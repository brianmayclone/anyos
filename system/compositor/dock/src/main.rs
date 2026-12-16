#![no_std]
#![no_main]

use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::println;
use anyos_std::process;

use libanyui_client as anyui;

anyos_std::entry!(main);

mod config;
mod events;
mod framebuffer;
mod render;
mod settings;
mod theme;
mod types;

use config::{
    ensure_finder, is_finder, load_dock_config, load_ico_icon, load_icons, load_icons_hires,
    save_dock_config,
};
use events::{should_hide_from_dock, unpack_event_name};
use framebuffer::Framebuffer;
use render::{dock_hit_test, render_dock, DragInfo, RenderState};
use settings::{DockSettings, POS_BOTTOM, POS_LEFT};
use theme::{geometry, set_geometry, DockGeometry, EDGE_GAP};
use types::{DockItem, STILL_RUNNING};

/// Context menu item layouts per dock item state.
/// Items are pipe-separated. Index order must match handle_context_menu_click().
const MENU_PINNED_RUNNING: &str = "Show Window|Hide|-|Quit|-|Remove from Dock";
const MENU_PINNED_STOPPED: &str = "Open|-|Remove from Dock";
const MENU_TRANSIENT_RUNNING: &str = "Show Window|Hide|-|Quit|-|Keep in Dock";
// Finder: always pinned, cannot be removed
const MENU_FINDER_RUNNING: &str = "Show Window|Hide|-|Quit";
const MENU_FINDER_STOPPED: &str = "Open";
const MENU_EMPTY: &str = " ";

/// IPC channel name for dock reload notifications.
const DOCK_CHANNEL_NAME: &str = "dock";
/// Compositor event code: current global cursor position.
const EVT_CURSOR_POS: u32 = 0x0066;
/// Compositor command: request current global cursor position.
const CMD_GET_CURSOR_POS: u32 = 0x1035;
const CMD_SET_DOCK_AREA: u32 = 0x1038;

fn announce_work_area(settings: &DockSettings) {
    let inset = if settings.auto_hide { 0 } else { geometry().dock_height + EDGE_GAP as u32 };
    anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &[
        CMD_SET_DOCK_AREA, process::getpid(), settings.position, inset, 0,
    ]);
}

/// Timer intervals for adaptive tick rate.
const TIMER_FAST_MS: u32 = 16;  // ~60 Hz for animations / drag
const TIMER_IDLE_MS: u32 = 200; // 5 Hz for idle polling

/// Duration of magnification enter/exit animation (milliseconds).
const MAG_ANIM_MS: u32 = 150;
/// Duration of dock slide animation for auto-hide.
const AUTO_HIDE_ANIM_MS: u32 = 180;
/// Edge trigger band kept active when auto-hide is enabled.
const AUTO_HIDE_TRIGGER_PX: u32 = 18;
/// Total size of the invisible edge trigger window.
const AUTO_HIDE_TRIGGER_BAND_PX: u32 = 28;
/// How long the dock stays visible after the mouse leaves it.
const AUTO_HIDE_HIDE_DELAY_MS: u32 = 2500;
/// How long stale dock hover is tolerated after a missed MouseLeave event.
const HOVER_STALE_TIMEOUT_MS: u32 = 3000;

/// Extra width for vertical dock windows (tooltip display area).
const TOOLTIP_EXTRA_W: u32 = 200;

fn unscale_cursor_coord(v: i32) -> i32 {
    let scale = anyui::theme::get_scale_factor().max(1) as i32;
    if v >= 0 {
        (v * 100 + scale / 2) / scale
    } else {
        -((-v * 100 + scale / 2) / scale)
    }
}

fn hover_stale_timeout_ticks() -> u32 {
    anyos_std::sys::tick_hz()
        .max(1)
        .saturating_mul(HOVER_STALE_TIMEOUT_MS)
        / 1000
}

struct DockApp {
    win: anyui::Window,
    canvas: anyui::Canvas,
    trigger_win: anyui::Window,
    trigger_canvas: anyui::Canvas,
    items: Vec<DockItem>,
    hovered_idx: Option<usize>,
    bounce_items: Vec<(usize, u32)>,
    screen_width: u32,
    screen_height: u32,
    scale_factor: u32,
    fb: Framebuffer,
    sys_sub: u32,
    has_gpu: bool,
    tid_names: Vec<(u32, String)>,
    needs_redraw: bool,
    last_theme: bool,
    // Context menu
    ctx_menu_id: u32,
    ctx_menu_idx: Option<usize>,
    last_menu_text: &'static str,
    // Drag-and-drop
    drag_mouse_down: bool,
    drag_start_x: i32,
    drag_start_y: i32,
    drag_idx: usize,
    drag_active: bool,
    // IPC channel for reload notifications
    dock_chan: u32,
    dock_sub: u32,
    compositor_chan: u32,
    compositor_reply_chan: u32,
    compositor_sub: u32,
    // Adaptive timer: 16ms when active, 200ms when idle
    timer_id: u32,
    fast_timer: bool,
    // Dock settings
    settings: DockSettings,
    // Magnification animation state
    mouse_in_dock: bool,
    mag_progress: i32,
    mag_start_val: i32,
    mag_target: i32,
    mag_start_time: u32,
    // Keyboard navigation
    kb_focus: bool,
    kb_selected: usize,
    // Window list poll — reconciliation safety net
    last_window_poll: u32,
    // Auto-hide slide animation state
    auto_hide_hot: bool,
    slide_progress: i32,
    slide_start_val: i32,
    slide_target: i32,
    slide_start_time: u32,
    win_x: i32,
    win_y: i32,
    trigger_hot: bool,
    hold_open_until: u32,
    trigger_visible: bool,
    screen_mouse_x: i32,
    screen_mouse_y: i32,
    last_cursor_in_dock_window: u32,
}

anyos_std::global_app_state!(DockApp);

/// Compute the dock window rectangle based on position and screen size.
fn dock_window_rect(geom: &DockGeometry, screen_w: u32, screen_h: u32) -> (i32, i32, u32, u32) {
    match geom.position {
        POS_LEFT => (0, 0, (geom.total_h + TOOLTIP_EXTRA_W).min(screen_w), screen_h),
        POS_BOTTOM => (0, screen_h.saturating_sub(geom.total_h) as i32, screen_w, geom.total_h),
        _ => {
            // POS_RIGHT
            let w = (geom.total_h + TOOLTIP_EXTRA_W).min(screen_w);
            ((screen_w - w) as i32, 0, w, screen_h)
        }
    }
}

fn dock_hidden_pos(geom: &DockGeometry, screen_w: u32, screen_h: u32, ww: u32, wh: u32) -> (i32, i32) {
    match geom.position {
        POS_LEFT => (-(ww as i32) + AUTO_HIDE_TRIGGER_PX as i32, 0),
        POS_BOTTOM => (0, screen_h as i32 - AUTO_HIDE_TRIGGER_PX as i32),
        _ => (screen_w as i32 - AUTO_HIDE_TRIGGER_PX as i32, 0),
    }
}

fn dock_window_rect_for_progress(
    geom: &DockGeometry,
    screen_w: u32,
    screen_h: u32,
    progress: i32,
) -> (i32, i32, u32, u32) {
    let (shown_x, shown_y, ww, wh) = dock_window_rect(geom, screen_w, screen_h);
    let (hidden_x, hidden_y) = dock_hidden_pos(geom, screen_w, screen_h, ww, wh);
    let p = progress.clamp(0, 1000);
    let x = hidden_x + (shown_x - hidden_x) * p / 1000;
    let y = hidden_y + (shown_y - hidden_y) * p / 1000;
    (x, y, ww, wh)
}

fn trigger_window_rect(geom: &DockGeometry, screen_w: u32, screen_h: u32) -> (i32, i32, u32, u32) {
    match geom.position {
        POS_LEFT => (0, 0, AUTO_HIDE_TRIGGER_BAND_PX, screen_h),
        POS_BOTTOM => (
            0,
            screen_h.saturating_sub(AUTO_HIDE_TRIGGER_BAND_PX) as i32,
            screen_w,
            AUTO_HIDE_TRIGGER_BAND_PX,
        ),
        _ => (
            screen_w.saturating_sub(AUTO_HIDE_TRIGGER_BAND_PX) as i32,
            0,
            AUTO_HIDE_TRIGGER_BAND_PX,
            screen_h,
        ),
    }
}

fn desired_slide_target() -> i32 {
    let a = app();
    let now = anyos_std::sys::uptime();
    let hold_open = a.hold_open_until != 0 && now <= a.hold_open_until;
    if !a.settings.auto_hide
        || a.drag_active
        || a.drag_mouse_down
        || a.kb_focus
        || a.auto_hide_hot
        || a.trigger_hot
        || hold_open
    {
        1000
    } else {
        0
    }
}

fn start_hide_delay() {
    let a = app();
    let delay_ticks = anyos_std::sys::tick_hz()
        .max(1)
        .saturating_mul(AUTO_HIDE_HIDE_DELAY_MS)
        / 1000;
    a.hold_open_until = anyos_std::sys::uptime().wrapping_add(delay_ticks.max(1));
}

fn ensure_slide_target(show: bool) {
    let a = app();
    let target = if show { 1000 } else { 0 };
    if a.slide_target == target && a.slide_progress == target {
        return;
    }
    if a.slide_target != target {
        a.slide_start_val = a.slide_progress;
        a.slide_target = target;
        a.slide_start_time = anyos_std::sys::uptime();
    }
}

fn apply_window_position(progress: i32) {
    let a = app();
    let (wx, wy, _, _) =
        dock_window_rect_for_progress(geometry(), a.screen_width, a.screen_height, progress);
    if wx != a.win_x || wy != a.win_y {
        a.win.move_to(wx, wy);
        a.win_x = wx;
        a.win_y = wy;
    }
}

fn update_trigger_window() {
    let a = app();
    let should_show = a.settings.auto_hide && a.slide_progress <= 120 && !a.auto_hide_hot;
    if should_show {
        let (tx, ty, tw, th) = trigger_window_rect(geometry(), a.screen_width, a.screen_height);
        if !a.trigger_visible {
            a.trigger_win.resize(tw, th);
            a.trigger_canvas.set_size(tw, th);
            a.trigger_win.move_to(tx, ty);
            a.trigger_visible = true;
        } else {
            a.trigger_win.move_to(tx, ty);
        }
    } else if a.trigger_visible {
        a.trigger_win.move_to(-10000, -10000);
        a.trigger_visible = false;
    }
}

fn point_in_rect(px: i32, py: i32, rx: i32, ry: i32, rw: u32, rh: u32) -> bool {
    px >= rx && py >= ry && px < rx + rw as i32 && py < ry + rh as i32
}

fn resolve_app_path_for_process_name(name: &str) -> String {
    anyos_std::icons::find_app_bundle_by_name(name)
        .unwrap_or_else(|| alloc::format!("/System/bin/{}", name))
}

fn dock_item_matches_process_name(item: &DockItem, name: &str) -> bool {
    let raw_basename = item.bin_path.rsplit('/').next().unwrap_or("");
    let basename = raw_basename.strip_suffix(".app").unwrap_or(raw_basename);
    if basename.eq_ignore_ascii_case(name) {
        return true;
    }

    if item.bin_path.ends_with(".app") {
        let display_name = anyos_std::icons::app_bundle_name(&item.bin_path);
        if display_name.as_str().eq_ignore_ascii_case(name) {
            return true;
        }
    }

    anyos_std::icons::find_app_bundle_by_name(name)
        .map(|bundle| bundle == item.bin_path)
        .unwrap_or(false)
}

fn thread_name_for_tid(tid: u32) -> Option<String> {
    let cached = {
        let a = app();
        a.tid_names
            .iter()
            .find(|(t, _)| *t == tid)
            .map(|(_, n)| n.clone())
    };
    let queried = events::query_thread_name(tid);

    let name = match (cached, queried) {
        (Some(cached), Some(queried)) => {
            if queried.len() > cached.len() {
                queried
            } else {
                cached
            }
        }
        (Some(cached), None) => cached,
        (None, Some(queried)) => queried,
        (None, None) => return None,
    };

    let a = app();
    if let Some((_, cached_name)) = a.tid_names.iter_mut().find(|(t, _)| *t == tid) {
        if cached_name.as_str() != name.as_str() {
            *cached_name = name.clone();
        }
    } else {
        a.tid_names.push((tid, name.clone()));
    }

    Some(name)
}

fn update_auto_hide_hot_from_cursor() {
    let a = app();
    let (dx, dy, dw, dh) = dock_window_rect_for_progress(
        geometry(),
        a.screen_width,
        a.screen_height,
        a.slide_progress,
    );
    let dock_hot = point_in_rect(a.screen_mouse_x, a.screen_mouse_y, dx, dy, dw, dh);
    let trigger_hot = if a.trigger_visible {
        let (tx, ty, tw, th) = trigger_window_rect(geometry(), a.screen_width, a.screen_height);
        point_in_rect(a.screen_mouse_x, a.screen_mouse_y, tx, ty, tw, th)
    } else {
        false
    };

    if dock_hot != a.auto_hide_hot {
        a.auto_hide_hot = dock_hot;
        if dock_hot {
            a.hold_open_until = 0;
        } else {
            start_hide_delay();
        }
    }
    if trigger_hot != a.trigger_hot {
        a.trigger_hot = trigger_hot;
        if trigger_hot {
            a.hold_open_until = 0;
        } else if !dock_hot {
            start_hide_delay();
        }
    }
}

fn poll_compositor_cursor() {
    let a = app();
    let request = [CMD_GET_CURSOR_POS, a.compositor_sub, a.compositor_reply_chan, 0, 0];
    anyos_std::ipc::evt_chan_emit(a.compositor_chan, &request);

    let mut buf = [0u32; 5];
    while anyos_std::ipc::evt_chan_poll(a.compositor_reply_chan, a.compositor_sub, &mut buf) {
        if buf[0] == EVT_CURSOR_POS {
            let a = app();
            a.screen_mouse_x = unscale_cursor_coord(buf[1] as i32);
            a.screen_mouse_y = unscale_cursor_coord(buf[2] as i32);
        }
    }
}

/// Check if the mouse cursor (in local/canvas coordinates) is within the dock zone.
fn mouse_in_dock_zone(lx: i32, ly: i32, fb_w: u32) -> bool {
    let geom = geometry();
    match geom.position {
        POS_BOTTOM => ly >= (geom.margin as i32 - 8),
        // Left: pill flush at x=0, zone extends pill_w + 8px into the window
        POS_LEFT => lx <= (geom.dock_height as i32 + EDGE_GAP + 8),
        // Right: pill flush at right edge of framebuffer
        _ => lx >= (fb_w as i32 - geom.dock_height as i32 - EDGE_GAP - 8),
    }
}

/// Returns true when the dock needs the fast 16ms timer.
fn needs_fast_timer() -> bool {
    let a = app();
    a.drag_active
        || a.drag_mouse_down
        || !a.bounce_items.is_empty()
        || a.mag_progress != a.mag_target
        || a.slide_progress != a.slide_target
}

/// Switch to fast (16ms) timer. No-op if already fast.
fn ensure_fast_timer() {
    let a = app();
    if a.fast_timer { return; }
    anyui::kill_timer(a.timer_id);
    a.timer_id = anyui::set_timer(TIMER_FAST_MS, || { tick(); });
    a.fast_timer = true;
}

/// Switch to idle (200ms) timer. No-op if already idle.
fn ensure_idle_timer() {
    let a = app();
    if !a.fast_timer { return; }
    anyui::kill_timer(a.timer_id);
    a.timer_id = anyui::set_timer(TIMER_IDLE_MS, || { tick(); });
    a.fast_timer = false;
}

fn main() {
    println!("dock: starting with anyui...");

    if !anyui::init() {
        println!("dock: FAILED to init anyui");
        return;
    }

    let (screen_width, screen_height) = anyui::screen_size();
    println!("dock: screen_size={}x{}", screen_width, screen_height);
    if screen_width == 0 || screen_height == 0 {
        println!("dock: FAILED — screen size is zero");
        return;
    }

    // Load settings and initialize geometry
    let dock_settings = settings::load_dock_settings();
    set_geometry(DockGeometry::from_settings(&dock_settings));

    let initial_slide = if dock_settings.auto_hide { 0 } else { 1000 };
    let initial_trigger_visible = dock_settings.auto_hide && initial_slide <= 120;
    let (wx, wy, ww, wh) =
        dock_window_rect_for_progress(geometry(), screen_width, screen_height, initial_slide);

    let flags =
        anyui::WIN_FLAG_BORDERLESS | anyui::WIN_FLAG_NOT_RESIZABLE | anyui::WIN_FLAG_ALWAYS_ON_TOP;
    let dock_flags = flags | anyui::WIN_FLAG_ALPHA_HIT_TEST;

    let win = anyui::Window::new_with_flags("Dock", wx, wy, ww, wh, dock_flags);
    win.set_color(0x00000000);

    let canvas = anyui::Canvas::new(ww, wh);
    canvas.set_dock(anyui::DOCK_FILL);
    canvas.set_interactive(true);
    win.add(&canvas);

    let (tx, ty, tw, th) = trigger_window_rect(geometry(), screen_width, screen_height);
    let trigger_win = anyui::Window::new_with_flags("DockTrigger", tx, ty, tw, th, flags);
    trigger_win.set_color(0x00000000);
    let trigger_canvas = anyui::Canvas::new(tw, th);
    trigger_canvas.set_dock(anyui::DOCK_FILL);
    trigger_canvas.set_interactive(true);
    trigger_canvas.clear(0);
    trigger_win.add(&trigger_canvas);
    if !initial_trigger_visible {
        trigger_win.move_to(-10000, -10000);
    }

    // Context menu (attached to canvas, text updated dynamically in tick)
    let ctx_menu = anyui::ContextMenu::new(MENU_EMPTY);
    let ctx_menu_id = anyui::Widget::id(&ctx_menu);
    canvas.set_context_menu(&ctx_menu);
    win.add(&ctx_menu);

    ctx_menu.on_item_click(|e| {
        handle_context_menu_click(e.index);
    });

    // Subscribe to system events (process spawn/exit notifications)
    let sys_sub = anyos_std::ipc::evt_sys_subscribe(0);

    // Create IPC channel for dock reload notifications (from Finder etc.)
    let dock_chan = anyos_std::ipc::evt_chan_create(DOCK_CHANNEL_NAME);
    let dock_sub = anyos_std::ipc::evt_chan_subscribe(dock_chan, 0);
    let compositor_cmd_chan = anyui::get_compositor_channel();
    announce_work_area(&dock_settings);
    let compositor_reply_chan = anyos_std::ipc::evt_chan_create("dock.reply");
    let compositor_sub = anyos_std::ipc::evt_chan_subscribe(compositor_reply_chan, EVT_CURSOR_POS);

    // Load dock items from config + icons (Finder is always present)
    let mut items = load_dock_config();
    ensure_finder(&mut items);
    load_icons(&mut items, dock_settings.icon_size);
    if dock_settings.magnification {
        load_icons_hires(&mut items, dock_settings.mag_size);
    }

    let fb = Framebuffer::new(ww, wh);
    let has_gpu = anyos_std::ui::window::gpu_has_accel();

    unsafe {
        APP = Some(DockApp {
            win,
            canvas,
            trigger_win,
            trigger_canvas,
            items,
            hovered_idx: None,
            bounce_items: Vec::new(),
            screen_width,
            screen_height,
            scale_factor: anyui::theme::get_scale_factor(),
            fb,
            sys_sub,
            has_gpu,
            tid_names: Vec::new(),
            needs_redraw: true,
            last_theme: theme::is_light(),
            ctx_menu_id,
            ctx_menu_idx: None,
            last_menu_text: MENU_EMPTY,
            drag_mouse_down: false,
            drag_start_x: 0,
            drag_start_y: 0,
            drag_idx: 0,
            drag_active: false,
            dock_chan,
            dock_sub,
            compositor_chan: compositor_cmd_chan,
            compositor_reply_chan,
            compositor_sub,
            timer_id: 0,
            fast_timer: false,
            settings: dock_settings,
            mouse_in_dock: false,
            mag_progress: 0,
            mag_start_val: 0,
            mag_target: 0,
            mag_start_time: 0,
            kb_focus: false,
            kb_selected: 0,
            last_window_poll: 0,
            auto_hide_hot: false,
            slide_progress: initial_slide,
            slide_start_val: initial_slide,
            slide_target: initial_slide,
            slide_start_time: anyos_std::sys::uptime(),
            win_x: wx,
            win_y: wy,
            trigger_hot: false,
            hold_open_until: 0,
            trigger_visible: initial_trigger_visible,
            screen_mouse_x: 0,
            screen_mouse_y: 0,
            last_cursor_in_dock_window: anyos_std::sys::uptime(),
        });
    }

    // Initial render
    {
        let a = app();
        let rs = RenderState {
            hover_idx: a.hovered_idx,
            bounce_items: &a.bounce_items,
            now: anyos_std::sys::uptime(),
            drag: None,
            mouse_along: 0,
            mag_progress: 0,
            settings: &a.settings,
            kb_focus: a.kb_focus,
        };
        render_dock(&mut a.fb, &a.items, a.screen_width, a.screen_height, &rs);
        a.canvas.copy_pixels_from(&a.fb.pixels);
        a.needs_redraw = false;
    }

    // Mouse move — immediate magnification render for smooth swiping
    app().canvas.on_mouse_move(|mx, my| {
        let a = app();
        a.last_cursor_in_dock_window = anyos_std::sys::uptime();
        // Mouse movement exits keyboard navigation mode
        if a.kb_focus {
            a.kb_focus = false;
            a.needs_redraw = true;
        }
        // Only do immediate render when magnification is active
        if !a.settings.magnification || a.mag_progress <= 0 || a.drag_active {
            return;
        }
        let mouse_along = match geometry().position {
            POS_BOTTOM => mx,
            _ => my,
        };

        // Update hover
        let new_hover = dock_hit_test(
            mx, my, a.screen_width, a.screen_height,
            &a.items, &a.settings, mouse_along, a.mag_progress,
        );
        if new_hover != a.hovered_idx {
            a.hovered_idx = new_hover;
            update_context_menu();
        }

        // Immediate render — no waiting for next timer tick
        let now = anyos_std::sys::uptime();
        let rs = RenderState {
            hover_idx: a.hovered_idx,
            bounce_items: &a.bounce_items,
            now,
            drag: None,
            mouse_along,
            mag_progress: a.mag_progress,
            settings: &a.settings,
            kb_focus: a.kb_focus,
        };
        render_dock(&mut a.fb, &a.items, a.screen_width, a.screen_height, &rs);
        a.canvas.copy_pixels_from(&a.fb.pixels);
        a.needs_redraw = false;
    });

    app().canvas.on_mouse_enter(|_| {
        let a = app();
        a.last_cursor_in_dock_window = anyos_std::sys::uptime();
        a.auto_hide_hot = true;
        a.trigger_hot = false;
        a.hold_open_until = 0;
        ensure_slide_target(true);
        ensure_fast_timer();
    });

    app().canvas.on_mouse_leave(|_| {
        let a = app();
        let now = anyos_std::sys::uptime();
        a.last_cursor_in_dock_window = now.wrapping_sub(hover_stale_timeout_ticks().max(1));
        a.hovered_idx = None;
        a.mouse_in_dock = false;
        a.mag_start_val = a.mag_progress;
        a.mag_target = 0;
        a.mag_start_time = now;
        a.auto_hide_hot = false;
        start_hide_delay();
        ensure_slide_target(desired_slide_target() != 0);
        a.needs_redraw = true;
        ensure_fast_timer();
    });

    app().trigger_canvas.on_mouse_enter(|_| {
        let a = app();
        a.trigger_hot = true;
        a.hold_open_until = 0;
        ensure_fast_timer();
    });

    app().trigger_canvas.on_mouse_leave(|_| {
        let a = app();
        a.trigger_hot = false;
        start_hide_delay();
        ensure_fast_timer();
    });

    // Mouse down — start potential drag (left button) or context menu prep (right button)
    app().canvas.on_mouse_down(|x, y, button| {
        let a = app();
        if button == 1 {
            // Left click — start potential drag
            let mouse_along = match geometry().position {
                POS_BOTTOM => x,
                _ => y,
            };
            if let Some(idx) = dock_hit_test(
                x, y, a.screen_width, a.screen_height,
                &a.items, &a.settings, mouse_along, a.mag_progress,
            ) {
                a.drag_mouse_down = true;
                a.drag_start_x = x;
                a.drag_start_y = y;
                a.drag_idx = idx;
                ensure_fast_timer();
            }
        }
        // Right-click context menu is handled automatically by anyui
    });

    // Mouse up — finalize drag or handle click
    app().canvas.on_mouse_up(|x, y, _button| {
        let a = app();
        if a.drag_active {
            finalize_drag(x, y);
        } else if a.drag_mouse_down {
            // Was a click (no drag movement)
            handle_dock_click(a.drag_start_x, a.drag_start_y);
        }
        a.drag_mouse_down = false;
        a.drag_active = false;
        a.needs_redraw = true;
    });

    // Keyboard navigation — activated when dock window receives focus (e.g. via Tab from desktop)
    app().win.on_key_down(|e| {
        handle_dock_key(e.keycode);
    });

    // Window lifecycle: add transient items only when a window is actually opened
    anyui::on_window_opened(|app_tid| {
        handle_window_opened(app_tid);
        ensure_fast_timer(); // bounce animation
    });

    // Window lifecycle: remove transient items when last window closes
    anyui::on_window_closed(|app_tid| {
        handle_window_closed(app_tid);
    });

    // Window list reconciliation: safety net for missed events
    anyui::on_window_list(|_count| {
        reconcile_window_list();
    });

    // Start with idle timer — switches to fast (16ms) when animations/drag are active
    app().timer_id = anyui::set_timer(TIMER_IDLE_MS, || {
        tick();
    });

    win.on_close(|_| {
        anyui::quit();
    });

    anyui::run();
}

fn tick() {
    // Scale changes arrive on the UI event channel, separate from the
    // resolution events we receive through the process subscription.
    if anyui::theme::get_scale_factor() != app().scale_factor {
        refresh_display_geometry();
    }
    let a = app();
    let now = anyos_std::sys::uptime();
    let hz = anyos_std::sys::tick_hz().max(1);

    poll_compositor_cursor();
    update_auto_hide_hot_from_cursor();

    // Check hover via the compositor cursor position.  `canvas.get_mouse()`
    // can be stale if a rapid exit skips MouseLeave, so this timer tick acts
    // as a watchdog and collapses magnification/tooltip state when the global
    // cursor is no longer over the dock window.
    let cursor_in_window = point_in_rect(
        a.screen_mouse_x,
        a.screen_mouse_y,
        a.win_x,
        a.win_y,
        a.fb.width,
        a.fb.height,
    );
    if cursor_in_window {
        a.last_cursor_in_dock_window = now;
    }
    let cursor_recently_in_window = cursor_in_window
        || now.wrapping_sub(a.last_cursor_in_dock_window) < hover_stale_timeout_ticks();
    let (mx, my, _) = a.canvas.get_mouse();
    let mouse_along = match geometry().position {
        POS_BOTTOM => mx,
        _ => my,
    };

    let new_hover = if a.drag_active || !cursor_recently_in_window {
        None // Suppress hover tooltip during drag
    } else {
        dock_hit_test(
            mx, my, a.screen_width, a.screen_height,
            &a.items, &a.settings, mouse_along, a.mag_progress,
        )
    };

    if new_hover != a.hovered_idx {
        a.hovered_idx = new_hover;
        a.needs_redraw = true;
        // Update context menu text for the hovered item
        update_context_menu();
    }

    // Magnification: check if mouse is in dock zone
    let in_zone = !a.items.is_empty()
        && a.settings.magnification
        && !a.drag_active
        && cursor_recently_in_window
        && mouse_in_dock_zone(mx, my, a.fb.width);

    if in_zone != a.mouse_in_dock {
        a.mouse_in_dock = in_zone;
        a.mag_start_val = a.mag_progress;
        a.mag_target = if in_zone { 1000 } else { 0 };
        a.mag_start_time = now;
        if in_zone {
            ensure_fast_timer();
        }
    }

    // Auto-hide slide animation
    let desired_target = desired_slide_target();
    if desired_target != a.slide_target {
        a.slide_start_val = a.slide_progress;
        a.slide_target = desired_target;
        a.slide_start_time = now;
        ensure_fast_timer();
    }
    if a.slide_progress != a.slide_target {
        let elapsed_ms = now.wrapping_sub(a.slide_start_time) * 1000 / hz;
        if elapsed_ms >= AUTO_HIDE_ANIM_MS {
            a.slide_progress = a.slide_target;
        } else {
            let t = (elapsed_ms * 1000 / AUTO_HIDE_ANIM_MS) as i32;
            let eased = t * (2000 - t) / 1000;
            let diff = a.slide_target - a.slide_start_val;
            a.slide_progress = a.slide_start_val + diff * eased / 1000;
        }
        apply_window_position(a.slide_progress);
    }
    update_trigger_window();

    // Animate magnification progress
    if a.mag_progress != a.mag_target {
        let elapsed_ms = now.wrapping_sub(a.mag_start_time) * 1000 / hz;
        if elapsed_ms >= MAG_ANIM_MS {
            a.mag_progress = a.mag_target;
        } else {
            let t = (elapsed_ms * 1000 / MAG_ANIM_MS) as i32;
            // EaseOut: t * (2 - t)
            let eased = t * (2000 - t) / 1000;
            let diff = a.mag_target - a.mag_start_val;
            a.mag_progress = a.mag_start_val + diff * eased / 1000;
        }
        a.needs_redraw = true;
    }

    // Mouse movement is already drawn synchronously in on_mouse_move.
    // A stationary pointer needs no new frame after the animation settles.

    // Check drag activation (button held, moved > 5px along dock axis)
    if a.drag_mouse_down && !a.drag_active {
        let drag_dist = match geometry().position {
            POS_BOTTOM => (mx - a.drag_start_x).abs(),
            _ => (my - a.drag_start_y).abs(),
        };
        if drag_dist > 5 {
            a.drag_active = true;
            a.needs_redraw = true;
        }
    }

    // During drag, continuously update render
    if a.drag_active {
        a.needs_redraw = true;
    }

    // Check theme changes
    let current_theme = theme::is_light();
    if current_theme != a.last_theme {
        a.last_theme = current_theme;
        a.needs_redraw = true;
    }

    // Poll system events + dock IPC channel
    process_system_events();
    poll_dock_channel();

    // Periodically request window list from compositor (every ~3 seconds)
    // This is a safety net: if EVT_WINDOW_OPENED/CLOSED events were missed
    // (e.g., race at startup, queue overflow), this reconciles the dock state.
    {
        let a = app();
        let elapsed = now.wrapping_sub(a.last_window_poll);
        let poll_interval = hz; // 1 second
        if elapsed >= poll_interval {
            a.last_window_poll = now;
            anyui::request_window_list();
        }
    }

    // Clean up finished bounces (>2 seconds)
    let a = app();
    a.bounce_items.retain(|(_, start)| {
        let elapsed_ms = now.wrapping_sub(*start) * 1000 / hz;
        elapsed_ms < 2000
    });
    if !a.bounce_items.is_empty() {
        a.needs_redraw = true;
    }

    // Redraw if needed
    if a.needs_redraw {
        let drag = if a.drag_active {
            Some(DragInfo {
                source_idx: a.drag_idx,
                mouse_x: mx,
                mouse_y: my,
            })
        } else {
            None
        };

        let rs = RenderState {
            hover_idx: a.hovered_idx,
            bounce_items: &a.bounce_items,
            now,
            drag,
            mouse_along,
            mag_progress: a.mag_progress,
            settings: &a.settings,
            kb_focus: a.kb_focus,
        };
        render_dock(&mut a.fb, &a.items, a.screen_width, a.screen_height, &rs);
        a.canvas.copy_pixels_from(&a.fb.pixels);
        a.needs_redraw = false;
    }

    // Adaptive timer: switch between 16ms (active) and 200ms (idle)
    if needs_fast_timer() {
        ensure_fast_timer();
    } else {
        ensure_idle_timer();
    }
}

/// Update context menu text based on the currently hovered dock item.
fn update_context_menu() {
    let a = app();
    let new_text = match a.hovered_idx {
        Some(idx) => {
            if let Some(item) = a.items.get(idx) {
                a.ctx_menu_idx = Some(idx);
                if is_finder(item) {
                    if item.running { MENU_FINDER_RUNNING } else { MENU_FINDER_STOPPED }
                } else if item.pinned {
                    if item.running { MENU_PINNED_RUNNING } else { MENU_PINNED_STOPPED }
                } else {
                    MENU_TRANSIENT_RUNNING
                }
            } else {
                a.ctx_menu_idx = None;
                MENU_EMPTY
            }
        }
        None => {
            a.ctx_menu_idx = None;
            MENU_EMPTY
        }
    };

    if !core::ptr::eq(new_text, a.last_menu_text) {
        a.last_menu_text = new_text;
        anyui::Control::from_id(a.ctx_menu_id).set_text(new_text);
    }
}

/// Handle keyboard navigation in the dock.
fn handle_dock_key(keycode: u32) {
    let a = app();
    let count = a.items.len();
    if count == 0 { return; }

    match keycode {
        anyui::KEY_RIGHT | anyui::KEY_DOWN => {
            // Activate keyboard mode or move to next item
            if !a.kb_focus {
                a.kb_focus = true;
                a.kb_selected = 0;
            } else {
                a.kb_selected = (a.kb_selected + 1) % count;
            }
            a.hovered_idx = Some(a.kb_selected);
            a.needs_redraw = true;
            ensure_fast_timer();
        }
        anyui::KEY_LEFT | anyui::KEY_UP => {
            if !a.kb_focus {
                a.kb_focus = true;
                a.kb_selected = count.saturating_sub(1);
            } else {
                a.kb_selected = if a.kb_selected == 0 { count - 1 } else { a.kb_selected - 1 };
            }
            a.hovered_idx = Some(a.kb_selected);
            a.needs_redraw = true;
            ensure_fast_timer();
        }
        anyui::KEY_ENTER => {
            if a.kb_focus {
                let idx = a.kb_selected;
                activate_dock_item(idx);
                a.kb_focus = false;
                a.hovered_idx = None;
                a.needs_redraw = true;
            }
        }
        anyui::KEY_ESCAPE => {
            if a.kb_focus {
                a.kb_focus = false;
                a.hovered_idx = None;
                a.needs_redraw = true;
            }
        }
        anyui::KEY_TAB => {
            // Tab enters keyboard mode if not yet active, otherwise exit
            if !a.kb_focus {
                a.kb_focus = true;
                a.kb_selected = 0;
                a.hovered_idx = Some(0);
                a.needs_redraw = true;
                ensure_fast_timer();
            } else {
                a.kb_focus = false;
                a.hovered_idx = None;
                a.needs_redraw = true;
            }
        }
        _ => {}
    }
}

/// Activate a dock item by index — launch if not running, focus if running.
fn activate_dock_item(idx: usize) {
    let a = app();
    let item = match a.items.get_mut(idx) {
        Some(i) => i,
        None => return,
    };

    if item.tid != 0 {
        let status = process::try_waitpid(item.tid);
        if status == STILL_RUNNING {
            // App running — focus its window
            let cmd: [u32; 5] = [0x100A, item.tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
            return;
        }
        item.running = false;
        item.tid = 0;
    }

    let tid = process::launch_app(&item.bin_path, "");
    if tid != 0 && tid != u32::MAX {
        item.tid = tid;
        item.running = true;
        if a.has_gpu {
            a.bounce_items.push((idx, anyos_std::sys::uptime()));
            ensure_fast_timer();
        }
        a.needs_redraw = true;
    }
}

/// Handle a click on a dock item — launch or focus the app.
fn handle_dock_click(lx: i32, ly: i32) {
    let a = app();
    let mouse_along = match geometry().position {
        POS_BOTTOM => lx,
        _ => ly,
    };
    let idx = match dock_hit_test(
        lx, ly, a.screen_width, a.screen_height,
        &a.items, &a.settings, mouse_along, a.mag_progress,
    ) {
        Some(i) => i,
        None => return,
    };
    let item = match a.items.get_mut(idx) {
        Some(i) => i,
        None => return,
    };

    if item.tid != 0 {
        let status = process::try_waitpid(item.tid);
        if status == STILL_RUNNING {
            // App running — focus its window via compositor IPC
            let cmd: [u32; 5] = [0x100A, item.tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
            return;
        }
        // App exited — reset and re-launch below
        item.running = false;
        item.tid = 0;
    }

    let tid = process::launch_app(&item.bin_path, "");
    if tid != 0 && tid != u32::MAX {
        item.tid = tid;
        item.running = true;
        if a.has_gpu {
            a.bounce_items.push((idx, anyos_std::sys::uptime()));
            ensure_fast_timer();
        }
        a.needs_redraw = true;
    }
}

/// Handle context menu item click.
fn handle_context_menu_click(index: u32) {
    let a = app();
    let item_idx = match a.ctx_menu_idx {
        Some(i) => i,
        None => return,
    };

    let menu_text = a.last_menu_text;

    if core::ptr::eq(menu_text, MENU_PINNED_RUNNING) {
        // "Show Window|Hide|-|Quit|-|Remove from Dock"
        match index {
            0 => action_focus(item_idx),
            1 => action_hide(item_idx),
            3 => action_quit(item_idx),
            5 => action_unpin(item_idx),
            _ => {}
        }
    } else if core::ptr::eq(menu_text, MENU_PINNED_STOPPED) {
        // "Open|-|Remove from Dock"
        match index {
            0 => action_open(item_idx),
            2 => action_unpin(item_idx),
            _ => {}
        }
    } else if core::ptr::eq(menu_text, MENU_TRANSIENT_RUNNING) {
        // "Show Window|Hide|-|Quit|-|Keep in Dock"
        match index {
            0 => action_focus(item_idx),
            1 => action_hide(item_idx),
            3 => action_quit(item_idx),
            5 => action_pin(item_idx),
            _ => {}
        }
    } else if core::ptr::eq(menu_text, MENU_FINDER_RUNNING) {
        // "Show Window|Hide|-|Quit"
        match index {
            0 => action_focus(item_idx),
            1 => action_hide(item_idx),
            3 => action_quit(item_idx),
            _ => {}
        }
    } else if core::ptr::eq(menu_text, MENU_FINDER_STOPPED) {
        // "Open"
        match index {
            0 => action_open(item_idx),
            _ => {}
        }
    }
}

fn action_focus(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get(idx) {
        if item.tid != 0 {
            let cmd: [u32; 5] = [0x100A, item.tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
        }
    }
}

fn action_hide(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get(idx) {
        if item.tid != 0 {
            let cmd: [u32; 5] = [0x1014, item.tid, 0, 0, 0]; // CMD_HIDE_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
        }
    }
}

fn action_quit(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get(idx) {
        if item.tid != 0 {
            process::kill(item.tid);
        }
    }
}

fn action_open(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get_mut(idx) {
        let tid = process::launch_app(&item.bin_path, "");
        if tid != 0 && tid != u32::MAX {
            item.tid = tid;
            item.running = true;
            if a.has_gpu {
                a.bounce_items.push((idx, anyos_std::sys::uptime()));
                ensure_fast_timer();
            }
            a.needs_redraw = true;
        }
    }
}

fn action_pin(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get_mut(idx) {
        item.pinned = true;
        a.needs_redraw = true;
    }
    save_dock_config(&app().items);
}

fn action_unpin(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get(idx) {
        if is_finder(item) { return; } // Finder cannot be removed
    }
    if let Some(item) = a.items.get_mut(idx) {
        if item.running {
            // Keep in dock as transient (will be removed when app exits)
            item.pinned = false;
        } else {
            // Not running — remove immediately
            a.items.remove(idx);
        }
        a.needs_redraw = true;
    }
    save_dock_config(&app().items);
}

/// Finalize a drag operation — reorder items.
fn finalize_drag(mouse_x: i32, mouse_y: i32) {
    let a = app();
    let src = a.drag_idx;
    if src >= a.items.len() { return; }

    let drop_idx = render::drag_drop_index(
        mouse_x, mouse_y, a.screen_width, a.screen_height, &a.items, src,
    );

    if drop_idx != src {
        let item = a.items.remove(src);
        let insert_at = if drop_idx > src { drop_idx - 1 } else { drop_idx };
        let insert_at = insert_at.min(a.items.len());
        a.items.insert(insert_at, item);
        a.needs_redraw = true;
        save_dock_config(&a.items);
    }
}

/// Handle window opened event — add transient dock item for windowed apps.
fn handle_window_opened(app_tid: u32) {
    // Already tracked (pinned or previously added)?
    if app().items.iter().any(|it| it.tid == app_tid) {
        return;
    }

    // Prefer the sysinfo name: EVT_PROCESS_SPAWNED only carries 12 bytes.
    let name = match thread_name_for_tid(app_tid) {
        Some(n) => n,
        None => return,
    };

    if should_hide_from_dock(name.as_str()) {
        return;
    }

    // WINDOW_OPENED can arrive before PROCESS_SPAWNED. Reuse an
    // idle pinned item just as reconciliation does, avoiding a second
    // icon and a redundant load of both icon resolutions.
    let a = app();
    if let Some(item) = a.items.iter_mut().find(|item| {
        item.pinned && item.tid == 0 && dock_item_matches_process_name(item, &name)
    }) {
        item.tid = app_tid;
        item.running = true;
        a.needs_redraw = true;
        return;
    }

    let (icon_size, mag_size, magnification) = {
        let a = app();
        (a.settings.icon_size, a.settings.mag_size, a.settings.magnification)
    };

    let bin_path = resolve_app_path_for_process_name(&name);
    let icon_path = anyos_std::icons::app_icon_path(&bin_path);
    let icon = load_ico_icon(&icon_path, icon_size);
    let icon_hires = if magnification {
        load_ico_icon(&icon_path, mag_size)
    } else {
        None
    };

    let a = app();
    a.items.push(DockItem {
        name,
        bin_path,
        icon,
        icon_hires,
        running: true,
        tid: app_tid,
        pinned: false,
    });
    if a.has_gpu {
        let idx = a.items.len() - 1;
        a.bounce_items.push((idx, anyos_std::sys::uptime()));
    }
    a.needs_redraw = true;
}

/// Handle window closed event — remove transient dock item when last window closes.
fn handle_window_closed(app_tid: u32) {
    let a = app();

    // Mark pinned items as not running
    for item in a.items.iter_mut() {
        if item.tid == app_tid && item.pinned {
            item.running = false;
            item.tid = 0;
            a.needs_redraw = true;
        }
    }

    // Remove transient items
    let mut i = 0;
    while i < a.items.len() {
        if a.items[i].tid == app_tid && !a.items[i].pinned {
            a.items.remove(i);
            a.needs_redraw = true;
        } else {
            i += 1;
        }
    }
}

/// Poll the dock IPC channel for reload notifications.
fn poll_dock_channel() {
    let a = app();
    let chan = a.dock_chan;
    let sub = a.dock_sub;

    let mut buf = [0u32; 5];
    while anyos_std::ipc::evt_chan_poll(chan, sub, &mut buf) {
        match buf[0] {
            1 => reload_dock_items(),
            2 => reload_settings(),
            _ => {}
        }
    }
}

/// Reload dock config and merge new items into the current list.
fn reload_dock_items() {
    let new_items = load_dock_config();

    let a = app();
    let icon_size = a.settings.icon_size;
    let mag_size = a.settings.mag_size;
    let magnification = a.settings.magnification;

    for new_item in new_items {
        // Skip if we already have this app (by bin_path)
        let already = a.items.iter().any(|it| it.bin_path == new_item.bin_path);
        if already {
            continue;
        }

        // New pinned item — load its icon and add
        let icon_path = anyos_std::icons::app_icon_path(&new_item.bin_path);
        let icon = load_ico_icon(&icon_path, icon_size);
        let icon_hires = if magnification {
            load_ico_icon(&icon_path, mag_size)
        } else {
            None
        };

        let a = app();
        a.items.push(DockItem {
            name: new_item.name,
            bin_path: new_item.bin_path,
            icon,
            icon_hires,
            running: false,
            tid: 0,
            pinned: true,
        });
        a.needs_redraw = true;
    }

    ensure_finder(&mut app().items);
}

/// Reload dock settings from config file and apply changes.
fn reload_settings() {
    let new_settings = settings::load_dock_settings();
    let a = app();

    let size_changed = new_settings.icon_size != a.settings.icon_size;
    let mag_size_changed = new_settings.mag_size != a.settings.mag_size;
    let position_changed = new_settings.position != a.settings.position;
    let mag_changed = new_settings.magnification != a.settings.magnification;

    a.settings = new_settings;

    // Update geometry
    set_geometry(DockGeometry::from_settings(&a.settings));
    announce_work_area(&a.settings);

    // Extract settings values before borrowing items
    let icon_size = a.settings.icon_size;
    let mag_size = a.settings.mag_size;
    let magnification = a.settings.magnification;

    // Reload icons if size changed
    if size_changed {
        load_icons(&mut a.items, icon_size);
    }
    if (size_changed || mag_size_changed || mag_changed) && magnification {
        load_icons_hires(&mut a.items, mag_size);
    }

    // Reposition/resize window if geometry changed
    if size_changed || position_changed {
        // Move off-screen first so the compositor marks the OLD area as dirty
        a.win.move_to(-10000, -10000);

        let (_, _, ww, wh) = dock_window_rect(geometry(), a.screen_width, a.screen_height);
        a.fb = Framebuffer::new(ww, wh);
        a.win.resize(ww, wh);
        a.canvas.set_size(ww, wh);
        a.bounce_items.clear();
    }

    let desired_target = if a.settings.auto_hide { 0 } else { 1000 };
    a.auto_hide_hot = false;
    a.trigger_hot = false;
    a.hold_open_until = 0;
    a.slide_start_val = a.slide_progress;
    a.slide_target = desired_target;
    a.slide_progress = desired_target;
    a.slide_start_time = anyos_std::sys::uptime();
    apply_window_position(a.slide_progress);
    update_trigger_window();

    a.needs_redraw = true;
}

fn refresh_display_geometry() {
    let (screen_w, screen_h) = anyui::screen_size();
    let scale = anyui::theme::get_scale_factor();
    let a = app();
    if screen_w == 0 || screen_h == 0
        || (screen_w, screen_h, scale) == (a.screen_width, a.screen_height, a.scale_factor)
    {
        return;
    }
    a.screen_width = screen_w;
    a.screen_height = screen_h;
    a.scale_factor = scale;
    let (x, y, w, h) = dock_window_rect_for_progress(geometry(), screen_w, screen_h, a.slide_progress);
    a.fb = Framebuffer::new(w, h);
    a.win.resize(w, h);
    a.canvas.set_size(w, h);
    // A logical coordinate can stay unchanged while its device position moves.
    a.win.move_to(x, y);
    a.win_x = x;
    a.win_y = y;
    a.bounce_items.clear();
    a.hovered_idx = None;
    a.needs_redraw = true;
    if a.trigger_visible {
        let (_, _, w, h) = trigger_window_rect(geometry(), screen_w, screen_h);
        a.trigger_win.resize(w, h);
        a.trigger_canvas.set_size(w, h);
    }
    update_trigger_window();
}

/// Handle system events (process spawn/exit, resolution change).
fn process_system_events() {
    let a = app();
    let sys_sub = a.sys_sub;

    let mut sys_buf = [0u32; 5];
    while anyos_std::ipc::evt_sys_poll(sys_sub, &mut sys_buf) {
        match sys_buf[0] {
            0x0020 => {
                // EVT_PROCESS_SPAWNED
                let spawned_tid = sys_buf[1];
                let name = unpack_event_name(sys_buf[2], sys_buf[3], sys_buf[4]);
                if name.is_empty() { continue; }

                let a = app();

                // Cache TID→name for later lookup
                if !a.tid_names.iter().any(|(t, _)| *t == spawned_tid) {
                    a.tid_names.push((spawned_tid, name.clone()));
                }

                if should_hide_from_dock(name.as_str()) {
                    continue;
                }

                // Match pinned items by bundle/display/executable name.
                for item in a.items.iter_mut() {
                    if item.pinned && item.tid == 0 {
                        if dock_item_matches_process_name(item, name.as_str()) {
                            item.tid = spawned_tid;
                            item.running = true;
                            a.needs_redraw = true;
                            break;
                        }
                    }
                }

                // Transient items are added via on_window_opened callback,
                // so only programs with actual windows appear in the dock.
            }
            0x0021 => {
                // EVT_PROCESS_EXITED
                let exited_tid = sys_buf[1];
                let a = app();

                // Mark pinned items as not running
                for item in a.items.iter_mut() {
                    if item.tid == exited_tid && item.pinned {
                        item.running = false;
                        item.tid = 0;
                        a.needs_redraw = true;
                    }
                }

                // Remove transient items
                let mut i = 0;
                while i < a.items.len() {
                    if a.items[i].tid == exited_tid && !a.items[i].pinned {
                        a.items.remove(i);
                        a.needs_redraw = true;
                    } else {
                        i += 1;
                    }
                }

                a.tid_names.retain(|(t, _)| *t != exited_tid);
            }
            // The event dimensions are physical. Query logical dimensions
            // just as we do at startup, including the current DPI factor.
            0x0040 => refresh_display_geometry(),
            _ => {}
        }
    }
}

/// Reconcile dock items against the actual compositor window list.
/// Called when the on_window_list callback fires with the authoritative TID list.
///
/// This is the safety net: it adds missing apps and removes stale ones.
fn reconcile_window_list() {
    let actual_tids = anyui::get_window_list_buffer();
    if actual_tids.is_empty() {
        return;
    }

    let a = app();

    // 1. Add missing apps — TIDs in the compositor window list that aren't tracked in dock
    for &tid in actual_tids {
        // Skip if already tracked
        if a.items.iter().any(|it| it.tid == tid) {
            continue;
        }

        let name = match thread_name_for_tid(tid) {
            Some(n) => n,
            None => continue,
        };

        if should_hide_from_dock(name.as_str()) {
            continue;
        }

        // Check if there's a pinned item with matching name that we should associate
        let a = app();
        let mut matched_pinned = false;
        for item in a.items.iter_mut() {
            if item.pinned && item.tid == 0 {
                if dock_item_matches_process_name(item, name.as_str()) {
                    item.tid = tid;
                    item.running = true;
                    a.needs_redraw = true;
                    matched_pinned = true;
                    break;
                }
            }
        }
        if matched_pinned {
            continue;
        }

        // Add as transient item (same logic as handle_window_opened)
        let icon_size = a.settings.icon_size;
        let mag_size = a.settings.mag_size;
        let magnification = a.settings.magnification;

        let bin_path = resolve_app_path_for_process_name(&name);
        let icon_path = anyos_std::icons::app_icon_path(&bin_path);
        let icon = load_ico_icon(&icon_path, icon_size);
        let icon_hires = if magnification {
            load_ico_icon(&icon_path, mag_size)
        } else {
            None
        };

        let a = app();
        a.items.push(DockItem {
            name,
            bin_path,
            icon,
            icon_hires,
            running: true,
            tid,
            pinned: false,
        });
        a.needs_redraw = true;
    }

    // 2. Remove stale transient items — TIDs in dock but NOT in compositor window list
    let a = app();
    let mut i = 0;
    while i < a.items.len() {
        let item = &a.items[i];
        if item.tid != 0 && item.running {
            let in_compositor = actual_tids.iter().any(|&t| t == item.tid);
            if !in_compositor {
                if item.pinned {
                    // Pinned: mark as not running but keep in dock
                    a.items[i].running = false;
                    a.items[i].tid = 0;
                    a.needs_redraw = true;
                    i += 1;
                } else {
                    // Transient: remove entirely
                    a.items.remove(i);
                    a.needs_redraw = true;
                    // Don't increment i — next item shifted into this position
                }
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
}
