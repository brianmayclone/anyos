#![no_std]
#![no_main]

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::println;
use anyos_std::process;

use libanyui_client as anyui;

anyos_std::entry!(main);

mod artwork;
mod caption;
mod config;
use libdesktop::{dock_icon, program_start, window_previews};
mod events;
mod fan;
mod fan_layout;
mod framebuffer;
mod grouping;
mod identity;
use libdesktop::label;
mod launcher;
mod launcher_layout;
mod motion;
mod programs;
mod progress;
mod raster;
use libpixel::sampling;
mod render;
mod replaced;
use libconf_schema::dock as settings;
mod starting;
mod starts;
mod theme;
mod tracking;
mod types;

use config::{
    ensure_finder, is_finder, is_launcher, place_launcher, load_dock_config, load_ico_icon, load_icons, load_icons_hires,
    save_dock_config,
};
use events::{should_hide_from_dock, unpack_event_name};
use framebuffer::Framebuffer;
use render::{dock_hit_test, render_dock, DragInfo, RenderState};
use settings::{DockSettings, POS_BOTTOM, POS_LEFT};
use theme::{geometry, set_geometry, DockGeometry, EDGE_GAP};
use tracking::Target;
use types::DockItem;

/// Context menu item layouts per dock item state.
/// Items are pipe-separated. Index order must match handle_context_menu_click().
const MENU_PINNED_RUNNING: &str = "Show Window|Hide|-|Quit|-|Remove from Dock";
const MENU_PINNED_STOPPED: &str = "Open|-|Remove from Dock";
const MENU_TRANSIENT_RUNNING: &str = "Show Window|Hide|-|Quit|-|Keep in Dock";
// Finder and standalone X11 clients have no pin toggle.
const MENU_UNPINNABLE_RUNNING: &str = "Show Window|Hide|-|Quit";
const MENU_FINDER_STOPPED: &str = "Open";
const MENU_EMPTY: &str = " ";

fn translated_menu(items: &str) -> String {
    let mut out = String::new();
    for (i, item) in items.split('|').enumerate() {
        if i > 0 {
            out.push('|');
        }
        out.push_str(anyos_std::i18n::t(item));
    }
    out
}

/// The same positions, but the labels of a group name all its windows.
fn group_menu(items: &str) -> String {
    let named: Vec<&str> = items.split('|').map(|item| match item {
        "Show Window" => "Show Windows",
        "Quit" => "Quit All",
        other => other,
    }).collect();
    named.join("|")
}

/// IPC channel name for dock reload notifications.
const DOCK_CHANNEL_NAME: &str = "dock";
/// Compositor event code: current global cursor position.
const EVT_CURSOR_POS: u32 = 0x0066;
/// Compositor command: request current global cursor position.
const CMD_GET_CURSOR_POS: u32 = 0x1035;
const CMD_SET_DOCK_AREA: u32 = 0x1038;
const CMD_SET_DOCK_SLOT: u32 = 0x104D;

fn announce_work_area(settings: &DockSettings) {
    let inset = if settings.auto_hide { 0 } else { geometry().dock_height + EDGE_GAP as u32 };
    anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &[
        CMD_SET_DOCK_AREA, process::getpid(), settings.position, inset, 0,
    ]);
}

/// Tell the compositor where the icons of the running programs are, so that
/// their windows go there. Only after a change.
fn announce_slots(a: &mut DockApp) {
    let count = a.items.len();
    let mut slots = Vec::new();
    for (index, item) in a.items.iter().enumerate() {
        let (along, _) = render::slot_centre(index, count, a.screen_width, a.screen_height);
        slots.extend(item.owners().map(|tid| (tid, along.max(0) as u32)));
    }
    if slots == a.slots {
        return;
    }
    let pid = process::getpid();
    for (tid, along) in core::iter::once(&(0, 0)).chain(&slots) {
        anyos_std::ipc::evt_chan_emit(a.compositor_chan, &[CMD_SET_DOCK_SLOT, pid, *tid, *along, 0]);
    }
    a.slots = slots;
}

/// Timer intervals for adaptive tick rate.
const TIMER_FAST_MS: u32 = 16;  // ~60 Hz for animations / drag
const TIMER_IDLE_MS: u32 = 200; // 5 Hz for idle polling

/// Duration of magnification enter/exit animation (milliseconds).
const MAG_ANIM_MS: u32 = 150;
/// Duration of dock slide animation for auto-hide.
const AUTO_HIDE_ANIM_MS: u32 = 180;
/// Only the edge needs to receive pointer events while the dock is off-screen.
const AUTO_HIDE_TRIGGER_BAND_PX: u32 = 2;
const AUTO_HIDE_HIDE_DELAY_MS: u32 = 450;

/// Extra width for vertical dock windows (tooltip display area).
const TOOLTIP_EXTRA_W: u32 = 200;

fn unscale_cursor_coord(v: i32) -> i32 {
    anyui::dpi::pixel(v, anyui::theme::get_scale_factor())
}

struct DockApp {
    win: anyui::Window,
    glassy_active: bool,
    last_glass: core::cell::Cell<(i32, i32, u32, u32, u32)>,
    canvas: anyui::Canvas,
    trigger_win: anyui::Window,
    trigger_canvas: anyui::Canvas,
    items: Vec<DockItem>,
    hovered_idx: Option<usize>,
    /// Programs that were started and still run.
    looks: Vec<starting::Look>,
    /// Starts that may still wait for the permission dialog.
    launching: Vec<(String, process::PendingLaunch)>,
    screen_width: u32,
    screen_height: u32,
    scale_factor: u32,
    fb: Framebuffer,
    sys_sub: u32,
    tid_names: BTreeMap<u32, String>,
    needs_redraw: bool,
    /// Programs and places the compositor knows, see `announce_slots`
    slots: Vec<(u32, u32)>,
    last_theme: bool,
    // Context menu
    ctx_menu_id: u32,
    ctx_menu_idx: Option<usize>,
    last_menu_text: &'static str,
    last_menu_group: bool,
    fan: Option<fan::Fan>,
    fan_request: Option<fan::Pending>,
    launcher: Option<launcher::Launcher>,
    catalog: launcher::Catalog,
    open_launcher_at: Option<u32>,
    /// This press closed the fan or the launcher of its own icon.
    press_closed: bool,
    // Drag-and-drop
    drag_mouse_down: bool,
    drag_start_x: i32,
    drag_start_y: i32,
    drag_idx: usize,
    drag_active: bool,
    // IPC channel for reload notifications
    dock_chan: u32,
    dock_sub: u32,
    live_icons: Vec<[u32; 5]>,
    progress: progress::Tasks,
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
    focus: motion::Focus,
    following: bool,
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
    pointer_moved: bool,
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

fn dock_hidden_pos(geom: &DockGeometry, screen_w: u32, screen_h: u32, ww: u32) -> (i32, i32) {
    match geom.position {
        POS_LEFT => (-(ww as i32), 0),
        POS_BOTTOM => (0, screen_h as i32),
        _ => (screen_w as i32, 0),
    }
}

fn dock_window_rect_for_progress(
    geom: &DockGeometry,
    screen_w: u32,
    screen_h: u32,
    progress: i32,
) -> (i32, i32, u32, u32) {
    let (shown_x, shown_y, ww, wh) = dock_window_rect(geom, screen_w, screen_h);
    let (hidden_x, hidden_y) = dock_hidden_pos(geom, screen_w, screen_h, ww);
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
    let hold_open = a.hold_open_until != 0 && (a.hold_open_until.wrapping_sub(now) as i32) > 0;
    if !a.settings.auto_hide
        || a.drag_active
        || a.drag_mouse_down
        || a.kb_focus
        || a.fan.is_some()
        || a.fan_request.is_some()
        || a.launcher.is_some()
        || a.auto_hide_hot
        || a.trigger_hot
        || starts::wants_attention(a)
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
    if name == "wxeui" {
        return String::from("/System/bin/wxeui");
    }
    anyos_std::icons::find_app_bundle_by_process_name(name)
        .unwrap_or_else(|| alloc::format!("/System/bin/{}", name))
}

fn window_owner(tid: u32, records: &[u8]) -> Option<(String, Option<identity::LinuxLaunch>)> {
    identity::owner(records, tid).or_else(|| {
        app().tid_names.get(&tid).map(|name| (name.clone(), None))
    })
}

fn update_auto_hide_hot_from_cursor() {
    let a = app();
    let (tx, ty, tw, th) = trigger_window_rect(geometry(), a.screen_width, a.screen_height);
    // Keep the edge active as the trigger window moves out of the way.
    let trigger_hot = point_in_rect(a.screen_mouse_x, a.screen_mouse_y, tx, ty, tw, th);
    let dock_hot = a.slide_progress > 0 && mouse_in_dock_zone(
        a.screen_mouse_x - a.win_x, a.screen_mouse_y - a.win_y,
    );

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
    // Drain replies before requesting a fresh sample. A local move is newer.

    let mut buf = [0u32; 5];
    while anyos_std::ipc::evt_chan_poll(a.compositor_reply_chan, a.compositor_sub, &mut buf) {
        if buf[0] == EVT_CURSOR_POS && !a.pointer_moved {
            let a = app();
            a.screen_mouse_x = unscale_cursor_coord(buf[1] as i32);
            a.screen_mouse_y = unscale_cursor_coord(buf[2] as i32);
        }
    }
    a.pointer_moved = false;
    let request = [CMD_GET_CURSOR_POS, a.compositor_sub, a.compositor_reply_chan, 0, 0];
    anyos_std::ipc::evt_chan_emit(a.compositor_chan, &request);
}

/// Do not treat the transparent margins and tooltip area as a giant hit target.
fn mouse_in_dock_zone(lx: i32, ly: i32) -> bool {
    let a = app();
    let g = geometry();
    if !point_in_rect(lx, ly, 0, 0, a.fb.width, a.fb.height) || a.items.is_empty() {
        return false;
    }
    let (axis, length, depth) = match g.position {
        POS_BOTTOM => (lx, a.fb.width, a.fb.height as i32 - ly),
        POS_LEFT => (ly, a.fb.height, lx),
        _ => (ly, a.fb.height, a.fb.width as i32 - lx),
    };
    let n = a.items.len() as u32;
    let extension = a.settings.mag_size.saturating_sub(g.icon_size) * a.mag_progress as u32 / 1000;
    let span = n * (g.icon_size + g.icon_spacing) - g.icon_spacing + 2 * g.h_padding;
    depth <= (g.dock_height + extension) as i32 + EDGE_GAP + 3
        && (axis * 2 - length as i32).unsigned_abs() <= span + 3 * extension
}

/// Returns true when the dock needs the fast 16ms timer.
fn busy_visible(a: &DockApp) -> bool {
    a.items.iter().any(|item| item.running && a.progress.of(item) == anyos_std::dock::Progress::Busy)
}

fn needs_fast_timer() -> bool {
    let a = app();
    a.drag_active
        || a.drag_mouse_down
        || a.items.iter().any(|i| i.bounce.is_some())
        || !a.launching.is_empty()
        || a.fan_request.is_some()
        || a.fan.as_ref().is_some_and(fan::Fan::busy)
        || a.open_launcher_at.is_some()
        || (a.launcher.is_some() && !a.catalog.complete())
        || a.launcher.as_ref().is_some_and(launcher::Launcher::busy)
        || busy_visible(a)
        || a.mouse_in_dock
        || a.following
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
    anyos_std::i18n::init();

    let (screen_width, screen_height) = anyui::screen_size();
    println!("dock: screen_size={}x{}", screen_width, screen_height);
    if screen_width == 0 || screen_height == 0 {
        println!("dock: FAILED — screen size is zero");
        return;
    }

    // Load settings and initialize geometry
    let dock_settings = settings::load_dock_settings("dock");
    set_geometry(DockGeometry::from_settings(&dock_settings));

    let initial_slide = if dock_settings.auto_hide { 0 } else { 1000 };
    let initial_trigger_visible = dock_settings.auto_hide && initial_slide <= 120;
    let (wx, wy, ww, wh) =
        dock_window_rect_for_progress(geometry(), screen_width, screen_height, initial_slide);

    let flags =
        anyui::WIN_FLAG_BORDERLESS
            | anyui::WIN_FLAG_NOT_RESIZABLE
            | anyui::WIN_FLAG_ALWAYS_ON_TOP
            | anyui::WIN_FLAG_NO_CLOSE
            // Whoever types while the Dock starts goes on typing.
            | anyui::WIN_FLAG_NO_ACTIVATE;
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
    place_launcher(&mut items, dock_settings.launcher);
    load_icons(&mut items, dock_settings.icon_size);
    if dock_settings.magnification {
        load_icons_hires(&mut items, dock_settings.mag_size);
    }

    let fb = Framebuffer::new(&canvas, ww, wh);

    unsafe {
        APP = Some(DockApp {
            win,
            canvas,
            trigger_win,
            trigger_canvas,
            items,
            hovered_idx: None,
            looks: Vec::new(),
            launching: Vec::new(),
            screen_width,
            screen_height,
            scale_factor: anyui::theme::get_scale_factor(),
            fb,
            sys_sub,
            tid_names: BTreeMap::new(),
            needs_redraw: true,
            slots: Vec::new(),
            last_theme: theme::is_light(),
            ctx_menu_id,
            ctx_menu_idx: None,
            last_menu_text: MENU_EMPTY,
            last_menu_group: false,
            fan: None,
            fan_request: None,
            launcher: None,
            catalog: launcher::Catalog::default(),
            open_launcher_at: None,
            press_closed: false,
            drag_mouse_down: false,
            drag_start_x: 0,
            drag_start_y: 0,
            drag_idx: 0,
            drag_active: false,
            dock_chan,
            dock_sub,
            live_icons: Vec::new(),
            progress: progress::Tasks::default(),
            compositor_chan: compositor_cmd_chan,
            compositor_reply_chan,
            compositor_sub,
            timer_id: 0,
            fast_timer: false,
            settings: dock_settings,
            mouse_in_dock: false,
            mag_progress: 0,
            focus: motion::Focus::default(),
            following: false,
            mag_start_val: 0,
            mag_target: 0,
            mag_start_time: 0,
            kb_focus: false,
            kb_selected: 0,
            glassy_active: anyui::theme::glassy_active(),
            last_glass: core::cell::Cell::default(),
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
            pointer_moved: false,
        });
    }

    // Initial render
    {
        let a = app();
        let rs = RenderState {
            window: &a.win,
            last_glass: &a.last_glass,
            hover_idx: a.hovered_idx,
            progress: &a.progress,
            now: anyos_std::sys::uptime(),
            drag: None,
            mouse_along: 0,
            mag_progress: 0,
            settings: &a.settings,
            kb_focus: a.kb_focus,
            pressed: a.drag_mouse_down,
        };
        render_dock(&mut a.fb, &a.items, a.screen_width, a.screen_height, &rs);
        a.canvas.copy_pixels_from(&a.fb.pixels);
        a.needs_redraw = false;
    }

    // A resize can also be the result of a live DPI change.
    app().win.on_resize(|_| refresh_display_geometry());

    // Coalesce bursts of motion into one frame. Do not rely on canvas.get_mouse()
    // after leaving an alpha-tested window, where local coordinates can be stale.
    app().canvas.on_mouse_move(|mx, my| {
        let a = app();
        a.screen_mouse_x = a.win_x + mx;
        a.screen_mouse_y = a.win_y + my;
        a.pointer_moved = true;
        a.kb_focus = false;
        a.needs_redraw |= a.mag_progress > 0;
        ensure_fast_timer();
    });

    app().canvas.on_mouse_enter(|_| {
        ensure_slide_target(true);
        ensure_fast_timer();
    });

    app().canvas.on_mouse_leave(|_| {
        let a = app();
        a.screen_mouse_x = -1;
        a.screen_mouse_y = -1;
        a.pointer_moved = true;
        start_hide_delay();
        ensure_fast_timer();
    });

    app().trigger_canvas.on_mouse_enter(|_| {
        start_hide_delay();
        ensure_slide_target(true);
        ensure_fast_timer();
    });

    // Mouse down — start potential drag (left button) or context menu prep (right button)
    app().canvas.on_mouse_down(|x, y, button| {
        let a = app();
        if button == 1 {
            // Left click — start potential drag
            let mouse_along = a.focus.position();
            if let Some(idx) = dock_hit_test(
                x, y, a.screen_width, a.screen_height,
                &a.items, &a.settings, mouse_along, a.mag_progress,
            ) {
                a.drag_mouse_down = true;
                a.press_closed = fan::belongs_to(a, idx) || launcher::belongs_to(a, idx);
                a.needs_redraw = true;
                a.screen_mouse_x = a.win_x + x;
                a.screen_mouse_y = a.win_y + y;
                a.pointer_moved = true;
                a.drag_start_x = x;
                a.drag_start_y = y;
                a.drag_idx = idx;
                ensure_fast_timer();
            }
        } else {
            // anyui measures and opens the menu on release.
            a.screen_mouse_x = a.win_x + x;
            a.screen_mouse_y = a.win_y + y;
            a.hovered_idx = dock_hit_test(
                x, y, a.screen_width, a.screen_height,
                &a.items, &a.settings, a.focus.position(), a.mag_progress,
            );
            update_context_menu();
        }
    });

    // Mouse up — finalize drag or handle click
    app().canvas.on_mouse_up(|x, y, _button| {
        let a = app();
        if a.drag_active {
            finalize_drag(x, y);
        } else if a.drag_mouse_down {
            // Window churn can change icon geometry between down and up.
            if a.press_closed {
                fan::close(a);
                launcher::close(a);
            } else {
                activate_dock_item(a.drag_idx);
            }
        }
        a.drag_mouse_down = false;
        a.drag_active = false;
        a.needs_redraw = true;
    });

    // Keyboard navigation — activated when dock window receives focus (e.g. via Tab from desktop)
    app().win.on_key_down(|e| {
        handle_dock_key(e.keycode);
    });

    app().win.on_blur(|_| {
        let a = app();
        if a.kb_focus {
            a.kb_focus = false;
            a.hovered_idx = None;
            a.needs_redraw = true;
            start_hide_delay();
            ensure_fast_timer();
        }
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
    anyui::on_window_list(reconcile_window_list);

    let language = anyos_std::i18n::Changes::subscribe();
    anyui::set_timer(400, move || {
        if language.apply() {
            let a = app();
            launcher::language_changed(a);
            a.needs_redraw = true;
            ensure_fast_timer();
        }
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
    let active = anyui::theme::glassy_active();
    if app().glassy_active != active {
        app().glassy_active = active;
        app().needs_redraw = true;
    }
    // Scale changes arrive on the UI event channel, separate from the
    // resolution events we receive through the process subscription.
    if anyui::theme::get_scale_factor() != app().scale_factor {
        refresh_display_geometry();
    }
    let a = app();
    let now = anyos_std::sys::uptime();
    let hz = anyos_std::sys::tick_hz().max(1);

    poll_launches(a);
    fan::tick(now, hz);
    launcher::tick(now, hz);
    poll_compositor_cursor();
    update_auto_hide_hot_from_cursor();

    let (mx, my) = (a.screen_mouse_x - a.win_x, a.screen_mouse_y - a.win_y);
    let pointer_axis = match geometry().position {
        POS_BOTTOM => mx,
        _ => my,
    };

    // Magnification: check if mouse is in dock zone
    let animations = anyui::theme::animations_enabled();
    if !animations && a.mag_progress != 0 {
        a.mag_progress = 0;
        a.mag_target = 0;
        a.needs_redraw = true;
    }
    let in_zone = animations && !a.items.is_empty()
        && a.settings.magnification
        && !a.drag_active
        && !a.kb_focus
        && a.fan.is_none()
        && a.launcher.is_none()
        && a.auto_hide_hot;

    if in_zone != a.mouse_in_dock {
        a.mouse_in_dock = in_zone;
        a.mag_start_val = a.mag_progress;
        a.mag_target = if in_zone { 1000 } else { 0 };
        a.mag_start_time = now;
        if in_zone {
            ensure_fast_timer();
        }
    }

    // Keep the last centre on leave. The canvas reports (-1, -1) and
    // using that as a target would make the lens disappear in one frame.
    a.following = false;
    if in_zone {
        let previous = a.focus.position();
        a.following = a.focus.follow(pointer_axis, now, hz, a.mag_progress == 0);
        a.needs_redraw |= a.focus.position() != previous;
    }
    let mouse_along = a.focus.position();

    // Animate magnification progress
    if a.mag_progress != a.mag_target {
        let elapsed_ms = now.wrapping_sub(a.mag_start_time) * 1000 / hz;
        a.mag_progress = motion::ease(a.mag_start_val, a.mag_target, elapsed_ms, MAG_ANIM_MS);
        a.needs_redraw = true;
    }

    let new_hover = if a.kb_focus {
        a.kb_selected = a.kb_selected.min(a.items.len().saturating_sub(1));
        (!a.items.is_empty()).then_some(a.kb_selected)
    } else if a.drag_active || !a.auto_hide_hot {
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
        a.slide_progress = if animations {
            motion::ease(a.slide_start_val, a.slide_target, elapsed_ms, AUTO_HIDE_ANIM_MS)
        } else {
            a.slide_target
        };
        apply_window_position(a.slide_progress);
    }
    update_trigger_window();

    // Check drag activation (button held, moved > 5px along dock axis)
    if a.drag_mouse_down && !a.drag_active && !a.items.get(a.drag_idx).is_some_and(is_launcher) {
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
    poll_dock_channel();
    process_system_events();

    // Request the compositor window list once per second.
    // This is a safety net: if EVT_WINDOW_OPENED/CLOSED events were missed
    // (e.g., race at startup, queue overflow), this reconciles the dock state.
    {
        let a = app();
        let elapsed = now.wrapping_sub(a.last_window_poll);
        let poll_interval = hz; // 1 second
        if elapsed >= poll_interval {
            a.last_window_poll = now;
            anyui::request_window_list();
            starts::review(a);
        }
    }

    let a = app();
    if starts::animate(a) || busy_visible(a) {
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
            window: &a.win,
            last_glass: &a.last_glass,
            hover_idx: a.hovered_idx.filter(|_| a.fan.is_none() && a.launcher.is_none()),
            progress: &a.progress,
            now,
            drag,
            mouse_along,
            mag_progress: a.mag_progress,
            settings: &a.settings,
            kb_focus: a.kb_focus,
            pressed: a.drag_mouse_down,
        };
        render_dock(&mut a.fb, &a.items, a.screen_width, a.screen_height, &rs);
        a.canvas.copy_pixels_from(&a.fb.pixels);
        a.needs_redraw = false;
        announce_slots(a);
    }

    // Adaptive timer: switch between 16ms (active) and 200ms (idle)
    if needs_fast_timer() {
        ensure_fast_timer();
    } else {
        ensure_idle_timer();
    }
}

/// Bind the context menu to the item under the pointer when the button goes down.
/// It keeps that item while the pointer passes other icons on its way.
fn update_context_menu() {
    let a = app();
    let new_text = match a.hovered_idx {
        Some(idx) => {
            if let Some(item) = a.items.get(idx) {
                a.ctx_menu_idx = Some(idx);
                if is_finder(item) {
                    if item.active() {
                        MENU_UNPINNABLE_RUNNING
                    } else {
                        MENU_FINDER_STOPPED
                    }
                } else if is_launcher(item) {
                    MENU_PINNED_STOPPED
                } else if item.pinned {
                    if item.active() {
                        MENU_PINNED_RUNNING
                    } else {
                        MENU_PINNED_STOPPED
                    }
                } else if matches!(item.bin_path.as_str(), "/System/bin/lxegui" | "/System/bin/wxeui" | "/System/bin/axe") {
                    // A bridge without a launcher cannot relaunch the client.
                    MENU_UNPINNABLE_RUNNING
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

    let group = a.ctx_menu_idx.and_then(|i| a.items.get(i)).is_some_and(DockItem::is_group);
    if !core::ptr::eq(new_text, a.last_menu_text) || group != a.last_menu_group {
        a.last_menu_text = new_text;
        a.last_menu_group = group;
        let text = if group { translated_menu(&group_menu(new_text)) } else { translated_menu(new_text) };
        anyui::Control::from_id(a.ctx_menu_id).set_text(&text);
    }
}

/// Handle keyboard navigation in the dock.
fn handle_dock_key(keycode: u32) {
    let a = app();
    // The compositor reports a tap on the Windows key here.
    if keycode == anyui::KEY_LEFT_SUPER {
        launcher::toggle(a);
        return;
    }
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
    if a.items.get(idx).is_some_and(DockItem::is_group) {
        fan::open(a, idx);
        return;
    }
    if a.items.get(idx).is_some_and(is_launcher) {
        launcher::open(a);
        return;
    }
    let item = match a.items.get_mut(idx) {
        Some(i) => i,
        None => return,
    };

    if item.tid != 0 {
        // A liveness probe must not reserve or consume an exit status.
        let mut info = anyos_std::debug::ThreadInfoEx::default();
        if anyos_std::debug::thread_info_ex(item.tid, &mut info) && info.state != 3 {
            // App running — focus its window
            let cmd: [u32; 5] = [0x100A, item.tid, 0, 0, 0]; // CMD_FOCUS_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
            return;
        }
        item.running = false;
        item.tid = 0;
    }

    if a.items[idx].start.is_none() {
        launch(idx);
    }
}

/// Request the start. The session host reports it to `starts` when the
/// program runs, `poll_launches` only waits for the answer.
fn launch(idx: usize) {
    if let Some(item) = app().items.get(idx) {
        launch_path(item.bin_path.clone());
    }
}

fn launch_path(path: String) {
    let a = app();
    if a.launching.iter().any(|(other, _)| *other == path) {
        return;
    }
    if let Some(pending) = process::launch_app_async(&path, "") {
        a.launching.push((path, pending));
        ensure_fast_timer();
    }
}

fn poll_launches(a: &mut DockApp) {
    a.launching.retain(|(_, pending)| pending.poll().is_none());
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
    } else if core::ptr::eq(menu_text, MENU_UNPINNABLE_RUNNING) {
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
    if a.items.get(idx).is_some_and(DockItem::is_group) {
        fan::open_after_menu(a, idx);
        return;
    }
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
        for tid in item.owners() {
            let cmd: [u32; 5] = [0x1014, tid, 0, 0, 0]; // CMD_HIDE_BY_TID
            anyos_std::ipc::evt_chan_emit(anyui::get_compositor_channel(), &cmd);
        }
    }
}

fn action_quit(idx: usize) {
    let a = app();
    if let Some(item) = a.items.get(idx) {
        for tid in item.owners().chain(item.start.map(|s| s.tid)) {
            process::kill(tid);
        }
    }
}

fn action_open(idx: usize) {
    let a = app();
    if a.items.get(idx).is_some_and(is_launcher) {
        launcher::open_after_menu(a);
        return;
    }
    launch(idx);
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
        if is_launcher(item) {
            let _ = settings::schema("dock").write_bool("config/launcher", false);
            reload_settings();
            return;
        }
    }
    if let Some(item) = a.items.get_mut(idx) {
        if item.running {
            // Keep in dock as transient (will be removed when app exits)
            item.pinned = false;
        } else {
            // Not running — remove immediately
            remove_item(a, idx);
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
    track_window(app_tid, true);
}

fn track_window(app_tid: u32, animate: bool) {
    if app_tid == 0 || app().items.iter().any(|it| it.owners().any(|t| t == app_tid)) {
        return;
    }
    let records = events::processes().unwrap_or_default();
    let Some((mut name, launch)) = window_owner(app_tid, &records) else {
        return;
    };
    if should_hide_from_dock(&name) {
        return;
    }
    let a = app();
    if starts::adopt(a, app_tid, &records) {
        apply_live_icon(a, app_tid);
        regroup(a);
        return;
    }
    let target = if let Some(launch) = launch {
        // A Dock launch initially tracks the launcher. Transfer focus and
        // lifecycle to the compositor's actual window owner.
        let bundle = events::linux_bundle(&launch);
        if let Some(index) = a.items.iter().position(|item| {
            item.pinned
                && (item.tid == 0 || item.tid == launch.launcher)
                && bundle.as_ref() == Some(&item.bin_path)
        }) {
            Target::Pinned(index)
        } else if let Some(path) = bundle {
            name = anyos_std::icons::app_bundle_name(&path);
            Target::Transient(path)
        } else {
            if !launch.program.is_empty() {
                name = launch.program;
            }
            Target::Transient(String::from("/System/bin/lxegui"))
        }
    } else {
        tracking::native_target(
            &a.items,
            &name,
            resolve_app_path_for_process_name,
            anyos_std::icons::app_bundle_name,
        )
    };
    let bin_path = match target {
        Target::Pinned(index) => {
            let item = &mut a.items[index];
            item.tid = app_tid;
            item.running = true;
            a.needs_redraw = true;
            apply_live_icon(a, app_tid);
            regroup(a);
            return;
        }
        Target::Transient(path) => path,
    };

    let (icon_size, mag_size, magnification) = (
        a.settings.icon_size,
        a.settings.mag_size,
        a.settings.magnification,
    );

    if bin_path == "/System/bin/wxeui" {
        name = identity::windows_program(&records, app_tid).unwrap_or_else(|| String::from("Windows"));
    }
    let icon_path = if bin_path == "/System/bin/wxeui" {
        String::from("/System/media/icons/program.ico")
    } else if matches!(bin_path.as_str(), "/System/bin/wxe" | "/System/bin/mxe") {
        // Their programs have slots of their own. What is left installs.
        String::from("/System/media/icons/apps/anypkg.ico")
    } else {
        anyos_std::icons::app_icon_path(&bin_path)
    };
    let icon = load_ico_icon(&icon_path, icon_size);
    let icon_hires = if magnification {
        load_ico_icon(&icon_path, mag_size)
    } else {
        None
    };

    a.items.push(DockItem {
        name,
        bin_path,
        icon,
        icon_hires,
        running: true,
        tid: app_tid,
        others: Vec::new(),
        pinned: false,
        ..DockItem::default()
    });
    apply_live_icon(a, app_tid);
    if let Some(item) = a.items.last_mut().filter(|_| animate) {
        starts::greet(item);
    }
    regroup(a);
    a.needs_redraw = true;
}

/// Join and split slots after the set of instances or the setting changed.
fn regroup(a: &mut DockApp) {
    let mut changed = false;
    for index in 0..a.items.len() {
        for tid in grouping::expand(&mut a.items[index], a.settings.group_instances) {
            let from = &a.items[index];
            let single = DockItem {
                name: from.name.clone(),
                bin_path: from.bin_path.clone(),
                icon: from.icon.clone(),
                icon_hires: from.icon_hires.clone(),
                running: true,
                tid,
                others: Vec::new(),
                pinned: false,
                ..DockItem::default()
            };
            a.items.push(single);
            apply_live_icon(a, tid);
            changed = true;
        }
    }
    while let Some((mut keep, members)) = a.settings.group_instances
        .then(|| grouping::collapse(&a.items)).flatten()
    {
        let mut owners: Vec<u32> = a.items[keep].owners().collect();
        owners.extend(members.iter().flat_map(|i| a.items[*i].owners()));
        for index in members.into_iter().rev() {
            remove_item(a, index);
            keep -= (index < keep) as usize;
        }
        let item = &mut a.items[keep];
        item.running = true;
        item.tid = owners.remove(0);
        item.others = owners;
        changed = true;
    }
    if changed {
        a.needs_redraw = true;
    }
}

/// Keep keyboard, pointer, menu and animation indices tied to their owner.
fn remove_item(a: &mut DockApp, index: usize) {
    a.items.remove(index);
    let adjust = |i| tracking::after_removal(i, index);
    a.hovered_idx = a.hovered_idx.and_then(adjust);
    a.ctx_menu_idx = a.ctx_menu_idx.and_then(adjust);
    if a.kb_focus {
        if let Some(next) = adjust(a.kb_selected) {
            a.kb_selected = next;
        } else {
            a.kb_focus = false;
        }
    }
    if a.drag_mouse_down {
        if let Some(next) = adjust(a.drag_idx) {
            a.drag_idx = next;
        } else {
            a.drag_mouse_down = false;
            a.drag_active = false;
        }
    }
    a.needs_redraw = true;
}

/// Take a finished owner out of its slot. Unpinned slots end with their last.
fn retire_owner(a: &mut DockApp, tid: u32) {
    a.progress.forget(tid);
    let mut found = false;
    for index in (0..a.items.len()).rev() {
        if a.items[index].release(tid) {
            found = true;
            if !a.items[index].active() && !a.items[index].pinned {
                remove_item(a, index);
            }
        }
    }
    if found {
        fan::forget(a, tid);
        regroup(a);
        a.needs_redraw = true;
    }
}

/// Remove a transient item when its owner's last window closes.
fn handle_window_closed(app_tid: u32) {
    retire_owner(app(), app_tid);
}

/// Keep the latest owner-bound transfer descriptor, never a borrowed
/// pointer. Icon and window notifications arrive on separate channels.
fn apply_live_icon(a: &mut DockApp, tid: u32) {
    let Some(event) = a.live_icons.iter().find(|e| e[1] == tid).copied() else {
        return;
    };
    let Some(item) = a.items.iter_mut().find(|item| item.owners().any(|t| t == tid)) else {
        return;
    };
    // A package-provided icon is stable across dialogs and splash windows.
    if anyos_std::icons::app_icon_path(&item.bin_path) != anyos_std::icons::DEFAULT_APP_ICON {
        return;
    }
    if event[3].max(event[4]) <= item.own_edge {
        return;
    }
    let Some(pixels) = dock_icon::receive(event) else {
        return;
    };
    let scale = a.scale_factor;
    let render = |size| {
        config::scale_icon(
            &pixels,
            event[3],
            event[4],
            anyui::dpi::scale_size(size, scale),
        )
    };
    if let Some(icon) = render(a.settings.icon_size) {
        item.icon = Some(icon);
        if a.settings.magnification {
            item.icon_hires = render(a.settings.mag_size);
        }
        a.needs_redraw = true;
    }
}

fn reload_live_icons(a: &mut DockApp) {
    for index in 0..a.live_icons.len() {
        let tid = a.live_icons[index][1];
        apply_live_icon(a, tid);
    }
}

/// Poll the dock IPC channel for reload notifications.
fn poll_dock_channel() {
    let a = app();
    let chan = a.dock_chan;
    let sub = a.dock_sub;

    // A slider can send many changes in one idle tick. Read only the
    // latest stored values and decode icons once per frame.
    let mut buf = [0u32; 5];
    let (mut items_changed, mut settings_changed) = (false, false);
    while anyos_std::ipc::evt_chan_poll(chan, sub, &mut buf) {
        match buf[0] {
            1 => items_changed = true,
            2 => settings_changed = true,
            anyos_std::dock::SET_PROGRESS => {
                a.needs_redraw |= a.progress.update(buf[1], buf[2], buf[3], buf[4]);
            }
            program_start::STARTED => starts::announced(a, buf),
            dock_icon::SET_ICON if buf[1] != 0 => {
                let tid = buf[1];
                a.live_icons.retain(|e| e[1] != tid);
                if a.live_icons.len() == 64 {
                    a.live_icons.remove(0);
                }
                a.live_icons.push(buf);
                apply_live_icon(a, tid);
            }
            _ => {}
        }
    }
    if settings_changed { reload_settings(); }
    if items_changed { reload_dock_items(); }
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
            others: Vec::new(),
            pinned: true,
            ..DockItem::default()
        });
        a.needs_redraw = true;
    }

    let a = app();
    ensure_finder(&mut a.items);
    place_launcher(&mut a.items, a.settings.launcher);
}

/// Reload dock settings from config file and apply changes.
fn reload_settings() {
    let new_settings = settings::load_dock_settings("dock");
    let a = app();

    let size_changed = new_settings.icon_size != a.settings.icon_size;
    let mag_size_changed = new_settings.mag_size != a.settings.mag_size;
    let position_changed = new_settings.position != a.settings.position;
    let mag_changed = new_settings.magnification != a.settings.magnification;

    a.settings = new_settings;
    fan::dismiss(a);
    launcher::dismiss(a);
    if place_launcher(&mut a.items, a.settings.launcher) {
        // Every other place has moved.
        (a.hovered_idx, a.ctx_menu_idx) = (None, None);
        (a.kb_focus, a.drag_mouse_down, a.drag_active) = (false, false, false);
        if let Some(item) = a.items.first_mut().filter(|i| is_launcher(i)) {
            load_icons(core::slice::from_mut(item), a.settings.icon_size);
            load_icons_hires(core::slice::from_mut(item), a.settings.mag_size);
        }
    }
    regroup(a);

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

    if size_changed || mag_size_changed || mag_changed {
        reload_live_icons(a);
    }

    // Reposition/resize window if geometry changed
    if size_changed || position_changed || mag_changed || mag_size_changed {
        a.win_x = i32::MIN;
        a.win_y = i32::MIN;
        a.mag_progress = 0;
        a.mag_target = 0;
        a.mouse_in_dock = false;
        a.hovered_idx = None;

        let (_, _, ww, wh) = dock_window_rect(geometry(), a.screen_width, a.screen_height);
        a.win.resize(ww, wh);
        a.canvas.set_size(ww, wh);
        a.fb = Framebuffer::new(&a.canvas, ww, wh);
    }

    apply_window_position(a.slide_progress);
    a.auto_hide_hot = false;
    a.trigger_hot = false;
    a.hold_open_until = 0;
    if a.trigger_visible {
        a.trigger_win.move_to(-10000, -10000);
        a.trigger_visible = false;
    }
    update_auto_hide_hot_from_cursor();
    ensure_slide_target(desired_slide_target() != 0);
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
    fan::dismiss(a);
    launcher::dismiss(a);
    a.screen_width = screen_w;
    a.screen_height = screen_h;
    if a.scale_factor != scale {
        a.scale_factor = scale;
        load_icons(&mut a.items, a.settings.icon_size);
        if a.settings.magnification {
            load_icons_hires(&mut a.items, a.settings.mag_size);
        }
        reload_live_icons(a);
    }
    let (x, y, w, h) = dock_window_rect_for_progress(geometry(), screen_w, screen_h, a.slide_progress);
    a.win.resize(w, h);
    a.canvas.set_size(w, h);
    a.fb = Framebuffer::new(&a.canvas, w, h);
    // A logical coordinate can stay unchanged while its device position moves.
    a.win.move_to(x, y);
    a.win_x = x;
    a.win_y = y;
    a.hovered_idx = None;
    a.needs_redraw = true;
    announce_work_area(&a.settings);
    if a.trigger_visible {
        a.trigger_win.move_to(-10000, -10000);
        a.trigger_visible = false;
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
                // A background task can share a name with a GUI app, and
                // this event truncates names at 12 bytes. Keep it only as a
                // fallback for sysinfo. Resolve bundles on real windows.
                if !name.is_empty() {
                    app().tid_names.insert(spawned_tid, name);
                }
            }
            0x0021 => {
                // EVT_PROCESS_EXITED
                let exited_tid = sys_buf[1];
                handle_window_closed(exited_tid);
                let a = app();
                starts::ended(a, exited_tid);
                a.tid_names.remove(&exited_tid);
                a.live_icons.retain(|e| e[1] != exited_tid);
            }
            // The event dimensions are physical. Query logical dimensions
            // just as we do at startup, including the current DPI factor.
            0x0040 => refresh_display_geometry(),
            _ => {}
        }
    }
}

/// Reconcile only complete responses. Retire old owners first so an
/// immediate restart can reuse the same pinned slot even after lost events.
fn reconcile_window_list(count: u32) {
    let actual_tids = anyui::get_window_list_buffer();
    let Some(owners) = tracking::complete_list(actual_tids, count) else {
        return;
    };
    let a = app();
    let gone: Vec<u32> = a.items.iter().filter(|i| i.running)
        .flat_map(DockItem::owners).filter(|t| !owners.contains(t)).collect();
    for tid in gone {
        retire_owner(a, tid);
    }
    for &tid in actual_tids {
        track_window(tid, false);
    }
}
