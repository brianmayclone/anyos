//! Bounded, little-endian core X11 subset for desktop clients.
//! The connection is consumed as a byte stream, never as TCP packets.
use super::{transport, Socket};
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use anyos_std::{fs, process, sys};
use core::sync::atomic::{AtomicU16, Ordering};
use libanyui_client::{self as ui, dpi, Widget};

type Result<T> = core::result::Result<T, &'static str>;
const ROOT: u32 = 1;
const VISUAL: u32 = 3;
static SEQUENCE: AtomicU16 = AtomicU16::new(0);

use libdesktop::dock_icon;
mod background;
mod buttons;
mod clipboard;
mod file_paths;
mod crossing;
mod xi;
mod drawable;
mod embed;
mod keyring;
mod links;
mod glx;
mod indirect;
#[path = "x11/indirect/software.rs"]
mod software;
mod pace;
mod present;
mod protocol;
mod record;
mod shaped;
pub(crate) mod shared;
pub(crate) mod shm;
mod size;
mod tray_menu;
use core::cell::{Cell, RefCell};
use drawable::{shape, value, Drawables, GraphicsContext};
use protocol::{coord, id, put16, put32, word, State};

const DISPLAY_CLOSED: &str = "display connection closed";

// A toolkit may close its socket after flushing requests without reading
// the last replies. Confirm the peer has gone before treating a failed
// write as a disconnect. A failed write to a live display is still fatal.
fn peer_closed_during_send(fd: u32, message: &str) -> bool {
    message == DISPLAY_CLOSED && transport::available(fd) >= u32::MAX - 1
}

fn send(fd: u32, data: &[u8]) -> Result<()> {
    // A retained window can still receive requests from a live peer.
    // Its former owner no longer has a socket to receive events.
    if fd == u32::MAX {
        return Ok(());
    }
    transport::send(fd, data, None).then_some(()).ok_or(DISPLAY_CLOSED)
}

/// X11 clients, including GLX drawables, always address real pixels. Only
/// the surrounding AnyUI window and its mouse events use logical units.
#[derive(Clone, Copy, Default, PartialEq)]
struct Desktop {
    screen: (u32, u32),
    area: (u32, u32, u32, u32),
    scale: u32,
    refresh_mhz: u32,
}

impl Desktop {
    fn read() -> Self {
        let scale = ui::theme::get_scale_factor();
        let (mut w, mut h) = (0, 0);
        libsyscall::screen_size(&mut w, &mut h);
        let (lw, lh) = (dpi::logical_size(w, scale), dpi::logical_size(h, scale));
        let (x, y, aw, ah) = anyos_std::display::primary_work_area(lw, lh)
            .unwrap_or((0, 0, lw, lh));
        // A rounded logical screen edge must still reach the last real pixel.
        let edge = |v, limit, full| if v == limit { full } else { dpi::scale_size(v, scale) };
        let right = edge(x + aw, lw, w);
        let bottom = edge(y + ah, lh, h);
        let (x, y) = (dpi::scale_size(x, scale), dpi::scale_size(y, scale));
        let outputs = anyos_std::display::list(16);
        let refresh_mhz = outputs.iter().filter(|o| o.is_connected())
            .max_by_key(|o| o.is_primary()).map_or(0, |o| o.refresh_mhz);
        Self {
            screen: (w, h),
            area: (x, y, right.saturating_sub(x), bottom.saturating_sub(y)),
            scale,
            refresh_mhz,
        }
    }

    fn dpi(self) -> u32 {
        dpi::scale_size(96, self.scale)
    }

    fn logical(self, w: u32, h: u32) -> (u32, u32) {
        (dpi::logical_size(w, self.scale).max(1), dpi::logical_size(h, self.scale).max(1))
    }
}

fn setup(fd: u32, base: u32, desktop: Desktop) -> Result<()> {
    send(fd, &protocol::setup_success(base, desktop.screen, desktop.dpi()))
}

fn packet(kind: u8) -> [u8; 32] {
    let mut b = [0; 32];
    b[0] = kind;
    put16(&mut b, 2, SEQUENCE.load(Ordering::Relaxed));
    b
}

fn input(fd: u32, win: u32, kind: u8, detail: u8, root: (i32, i32), local: (i32, i32), state: u16) {
    let mut b = packet(kind);
    b[1] = detail;
    put32(&mut b, 4, sys::uptime_ms());
    put32(&mut b, 8, ROOT);
    put32(&mut b, 12, win);
    protocol::input_positions(&mut b, root, local);
    put16(&mut b, 28, state);
    b[30] = 1;
    let _ = send(fd, &b);
}

fn keycode(key: &ui::KeyEvent) -> Option<u8> {
    match key.keycode {
        ui::KEY_ENTER => Some(36),
        ui::KEY_BACKSPACE => Some(22),
        ui::KEY_TAB => Some(23),
        ui::KEY_DELETE => Some(119),
        ui::KEY_SPACE => Some(65),
        ui::KEY_ESCAPE => Some(9),
        ui::KEY_LEFT => Some(113),
        ui::KEY_RIGHT => Some(114),
        ui::KEY_HOME => Some(110),
        ui::KEY_UP => Some(111),
        ui::KEY_PAGE_UP => Some(112),
        ui::KEY_END => Some(115),
        ui::KEY_DOWN => Some(116),
        ui::KEY_PAGE_DOWN => Some(117),
        ui::KEY_F1..=ui::KEY_F10 => Some(67 + (key.keycode - ui::KEY_F1) as u8),
        ui::KEY_F11 => Some(95),
        ui::KEY_F12 => Some(96),
        // anyUI passes the physical scan code for modifier-only events.
        // Blender tracks these transitions separately from the event mask.
        0x1d if key.char_code == 0 => Some(37),
        0x2a if key.char_code == 0 => Some(50),
        0x36 if key.char_code == 0 => Some(62),
        0x38 if key.char_code == 0 => Some(64),
        _ if key.char_code == 32 => Some(65),
        _ => None,
    }
}

type Events = Rc<RefCell<Vec<(u8, u8, i32, i32, u16)>>>;

struct View {
    restore: [Option<(i32, u32)>; 2],
    fullscreen_event: Rc<Cell<Option<bool>>>,
    windowed: Option<(i32, i32, u32, u32)>,
    drag_anchor: Cell<Option<(i32, i32)>>,
    title: u32,
    display_size: Cell<(u32, u32)>,
    window: ui::Window,
    canvas: ui::Canvas,
    inputs: Events,
    drop_target: clipboard::drop::Target,
    locked: Rc<Cell<bool>>,
    changes: size::Changes,
}

/// A new window, or one that was put above another, reports the place of its
/// content. A moved one reports its frame. Put it where it is, so that it is
/// always the frame.
fn frame_position(win: &ui::Window, title: u32, scale: u32) {
    if title != 0 {
        let (x, y) = win.get_position();
        win.move_to(dpi::logical_edge(x, scale), dpi::logical_edge(y - title as i32, scale));
    }
}

impl View {
    fn move_client(&self, x: i32, y: i32, scale: u32) {
        let (cx, cy) = self.canvas.get_abs_position();
        let y = y - self.title() as i32;
        self.window.move_to(dpi::logical_edge(x, scale) - cx, dpi::logical_edge(y, scale) - cy);
    }

    /// Where the picture of the program starts on the screen.
    fn client_origin(&self, scale: u32) -> (i32, i32) {
        // The window reports its frame in real pixels, the canvas its
        // place below the title bar in logical ones.
        let (x, y) = self.window.get_position();
        let (cx, cy) = self.canvas.get_abs_position();
        (x + dpi::edge(cx, scale), y + dpi::edge(cy, scale) + self.title() as i32)
    }

    /// Height of the title bar above the picture. Fullscreen hides it.
    fn title(&self) -> u32 {
        if self.windowed.is_some() { 0 } else { self.title }
    }

    fn set_pointer_lock(&self, locked: bool) {
        if self.locked.replace(locked) != locked {
            self.window.set_cursor_visible(!locked);
        }
    }
}

struct TrayItem {
    native: Option<ui::TrayIcon>,
    pixels: [u32; 256],
    clicks: Rc<Cell<u8>>,
    /// Clicks with the secondary button
    menu_clicks: Rc<Cell<u8>>,
    menu: tray_menu::TrayMenu,
    balloon: protocol::tray::Message,
}

#[derive(Default)]
struct Display {
    application: String,
    /// Path of the program inside of Linux.
    program: String,
    tray: BTreeMap<u32, TrayItem>,
    tree: Drawables,
    embed: embed::Embed,
    base: u32,
    glx: glx::Glx,
    present_events: present::Present,
    /// Direct rendering needs both a local socket and a render node.
    local: bool,
    descriptors: transport::Descriptors,
    shared: shared::Shared,
    segments: shm::Segments,
    randr: protocol::randr::Randr,
    regions: protocol::Regions,
    renderer: Option<indirect::Renderer>,
    desktop: Desktop,
    views: BTreeMap<u32, View>,
    state: State,
    root_events: u32,
    do_not_propagate: BTreeMap<u32, u32>,
    focus: Option<(u32, u8)>,
    pointer: (i32, i32, u16),
    // WarpPointer stays inside this private display. While grabbed, apply
    // physical motion deltas to the warped position until the grab ends.
    pointer_offset: (i32, i32),
    // Active grabs remain local to the application's private display.
    buttons: buttons::Buttons,
    xi: xi::Input,
    // Preserve the effective visibility even after XFreeCursor drops the ID.
    cursor_visible: BTreeMap<u32, bool>,
    keys: buttons::Keys,
    activating_key: Option<u8>,
    passive_active: bool,
    /// The way of the first pressed button until all are up.
    press: Option<xi::Route>,
    confine: u32,
    freeze: buttons::Freeze,
    replay: Option<(u32, u32)>,
    pointer_grab: crossing::Grab,
    crossings: crossing::Crossings,
    keyboard_grab: Option<(u32, bool)>,
    selection_events: protocol::SelectionEvents,
    /// Events for the bridge to the clipboard, which has no socket.
    notices: RefCell<Vec<[u8; 32]>>,
    gc: BTreeMap<u32, GraphicsContext>,
    pixels: Vec<u32>,
    reduced: Vec<u32>,
    dirty: bool,
    image_start: Option<u32>,
    dock_artwork: Option<dock_icon::Published>,
    tray_artwork: Option<Rc<[u32; 256]>>,
}

impl Display {
    fn notice(&self, event: [u8; 32]) {
        let mut notices = self.notices.borrow_mut();
        if notices.len() < 256 {
            notices.push(event);
        }
    }

    fn deliver_selection(&self, fd: u32, seq: u16, event: &protocol::SelectionEvent) -> Result<()> {
        match *event {
            protocol::SelectionEvent::Core(client, mut packet) if client == self.base => {
                put16(&mut packet, 2, seq);
                send(fd, &packet)
            }
            protocol::SelectionEvent::Changed { atom, owner, changed, kind } => {
                let events = self.selection_events.notify(
                    seq, atom, owner, sys::uptime_ms(), changed, kind,
                );
                send(fd, &events)
            }
            _ => Ok(()),
        }
    }

    fn update_desktop(&mut self, fd: u32, desktop: Desktop) -> Result<()> {
        let old = self.desktop;
        if old == desktop {
            return Ok(());
        }
        self.desktop = desktop;
        self.state.set_desktop(desktop.screen, desktop.area);
        let changes = self.randr.configure(
            SEQUENCE.load(Ordering::Relaxed), sys::uptime_ms(), desktop.screen,
            desktop.dpi(), desktop.refresh_mhz,
        );
        send(fd, &changes)?;
        if old.scale != desktop.scale {
            self.state.set_dpi(desktop.dpi());
        }
        if old.scale != desktop.scale || old.area != desktop.area {
            for xid in self.views.keys().copied().collect::<Vec<_>>() {
                let s = self.tree.get(xid)?;
                self.resize_window(xid, s.w as u32, s.h as u32)?;
            }
        }
        if old.scale != 0 && self.root_events & (1 << 22) != 0 {
            for (changed, name) in [
                (old.scale != desktop.scale, b"RESOURCE_MANAGER".as_slice()),
                (old.scale != desktop.scale, b"_XSETTINGS_SETTINGS"),
                (old.screen != desktop.screen, b"_NET_DESKTOP_GEOMETRY"),
                (old.area != desktop.area, b"_NET_WORKAREA"),
            ] {
                if changed {
                    if let Some(atom) = self.state.atom(name) {
                        let mut event = packet(28);
                        put32(&mut event, 4, ROOT);
                        put32(&mut event, 8, atom);
                        put32(&mut event, 12, sys::uptime_ms());
                        send(fd, &event)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn display_size(&self, xid: u32, w: u32, h: u32) -> (u32, u32) {
        let Ok(surface) = self.tree.get(xid) else { return (w, h) };
        if surface.override_redirect || self.views.get(&xid).is_some_and(|v| v.windowed.is_some()) {
            return (w, h);
        }
        let (_, _, aw, ah) = self.desktop.area;
        if !self.state.borderless(xid) {
            // Fixed-size clients cannot be resized by the native WM. Reserve
            // the compositor's title bar in addition to the desktop insets.
            let title = dpi::scale_size(28, self.desktop.scale);
            return protocol::fit_canvas((w, h), (aw, ah.saturating_sub(title)));
        }
        // Keep intentional borderless fullscreen windows pixel-exact.
        if (w, h) == self.desktop.screen || self.state.fullscreen(xid) {
            return (w, h);
        }
        protocol::fit_canvas((w, h), (aw, ah))
    }

    fn resize_window(&mut self, xid: u32, w: u32, h: u32) -> Result<()> {
        if let Some(View {
            window: win,
            canvas,
            display_size,
            ..
        }) = self.views.get(&xid)
        {
            let (cw, ch) = self.display_size(xid, w, h);
            let (lw, lh) = self.desktop.logical(cw, ch);
            if !canvas.set_pixel_size(cw, ch) && (lw, lh) != (cw, ch) {
                return Err("device pixel canvas unavailable");
            }
            display_size.set((cw, ch));
            // The compositor owns the fullscreen surface and restores its
            // pre-transition bounds before delivering the exit callback.
            if self.views[&xid].windowed.is_none() {
                win.resize(lw, lh);
            }
            canvas.set_size(lw, lh);
            self.dirty = true;
        }
        Ok(())
    }

    fn open(&mut self) -> Result<()> {
        let surface = self.tree.get(self.tree.top)?;
        let (w, h) = (surface.w as u32, surface.h as u32);
        let xid = self.tree.top;
        let inputs = Events::default();
        let title = self.state.caption(xid, &self.application);
        let (cw, ch) = self.display_size(xid, w, h);
        let (lw, lh) = self.desktop.logical(cw, ch);
        let resizable = !surface.override_redirect && self.state.resizable(xid);
        let mut flags = if resizable { 0 } else {
            ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE
        };
        // Override-redirect windows include tooltips and completion lists.
        // Mapping one must not take the keyboard away from the editor.
        let (x, y) = if surface.override_redirect {
            flags |= ui::WIN_FLAG_BORDERLESS
                | ui::WIN_FLAG_NO_ACTIVATE
                | ui::WIN_FLAG_NO_FOCUS_ON_CLICK;
            let position = |v: i32| dpi::logical_size(v.max(0) as u32, self.desktop.scale) as i32;
            (position(surface.x), position(surface.y))
        } else {
            if self.state.borderless(xid) {
                flags |= ui::WIN_FLAG_BORDERLESS;
                if (w, h) == self.desktop.screen || self.state.fullscreen(xid) {
                    (0, 0)
                } else {
                    let (x, y) = protocol::work_origin(
                        (cw, ch), self.desktop.screen, self.desktop.area,
                    );
                    let logical = |v| if v == -1 { -1 } else { dpi::logical_edge(v, self.desktop.scale) };
                    (logical(x), logical(y))
                }
            } else {
                (-1, -1)
            }
        };
        let win = ui::Window::new_with_flags(&title, x, y, lw, lh, flags);
        let title = if flags & ui::WIN_FLAG_BORDERLESS != 0 { 0 } else {
            dpi::scale_size(28, self.desktop.scale)
        };
        if flags & ui::WIN_FLAG_BORDERLESS != 0 {
            if surface.depth == 32 || self.tree.shapes.is_cut(xid) {
                win.set_color(0);
            }
            self.tree.shapes.frameless.insert(xid);
        }
        let surface = self.tree.get(xid)?;
        let canvas = ui::Canvas::new(lw, lh);
        if !canvas.set_pixel_size(cw, ch) && (lw, lh) != (cw, ch) {
            win.destroy();
            return Err("device pixel canvas unavailable");
        }
        canvas.set_size(lw, lh);
        canvas.clear(surface.bg);
        win.add(&canvas);
        // Releasing AltGr looks like the release of the other Alt key.
        let level3 = Rc::new(Cell::new(false));
        let keys = |events: Events, kind| {
            let level3 = level3.clone();
            move |key: &ui::KeyEvent| {
                let mapped = keycode(key)
                    .map(|code| {
                        let right = code == 64 && (key.modifiers & 16 != 0 || (kind == 3 && level3.get()));
                        if right { level3.set(kind == 2); }
                        (if right { protocol::LEVEL3 } else { code }, key.modifiers as u16 & 1)
                    })
                    .or_else(|| protocol::character_key(key.char_code));
                if let Some((code, level)) = mapped {
                    let state = level | ((key.modifiers as u16 & 6) << 1);
                    let mask = protocol::modifier_mask(code);
                    // The X11 event describes state before this transition.
                    let before = if kind == 2 {
                        state & !mask
                    } else {
                        state | mask
                    };
                    events.borrow_mut().push((kind, code, 0, 0, before));
                }
            }
        };
        if !surface.override_redirect {
            if let Some(owner) = self.owner_view(xid) {
                win.keep_above(&owner.window);
            }
        }
        frame_position(&win, title, self.desktop.scale);
        win.on_key_down(keys(inputs.clone(), 2));
        win.on_key_up(keys(inputs.clone(), 3));
        // anyUI sends a wheel callback immediately followed by a legacy
        // mouse-down at the scroll position. Convert the pair only once.
        // Release callbacks have a cleared button mask, so retain the press.
        let locked = Rc::new(Cell::new(false));
        let captured = locked.clone();
        let wheel = Rc::new(Cell::new(0));
        let scroll = wheel.clone();
        let events = inputs.clone();
        let scroll_events = |queue: &mut Vec<_>, delta: i32, x, y| {
            let button = if delta > 0 { 4 } else { 5 };
            for _ in 0..delta.unsigned_abs().min(32) {
                queue.push((4, button, x, y, 0));
                queue.push((5, button, x, y, 0));
            }
        };
        canvas.on_wheel(move |delta| {
            if captured.get() {
                // Captured wheels have no following mouse-down callback.
                scroll_events(&mut events.borrow_mut(), delta, 0, 0);
            } else {
                scroll.set(delta);
            }
        });
        let pressed = Rc::new(Cell::new(0));
        let down = pressed.clone();
        let events = inputs.clone();
        canvas.on_mouse_down(move |x, y, buttons| {
            let mut queue = events.borrow_mut();
            let delta = wheel.replace(0);
            if delta != 0 {
                scroll_events(&mut queue, delta, x, y);
            } else {
                let button = match buttons {
                    4 => 2,
                    2 => 3,
                    _ => 1,
                };
                down.set(button);
                queue.push((4, button, x, y, 0));
            }
        });
        let events = inputs.clone();
        let up = pressed.clone();
        let captured = locked.clone();
        canvas.on_mouse_up(move |x, y, buttons| {
            let previous = up.replace(0);
            let button = match (captured.get(), buttons) {
                (true, 1) => 1,
                (true, 4) => 2,
                (true, 2) => 3,
                _ => previous,
            };
            if button != 0 {
                events.borrow_mut().push((5, button, x, y, 0));
            }
        });
        canvas.set_interactive(true);
        let events = inputs.clone();
        canvas.on_mouse_move(move |x, y| events.borrow_mut().push((6, 0, x, y, 0)));
        let events = inputs.clone();
        canvas.on_mouse_delta(move |dx, dy| events.borrow_mut().push((6, 0, dx, dy, 0)));
        let events = inputs.clone();
        canvas.on_mouse_leave(move |_| events.borrow_mut().push((7, 0, 0, 0, 0)));
        let events = inputs.clone();
        win.on_close_request(move |_| events.borrow_mut().push((0, 0, 0, 0, 0)));
        let events = inputs.clone();
        if !surface.override_redirect {
            win.on_focus(move |_| events.borrow_mut().push((1, 0, 0, 0, 0)));
            let events = inputs.clone();
            win.on_blur(move |_| {
                pressed.set(0);
                events.borrow_mut().push((1, 1, 0, 0, 0));
            });
        }
        let fullscreen_event = Rc::new(Cell::new(None));
        if !surface.override_redirect && !self.state.is_splash(xid) {
            let enter = fullscreen_event.clone();
            let exit = fullscreen_event.clone();
            win.on_fullscreen_enter(move |_| enter.set(Some(true)));
            win.on_fullscreen_exit(move |_| exit.set(Some(false)));
            if self.state.fullscreen(xid) || self.fills_screen(xid) {
                win.enter_fullscreen_with_escape();
            } else {
                win.set_fullscreen_capable(false);
            }
        }
        let changes = size::Changes::default();
        if resizable {
            let resized = changes.resized.clone();
            win.on_resize(move |_| resized.set(true));
            let maximized = changes.maximized.clone();
            win.on_maximized(move |on| maximized.set(Some(on)));
        }
        let drop_target = clipboard::drop::Target::attach(&canvas);
        self.views.insert(
            xid,
            View {
                restore: [None; 2],
                fullscreen_event,
                windowed: None,
                drag_anchor: Cell::new(None),
                title,
                window: win,
                display_size: Cell::new((cw, ch)),
                canvas,
                inputs,
                drop_target,
                locked,
                changes,
            },
        );
        if !surface.override_redirect {
            self.adopt_dialogs(xid);
            self.publish_icon(xid);
        }
        Ok(())
    }

    /// Some programs open a dialog before the main window it belongs to. The
    /// main window would cover it and wait for an answer that nobody can give.
    fn adopt_dialogs(&self, xid: u32) {
        let owner = &self.views[&xid];
        for (&dialog, view) in &self.views {
            if self.tree.get(dialog).is_ok_and(|s| !s.override_redirect)
                && self.owner_view(dialog).is_some_and(|found| core::ptr::eq(found, owner))
            {
                view.window.keep_above(&owner.window);
                frame_position(&view.window, view.title, self.desktop.scale);
            }
        }
    }

    /// The open window that a dialog belongs to. Programs may name a window
    /// inside of it.
    fn owner_view(&self, dialog: u32) -> Option<&View> {
        let mut owner = self.state.transient_for(dialog)?;
        for _ in 0..32 {
            if owner == dialog {
                return None;
            }
            if let Some(view) = self.views.get(&owner) {
                return Some(view);
            }
            owner = self.tree.get(owner).ok()?.parent;
        }
        None
    }

    fn publish_icon(&mut self, xid: u32) {
        if let Some((w, h, pixels)) = self.state.window_icon(xid, dock_icon::MAX_EDGE) {
            self.tray_artwork = Some(Rc::new(protocol::tray::application_icon(w, h, pixels)));
            if let Some(lease) = dock_icon::publish(w, h, pixels) {
                self.dock_artwork = Some(lease);
            }
        }
    }

    fn set_focus(
        tree: &Drawables,
        focus: &mut Option<(u32, u8)>,
        xi: &xi::Input,
        pointer: (i32,i32,u16),
        fd: u32,
        target: u32,
        revert: u8,
    ) -> Result<()> {
        let previous = focus.map_or(ROOT, |f| f.0);
        *focus = Some((target, revert));
        if previous != target {
            for (xid, kind) in [(previous, 10), (target, 9)] {
                if let Some(e) = xi.event(tree, SEQUENCE.load(Ordering::Relaxed), sys::uptime_ms(),
                    xid, kind, 0, (pointer.0, pointer.1), pointer.2) {
                    send(fd, &e)?;
                }
                if tree.get(xid).is_ok_and(|s| s.events & (1 << 21) != 0) {
                    let mut event = packet(kind);
                    event[1] = 3;
                    put32(&mut event, 4, xid);
                    send(fd, &event)?;
                }
            }
        }
        Ok(())
    }

    // A client request may be denied when another window has focus.
    // Publish the X11 transition only after the compositor confirms it.
    fn fullscreen_event(&mut self, fd: u32, xid: u32, entered: bool) -> Result<()> {
        let view = self.views.get_mut(&xid).unwrap();
        let s = self.tree.get(xid)?;
        let current = (s.x, s.y, s.w as u32, s.h as u32);
        let events = s.events;
        let (x, y, w, h) = if entered {
            let (w, h) = self.desktop.screen;
            (0, 0, w, h)
        } else {
            view.windowed.unwrap_or(current)
        };
        let flag = self.state.atom(b"_NET_WM_STATE_FULLSCREEN").unwrap_or(0);
        let Some((atom, _, updated)) = self.state.change_wm_state(xid, entered as u32, [flag, 0])
        else {
            if entered { view.window.exit_fullscreen(); }
            return Ok(());
        };
        if (w, h) != (current.2, current.3) && self.tree.resize(xid, w, h).is_err() {
            if entered { view.window.exit_fullscreen(); }
            return Ok(());
        }
        if entered {
            view.windowed.get_or_insert(current);
        } else {
            view.windowed = None;
        }
        let s = self.tree.get_mut(xid)?;
        (s.x, s.y) = (x, y);
        self.state.publish_state(xid, atom, updated);
        self.resize_window(xid, w, h)?;
        if events & (1 << 22) != 0 {
            let mut event = packet(28);
            put32(&mut event, 4, xid);
            put32(&mut event, 8, atom);
            put32(&mut event, 12, sys::uptime_ms());
            send(fd, &event)?;
        }
        self.configure_notify(fd, xid)?;
        self.expose(fd, xid)
    }

    fn send_events(&mut self, fd: u32) -> Result<()> {
        while let Some((xid, entered)) = self.views.iter().find_map(|(&xid, view)| {
            view.fullscreen_event.take().map(|entered| (xid, entered))
        }) {
            self.fullscreen_event(fd, xid, entered)?;
        }
        self.window_changes(fd)?;
        for (&xid, item) in &mut self.tray {
            let surface = self.tree.get(xid)?;
            let center = (surface.w as i32 / 2, surface.h as i32 / 2);
            let root = (surface.x + center.0, surface.y + center.1);
            for (button, clicks) in [(1, &item.clicks), (3, &item.menu_clicks)] {
                for _ in 0..clicks.replace(0) {
                    item.menu.want();
                    input(fd, xid, 4, button, root, center, 0);
                    input(fd, xid, 5, button, root, center, 1 << (7 + button));
                }
            }
            if let Some(event) = item.menu.chosen().and_then(|row| self.state.tray_choice(xid, row)) {
                send(fd, &event)?;
            }
        }
        let selected = self.tree.top;
        for (&xid, view) in &self.views {
            if view.inputs.borrow().is_empty() {
                continue;
            }
            self.tree.select_top(xid);
            // Managed windows are placed by the compositor. Keep X11's
            // client origin in sync before a menu can query its anchor.
            let surface = self.tree.get_mut(xid)?;
            if !surface.override_redirect {
                let origin = view.client_origin(self.desktop.scale);
                if (surface.x, surface.y) != origin {
                    (surface.x, surface.y) = origin;
                    self.configure_notify(fd, xid)?;
                }
            }
            let main = self.tree.get(xid)?;
            let top = xid;
            let mut queue = view.inputs.borrow_mut();
            if queue.len() > 4096 && queue.iter().any(|e| self.freeze.blocked(e.0)) {
                return Err("frozen X11 input queue full");
            }
            let mut deferred = 0;
            for index in 0..queue.len() {
                let event @ (kind, detail, x, y, state) = queue[index];
                if self.freeze.blocked(kind) {
                    if kind == 6 && deferred != 0 && queue[deferred - 1].0 == 6
                        && !view.locked.get()
                    {
                        // Only the latest absolute location is needed.
                        deferred -= 1;
                    }
                    queue[deferred] = event;
                    deferred += 1;
                    continue;
                }
                self.freeze.delivered(top, event);
                if kind == 1 {
                    if detail == 0 {
                        Self::set_focus(&self.tree, &mut self.focus, &self.xi, self.pointer, fd, top, 1)?;
                    } else {
                        view.drag_anchor.set(None);
                        view.set_pointer_lock(false);
                        // Desktop focus may move to another process without
                        // any X11 request. Notify the focused client so GLFW
                        // releases pressed keys and suspends disabled-cursor
                        // mode. Ignore late blur events from another view.
                        let belongs = |xid| {
                            self.tree.belongs(xid, top)
                        };
                        if self.focus.is_some_and(|(xid, _)| belongs(xid)) {
                            self.state.clear_keys();
                            self.pointer.2 = 0;
                            deferred = 0;
                            self.replay = None;
                            if self.pointer_grab.is_some_and(|(xid, _, _)| xid == ROOT || belongs(xid)) {
                                self.pointer_grab = None;
                                self.passive_active = false;
                                self.confine = 0;
                                self.freeze = Default::default();
                                self.pointer_offset = (0, 0);
                            }
                            if self.keyboard_grab.is_some_and(|(xid, _)| belongs(xid)) {
                                self.keyboard_grab = None;
                            }
                            Self::set_focus(&self.tree, &mut self.focus, &self.xi, self.pointer, fd, ROOT, 0)?;
                        }
                    }
                    continue;
                }
                if kind == 7 {
                    if view.locked.get() {
                        continue;
                    }
                    let (x, y, buttons) = self.pointer;
                    let now = crossing::Moment {
                        seq: SEQUENCE.load(Ordering::Relaxed),
                        time: sys::uptime_ms(),
                        root: (x, y),
                        state: buttons | self.state.modifiers(),
                        focus: self.focus.map_or(0, |f| f.0),
                    };
                    for e in self.crossings.left(&self.tree, self.pointer_grab, top, &now) {
                        send(fd, &e)?;
                    }
                    continue;
                }
                if kind == 0 {
                    if let Some((protocols, delete)) = self.state.delete_protocol(top) {
                        let mut event = packet(33);
                        event[1] = 32;
                        put32(&mut event, 4, top);
                        put32(&mut event, 8, protocols);
                        put32(&mut event, 12, delete);
                        put32(&mut event, 16, sys::uptime_ms());
                        send(fd, &event)?;
                    } else if self.views.len() > 1 {
                        input(fd, top, 2, 9, (self.pointer.0, self.pointer.1), (0, 0), 0);
                        input(fd, top, 3, 9, (self.pointer.0, self.pointer.1), (0, 0), 0);
                    } else {
                        ui::quit();
                    }
                    continue;
                }
                let (x, y) = if kind == 6 && view.locked.get() {
                    // Locked motion already arrives in physical pixels.
                    // Recenter warps change only the private X11 position.
                    let (x, y) = self.state.pointer_delta(x, y);
                    (
                        (self.pointer.0 - main.x).saturating_add(x).clamp(-32768, 32767),
                        (self.pointer.1 - main.y).saturating_add(y).clamp(-32768, 32767),
                    )
                } else if kind < 4 || view.locked.get() {
                    (self.pointer.0 - main.x, self.pointer.1 - main.y)
                } else {
                    let (w, h) = (main.w as u32, main.h as u32);
                    let (cw, ch) = view.display_size.get();
                    let coord = |v, src: u32, dst: u32| {
                        let pos = dpi::edge(v, self.desktop.scale);
                        if src == dst {
                            pos
                        } else {
                            (pos as i64 * src as i64 / dst.max(1) as i64) as i32
                        }
                    };
                    (coord(x, w, cw) + self.pointer_offset.0, coord(y, h, ch) + self.pointer_offset.1)
                };
                let root = self.confined((main.x + x, main.y + y));
                let (x, y) = (root.0 - main.x, root.1 - main.y);
                if let Some((ax, ay)) = view.drag_anchor.get() {
                    if kind == 6 {
                        view.move_client(root.0 - ax, root.1 - ay, self.desktop.scale);
                        continue;
                    }
                    if kind == 5 {
                        view.drag_anchor.set(None);
                    }
                }
                // X11 reports the button state immediately before this event.
                let state = state | self.pointer.2
                    | if kind >= 4 { self.state.modifiers() } else { 0 };
                let mask = if kind == 6 {
                    (1 << 6)
                        | if state & 0x1f00 != 0 {
                            (state as u32 & 0x1f00) | (1 << 13)
                        } else {
                            0
                        }
                } else {
                    1 << (kind - 2)
                };
                // Drop only repeated key-downs, before XI2 or core delivery.
                if kind == 2 && self.state.suppress_repeat(detail) {
                    continue;
                }
                let mut by_xi = false;
                if matches!(kind, 2..=6) {
                    let target = if kind < 4 { self.focus.map_or(top, |f| f.0) } else { top };
                    let seq = SEQUENCE.load(Ordering::Relaxed);
                    let now = sys::uptime_ms();
                    let delta = if view.locked.get() {
                        (event.2, event.3)
                    } else {
                        (root.0 - self.pointer.0, root.1 - self.pointer.1)
                    };
                    if kind < 4 {
                        if let Some(e) = self.state.xkb_state(seq, now, state) {
                            send(fd, &e)?;
                        }
                    }
                    if let Some(e) = self.xi.raw(seq, now, kind, detail, delta) {
                        send(fd, &e)?;
                    }
                    if kind >= 4 {
                        // A captured cursor stays where the program put it.
                        if !view.locked.get() {
                            let to = crossing::window_at(&self.tree, top, (x, y));
                            let focus = self.focus.map_or(0, |f| f.0);
                            let moment = crossing::Moment { seq, time: now, root, state, focus };
                            for e in self.crossings.moved(&self.tree, self.pointer_grab, to, &moment) {
                                send(fd, &e)?;
                            }
                        }
                        if let Some(previous) = self.xi.hover(top) {
                            for (win, crossing) in [(previous, 8), (top, 7)] {
                                if win != 0 {
                                    if let Some(e) = self.xi.event(&self.tree, seq, now, win, crossing, 0, root, state) {
                                        send(fd, &e)?;
                                    }
                                }
                            }
                        }
                    }
                    if kind == 4 && self.pointer_grab.is_none() {
                        let mut path = alloc::vec![ROOT, top];
                        let (mut current, mut cx, mut cy) = (top, x, y);
                        loop {
                            let child = self.tree.translate(current, current, cx, cy)?.0;
                            if child == 0 { break; }
                            path.push(child);
                            let s = self.tree.get(child)?;
                            (current, cx, cy) = (child, cx - s.x, cy - s.y);
                        }
                        // ReplayPointer must not retrigger the same passive
                        // grab, nor grabs belonging to its ancestors.
                        let start = self.replay.take().filter(|r| r.0 == top)
                            .and_then(|r| path.iter().position(|w| *w == r.1)).map_or(0, |i| i + 1);
                        if let Some((win, mask, owner, sync, confine)) =
                            self.buttons.activate(path.into_iter().skip(start), detail, state)
                                .filter(|binding| binding.4 == 0 ||
                                    self.tree.pointer_bounds(binding.4, self.desktop.screen).is_some())
                        {
                            self.pointer_grab = Some((win, mask, owner));
                            self.passive_active = true;
                            self.confine = confine;
                            self.freeze.begin(sync, top, event);
                        }
                    }
                    if kind < 4 {
                        if let Some(e) = self.xi.event(&self.tree, seq, now, target, kind, detail, root, state) {
                            send(fd, &e)?;
                        }
                    } else {
                        let at = match crossing::window_at(&self.tree, top, (x, y)) {
                            ROOT => top,
                            win => win,
                        };
                        let first = kind == 4 && self.pointer.2 & 0x1f00 == 0;
                        self.press = self.press.filter(|p| !first && p.alive(&self.tree));
                        let grab = self.pointer_grab.map(|g| g.2);
                        let route = self.xi.route(&self.tree, at, kind, mask, grab, self.press);
                        if self.xi.grabbed() || grab.is_some() {
                            self.press = None;
                        } else if first {
                            self.press = route;
                        }
                        if let Some(xi::Route::Xi(win, selected)) = route {
                            by_xi = true;
                            if let Some(e) = self.xi.event_on(&self.tree, seq, now, win, kind,
                                detail, root, state, Some((win, selected)))
                            {
                                send(fd, &e)?;
                            }
                        }
                    }
                }
                let mut key_grab = self.keyboard_grab;
                if kind < 4 {
                    self.state.key_event(detail, kind == 2);
                    if kind == 2 && key_grab.is_none() {
                        let focus = self.focus.map_or(top, |f| f.0);
                        key_grab = self.keys.activate(&self.tree, focus, detail, state);
                        if key_grab.is_some() {
                            self.keyboard_grab = key_grab;
                            self.activating_key = Some(detail);
                        }
                    } else if kind == 3 && self.activating_key == Some(detail) {
                        // Deliver the matching release through the grab before
                        // reverting to the focus for subsequent events.
                        self.keyboard_grab = None;
                        self.activating_key = None;
                    }
                    if let Some((xid, false)) = key_grab {
                        let (_, x, y) = self.tree.translate(top, xid, x, y)?;
                        input(fd, xid, kind, detail, root, (x, y), state);
                        continue;
                    }
                    if let Some((xid, _)) = self.focus {
                        if xid == 0 {
                            continue;
                        }
                        if xid > ROOT
                            && xid != top
                            && !self.views.contains_key(&xid)
                            && self
                                .tree
                                .get(xid)
                                .is_ok_and(|s| s.mapped && s.events & mask != 0)
                        {
                            input(fd, xid, kind, detail, root, (x, y), state);
                            continue;
                        }
                    }
                }
                // Route the final release through the grab, then restore
                // ordinary dispatch even when the event is filtered out.
                let grab_for_event = self.pointer_grab;
                if kind >= 4 {
                    let button = if detail > 0 && detail <= 5 {
                        1 << (7 + detail)
                    } else {
                        0
                    };
                    // A newly activated grab may move the logical
                    // pointer, but the triggering event keeps its origin.
                    let pos = if kind == 4 { self.confined(root) } else { root };
                    self.pointer = (
                        pos.0,
                        pos.1,
                        match kind {
                            4 => self.pointer.2 | button,
                            5 => self.pointer.2 & !button,
                            _ => self.pointer.2,
                        },
                    );
                    if kind == 5 && self.passive_active && self.pointer.2 == 0 {
                        self.passive_active = false;
                        self.confine = 0;
                        self.freeze = Default::default();
                        self.pointer_grab = None;
                        self.pointer_offset = (0, 0);
                    }
                    if self.pointer.2 & 0x1f00 == 0 {
                        self.press = None;
                    }
                    if by_xi {
                        continue;
                    }
                    if let Some((xid, selected, false)) = grab_for_event {
                        if selected as u32 & mask != 0 {
                            if let Ok((_, local_x, local_y)) = self.tree.translate(top, xid, x, y) {
                                input(fd, xid, kind, detail, root, (local_x, local_y), state);
                            }
                        }
                        continue;
                    }
                    let mut target = None;
                    let (mut current, mut cx, mut cy) = (top, x, y);
                    loop {
                        let child = self.tree.translate(current, current, cx, cy)?.0;
                        if child == 0 { break; }
                        let s = self.tree.get(child)?;
                        (current, cx, cy) = (child, cx - s.x, cy - s.y);
                        if s.events & mask != 0 {
                            target = Some((current, cx, cy));
                        }
                    }
                    if let Some((id, lx, ly)) = target {
                        input(fd, id, kind, detail, root, (lx, ly), state);
                        continue;
                    }
                }
                if main.events & mask != 0 {
                    input(fd, top, kind, detail, root, (x, y), state);
                } else {
                    // With owner_events set, fall back to the grab window if the
                    // client would not ordinarily receive this event.
                    let grab = if kind < 4 {
                        key_grab.map(|g| g.0)
                    } else {
                        grab_for_event
                            .filter(|g| g.1 as u32 & mask != 0)
                            .map(|g| g.0)
                    };
                    if let Some(xid) = grab {
                        if let Ok((_, x, y)) = self.tree.translate(top, xid, x, y) {
                            input(fd, xid, kind, detail, root, (x, y), state);
                        }
                    }
                }
            }
            queue.truncate(deferred);
        }
        self.tree.select_top(selected);
        Ok(())
    }

    fn close_view(&mut self, xid: u32) {
        if let Some(view) = self.views.remove(&xid) {
            view.set_pointer_lock(false);
            view.window.destroy();
            if let Some(&next) = self.views.keys().next_back() {
                self.tree.select_top(next);
            }
        }
    }

    fn confined(&self, pos: (i32, i32)) -> (i32, i32) {
        if self.confine != 0 {
            if let Some((l, t, r, b)) = self.tree.pointer_bounds(self.confine, self.desktop.screen) {
                return (pos.0.clamp(l, r), pos.1.clamp(t, b));
            }
        }
        pos
    }

    fn release_grabs(&mut self, xid: u32) {
        if xid == self.tree.top || self.pointer_grab.is_some_and(|g| g.0 == xid)
            || (self.confine != 0 && self.tree.belongs(self.confine, xid))
        {
            self.release_pointer();
        }
        if xid == self.tree.top || self.keyboard_grab.is_some_and(|g| g.0 == xid) {
            self.keyboard_grab = None;
        }
    }

    fn release_pointer(&mut self) {
        self.press = None;
        self.freeze = Default::default();
        self.passive_active = false;
        self.confine = 0;
        if let Some((xid, _, _)) = self.pointer_grab.take() {
            if let Some(view) = self.views.get(&xid) {
                view.set_pointer_lock(false);
            }
        }
        self.pointer_offset = (0, 0);
    }

    fn expose(&self, fd: u32, xid: u32) -> Result<()> {
        let s = self.tree.get(xid)?;
        if s.events & (1 << 15) != 0
            && protocol::map_state(&self.tree, xid) == 2
            && (self.views.keys().any(|&top| self.tree.belongs(xid, top))
                || self.embed.shown(self.tree.outermost(xid)))
        {
            let mut expose = packet(12);
            put32(&mut expose, 4, xid);
            put16(&mut expose, 12, s.w);
            put16(&mut expose, 14, s.h);
            send(fd, &expose)?;
        }
        Ok(())
    }
    fn newly_visible(&self, fd: u32, xid: u32) -> Result<()> {
        if let Some(event) =
            protocol::visibility_on_map(&self.tree, xid, SEQUENCE.load(Ordering::Relaxed))
        {
            send(fd, &event)?;
        }
        self.expose(fd, xid)
    }

    fn client_size(&self, xid: u32, size: (u32, u32)) -> (u32, u32) {
        if self.embed.parent(xid).is_some()
            || !self.tree.get(xid).is_ok_and(|s| s.parent == ROOT && !s.override_redirect)
        {
            return size;
        }
        let (_, _, w, h) = self.desktop.area;
        // Match compositor::desktop::window::title_bar_height in device pixels.
        let title = dpi::scale_size(28, self.desktop.scale);
        let fitted = self.state.fit_dialog(xid, size, (w, h), title);
        // A window that the user has made larger keeps its size.
        let kept = self.views.contains_key(&xid)
            && self.tree.get(xid).is_ok_and(|s| (s.w as u32, s.h as u32) == size);
        if fitted != size || kept || w == 0 || self.state.fullscreen(xid) || !self.state.resizable(xid) {
            return fitted;
        }
        self.state.limits(xid).within(size, (w, h.saturating_sub(title).max(1)))
    }

    fn configure_notify(&self, fd: u32, xid: u32) -> Result<()> {
        let s = self.tree.get(xid)?;
        if s.events & (1 << 17) != 0 {
            let mut event = packet(22);
            put32(&mut event, 4, xid);
            put32(&mut event, 8, xid);
            put16(&mut event, 16, s.x as u16);
            put16(&mut event, 18, s.y as u16);
            put16(&mut event, 20, s.w);
            put16(&mut event, 22, s.h);
            send(fd, &event)?;
        }
        let seq = SEQUENCE.load(Ordering::Relaxed);
        send(fd, &self.present_events.configure(seq, xid, s))
    }

    fn map(&mut self, fd: u32, xid: u32) -> Result<()> {
        if self.tree.roots.contains(&xid) {
            self.tree.select_top(xid);
        }
        let s = self.tree.get(xid)?;
        if s.mapped {
            return Ok(());
        }
        if s.parent == 0 {
            return Err("cannot map pixmap");
        }
        // GTK may publish its dialog type after CreateWindow. Negotiate
        // the drawable before opening the native view so GTK lays out the
        // controls at the new size instead of stretching or clipping pixels.
        let requested = (s.w as u32, s.h as u32);
        let (w, h) = self.client_size(xid, requested);
        if (w, h) != requested {
            self.tree.resize(xid, w, h)?;
            self.configure_notify(fd, xid)?;
        }
        self.tree.clear(xid, 0, 0, w as u16, h as u16)?;
        let s = self.tree.get_mut(xid)?;
        s.mapped = true;
        let activate = !s.override_redirect;
        if s.events & (1 << 17) != 0 {
            let mut event = packet(19);
            event[12] = s.override_redirect as u8;
            put32(&mut event, 4, xid);
            put32(&mut event, 8, xid);
            send(fd, &event)?;
        }
        self.dirty = true;
        if xid == self.tree.top && !self.tray.contains_key(&xid) && self.embed.parent(xid).is_none() {
            self.open()?;
            if activate {
                Self::set_focus(&self.tree, &mut self.focus, &self.xi, self.pointer, fd, xid, 1)?;
                // A client requests the initial state in the property before
                // it maps the window. Messages only change mapped windows.
                if let Some((atom, axes, updated)) = self.state.initial_maximized(xid) {
                    self.set_maximized(fd, xid, atom, axes, updated)?;
                }
            }
        }
        for child in self.tree.descendants(xid) {
            self.newly_visible(fd, child)?;
        }
        self.newly_visible(fd, xid)
    }
    fn visible(&self) -> bool {
        !self.views.is_empty()
            || self
                .tray
                .keys()
                .any(|id| self.tree.get(*id).is_ok_and(|s| s.mapped))
    }

    fn present(&mut self, artwork: Option<&[u32; 256]>) {
        if !self.dirty {
            return;
        }
        // Never postpone a lone partial update indefinitely. Subsequent
        // strips cannot move this deadline while the producer is active.
        if let Some(start) = self.image_start {
            if sys::uptime_ms().wrapping_sub(start) < 12 {
                return;
            }
            self.image_start = None;
        }
        let selected = self.tree.top;
        for (&xid, view) in &self.views {
            self.tree.select_top(xid);
            if let Some(pixels) = self.tree.compose(&mut self.pixels) {
                let Ok(surface) = self.tree.get(xid) else { continue };
                let size = (surface.w as u32, surface.h as u32);
                let target = view.display_size.get();
                if size == target {
                    view.canvas.copy_pixels_from(pixels);
                } else if protocol::downsample(pixels, size, &mut self.reduced, target) {
                    view.canvas.copy_pixels_from(&self.reduced);
                }
            }
        }
        for (&xid, item) in &mut self.tray {
            self.tree.select_top(xid);
            let Ok(s) = self.tree.get(xid) else { continue };
            if !s.mapped {
                continue;
            }
            if let Some(frame) = self.tree.compose(&mut self.pixels) {
                let pixels = protocol::tray::icon(frame, s.w as usize, s.h as usize, s.depth);
                let pixels = if pixels == [0xff000000; 256] {
                    let Some(&app) = artwork else { continue };
                    app
                } else {
                    pixels
                };
                if let Some(icon) = &item.native {
                    if pixels != item.pixels {
                        icon.set_pixels(&pixels);
                    }
                } else {
                    let icon = ui::TrayIcon::new(xid, &pixels);
                    let clicks = item.clicks.clone();
                    icon.on_click(move || clicks.set(clicks.get().saturating_add(1)));
                    let clicks = item.menu_clicks.clone();
                    icon.on_menu(move || clicks.set(clicks.get().saturating_add(1)));
                    item.native = Some(icon);
                }
                item.pixels = pixels;
            }
        }
        self.tree.select_top(selected);
        self.dirty = false;
    }

    fn pointer_window(&self) -> u32 {
        let (x, y, _) = self.pointer;
        let child = |win| self.tree.translate(ROOT, win, x, y).ok().map_or(0, |v| v.0);
        let top = child(ROOT);
        if top == 0 {
            return ROOT;
        }
        match child(top) {
            0 => top,
            xid => xid,
        }
    }

    fn wm_message(&mut self, fd: u32, b: &[u8]) -> Result<bool> {
        if id(b, 4) != ROOT || b[12] != 33 || b[13] != 32 {
            return Ok(false);
        }
        let xid = id(b, 16);
        let Some(view) = self.views.get_mut(&xid) else { return Ok(false) };
        let s = self.tree.get(xid)?;
        if s.override_redirect {
            return Ok(false);
        }
        let message = Some(id(b, 20));
        if message == self.state.atom(b"_NET_WM_MOVERESIZE") {
            match id(b, 32) {
                8 if self.pointer.2 & 0x1f00 != 0 => {
                    view.drag_anchor.set(Some((coord(b, 24) - s.x, coord(b, 28) - s.y)));
                }
                11 => view.drag_anchor.set(None),
                _ => {}
            }
            return Ok(true);
        }
        if message != self.state.atom(b"_NET_WM_STATE") {
            return Ok(false);
        }
        let Some((atom, axes, updated)) = self.state.change_wm_state(xid, id(b, 24), [id(b, 28), id(b, 32)])
        else { return Ok(false) };
        if axes[2] != view.windowed.is_some() {
            if axes[2] {
                // Slide shows and players have their own use for Escape.
                view.window.enter_fullscreen_with_escape();
            } else {
                view.window.exit_fullscreen();
            }
            return Ok(true);
        }
        if axes[2] {
            return Ok(true);
        }
        self.set_maximized(fd, xid, atom, axes, updated)?;
        Ok(true)
    }

    /// Fill the work area on the selected axes and restore the others.
    fn set_maximized(
        &mut self, fd: u32, xid: u32, atom: u32, axes: [bool; 3], updated: Vec<u8>,
    ) -> Result<()> {
        if axes[0] == axes[1] && self.state.resizable(xid) && self.views.contains_key(&xid) {
            // The desktop does it, so its green button knows the state too.
            // `maximized_by_user` tells the program when it has happened.
            return self.ask_to_maximize(xid, axes[0]);
        }
        let Some(view) = self.views.get_mut(&xid) else { return Ok(()) };
        let s = self.tree.get(xid)?;
        let (left, top, width, height) = self.desktop.area;
        let (cx, cy) = view.canvas.get_abs_position();
        let dx = dpi::edge(cx, self.desktop.scale).max(0) as u32;
        let dy = dpi::edge(cy, self.desktop.scale).max(0) as u32;
        // The compositor draws its title bar inside the same work area.
        let title = view.title();
        let area = [((left + dx) as i32, width.saturating_sub(dx)),
                    ((top + dy + title) as i32, height.saturating_sub(dy + title))];
        let mut geometry = [(s.x, s.w as u32), (s.y, s.h as u32)];
        let mut restore = view.restore;
        let events = s.events;
        let old_size = (s.w as u32, s.h as u32);
        for i in 0..2 {
            if axes[i] {
                // A window that never had a usable size gets one to return to.
                let (at, size) = geometry[i];
                restore[i].get_or_insert(if size < 64 {
                    (area[i].0 + area[i].1 as i32 / 8, area[i].1 * 3 / 4)
                } else {
                    (at, size)
                });
                geometry[i] = area[i];
            } else if let Some(old) = restore[i].take() {
                geometry[i] = old;
            }
        }
        let [(x, w), (y, h)] = geometry;
        if old_size != (w, h) && self.tree.resize(xid, w, h).is_err() {
            return Ok(());
        }
        view.restore = restore;
        self.state.publish_state(xid, atom, updated);
        if events & (1 << 22) != 0 {
            let mut event = packet(28);
            put32(&mut event, 4, xid);
            put32(&mut event, 8, atom);
            put32(&mut event, 12, sys::uptime_ms());
            send(fd, &event)?;
        }
        view.move_client(x, y, self.desktop.scale);
        let s = self.tree.get_mut(xid)?;
        (s.x, s.y) = (x, y);
        self.resize_window(xid, w, h)?;
        self.configure_notify(fd, xid)?;
        self.expose(fd, xid)
    }

    /// Window events may target another X11 connection. Deliver the event
    /// there, but report a failed request on its originating connection.
    fn window_event(&mut self, fd: u32, b: &[u8], recipient: u32, seq: u16) -> Result<()> {
        let error = |code, value| {
            send(
                fd,
                &protocol::error(SEQUENCE.load(Ordering::Relaxed), code, b[0], value),
            )
        };
        match b[0] {
            10 if b.len() == 8 => {
                let xid = id(b, 4);
                let events = match protocol::unmap(
                    &mut self.tree,
                    &mut self.focus,
                    xid,
                    self.root_events,
                    seq,
                ) {
                    Ok(Some(events)) => events,
                    Ok(None) => return Ok(()),
                    Err(code) => return error(code, xid),
                };
                self.release_grabs(xid);
                self.xi.release_hidden(&self.tree);
                self.close_view(xid);
                if let Some(item) = self.tray.get_mut(&xid) {
                    item.native = None;
                    item.clicks.set(0);
                    item.menu_clicks.set(0);
                    item.menu.close();
                }
                self.dirty = true;
                for event in events {
                    send(recipient, &event)?;
                }
            }
            25 if b.len() == 44 => {
                if self.wm_message(recipient, b)? {
                    return Ok(());
                }
                if let Some(request) = self.state.tray_request(b) {
                    use protocol::tray::Request;
                    match request {
                        Request::Dock(xid) => {
                            if !self.tree.roots.contains(&xid) {
                                return error(3, xid);
                            }
                            if !self.tray.contains_key(&xid) && self.tray.len() >= 8 {
                                return error(11, xid);
                            }
                            self.close_view(xid);
                            self.tray.entry(xid).or_insert_with(|| TrayItem {
                                native: None,
                                pixels: [0; 256],
                                clicks: Rc::new(Cell::new(0)),
                                menu_clicks: Default::default(),
                                menu: Default::default(),
                                balloon: Default::default(),
                            });
                            let edge = dpi::scale_size(16, self.desktop.scale);
                            self.tree.resize(xid, edge, edge)?;
                            // A docked client is not a normal window at the X root
                            // origin. GTK would treat the initial pointer as a hover.
                            let icon = self.tree.get_mut(xid)?;
                            icon.x = self.desktop.screen.0.saturating_sub(edge as u32) as i32;
                            icon.y = 0;
                            let mut event = self.state.embedded(xid, sys::uptime_ms());
                            put16(&mut event, 2, seq);
                            send(fd, &event)?;
                            self.configure_notify(fd, xid)?;
                            if self.tree.get(xid)?.mapped {
                                self.expose(fd, xid)?;
                            } else {
                                self.map(fd, xid)?;
                            }
                            self.dirty = true;
                        }
                        Request::Begin(xid, len, timeout, serial) => {
                            if let Some(item) = self.tray.get_mut(&xid) {
                                item.balloon.begin(len, timeout, serial);
                            }
                        }
                        Request::Menu(xid) => {
                            if let (Some(item), Some(rows)) = (self.tray.get_mut(&xid), self.state.tray_menu(xid)) {
                                item.menu.show(rows);
                            }
                        }
                        Request::Cancel(xid, serial) => {
                            if let Some(item) = self.tray.get_mut(&xid) {
                                item.balloon.cancel(serial);
                            }
                        }
                        Request::Data(xid, data) => {
                            if let Some(item) = self.tray.get_mut(&xid) {
                                if let Some((msg, timeout)) = item.balloon.append(data) {
                                    let title = self
                                        .state
                                        .title(xid)
                                        .and_then(|b| core::str::from_utf8(b).ok())
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or("Linux");
                                    ui::show_notification(
                                        title,
                                        msg,
                                        item.native.as_ref().map(|_| &item.pixels),
                                        timeout,
                                    );
                                }
                            }
                        }
                    }
                    return Ok(());
                }
                let target = match id(b, 4) {
                    0 => self.pointer_window(),
                    // This display's root XID also denotes InputFocus. WM
                    // substructure messages explicitly target the root.
                    ROOT if id(b, 8) & ((1 << 19) | (1 << 20)) == 0 => {
                        self.focus.map_or(ROOT, |f| f.0)
                    }
                    xid => xid,
                };
                let outcome = protocol::send_event(b, target, seq, |xid| {
                    if xid == ROOT {
                        return Some((0, self.root_events, 0));
                    }
                    let s = self.tree.get(xid).ok()?;
                    let blocked = self.do_not_propagate.get(&xid).copied().unwrap_or(0);
                    (s.parent != 0).then_some((s.parent, s.events, blocked))
                });
                match outcome {
                    Ok(Some(event)) => send(recipient, &event)?,
                    Ok(None) => {}
                    Err((code, value)) => return error(code, value),
                }
            }
            _ => return error(16, 0), // BadLength
        }
        Ok(())
    }

    /// The requester owns the GC and the reply stream. An auxiliary
    /// process may target a drawable on the launch's main X connection.
    fn presented(&mut self, fd: u32, (events, changed): (Vec<u8>, bool)) -> Result<()> {
        self.dirty |= changed;
        send(fd, &events)
    }

    /// Show the pictures whose time has come.
    fn present_due(&mut self, fd: u32) -> Result<()> {
        let result = self.present_events.due(
            SEQUENCE.load(Ordering::Relaxed), &mut self.tree, &self.shared, sys::uptime_ms(),
        );
        self.presented(fd, result)
    }

    /// Buffers of a graphics card take part in ordinary drawing: fetch what
    /// the card has drawn before a request, and give it the result.
    fn request(
        &mut self,
        fd: u32,
        b: &[u8],
        requester: Option<&Display>,
        owner: (u32, u16),
        peers: (&mut [Connection], &mut [Connection]),
    ) -> Result<()> {
        let mut used = [0; 2];
        if matches!(b[0], 62..=77) && b.len() >= 12 {
            used[0] = id(b, 4);
            if b[0] < 64 {
                used[1] = id(b, 8);
            }
        }
        for xid in used {
            self.shared.pull(xid, &mut self.tree);
        }
        self.execute(fd, b, requester, owner, peers)?;
        self.count_picture(b);
        if b[0] != 73 {
            // Of two drawables, only the second is written to.
            self.shared.push(if b[0] < 64 { used[1] } else { used[0] }, &self.tree);
        }
        Ok(())
    }

    fn execute(
        &mut self,
        fd: u32,
        b: &[u8],
        requester: Option<&Display>,
        owner: (u32, u16),
        peers: (&mut [Connection], &mut [Connection]),
    ) -> Result<()> {
        if option_env!("LXE_X11_TRACE").is_some() && b[0] != 16 {
            anyos_std::println!(
                "lxe X11 request op={} detail={} bytes={}",
                b[0],
                b[1],
                b.len()
            );
        }
        // Window-manager discovery can race a disappearing selection owner.
        // Return a protocol error that the client's X error trap can catch.
        if b.len() >= 8
            && matches!(
                b[0],
                2 | 3 | 4 | 8 | 9 | 10 | 12 | 14 | 15 | 18..=21 | 38 | 64..=72 | 74..=77 | 83
            )
        {
            let xid = id(b, 4);
            if xid != ROOT && self.tree.get(xid).is_err() {
                let code = if matches!(b[0], 14 | 64..=72 | 74..=77) {
                    9
                } else {
                    3
                };
                return send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), code, b[0], xid),
                );
            }
        }
        let cmap = match b[0] {
            1 if b.len() >= 32 => value(id(b, 28), &b[32..], 1 << 13)?,
            2 if b.len() >= 12 => value(id(b, 8), &b[12..], 1 << 13)?,
            _ => None,
        };
        // A renderer and the UI connection can share a TrueColor map.
        // Look up its immutable visual without copying the resource or
        // transferring ownership to the window's connection.
        let visual = if let Some(xid) = cmap.filter(|&xid| xid != 0) {
            let Some(visual) = self.state.colormap_visual(xid).or_else(|| {
                let base = xid & !protocol::RESOURCE_MASK;
                peers.0.iter().chain(peers.1.iter())
                    .find(|c| c.ready && c.base == base)
                    .and_then(|c| c.display.state.colormap_visual(xid))
            }) else {
                return send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 12, b[0], xid),
                );
            };
            Some(visual)
        } else {
            None
        };
        if matches!(b[0], 1 | 2) && id(b, 4) != ROOT {
            let depth = match b[0] {
                1 if b.len() >= 32 => self.tree.window_depth(b),
                2 if b.len() >= 12 => self.tree.get(id(b, 4)).ok().map(|s| s.depth),
                _ => None,
            };
            let matches_parent = match depth {
                Some(depth) => self.tree.parent_relative_matches(b, depth)?,
                None => false,
            };
            if !matches_parent || visual.is_some() && depth.map(protocol::visual) != visual {
                return send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 8, b[0], id(b, 4)),
                );
            }
        }
        match b[0] {
            1 if b.len() >= 32 => {
                self.tree.create(b)?;
                if let Some(mask) = value(id(b, 28), &b[32..], 1 << 12)? {
                    self.do_not_propagate.insert(id(b, 4), mask);
                }
            }
            53 if b.len() == 16 && matches!(b[1], 1 | 24 | 32) => {
                if let Err(message) = self.tree.create(b) {
                    if option_env!("LXE_X11_TRACE").is_some() {
                        anyos_std::println!(
                            "lxe gui: {} pixmap={} w={} h={} count={}",
                            message,
                            id(b, 4),
                            word(b, 12),
                            word(b, 14),
                            self.tree.surfaces.len()
                        );
                    }
                    let code = if word(b, 12) == 0 || word(b, 14) == 0 {
                        2
                    } else if self.tree.get(id(b, 4)).is_ok() {
                        14
                    } else {
                        11
                    };
                    send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), code, 53, id(b, 4)),
                    )?;
                }
            }
            53 if b.len() == 16 => {
                // A client may probe additional depths with its own X error
                // handler. BadValue is recoverable on this same connection.
                send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 2, b[0], b[1] as u32),
                )?;
            }
            54 if b.len() == 8 => {
                let pixmap = id(b, 4);
                if self.tree.get(pixmap).is_ok_and(|s| s.parent == 0) {
                    let result = self.present_events.release(
                        SEQUENCE.load(Ordering::Relaxed), pixmap, &mut self.tree, &self.shared, sys::uptime_ms(),
                    );
                    self.tree.remove(pixmap);
                    self.shared.forget(pixmap);
                    self.presented(fd, result)?;
                } else {
                    send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), 4, b[0], pixmap),
                    )?;
                }
            }
            2 if b.len() >= 12 && id(b, 4) == ROOT => {
                if let Some(events) = value(id(b, 8), &b[12..], 1 << 11)? {
                    self.root_events = events;
                }
            }
            2 if b.len() >= 12 => {
                self.tree.attributes(id(b, 4), id(b, 8), &b[12..])?;
                if let Some(mask) = value(id(b, 8), &b[12..], 1 << 12)? {
                    self.do_not_propagate.insert(id(b, 4), mask);
                }
            }
            3 if b.len() == 8 => {
                let mut out = protocol::reply(SEQUENCE.load(Ordering::Relaxed), 12);
                put32(&mut out, 8, VISUAL);
                put16(&mut out, 12, 1);
                out[15] = 1;
                put32(&mut out, 16, u32::MAX);
                out[26] = 2;
                let mut cmap = protocol::DEFAULT_COLORMAP;
                if id(b, 4) == ROOT {
                    put32(&mut out, 32, self.root_events);
                    put32(&mut out, 36, self.root_events);
                } else {
                    let s = self.tree.get(id(b, 4))?;
                    put32(&mut out, 8, protocol::visual(s.depth));
                    cmap = s.colormap;
                    out[26] = protocol::map_state(&self.tree, id(b, 4));
                    out[27] = s.override_redirect as u8;
                    put32(&mut out, 32, s.events);
                    put32(&mut out, 36, if requester.is_none() { s.events } else { 0 });
                    if let Some(&mask) = self.do_not_propagate.get(&id(b, 4)) {
                        put16(&mut out, 40, mask as u16);
                    }
                }
                out[25] = (self.state.installed_colormap() == cmap) as u8;
                put32(&mut out, 28, cmap);
                send(fd, &out)?;
            }
            14 if b.len() == 8 => {
                let mut out = packet(1);
                out[1] = 24;
                put32(&mut out, 8, ROOT);
                let (w, h) = if id(b, 4) == ROOT {
                    let (w, h) = self.desktop.screen;
                    (w as u16, h as u16)
                } else {
                    let s = self.tree.get(id(b, 4))?;
                    out[1] = s.depth;
                    put16(&mut out, 12, s.x as u16);
                    put16(&mut out, 14, s.y as u16);
                    (s.w, s.h)
                };
                put16(&mut out, 16, w);
                put16(&mut out, 18, h);
                send(fd, &out)?;
            }
            15 if b.len() == 8 => {
                let win = id(b, 4);
                let children = self.tree.children(win);
                let mut out = protocol::reply(SEQUENCE.load(Ordering::Relaxed), children.len() * 4);
                put32(&mut out, 8, ROOT);
                if win != ROOT {
                    put32(&mut out, 12, self.embed.parent(win).unwrap_or(self.tree.get(win)?.parent));
                }
                put16(&mut out, 16, children.len() as u16);
                for (i, &id) in children.iter().enumerate() {
                    put32(&mut out, 32 + 4 * i, id);
                }
                send(fd, &out)?;
            }
            4 if b.len() == 8 => {
                let xid = id(b, 4);
                if xid == ROOT || xid == protocol::WM_WINDOW { return Ok(()); }
                // Resolve grabs before removal changes tree.top and drops children.
                if self.tree.get(xid).is_ok_and(|s| s.parent != 0) {
                    self.release_grabs(xid);
                    if self.pointer_grab.is_some_and(|g| self.tree.belongs(g.0, xid)) {
                        self.release_pointer();
                    }
                    if self.keyboard_grab.is_some_and(|g| self.tree.belongs(g.0, xid)) {
                        self.keyboard_grab = None;
                    }
                }
                let notifications = match protocol::destroy(
                    &mut self.tree, &mut self.focus, xid, self.root_events, owner.1,
                ) {
                    Ok(events) => events,
                    Err(code) => return send(fd, &protocol::error(
                        SEQUENCE.load(Ordering::Relaxed), code, 4, xid)),
                };
                self.close_view(xid);
                self.tray.remove(&xid);
                for event in notifications {
                    send(owner.0, &event)?;
                }
                let tree = &self.tree;
                let valid = |win| win == ROOT || tree.surfaces.contains_key(&win);
                self.state.retire_properties(valid);
                self.buttons.retire(valid);
                self.xi.retire(valid);
                self.cursor_visible.retain(|win, _| valid(*win));
                self.keys.retire(valid);
                self.selection_events.retire(valid);
                self.randr.retire(valid);
                self.present_events.retire(&self.tree);
                self.do_not_propagate
                    .retain(|id, _| self.tree.surfaces.contains_key(id));
                self.dirty = true;
            }
            7 => {
                let xid = if b.len() == 16 { id(b, 4) } else { 0 };
                let mapped = self.tree.get(xid).is_ok_and(|s| s.mapped);
                let seq = SEQUENCE.load(Ordering::Relaxed);
                if mapped {
                    let mut request = [10, 0, 2, 0, 0, 0, 0, 0];
                    put32(&mut request, 4, xid);
                    self.window_event(fd, &request, fd, seq)?;
                }
                match protocol::reparent(&mut self.tree, b, self.root_events, seq) {
                    Ok(events) => for event in events { send(fd, &event)?; },
                    Err((code, value)) => send(fd, &protocol::error(seq, code, 7, value))?,
                }
                if mapped {
                    self.map(fd, xid)?;
                }
            }
            8 if b.len() == 8 => self.map(fd, id(b, 4))?,
            10 | 25 => self.window_event(fd, b, fd, SEQUENCE.load(Ordering::Relaxed))?,
            9 if b.len() == 8 => {
                for child in self.tree.children(id(b, 4)).to_vec() {
                    self.map(fd, child)?;
                }
            }
            12 if b.len() >= 12 => {
                let xid = id(b, 4);
                let s = self.tree.get(xid)?;
                let mask = word(b, 8) as u32;
                if self.desktop_sizes(xid, mask) {
                    return self.configure_notify(fd, xid);
                }
                let x = value(mask, &b[12..], 1)?.map_or(s.x, |v| v as i16 as i32);
                let y = value(mask, &b[12..], 2)?.map_or(s.y, |v| v as i16 as i32);
                let w = value(mask, &b[12..], 4)?.unwrap_or(s.w as u32);
                let h = value(mask, &b[12..], 8)?.unwrap_or(s.h as u32);
                let requested = (w, h);
                let (w, h) = self.client_size(xid, requested);
                let resized = (w, h) != (s.w as u32, s.h as u32);
                let position = (x, y);
                let (x, y) = if self.views.contains_key(&xid) && !s.override_redirect
                    && !self.state.fullscreen(xid)
                    && !(self.state.borderless(xid) && (w, h) == self.desktop.screen)
                {
                    let (cw, ch) = self.display_size(xid, w, h);
                    let title = self.views[&xid].title();
                    let (left, top, aw, ah) = self.desktop.area;
                    protocol::work_position(position, (cw, ch), self.desktop.screen,
                        (left, top + title, aw, ah.saturating_sub(title)))
                } else {
                    position
                };
                let moved = (x, y) != (s.x, s.y);
                if resized {
                    if self.tree.resize(xid, w, h).is_err() {
                        return send(
                            fd,
                            &protocol::error(SEQUENCE.load(Ordering::Relaxed), 2, 12, xid),
                        );
                    }
                    self.resize_window(xid, w, h)?;
                }
                let s = self.tree.get_mut(xid)?;
                s.x = x;
                s.y = y;
                if moved {
                    if let Some(view) = self.views.get(&xid) {
                        view.move_client(x, y, self.desktop.scale);
                    }
                }
                if resized || moved || requested != (w, h) || position != (x, y) {
                    self.configure_notify(fd, xid)?;
                }
                if resized {
                    self.expose(fd, xid)?;
                }
                self.dirty = true;
            }
            78 if b.len() == 16
                && id(b, 8) != ROOT
                && !self.tree.get(id(b, 8)).is_ok_and(|s| s.parent != 0) =>
            {
                send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 3, 78, id(b, 8)),
                )?;
            }
            93 if b.len() == 32 => {
                self.state.create_cursor(id(b, 4), self.tree.get(id(b, 12)).ok())?;
            }
            46..=48 if b.len() < 8 || (b[0] == 46 && b.len() != 8) => {
                send(fd, &protocol::error(SEQUENCE.load(Ordering::Relaxed), 16, b[0], 0))?;
            }
            47 | 48 => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let font = id(b, 4);
                if self.gc.contains_key(&font) || self.state.text_fonts.contains_key(&font) {
                    send(fd, &protocol::fonts::query(&mut self.state, seq, b))?;
                } else {
                    send(fd, &protocol::error(seq, 7, b[0], font))?;
                }
            }
            16..=21 | 44..=46 | 49..=50 | 78..=85 | 88 | 91..=92 | 94..=97 | 101..=108 | 112 | 115 | 119 => {
                if let Some(reply) = self.state.handle(SEQUENCE.load(Ordering::Relaxed), b)? {
                    send(fd, &reply)?;
                    if reply.first() == Some(&0) {
                        return Ok(()); // A rejected change has no PropertyNotify.
                    }
                } else if b[0] == 79 && id(b, 4) != protocol::DEFAULT_COLORMAP {
                    let xid = id(b, 4);
                    self.tree.retire_colormaps(|map| map == xid);
                    for peer in peers.0.iter_mut().chain(peers.1.iter_mut()) {
                        peer.display.tree.retire_colormaps(|map| map == xid);
                    }
                }
                if matches!(b[0], 18 | 19) {
                    let win = id(b, 4);
                    let events = if win == ROOT {
                        self.root_events
                    } else {
                        self.tree.get(win)?.events
                    };
                    if events & (1 << 22) != 0 {
                        let mut event = packet(28);
                        put32(&mut event, 4, win);
                        put32(&mut event, 8, id(b, 8));
                        put32(&mut event, 12, sys::uptime_ms());
                        event[16] = b[0] - 18;
                        put16(&mut event, 2, owner.1);
                        send(owner.0, &event)?;
                    }
                }
                if b[0] == 18 {
                    let xid = id(b, 4);
                    if self.views.contains_key(&xid)
                        && self.state.atom(b"_NET_WM_ICON") == Some(id(b, 8))
                        && !self.tree.get(xid)?.override_redirect
                    {
                        self.publish_icon(xid);
                    }
                }
                // GetProperty with delete set can also retire the current title.
                if (matches!(b[0], 18 | 19) || (b[0] == 20 && b[1] != 0))
                    && b.len() >= 12 && self.state.title_property(id(b, 8))
                {
                    let xid = id(b, 4);
                    if let Some(view) = self.views.get(&xid) {
                        view.window.set_title(&self.state.caption(xid, &self.application));
                    }
                }
            }
            26 | 31 if b.len() == if b[0] == 26 { 24 } else { 16 } => {
                let target = id(b, 4);
                let mut reply = packet(1);
                if target != ROOT && protocol::map_state(&self.tree, target) != 2 {
                    reply[1] = 3; // GrabNotViewable
                } else if b[0] == 26 {
                    // Lock only a confined, explicitly invisible pointer.
                    // Ordinary menus and drag grabs keep the desktop cursor.
                    self.release_pointer();
                    if id(b, 12) == target && self.state.cursor_hidden(id(b, 16)) {
                        if let Some(view) = self.views.get(&target) {
                            view.set_pointer_lock(true);
                        }
                    }
                    self.pointer_grab = Some((target, word(b, 8), b[1] != 0));
                } else {
                    self.activating_key = None;
                    self.keyboard_grab = Some((target, b[1] != 0));
                }
                send(fd, &reply)?;
            }
            27 if b.len() == 8 => self.release_pointer(),
            28 | 29 | 33 | 34 => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                if b.len() >= 8 {
                    let win = id(b, 4);
                    if win != ROOT && !self.tree.get(win).is_ok_and(|s| s.parent != 0) {
                        return send(fd, &protocol::error(seq, 3, b[0], win));
                    }
                }
                if b[0] == 28 && b.len() == 24 {
                    let target = id(b, 12);
                    if target > ROOT && !self.tree.get(target).is_ok_and(|s| s.parent != 0) {
                        return send(fd, &protocol::error(seq, 3, 28, target));
                    }
                }
                let result = if b[0] >= 33 { self.keys.request(b) } else { self.buttons.request(b) };
                if let Err((code, value)) = result {
                    return send(fd, &protocol::error(seq, code, b[0], value));
                }
            }
            30 if b.len() == 16 => {
                if let Some((_, mask, _)) = &mut self.pointer_grab {
                    *mask = word(b, 12);
                }
            }
            32 if b.len() == 8 => self.keyboard_grab = None,
            35 if b.len() == 8 => {
                if b[1] > 7 {
                    return send(fd, &protocol::error(SEQUENCE.load(Ordering::Relaxed), 2, 35, b[1] as u32));
                }
                if let Some((top, event)) = self.freeze.allow(b[1]) {
                    let grab = self.pointer_grab.take();
                    self.release_pointer();
                    if let (Some((win, _, _)), Some(view)) = (grab, self.views.get(&top)) {
                        if event.0 == 4 {
                            self.replay = Some((top, win));
                            if (1..=5).contains(&event.1) { self.pointer.2 &= !(1 << (7 + event.1)); }
                        }
                        view.inputs.borrow_mut().insert(0, event);
                    }
                }
            }
            // GrabServer/UngrabServer are exclusive by construction. No
            // other connection can mutate this client's window tree.
            36 | 37 if b.len() == 4 => {}
            38 if b.len() == 8 => {
                let (root_x, root_y, mask) = self.pointer;
                let (child, x, y) = self.tree.translate(ROOT, id(b, 4), root_x, root_y)?;
                let mut out = packet(1);
                out[1] = 1;
                put32(&mut out, 8, ROOT);
                put32(&mut out, 12, child);
                for (i, v) in [root_x, root_y, x, y].into_iter().enumerate() {
                    put16(&mut out, 16 + 2 * i, v as u16);
                }
                put16(&mut out, 24, mask);
                send(fd, &out)?;
            }
            41 | xi::OPCODE if b[0] == 41 || b[1] == 41 => {
                let xi_warp = b[0] == xi::OPCODE;
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let fail = |code, value| {
                    let mut e = protocol::error(seq, code, b[0], value);
                    if xi_warp {
                        put16(&mut e, 8, 41);
                    }
                    send(fd, &e)
                };
                if b.len() != if xi_warp { 36 } else { 24 } {
                    return fail(16, 0);
                }
                if xi_warp && !matches!(word(b, 32), 2 | 4) {
                    return fail(xi::ERR, word(b, 32) as u32);
                }
                let (old_x, old_y, buttons) = self.pointer;
                let (x, y) = match self
                    .tree
                    .warp_pointer(b, (old_x, old_y), self.desktop.screen)
                {
                    Err(win) => return fail(3, win),
                    Ok(None) => return Ok(()),
                    Ok(Some(pos)) if pos == (old_x, old_y) => return Ok(()),
                    Ok(Some(pos)) => self.confined(pos),
                };
                if self.pointer_grab.is_some_and(|(xid, _, _)| {
                    !self.views.get(&xid).is_some_and(|view| view.locked.get())
                }) {
                    self.pointer_offset.0 += x - old_x;
                    self.pointer_offset.1 += y - old_y;
                }
                self.pointer = (x, y, buttons);
                let (top, _, _) = self.tree.translate(ROOT, ROOT, x, y)?;
                // A synthetic warp produces cooked motion, not raw physical motion.
                if let Some(event) = self.xi.event(
                    &self.tree, seq, sys::uptime_ms(), if top == 0 { ROOT } else { top },
                    6, 0, (x, y), buttons | self.state.modifiers(),
                ) {
                    send(fd, &event)?;
                }
                let motion = (1 << 6)
                    | if buttons != 0 {
                        buttons as u32 | (1 << 13)
                    } else {
                        0
                    };
                let target = match self.pointer_grab {
                    Some((win, events, false)) if events as u32 & motion != 0 => win,
                    Some((_, _, false)) => return Ok(()),
                    _ if self.tree.get(top).is_ok_and(|s| s.events & motion != 0) => top,
                    Some((win, events, _)) if events as u32 & motion != 0 => win,
                    _ => return Ok(()),
                };
                let (_, local_x, local_y) = self.tree.translate(ROOT, target, x, y)?;
                input(fd, target, 6, 0, (x, y), (local_x, local_y), buttons);
            }
            117 if b.len() == 4 => {
                // Three physical buttons and vertical wheel directions.
                let mut out = protocol::reply(SEQUENCE.load(Ordering::Relaxed), 5);
                out[1] = 5;
                out[32..37].copy_from_slice(&[1, 2, 3, 4, 5]);
                send(fd, &out)?;
            }
            42 if b.len() == 12 => {
                let target = id(b, 4);
                let error = if b[1] > 2 {
                    2
                } else if target > ROOT && self.tree.get(target).is_err() {
                    3
                } else if target > ROOT && protocol::map_state(&self.tree, target) != 2 {
                    8
                } else {
                    0
                };
                if error != 0 {
                    return send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), error, 42, target),
                    );
                }
                Self::set_focus(&self.tree, &mut self.focus, &self.xi, self.pointer, fd, target, b[1])?;
            }
            43 => {
                let mut reply = packet(1);
                let (focus, revert) = self.focus.unwrap_or((ROOT, 0));
                reply[1] = revert;
                put32(&mut reply, 8, focus);
                send(fd, &reply)?;
            }
            98 | 99 => send(fd, &protocol::query_extension(SEQUENCE.load(Ordering::Relaxed), b, self.local))?,
            xi::GE if b.len() == 8 && b[1] == 0 => {
                let mut out = packet(1);
                put16(&mut out, 8, 1);
                send(fd, &out)?;
            }
            xi::OPCODE if b[1] == 42 && b.len() == 16 => {
                let (win, cursor, device) = (id(b, 4), id(b, 8), word(b, 12));
                let invalid = if win != ROOT && !self.tree.get(win).is_ok_and(|s| s.parent != 0) {
                    Some((3, win))
                } else if device != 2 && device != 4 {
                    Some((xi::ERR, device as u32))
                } else if cursor != 0 && self.state.cursor_visibility(cursor).is_none() {
                    Some((6, cursor))
                } else {
                    None
                };
                if let Some((code, value)) = invalid {
                    let mut e = protocol::error(SEQUENCE.load(Ordering::Relaxed), code, xi::OPCODE, value);
                    put16(&mut e, 8, 42);
                    return send(fd, &e);
                }
                if let Some(visible) = self.state.cursor_visibility(cursor) {
                    self.cursor_visible.insert(win, visible);
                } else {
                    self.cursor_visible.remove(&win);
                }
                // Visible cursors use the native pointer. Invisible cursors
                // hide it without switching to relative input.
                for (&top, view) in &self.views {
                    if !view.locked.get() && (win == ROOT || top == win) {
                        let visible = self.cursor_visible.get(&top)
                            .or_else(|| self.cursor_visible.get(&ROOT)).copied().unwrap_or(true);
                        if visible {
                            view.window.set_cursor_visible(true);
                        } else {
                            view.window.use_software_cursor();
                        }
                    }
                }
            }
            xi::OPCODE => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let result = self.xi.request(seq, b, &self.tree, self.pointer, self.state.modifiers(), self.focus.map_or(ROOT, |f| f.0));
                if let Some(out) = result {
                    send(fd, &out)?;
                }
            }
            protocol::xkb::OPCODE => {
                if let Some(out) = self.state.xkb_request(SEQUENCE.load(Ordering::Relaxed), b) {
                    send(fd, &out)?;
                }
            }
            keyring::OPCODE => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                send(fd, &keyring::answer(seq, b, &self.program, &mut libkeyring::System))?;
            }
            links::OPCODE => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                send(fd, &links::answer(seq, b, super::open_page))?;
            }
            protocol::XINERAMA => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let valid = b.len() >= 8 && (id(b, 4) == ROOT || self.tree.get(id(b, 4)).is_ok());
                send(fd, &protocol::xinerama(seq, b, valid, self.desktop.screen))?;
            }
            protocol::randr::OPCODE => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let valid = b.len() >= 8 && (id(b, 4) == ROOT || self.tree.get(id(b, 4)).is_ok());
                send(fd, &self.randr.request(seq, b, valid))?;
            }
            protocol::XFIXES if b[1] == 2 => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let valid = b.len() >= 8 && (id(b, 4) == ROOT || self.tree.get(id(b, 4)).is_ok());
                send(fd, &self.selection_events.select(seq, b, valid))?;
            }
            protocol::XFIXES if matches!(b[1], 23 | 24) => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                send(fd, &self.state.cursor_name(seq, b))?;
            }
            shape::OPCODE => self.reshape(fd, b)?,
            protocol::XFIXES if b[1] == 21 && b.len() == 20 => self.reshape(fd, b)?,
            protocol::XFIXES => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                send(fd, &self.regions.request(seq, b, self.base))?;
            }
            shared::DRI3 if self.local => {
                let (out, descriptor) = self.shared.dri3(
                    SEQUENCE.load(Ordering::Relaxed), b, self.base, &mut self.tree, &mut self.descriptors,
                );
                let sent = transport::send(fd, &out, descriptor);
                if let Some(descriptor) = descriptor {
                    fs::close(descriptor);
                }
                return sent.then_some(()).ok_or(DISPLAY_CLOSED);
            }
            shared::SYNC if self.local => {
                send(fd, &self.shared.sync(SEQUENCE.load(Ordering::Relaxed), b, self.base))?;
                // A fence may be what a picture waits for.
                self.present_due(fd)?;
            }
            protocol::PRESENT if self.local => {
                let result = self.present_events.local(
                    SEQUENCE.load(Ordering::Relaxed), b, self.base, &mut self.tree, &self.shared, sys::uptime_ms(),
                );
                self.presented(fd, result)?;
            }
            protocol::PRESENT => {
                let (events, copied) = self.present_events.request(
                    SEQUENCE.load(Ordering::Relaxed), b, self.base, &mut self.tree,
                    sys::uptime_ms() as u64 * 1000,
                );
                self.dirty |= copied;
                send(fd, &events)?;
            }
            glx::OPCODE => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                let out = if indirect::handles(b[1]) && self.renderer.is_some() {
                    let ctx = self.renderer.as_mut().unwrap();
                    ctx.request(seq, b, &self.glx, &mut self.tree, &mut self.dirty)
                } else {
                    let out = self.glx.handle(seq, self.base, b, &mut self.tree, || {
                        self.renderer = indirect::Renderer::open(software::open);
                        self.renderer.is_some()
                    });
                    if self.glx.indirect.is_none() {
                        self.renderer = None;
                    }
                    out
                };
                if let Some(reply) = out {
                    send(fd, &reply)?;
                }
            }
            // A rejected CreateGC may already have dependent requests in flight.
            56..=60 if b.len() >= 8 && !self.gc.contains_key(&id(b, 4)) => {
                return send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 13, b[0], id(b, 4)),
                );
            }
            56 if b.len() >= 12 => {
                if let Some(gc) = self.gc.get_mut(&id(b, 4)) {
                    if let Err((code, bad)) = gc.change(id(b, 8), &b[12..]) {
                        return send(fd, &protocol::error(SEQUENCE.load(Ordering::Relaxed), code, 56, bad));
                    }
                }
            }
            57 if b.len() == 16 => {
                let (src, dst) = (id(b, 4), id(b, 8));
                if src != dst {
                    let Some(mut gc) = self.gc.remove(&dst) else {
                        return send(fd, &protocol::error(SEQUENCE.load(Ordering::Relaxed), 13, 57, dst));
                    };
                    gc.copy_from(self.gc.get(&src).ok_or("missing source GC")?, id(b, 12));
                    self.gc.insert(dst, gc);
                }
            }
            58 => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                if b.len() < 12 {
                    return send(fd, &protocol::error(seq, 16, 58, 0));
                }
                let gc = self.gc.get_mut(&id(b, 4)).ok_or("missing graphics context")?;
                if let Err(code) = gc.set_dashes(b) {
                    return send(fd, &protocol::error(seq, code, 58, 0));
                }
            }
            59 if b.len() >= 12 => {
                let gc = self.gc.get_mut(&id(b, 4)).ok_or("missing graphics context")?;
                gc.set_clip(b)?;
            }
            62..=63 if b.len() == if b[0] == 62 { 28 } else { 32 } => {
                for off in [4, 8] {
                    if self.tree.get(id(b, off)).is_err() {
                        return send(
                            fd,
                            &protocol::error(SEQUENCE.load(Ordering::Relaxed), 9, b[0], id(b, off)),
                        );
                    }
                }
                if b[0] == 62 && self.tree.get(id(b, 4))?.depth != self.tree.get(id(b, 8))?.depth {
                    return send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), 8, b[0], id(b, 8)),
                    );
                }
                if b[0] == 63
                    && (!id(b, 28).is_power_of_two()
                        || id(b, 28).trailing_zeros() >= self.tree.get(id(b, 4))?.depth as u32)
                {
                    return send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), 2, b[0], id(b, 28)),
                    );
                }
                let Some(gc) = self.gc.get(&id(b, 12)) else {
                    return send(
                        fd,
                        &protocol::error(SEQUENCE.load(Ordering::Relaxed), 13, b[0], id(b, 12)),
                    );
                };
                self.tree.copy_area(b, gc)?;
                self.dirty |= self.tree.get(id(b, 8))?.mapped;
                if gc.exposures {
                    let mut event = packet(14); // NoExpose
                    put32(&mut event, 4, id(b, 8));
                    event[10] = b[0];
                    send(fd, &event)?;
                }
            }
            60 if b.len() >= 8 => {
                self.gc.remove(&id(b, 4));
            }
            61 if b.len() == 16 => {
                let xid = id(b, 4);
                let (x, y) = (coord(b, 8), coord(b, 10));
                let w = if word(b, 12) == 0 {
                    u16::MAX
                } else {
                    word(b, 12)
                };
                let h = if word(b, 14) == 0 {
                    u16::MAX
                } else {
                    word(b, 14)
                };
                self.tree.clear(xid, x, y, w, h)?;
                self.dirty |= self.tree.get(xid)?.mapped;
                if b[1] != 0 {
                    self.expose(fd, id(b, 4))?;
                }
            }
            64..=72
                if b.len() >= 12 && !requester.unwrap_or(self).gc.contains_key(&id(b, 8)) =>
            {
                return send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 13, b[0], id(b, 8)),
                );
            }
            64..=69 | 71 if b.len() >= 12 => {
                let gc = requester
                    .map_or(&self.gc, |other| &other.gc)
                    .get(&id(b, 8))
                    .ok_or("missing graphics context")?;
                requester.map_or(&self.tree, |other| &other.tree).load_pattern(gc);
                let dest = self.tree.get_mut(id(b, 4))?;
                if b[0] == 66 && (b.len() - 12) % 8 == 0 {
                    for seg in b[12..].chunks_exact(8) {
                        dest.segment(seg, gc);
                    }
                } else {
                    dest.geometry(b, gc)?;
                }
                self.dirty |= dest.mapped;
            }
            73 if b.len() >= 8 && id(b, 4) == ROOT => {
                let mut picture = Vec::new();
                record::image(
                    fd, SEQUENCE.load(Ordering::Relaxed), b, self.desktop.screen, &self.program, &mut picture,
                );
                send(fd, &picture)?;
            }
            73 => self.tree.get_image(
                SEQUENCE.load(Ordering::Relaxed),
                b,
                &mut self.pixels,
                |part| send(fd, part),
            )?,
            72 if b.len() >= 24 => {
                let gc = requester.map_or(&self.gc, |other| &other.gc).get(&id(b, 8)).ok_or("missing graphics context")?;
                let s = self.tree.get_mut(id(b, 4))?;
                s.put_image(b, gc)?;
                if s.mapped {
                    if protocol::image_strip(b, s.w, s.h) {
                        self.image_start.get_or_insert_with(sys::uptime_ms);
                    } else {
                        self.image_start = None;
                    }
                }
                self.dirty |= s.mapped;
            }
            70 if b.len() >= 12 => {
                let gc = requester.map_or(&self.gc, |other| &other.gc).get(&id(b, 8)).ok_or("missing graphics context")?;
                requester.map_or(&self.tree, |other| &other.tree).load_pattern(gc);
                let s = self.tree.get_mut(id(b, 4))?;
                for rect in b[12..].chunks_exact(8) {
                    gc.fill(s, rect);
                }
                self.dirty |= s.mapped;
            }
            74..=77 => {
                let seq = SEQUENCE.load(Ordering::Relaxed);
                if b.len() < 16 {
                    return send(fd, &protocol::error(seq, 16, b[0], 0));
                }
                let context = id(b, 8);
                let gc = requester.map_or(&self.gc, |other| &other.gc);
                let Some(gc) = gc.get(&context) else {
                    return send(fd, &protocol::error(seq, 13, b[0], context));
                };
                let fonts = &requester.map_or(&self.state, |other| &other.state).text_fonts;
                let Ok(dest) = self.tree.get_mut(id(b, 4)) else {
                    return send(fd, &protocol::error(seq, 9, b[0], id(b, 4)));
                };
                let result = gc.text(dest, b, |font| fonts.contains_key(&font), |ch, cell| {
                    let mut bytes = [0u8; 4];
                    anyos_std::ui::window::font_render_buf(
                        0, 13, cell, 8, 16, 0, 0, 0xffff_ffff, ch.encode_utf8(&mut bytes),
                    );
                });
                if let Err((code, value)) = result {
                    return send(fd, &protocol::error(seq, code, b[0], value));
                }
                self.dirty |= dest.mapped;
            }
            127 => {}
            op => {
                anyos_std::println!("lxe gui: unsupported X11 request {}", op);
                // Send BadRequest for unimplemented core requests. A
                // feature probe must not close the whole display connection.
                send(
                    fd,
                    &protocol::error(SEQUENCE.load(Ordering::Relaxed), 1, op, 0),
                )?;
            }
        }
        Ok(())
    }
}

/// Independent resource and event queues per connection. A toolkit may
/// block in its second connection while its main connection is idle.
/// Consume at most one buffer per iteration per client to avoid starvation.
struct Connection {
    socket: Option<Socket>,
    base: u32,
    display: Display,
    ready: bool,
    big_requests: bool,
    queue: Vec<u8>,
    queued: usize,
    /// The last picture out of shared memory, as a request.
    picture: Vec<u8>,
    sequence: u16,
    started: u32,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // A helper may disconnect with mapped windows, including when a
        // process exits without sending DestroyWindow or XCloseDisplay.
        for view in self.display.views.values() {
            view.set_pointer_lock(false);
            view.window.destroy();
        }
    }
}

/// A request for shared memory. The result is the event that follows after
/// the picture, which is in `picture`, or None if nothing is left to do.
fn shared_memory(
    fd: u32,
    seq: u16,
    b: &[u8],
    own: &mut Display,
    before: &mut [Connection],
    after: &mut [Connection],
    picture: &mut Vec<u8>,
) -> Result<Option<Option<[u8; 32]>>> {
    if !matches!(b[1], shm::PUT | shm::GET) {
        let base = own.base;
        let out = own.segments.request(seq, b, base, |id, read_only| transport::segment(fd, id, read_only));
        return if out.is_empty() { Ok(None) } else { send(fd, &out).map(|_| None) };
    }
    // Drawables and segments may belong to another connection.
    let base_of = |at| if b.len() >= at + 4 { id(b, at) & !protocol::RESOURCE_MASK } else { 0 };
    let segment_at = if b[1] == shm::PUT { 32 } else { 24 };
    let (surface, memory) = (base_of(4), base_of(segment_at));
    let mut displays: Vec<&mut Display> = Vec::with_capacity(1 + before.len() + after.len());
    displays.push(own);
    displays.extend(before.iter_mut().chain(after.iter_mut()).filter(|c| c.ready).map(|c| &mut c.display));
    let find = |displays: &[&mut Display]| displays.iter().position(|d| d.base == memory);
    let segment = find(&displays).and_then(|i| displays[i].segments.get(id(b, segment_at)));
    let owner = displays.iter().position(|d| d.base == surface);
    let root = b[1] == shm::GET && b.len() >= 8 && id(b, 4) == ROOT;
    let depth = if root { Some(24) } else {
        owner.and_then(|i| displays[i].tree.get(id(b, 4)).ok()).map(|s| s.depth)
    };
    if b[1] == shm::PUT {
        return match shm::put(seq, b, segment, depth, picture) {
            Ok(event) => Ok(Some(event)),
            Err(error) => send(fd, &error).map(|_| None),
        };
    }
    let core = match shm::get(seq, b, segment, depth) {
        Ok(core) => core,
        Err(error) => return send(fd, &error).map(|_| None),
    };
    if root {
        let d = &mut *displays[0];
        record::image(fd, seq, &core, d.desktop.screen, &d.program, picture);
    } else {
        let d = &mut *displays[owner.ok_or("missing drawable")?];
        d.shared.pull(id(b, 4), &mut d.tree);
        picture.clear();
        d.tree.get_image(seq, &core, &mut d.pixels, |part| {
            picture.extend_from_slice(part);
            Ok(())
        })?;
    }
    let segment = find(&displays).and_then(|i| displays[i].segments.get(id(b, segment_at)));
    send(fd, &shm::got(b, segment.ok_or("missing segment")?, picture)).map(|_| None)
}

impl Connection {
    fn with(socket: Option<Socket>, local: bool, base: u32) -> Self {
        Self {
            socket,
            base,
            display: Display {
                base,
                local,
                tree: Drawables::managed(),
                ..Display::default()
            },
            ready: false,
            big_requests: false,
            queue: Vec::new(),
            queued: 0,
            picture: Vec::new(),
            sequence: 0,
            started: sys::uptime_ms(),
        }
    }

    /// A participant inside of this server.
    fn unseen(base: u32, window: u32) -> Self {
        let mut connection = Self::with(None, false, base);
        connection.ready = true;
        connection.display.tree = Drawables::unlisted(window);
        connection
    }

    fn deliver_selection(&self, event: &protocol::SelectionEvent) {
        if self.base == clipboard::BASE {
            if let protocol::SelectionEvent::Core(clipboard::BASE, packet) = event {
                self.display.notice(*packet);
            }
            return;
        }
        if let Some(socket) = self.socket.as_ref().filter(|_| self.ready) {
            // A disappearing listener must not disconnect the requesting client.
            // Its socket is retired by the regular server poll.
            let _ = self.display.deliver_selection(socket.0, self.sequence, event);
        }
    }

    fn pump(
        &mut self,
        available: usize,
        before: &mut [Connection],
        after: &mut [Connection],
        selections: &mut protocol::Selections,
    ) -> Result<()> {
        let fd = self.socket.as_ref().ok_or("disconnected X11 client")?.0;
        let queue = &mut self.queue;
        SEQUENCE.store(self.sequence, Ordering::Relaxed);
        // Receive straight into the incomplete X11 frame. Keep the initialized
        // high-water mark to avoid copying or clearing each image strip.
        let n = available.min(65536);
        let end = self.queued + n;
        if queue.len() < end {
            queue.resize(end, 0);
        }
        let got = transport::receive(fd, &mut queue[self.queued..end], &mut self.display.descriptors);
        if got == 0 || got > n {
            return Err("X11 read failed");
        }
        self.queued += got;
        let mut used = 0;
        loop {
            let b = &mut queue[used..self.queued];
            let (size, offset) = if !self.ready {
                if b.len() < 12 {
                    break;
                }
                if b[0] != b'l' || word(b, 2) != 11 {
                    return Err("expected little-endian X11");
                }
                let padded = |i| (word(b, i) as usize + 3) & !3;
                (12 + padded(6) + padded(8), 0)
            } else {
                let Some(frame) = protocol::request_frame(b, self.big_requests)? else {
                    break;
                };
                frame
            };
            if b.len() < size {
                break;
            }
            if !self.ready {
                self.display.update_desktop(fd, Desktop::read())?;
                setup(fd, self.base, self.display.desktop)?;
                self.ready = true;
            } else {
                let mut request = &b[offset..size];
                let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                let mut completion = None;
                if request[0] == shm::OPCODE {
                    // A picture goes on like one that came over the connection.
                    let next = shared_memory(fd, sequence, request, &mut self.display, before, after, &mut self.picture)?;
                    let Some(event) = next else {
                        used += size;
                        continue;
                    };
                    completion = event;
                    request = &self.picture;
                }
                let mut events = Vec::new();
                let mut borrowed = [None, None];
                for (slot, xid) in borrowed.iter_mut().zip(protocol::contexts(request)) {
                    let base = xid & !protocol::RESOURCE_MASK;
                    if base != self.base {
                        let peer = before.iter_mut().chain(after.iter_mut()).find(|c| c.ready && c.base == base);
                        if let Some(gc) = peer.and_then(|c| c.display.gc.remove(&xid)) {
                            self.display.gc.insert(xid, gc);
                            *slot = Some(xid);
                        }
                    }
                }
                if clipboard::is_for_bridge(request) && before.iter_mut().chain(after.iter_mut())
                    .find(|c| c.base == clipboard::BASE)
                    .is_some_and(|c| clipboard::request(&mut c.display, self.base, request))
                {
                    // Done.
                } else if matches!(request[0], 22..=24) {
                    let to_bridge = request[0] == 24 && request.len() == 24
                        && selections.owner(id(request, 8)).is_some_and(|o| o.0 == clipboard::BASE);
                    let valid = |win| {
                        let base = win & !protocol::RESOURCE_MASK;
                        // The toolkit may own a helper window on this connection.
                        if to_bridge && base != self.base { return false; }
                        let is_window = |d: &Display| {
                            d.base == base && d.tree.get(win).is_ok_and(|s| s.parent != 0)
                        };
                        win == ROOT || is_window(&self.display)
                            || before.iter().chain(after.iter()).any(|c| c.ready && is_window(&c.display))
                    };
                    events = selections.request(
                        self.base, &self.display.state, sys::uptime_ms(), request, valid,
                    );
                } else if request[0] == protocol::BIG_REQUESTS {
                    if request.len() == 4 && request[1] == 0 {
                        self.big_requests = true;
                        let mut reply = protocol::reply(sequence, 0);
                        put32(&mut reply, 8, protocol::MAX_REQUEST_WORDS);
                        send(fd, &reply)?;
                    } else {
                        let code = if request[1] == 0 { 16 } else { 1 };
                        send(fd, &protocol::error(sequence, code, request[0], 0))?;
                    }
                } else if request[0] == 40 {
                    let reply = protocol::translate_coordinates(
                        sequence,
                        request,
                        &self.display.tree,
                        |owner| {
                            if owner == self.base {
                                return Some(&self.display.tree);
                            }
                            before
                                .iter()
                                .chain(after.iter())
                                .find(|c| c.ready && c.base == owner)
                                .map(|c| &c.display.tree)
                        },
                    );
                    send(fd, &reply)?;
                } else if !protocol::valid_allocation(request, self.base) {
                    send(
                        fd,
                        &protocol::error(sequence, 14, request[0], id(request, 4)),
                    )?;
                } else if request[0] == 113 && request.len() == 8 && id(request, 4) == 0 {
                    // KillClient(AllTemporary) only removes disconnected
                    // RetainTemporary resources in this private X display.
                    for peer in before.iter_mut().chain(after.iter_mut()) {
                        if peer.socket.is_none() && peer.display.state.close_down == 2 {
                            peer.ready = false;
                        }
                    }
                } else if request[0] == 55 {
                    // The GC belongs to the requester. Electron creates it
                    // against a window owned by a different display connection.
                    let xid = id(request, 4);
                    let gc = self.display.tree.create_gc_for(sequence, request, |base|
                        before.iter().chain(after.iter())
                            .find(|c| c.ready && c.base == base)
                            .map(|c| &c.display.tree));
                    match gc {
                        Err(error) => send(fd, &error)?,
                        Ok(_) if self.display.gc.contains_key(&xid) =>
                            send(fd, &protocol::error(sequence, 14, 55, xid))?,
                        Ok(_) if self.display.gc.len() >= 1024 =>
                            send(fd, &protocol::error(sequence, 11, 55, 0))?,
                        Ok(gc) => { self.display.gc.insert(xid, gc); }
                    }
                } else if embed::request(fd, sequence, request, &mut self.display, before, after)? {
                    // Done.
                } else if let Some(owner) =
                    protocol::drawable_owner(request).filter(|&base| base != self.base)
                {
                    if let Some(peer) = before
                        .iter_mut()
                        .chain(after.iter_mut())
                        .find(|c| c.ready && c.base == owner)
                    {
                        let recipient = peer.socket.as_ref().map_or(u32::MAX, |s| s.0);
                        if matches!(request[0], 10 | 25) {
                            peer.display.window_event(fd, request, recipient, peer.sequence)?;
                        } else {
                            peer.display.request(
                                fd,
                                request,
                                Some(&self.display),
                                (recipient, peer.sequence),
                                (&mut [], &mut []),
                            )?;
                        }
                    } else {
                        let code = if matches!(request[0], 14 | 64..=77) {
                            9
                        } else {
                            3
                        };
                        send(
                            fd,
                            &protocol::error(sequence, code, request[0], id(request, 4)),
                        )?;
                    }
                } else {
                    self.display.request(fd, request, None, (fd, sequence), (&mut *before, &mut *after))?;
                    if request[0] == 4 {
                        embed::settle(fd, sequence, &mut self.display, before, after);
                        events = selections.retire(1, |_, win| {
                            win & !protocol::RESOURCE_MASK == self.base
                                && !self.display.tree.surfaces.contains_key(&win)
                        });
                    }
                }
                for xid in borrowed.into_iter().flatten() {
                    // FreeGC may just have removed it.
                    let Some(gc) = self.display.gc.remove(&xid) else { continue };
                    let base = xid & !protocol::RESOURCE_MASK;
                    if let Some(peer) = before.iter_mut().chain(after.iter_mut()).find(|c| c.base == base) {
                        peer.display.gc.insert(xid, gc);
                    }
                }
                if let Some(event) = completion {
                    send(fd, &event)?;
                }
                for event in events {
                    self.display.deliver_selection(fd, sequence, &event)?;
                    for peer in before.iter().chain(after.iter()) {
                        peer.deliver_selection(&event);
                    }
                }
            }
            used += size;
        }
        if used != 0 {
            queue.copy_within(used..self.queued, 0);
            self.queued -= used;
        }
        self.sequence = SEQUENCE.load(Ordering::Relaxed);
        Ok(())
    }
}

// A toolkit can hold several displays open while launching more clients.
// Keep room for other TCP users and reject overload during setup instead
// of leaving an accepted client blocked forever waiting for a reply.
const MAX_X11_CLIENTS: usize = 32;

fn refuse_connection(fd: u32) {
    // SetupFailed in the little-endian X11 format used by LXE.
    let mut reply = [0u8; 32];
    let message = b"Too many X11 connections";
    reply[1] = message.len() as u8;
    put16(&mut reply, 2, 11);
    put16(&mut reply, 6, 6);
    reply[8..].copy_from_slice(message);
    let _ = send(fd, &reply);
}

fn sockets(clients: &[Connection]) -> Vec<u32> {
    clients.iter().filter_map(|c| c.socket.as_ref()).map(|s| s.0).collect()
}

pub(super) fn serve(
    listener: Socket,
    direct: bool,
    mut mesa: Option<crate::virpipe::Server>,
    child: &mut super::Client,
    application: &str,
    program: &str,
) -> Result<()> {
    let mut clients: Vec<Connection> = Vec::new();
    let mut selections = protocol::Selections::default();
    let mut next = 1u32;
    let mut idle_ms = 5;
    let mut buf = alloc::vec![0u8; 65536];
    let mut tray_artwork: Option<Rc<[u32; 256]>> = None;
    let mut last_frame = sys::uptime_ms();
    let mut mesa_retries = 0u8;
    let mut last_traffic = last_frame;
    let mut last_desktop = last_frame;
    let mut background = background::Background::default();
    let mut clipboard = clipboard::Bridge::default();
    loop {
        if clients.iter().all(|c| c.base == clipboard::BASE) && !clients.is_empty() {
            clients.clear();
            selections = protocol::Selections::default();
            clipboard = clipboard::Bridge::default();
        }
        // A console installer can run for minutes before XOpenDisplay.
        // Splash screens and toolkit probes may disconnect during updates.
        // Keep polling Mesa in both cases, even with no X11 connections.
        if clients.iter().all(|c| c.socket.is_none()) {
            if child.exited() {
                return Ok(());
            }
            next = 1;
        }
        if let Some(socket) = listener.accept_local() {
            if clients.iter().filter(|c| c.base != clipboard::BASE).count() >= MAX_X11_CLIENTS {
                refuse_connection(socket.0);
            } else {
                while clients.iter().any(|c| c.base == (next << 21)) {
                    next = (next - 1) % 126 + 2;
                }
                idle_ms = 5;
                let mut connection = Connection::with(Some(socket), direct, next << 21);
                connection.display.application = String::from(application);
                connection.display.program = String::from(program);
                if let Some(first) = clients.first() {
                    connection.display.state.share_atoms(&first.display.state);
                }
                clients.push(connection);
                next = (next - 1) % 126 + 2;
            }
        }
        let now = sys::uptime_ms();
        // Share one geometry query across X11 connections. Do not query
        // display configuration on the image and event hot paths.
        let desktop = (!clients.is_empty() && now.wrapping_sub(last_desktop) >= 250).then(|| {
            last_desktop = now;
            Desktop::read()
        });
        let mut pending = match mesa.as_mut() {
            Some(server) => server.poll(&mut buf)?,
            None => false,
        };
        // Virpipe alternates short synchronous requests with replies.
        // Let Mesa run and retry briefly before paying a full timer tick.
        // Only actual GPU traffic rearms the budget. Idle windows sleep.
        if pending {
            mesa_retries = 24;
        }
        let mut index = 0;
        while index < clients.len() {
            let (before, remaining) = clients.split_at_mut(index);
            let (client, after) = remaining.split_first_mut().unwrap();
            let Some(socket) = client.socket.as_ref() else {
                if client.ready {
                    index += 1;
                } else {
                    for peer in before.iter_mut().chain(after.iter_mut()) {
                        peer.display.tree.retire_colormaps(|map| {
                            map & !protocol::RESOURCE_MASK == client.base
                        });
                    }
                    clients.remove(index);
                }
                continue;
            };
            let fd = socket.0;
            let available = transport::available(fd);
            let gone = available >= u32::MAX - 1;
            // Destroying the last window does not end an X11 session.
            // A launcher can still use this connection for its main UI.
            // Bound incomplete handshakes independently of the time the
            // application takes to map its first window.
            let timeout = !client.ready && now.wrapping_sub(client.started) > 60_000;
            let result = if gone {
                Err("X11 connection lost")
            } else if timeout {
                Err("X11 handshake timed out")
            } else if available > 0 {
                pending = true;
                client.pump(available as usize, before, after, &mut selections)
            } else {
                Ok(())
            };
            let result = result.and_then(|()| {
                if client.display.present_events.waits() {
                    // Keep polling often enough to be in time.
                    last_traffic = now;
                    SEQUENCE.store(client.sequence, Ordering::Relaxed);
                    client.display.present_due(fd)?;
                }
                if let Some(desktop) = desktop.filter(|_| client.ready) {
                    SEQUENCE.store(client.sequence, Ordering::Relaxed);
                    client.display.update_desktop(fd, desktop)?;
                }
                Ok(())
            });
            if let Err(message) = result {
                for event in selections.retire(2, |owner, win| {
                    owner == client.base || win & !protocol::RESOURCE_MASK == client.base
                }) {
                    for peer in before.iter().chain(after.iter()) {
                        peer.deliver_selection(&event);
                    }
                }
                if option_env!("LXE_X11_TRACE").is_some() {
                    anyos_std::println!("lxe gui: connection {} closed ({})", index, message);
                }
                // Do not turn another client's valid connection into a
                // timed-out splash display. The transport owns its lifetime.
                if before.iter().all(|c| c.socket.is_none()) && !timeout && !(gone && client.queued == 0)
                    && !(client.ready && peer_closed_during_send(fd, message))
                {
                    return Err(message);
                }
                // Keep retained resources addressable by other X connections,
                // bounded by the same client limit and the launcher lifetime.
                // Release the transport and receive buffer immediately.
                if client.ready && client.display.state.close_down != 0 {
                    client.socket = None;
                    client.queue = Vec::new();
                    index += 1;
                    continue;
                }
                // Drop references before the resource base can be reused.
                for peer in before.iter_mut().chain(after.iter_mut()) {
                    peer.display.tree.retire_colormaps(|map| {
                        map & !protocol::RESOURCE_MASK == client.base
                    });
                }
                clients.remove(index);
                if clients.is_empty() {
                    selections = protocol::Selections::default();
                    break;
                }
                continue;
            }
            index += 1;
        }
        embed::tend(&mut clients);
        clipboard.step(now, &mut clients, &mut selections);
        background.check(now, &clients, child, application);
        let visible = clients.iter().any(|c| c.display.visible());
        if visible && (!pending || now.wrapping_sub(last_frame) >= 16) {
            // The toolkit may use a separate X connection for its tray.
            let artwork = clients.iter().find_map(|c| c.display.tray_artwork.clone());
            let changed = artwork.as_ref().map(Rc::as_ptr) != tray_artwork.as_ref().map(Rc::as_ptr);
            tray_artwork = artwork;
            embed::show(&mut clients);
            for client in &mut clients {
                if changed && !client.display.tray.is_empty() {
                    client.display.dirty = true;
                }
                client.display.present(tray_artwork.as_deref());
            }
            if !ui::run_once() {
                return Ok(());
            }
            background.observe(now, &clients);
            clipboard.observe(now, &mut clients, &mut selections);
            for client in &mut clients {
                let Some(socket) = client.socket.as_ref() else {
                    for view in client.display.views.values() {
                        view.inputs.borrow_mut().clear();
                    }
                    continue;
                };
                let fd = socket.0;
                if client.display.visible() {
                    SEQUENCE.store(client.sequence, Ordering::Relaxed);
                    if let Err(message) = client.display.send_events(fd) {
                        // Retire the disconnected client on the next poll,
                        // including its selection owners and colormaps.
                        if !peer_closed_during_send(fd, message) {
                            return Err(message);
                        }
                    }
                }
            }
            last_frame = now;
        }
        if pending {
            last_traffic = now;
            idle_ms = 5;
        } else if clients.is_empty() {
            process::sleep(idle_ms);
            idle_ms = (idle_ms * 2).min(100);
        } else if mesa_retries > 0 {
            mesa_retries -= 1;
            process::yield_cpu();
        } else if now.wrapping_sub(last_traffic) < 32 {
            // Mesa and GTK alternate synchronous queries and X11 writes.
            // Avoid an entire idle interval between messages of a hot frame.
            // Input and pictures that wait for their time need the interval.
            transport::wait(&sockets(&clients), 1);
        } else {
            // Windowless launchers can keep a display connection open.
            // Back off after the last frame, keeping trays responsive.
            if visible {
                transport::wait(&sockets(&clients), 8);
            } else {
                transport::wait(&sockets(&clients), idle_ms);
                idle_ms = (idle_ms * 2).min(32);
            }
        }
    }
}
