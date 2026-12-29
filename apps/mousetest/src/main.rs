//! Mouse Test — diagnostic tool for verifying mouse input on multi-monitor.
//!
//! Layout:
//!   ┌─────────────────────────────────────────────────────┐
//!   │ Mouse Test                                  _ □ ✕ │
//!   ├─────────────────────────────────────────────────────┤
//!   │ Window: (X, Y)  Size: WxH                           │
//!   │ Desktop: (DX, DY)  Monitor: M0  Local: (LX, LY)     │
//!   ├─────────────────────────────────────────────────────┤
//!   │                                                     │
//!   │   [coordinate grid + crosshair at cursor]           │
//!   │                                                     │
//!   ├─────────────────────────────────────────────────────┤
//!   │ Last button: Left (single click)  Wheel: 5 events  │
//!   └─────────────────────────────────────────────────────┘
//!
//! On every mouse event we also dump the raw coords to serial via
//! `anyos_std::println!`, and a 1 Hz timer prints a positional snapshot
//! so a parallel `tee /tmp/anyos.log` capture preserves the full trace.

#![no_std]
#![no_main]

use anyos_std::{format, String};
use libanyui_client as ui;
use ui::Widget;

anyos_std::entry!(main);

const WIN_W: u32 = 800;
const WIN_H: u32 = 600;
const STATUS_H: u32 = 36;

const COL_CROSSHAIR: u32 = 0xFF0A84FF;
const COL_TRAIL: u32 = 0xFF80B0FF;

struct ClickInfo {
    button: u8, // 1=L, 2=R, 4=M, combined as bitmask
    last_time_ms: u32,
    consecutive: u32,
}

struct AppState {
    canvas: ui::Canvas,

    /// Last cursor position in canvas-local coords.
    cur_x: i32,
    cur_y: i32,

    /// Position trail for visualization (last N samples).
    trail: anyos_std::Vec<(i32, i32)>,

    /// Click detection.
    click: ClickInfo,

    /// Wheel event counters.
    wheel_up_events: u32,
    wheel_down_events: u32,

    /// Status labels.
    lbl_win_pos: ui::Label,
    lbl_win_size: ui::Label,
    lbl_canvas_pos: ui::Label,
    lbl_desktop_pos: ui::Label,
    lbl_monitor: ui::Label,
    lbl_monitor_local: ui::Label,
    lbl_button: ui::Label,
    lbl_wheel: ui::Label,

    /// Cached window handle so we can query its position each frame
    /// (the user might drag the window mid-test).
    win_id: u32,
}

static mut APP: Option<AppState> = None;
fn app() -> &'static mut AppState {
    unsafe { APP.as_mut().unwrap() }
}

const TRAIL_LEN: usize = 64;

fn current_time_ms() -> u32 {
    // anyos_std::sys::uptime_ms exists; fall back to a monotonic counter
    // if it doesn't on this branch. Approximate ms granularity is fine
    // for click-debounce.
    anyos_std::sys::uptime_ms() as u32
}

fn button_label(mask: u8) -> &'static str {
    match mask {
        0 => anyos_std::i18n::t("(none)"),
        1 => anyos_std::i18n::t("Left"),
        2 => anyos_std::i18n::t("Right"),
        4 => anyos_std::i18n::t("Middle"),
        3 => anyos_std::i18n::t("Left+Right"),
        5 => anyos_std::i18n::t("Left+Middle"),
        6 => anyos_std::i18n::t("Right+Middle"),
        7 => anyos_std::i18n::t("Left+Right+Middle"),
        _ => anyos_std::i18n::t("(unknown)"),
    }
}

fn click_count_word(n: u32) -> &'static str {
    match n {
        0 | 1 => anyos_std::i18n::t("single click"),
        2 => anyos_std::i18n::t("double click"),
        3 => anyos_std::i18n::t("triple click"),
        _ => anyos_std::i18n::t("multi click"),
    }
}

fn record_click(button: u8) {
    let now = current_time_ms();
    let s = app();
    // 500 ms debounce — same window most desktops use for double-click.
    let same_button = s.click.button == button;
    let close_in_time = now.saturating_sub(s.click.last_time_ms) <= 500;
    if same_button && close_in_time {
        s.click.consecutive = s.click.consecutive.saturating_add(1);
    } else {
        s.click.consecutive = 1;
    }
    s.click.button = button;
    s.click.last_time_ms = now;
}

fn render_grid() {
    let s = app();
    let canvas = &s.canvas;
    canvas.clear(ui::theme::colors().card_bg);

    // Grid: minor 25 px, major 100 px.
    let (width, height) = canvas.get_size();
    let (cw, ch) = (width as i32, height as i32);
    let mut x = 0i32;
    while x <= cw {
        let col = if x % 100 == 0 {
            ui::theme::colors().input_border
        } else {
            ui::theme::colors().separator
        };
        canvas.fill_rect(x, 0, 1, ch as u32, col);
        x += 25;
    }
    let mut y = 0i32;
    while y <= ch {
        let col = if y % 100 == 0 {
            ui::theme::colors().input_border
        } else {
            ui::theme::colors().separator
        };
        canvas.fill_rect(0, y, cw as u32, 1, col);
        y += 25;
    }

    // Coordinate labels on major lines.
    let mut x = 0i32;
    while x <= cw {
        if x > 0 && x + 24 <= cw {
            let label = format!("{}", x);
            canvas.draw_text(x + 2, 2, ui::theme::colors().text_secondary, 0, 10, &label);
        }
        x += 100;
    }
    let mut y = 0i32;
    while y <= ch {
        if y > 0 && y + 14 <= ch {
            let label = format!("{}", y);
            canvas.draw_text(2, y + 2, ui::theme::colors().text_secondary, 0, 10, &label);
        }
        y += 100;
    }

    // Trail of recent positions (oldest-faded).
    for (i, &(tx, ty)) in s.trail.iter().enumerate() {
        let radius = 2i32 + (i as i32 / 16);
        canvas.fill_rect(
            (tx - radius).max(0),
            (ty - radius).max(0),
            (radius * 2) as u32,
            (radius * 2) as u32,
            COL_TRAIL,
        );
    }

    // Crosshair at current cursor.
    if s.cur_x >= 0 && s.cur_x < cw && s.cur_y >= 0 && s.cur_y < ch {
        canvas.fill_rect(0, s.cur_y, cw as u32, 1, COL_CROSSHAIR);
        canvas.fill_rect(s.cur_x, 0, 1, ch as u32, COL_CROSSHAIR);
        // Centre marker.
        let r = 6i32;
        canvas.draw_rect(
            (s.cur_x - r).max(0),
            (s.cur_y - r).max(0),
            (r * 2) as u32,
            (r * 2) as u32,
            COL_CROSSHAIR,
            2,
        );
    }
}

/// Map a canvas-local point to virtual-desktop coordinates by combining
/// the window's frame position with the canvas's window-relative
/// position (queried live from libanyui so layout changes / drags are
/// reflected each event).
fn canvas_to_desktop(s: &AppState, cx: i32, cy: i32) -> (i32, i32) {
    let win: ui::Window = unsafe { core::mem::transmute(s.win_id) };
    let (wx, wy) = win.get_position();
    let (cax, cay) = s.canvas.get_abs_position();
    (wx + cax + cx, wy + cay + cy)
}

fn refresh_position_labels() {
    let s = app();
    let win: ui::Window = unsafe { core::mem::transmute(s.win_id) };
    let (wx, wy) = win.get_position();
    let (ww, wh) = win.get_size();

    s.lbl_win_pos
        .set_text(&anyos_std::i18n::tf("Window pos: ({}, {})", &[&(wx), &(wy)]));
    s.lbl_win_size
        .set_text(&anyos_std::i18n::tf("Window size: {}x{}", &[&(ww), &(wh)]));
    s.lbl_canvas_pos
        .set_text(&anyos_std::i18n::tf("Canvas-local: ({}, {})", &[&(s.cur_x), &(s.cur_y)]));

    // Desktop coords via libanyui's get_abs_position — includes the
    // window's frame offset (titlebar + borders) plus the canvas's
    // position inside the window content area, queried live so a window
    // drag or resize is picked up automatically.
    let (dx, dy) = canvas_to_desktop(s, s.cur_x, s.cur_y);
    s.lbl_desktop_pos
        .set_text(&anyos_std::i18n::tf("Desktop: ({}, {})", &[&(dx), &(dy)]));

    // Note: ui::Screen::at falls back to the primary when no screen
    // contains the point — useless for the "is the cursor visible
    // somewhere?" question. Do strict containment ourselves.
    let screens = ui::Screen::list();
    let containing = screens.iter().find(|scr| {
        dx >= scr.virtual_x && dy >= scr.virtual_y && dx < scr.right() && dy < scr.bottom()
    });
    if let Some(scr) = containing {
        let lx = dx - scr.virtual_x;
        let ly = dy - scr.virtual_y;
        let monitor = if scr.primary {
            "Primary monitor: M{} ({}x{})"
        } else {
            "Monitor: M{} ({}x{})"
        };
        s.lbl_monitor.set_text(&anyos_std::i18n::tf(
            monitor,
            &[&scr.id, &scr.width, &scr.height],
        ));
        s.lbl_monitor_local
            .set_text(&anyos_std::i18n::tf("Monitor-local: ({}, {})", &[&(lx), &(ly)]));
    } else {
        // Cursor sits outside every output — typical when the window
        // has been dragged so the canvas extends past a monitor edge.
        // Surface this clearly instead of silently reporting the
        // primary monitor's coords (which would be misleading).
        s.lbl_monitor
            .set_text(anyos_std::i18n::t("Outside all monitors"));
        s.lbl_monitor_local
            .set_text(anyos_std::i18n::t("Monitor-local: unavailable"));
    }
}

fn refresh_button_labels() {
    let s = app();
    let btn = button_label(s.click.button);
    let count = click_count_word(s.click.consecutive);
    if s.click.button == 0 {
        s.lbl_button.set_text(anyos_std::i18n::t("Last: (no click)"));
    } else {
        s.lbl_button.set_text(&anyos_std::i18n::tf("Last: {} ({}, x{})", &[&(btn), &(count), &(s.click.consecutive)]));
    }
    s.lbl_wheel.set_text(&anyos_std::i18n::tf("Wheel up: {}  down: {}", &[&(s.wheel_up_events), &(s.wheel_down_events)]));
}

fn handle_mouse_move(cx: i32, cy: i32) {
    let s = app();
    s.cur_x = cx;
    s.cur_y = cy;
    if s.trail.len() >= TRAIL_LEN {
        s.trail.remove(0);
    }
    s.trail.push((cx, cy));
    render_grid();
    refresh_position_labels();
}

fn handle_mouse_down(cx: i32, cy: i32, button_mask: u32) {
    // Filter out libanyui's wheel-as-mouse-down synthesised events
    // (button=2 -> wheel up, button=3 -> wheel down). The proper wheel
    // event is delivered via the on_wheel handler below; logging the
    // synthesised down here would double-count and inflate the
    // consecutive-click counter.
    if button_mask == 2 || button_mask == 3 {
        return;
    }
    let s = app();
    s.cur_x = cx;
    s.cur_y = cy;
    record_click(button_mask as u8);
    refresh_button_labels();
    refresh_position_labels();

    // Per-event serial dump for offline analysis.
    let (dx, dy) = canvas_to_desktop(s, cx, cy);
    let monitor = monitor_label(dx, dy);
    anyos_std::println!(
        "[mousetest] DOWN btn=0x{:x} canvas=({},{}) desktop=({},{}) {} consecutive={}",
        button_mask,
        cx,
        cy,
        dx,
        dy,
        monitor,
        s.click.consecutive
    );
}

fn handle_mouse_up(cx: i32, cy: i32, button_mask: u32) {
    if button_mask == 2 || button_mask == 3 {
        return;
    }
    let s = app();
    let (dx, dy) = canvas_to_desktop(s, cx, cy);
    let monitor = monitor_label(dx, dy);
    anyos_std::println!(
        "[mousetest]   UP btn=0x{:x} canvas=({},{}) desktop=({},{}) {}",
        button_mask,
        cx,
        cy,
        dx,
        dy,
        monitor
    );
}

fn handle_wheel(dz: i32) {
    let s = app();
    if dz > 0 {
        s.wheel_up_events = s.wheel_up_events.saturating_add(1);
    } else if dz < 0 {
        s.wheel_down_events = s.wheel_down_events.saturating_add(1);
    }
    refresh_button_labels();
    let dir = if dz > 0 {
        "up"
    } else if dz < 0 {
        "down"
    } else {
        "none"
    };
    let (dx, dy) = canvas_to_desktop(s, s.cur_x, s.cur_y);
    let monitor = monitor_label(dx, dy);
    anyos_std::println!(
        "[mousetest] WHEEL {} dz={} canvas=({},{}) desktop=({},{}) {} up={} down={}",
        dir,
        dz,
        s.cur_x,
        s.cur_y,
        dx,
        dy,
        monitor,
        s.wheel_up_events,
        s.wheel_down_events
    );
}

/// Look up which output a virtual-desktop point sits on. Strict
/// containment — `ui::Screen::at` falls back to the primary which would
/// log "M0" for a cursor that's actually off-screen.
fn monitor_label(dx: i32, dy: i32) -> String {
    let screens = ui::Screen::list();
    match screens.iter().find(|scr| {
        dx >= scr.virtual_x && dy >= scr.virtual_y && dx < scr.right() && dy < scr.bottom()
    }) {
        Some(scr) => format!(
            "M{} local=({},{})",
            scr.id,
            dx - scr.virtual_x,
            dy - scr.virtual_y
        ),
        None => String::from("(off-screen)"),
    }
}

fn one_second_tick() {
    let s = app();
    let (dx, dy) = canvas_to_desktop(s, s.cur_x, s.cur_y);
    let monitor = monitor_label(dx, dy);
    anyos_std::println!(
        "[mousetest] tick canvas=({},{}) desktop=({},{}) {} btn={} clicks={} wheel={}",
        s.cur_x,
        s.cur_y,
        dx,
        dy,
        monitor,
        button_label(s.click.button),
        s.click.consecutive,
        format!("up={} down={}", s.wheel_up_events, s.wheel_down_events)
    );
}

fn main() {
    if !ui::init() {
        return;
    }
    anyos_std::i18n::init();

    let (_, _, area_w, area_h) = ui::work_area();
    let width = area_w.saturating_sub(24).clamp(456, WIN_W);
    let height = area_h.saturating_sub(44).clamp(200, WIN_H);
    let right = width / 2 + 6;
    let column = width / 2 - 22;
    let hint_text = anyos_std::i18n::t(
        "Move / click / scroll over the grid below. Positions are logged to serial every second.",
    );
    let wrap = ui::measure_text(hint_text, 0, 11).0 > width - 32;
    let info_h = if wrap { 112 } else { 96 };
    let win = ui::Window::new_with_flags(
        anyos_std::i18n::t("Mouse Test"), -1, -1, width, height,
        ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE,
    );
    win.set_color(ui::theme::colors().window_bg);

    // ── Top info card ─────────────────────────────────────────
    let info = ui::View::new();
    info.set_dock(ui::DOCK_TOP);
    info.set_size(width, info_h);
    info.set_color(ui::theme::colors().toolbar_bg);
    info.set_padding(12, 8, 12, 8);

    let lbl_win_pos = ui::Label::new(anyos_std::i18n::t("Window pos: (?, ?)"));
    lbl_win_pos.set_position(16, 8);
    lbl_win_pos.set_size(column, 18);
    lbl_win_pos.set_text_color(ui::theme::colors().text);
    info.add(&lbl_win_pos);

    let lbl_win_size = ui::Label::new(anyos_std::i18n::t("Window size: ? x ?"));
    lbl_win_size.set_position(right as i32, 8);
    lbl_win_size.set_size(column, 18);
    lbl_win_size.set_text_color(ui::theme::colors().text);
    info.add(&lbl_win_size);

    let lbl_canvas_pos = ui::Label::new(anyos_std::i18n::t("Canvas-local: (?, ?)"));
    lbl_canvas_pos.set_position(16, 30);
    lbl_canvas_pos.set_size(column, 18);
    lbl_canvas_pos.set_text_color(ui::theme::colors().text);
    info.add(&lbl_canvas_pos);

    let lbl_desktop_pos = ui::Label::new(anyos_std::i18n::t("Desktop: (?, ?)"));
    lbl_desktop_pos.set_position(right as i32, 30);
    lbl_desktop_pos.set_size(column, 18);
    lbl_desktop_pos.set_text_color(ui::theme::colors().text);
    info.add(&lbl_desktop_pos);

    let lbl_monitor = ui::Label::new(anyos_std::i18n::t("Monitor: ?"));
    lbl_monitor.set_position(16, 52);
    lbl_monitor.set_size(column, 18);
    lbl_monitor.set_text_color(ui::theme::colors().text);
    info.add(&lbl_monitor);

    let lbl_monitor_local = ui::Label::new(anyos_std::i18n::t("Monitor-local: (?, ?)"));
    lbl_monitor_local.set_position(right as i32, 52);
    lbl_monitor_local.set_size(column, 18);
    lbl_monitor_local.set_text_color(ui::theme::colors().text);
    info.add(&lbl_monitor_local);

    // Hint
    let hint = ui::Label::new(hint_text);
    hint.set_position(16, 78);
    hint.set_size(width - 32, info_h - 78);
    hint.set_text_color(ui::theme::colors().text_secondary);
    hint.set_font_size(11);
    info.add(&hint);

    win.add(&info);

    // ── Bottom status card ───────────────────────────────────
    let status = ui::View::new();
    status.set_dock(ui::DOCK_BOTTOM);
    status.set_size(width, STATUS_H);
    status.set_color(ui::theme::colors().toolbar_bg);
    status.set_padding(12, 8, 12, 8);

    let lbl_button = ui::Label::new(anyos_std::i18n::t("Last: (no click)"));
    lbl_button.set_position(16, 8);
    lbl_button.set_size(column, 20);
    lbl_button.set_text_color(ui::theme::colors().text);
    status.add(&lbl_button);

    let lbl_wheel = ui::Label::new(anyos_std::i18n::t("Wheel up: 0  down: 0"));
    lbl_wheel.set_position(right as i32, 8);
    lbl_wheel.set_size(column, 20);
    lbl_wheel.set_text_color(ui::theme::colors().text);
    status.add(&lbl_wheel);

    win.add(&status);

    // ── Centre canvas ────────────────────────────────────────
    let canvas_w = width - 24;
    let canvas_h = height - info_h - STATUS_H;
    let canvas = ui::Canvas::new(canvas_w, canvas_h);
    canvas.set_dock(ui::DOCK_FILL);
    canvas.set_margin(12, 0, 12, 0);
    canvas.set_interactive(true);
    win.add(&canvas);

    // Initialise app state.
    unsafe {
        APP = Some(AppState {
            canvas: canvas.clone(),
            cur_x: -1,
            cur_y: -1,
            trail: anyos_std::Vec::with_capacity(TRAIL_LEN),
            click: ClickInfo {
                button: 0,
                last_time_ms: 0,
                consecutive: 0,
            },
            wheel_up_events: 0,
            wheel_down_events: 0,
            lbl_win_pos,
            lbl_win_size,
            lbl_canvas_pos,
            lbl_desktop_pos,
            lbl_monitor,
            lbl_monitor_local,
            lbl_button,
            lbl_wheel,
            win_id: win.id(),
        });
    }

    render_grid();
    refresh_position_labels();
    refresh_button_labels();

    // ── Wiring ────────────────────────────────────────────────
    canvas.on_mouse_move(|cx, cy| handle_mouse_move(cx, cy));
    canvas.on_mouse_down(|cx, cy, btn| handle_mouse_down(cx, cy, btn));
    canvas.on_mouse_up(|cx, cy, btn| handle_mouse_up(cx, cy, btn));
    canvas.on_wheel(|dz| handle_wheel(dz));

    // 1 Hz tick logging snapshot to serial.
    let _timer = ui::set_timer(1000, || one_second_tick());

    win.on_close(|_| ui::quit());
    ui::run();
}
