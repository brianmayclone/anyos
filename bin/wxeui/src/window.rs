extern crate alloc;
use alloc::rc::Rc;
use anyos_std::{ipc, news};
use core::cell::{Cell, RefCell};
use core::sync::atomic::Ordering;
use libanyui_client::{self as ui, dpi, Widget};
use libwxeui::*;

#[path = "caption.rs"]

// anyUI numbers its buttons 1 to 3. Win32 uses VK codes and MK flags.
fn virtual_button(button: u32) -> u32 {
    if button == 3 { 4 } else { button }
}
fn button_flag(button: u32) -> u32 {
    if button == 3 { 0x10 } else { button }
}

/// Tell the compositor whether this window follows a containing window.
fn embed(inside: bool) {
    ipc::evt_chan_emit(ui::get_compositor_channel(),
        &[0x1046, anyos_std::process::getpid(), inside as u32, 0, 0]);
}

/// Tell the compositor which window this one stays above, and whether it
/// leaves the input to its own dialogs.
fn relate((owner, disabled): (u32, bool)) {
    ipc::evt_chan_emit(ui::get_compositor_channel(),
        &[0x1048, anyos_std::process::getpid(), owner, disabled as u32, 0]);
}

const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WS_DISABLED: u32 = 0x0800_0000;

/// What the styles of a window mean for its native frame.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    borderless: bool,
    /// WIN_FLAG_* bits for missing abilities.
    traits: u32,
}

impl Shape {
    fn of(style: u32, extended: u32) -> Self {
        let mut traits = 0;
        if style & WS_THICKFRAME == 0 { traits |= ui::WIN_FLAG_NOT_RESIZABLE; }
        if style & WS_MAXIMIZEBOX == 0 { traits |= ui::WIN_FLAG_NO_MAXIMIZE; }
        if style & 0x20000 == 0 { traits |= ui::WIN_FLAG_NO_MINIMIZE; }
        let borderless = borderless_window(style, extended);
        if borderless { traits |= ui::WIN_FLAG_ALPHA_HIT_TEST; }
        if extended & WS_EX_NOACTIVATE != 0 { traits |= ui::WIN_FLAG_NO_FOCUS_ON_CLICK; }
        Self { borderless, traits }
    }
}

// Child controls and the window share modifier state and key translation.
pub(crate) type KeySender = Rc<dyn Fn(&ui::KeyEvent, bool, u32)>;

fn key_sender(surface: &'static Surface) -> KeySender {
    let altgr_down = Cell::new(false);
    Rc::new(move |k: &ui::KeyEvent, down: bool, target: u32| {
        surface.keys.update(0x10, k.shift());
        // Windows knows AltGr as Ctrl and Alt together. With Alt alone the
        // character would be a shortcut.
        let (ctrl, alt) = (k.ctrl() || k.altgr(), k.alt() || k.altgr());
        surface.keys.update(0x11, ctrl);
        surface.keys.update(0x12, alt);
        let Some(vk) = crate::keys::virtual_key(k, anyos_std::kbd::get_layout()) else { return };
        // The key AltGr itself is the left Ctrl and the right Alt.
        const VK_RMENU: u32 = 0xa5;
        let mut vk = vk;
        if vk == 0x12 && (k.altgr() || (!down && altgr_down.get())) {
            vk = VK_RMENU;
            altgr_down.set(down);
            if down {
                surface.push_to(target, WM_KEYDOWN, 0x11 | (8 << 16), 0);
            } else {
                surface.push_to(target, WM_KEYUP, 0x11, 0xc0000001);
            }
        }
        surface.keys.update(vk, down);
        // Preserve the translated character until TranslateMessage. The
        // kernel publishes the normal Win32 repeat count in MSG.lParam.
        let ch = match vk {
            8 | 9 | 13 | 27 => vk,
            // A Ctrl-letter chord produces a control code, never the literal
            // shortcut letter. Preserve translated AltGr text (Ctrl+Alt).
            0x41..=0x5a if ctrl && !alt => vk - 0x40,
            _ => k.char_code,
        };
        // Preserve Shift, Control and Alt on the event itself. Looking up
        // current state after a delayed dequeue loses short key chords.
        let flags = (k.shift() as u32) << 2 | (ctrl as u32) << 3 | (alt as u32) << 4;
        if down {
            surface.push_to(target, WM_KEYDOWN, vk | (flags << 16), ch);
        } else {
            surface.push_to(target, WM_KEYUP, vk | (flags << 16), 0xc0000001);
        }
    })
}

pub fn run(args: &str) {
    let mut fields = args.splitn(4, ' ');
    let mut number = || fields.next()?.parse::<u32>().ok();
    let (Some(shm), Some(width), Some(height)) = (number(), number(), number()) else {
        return;
    };
    let Some(initial) = window_capacity(width, height) else { return };
    let capacity = ipc::shm_size(shm) as usize;
    if capacity < initial {
        return;
    }
    if !ui::init() {
        return;
    }
    news::with_input();
    let addr = ipc::shm_map(shm) as usize;
    if addr == 0 || addr == u32::MAX as usize {
        return;
    }
    // The WXE owner publishes exactly one complete frame at a time.
    let surface = unsafe { &*(addr as *const Surface) };
    // Let the owner negotiate a custom caption before native creation.
    // Older clients and synchronous commands must still be able to start.
    for _ in 0..100 {
        if surface.client_frame.load(Ordering::Acquire) != 1
            || surface.command.op.load(Ordering::Acquire) != 0 {
            break;
        }
        anyos_std::process::sleep(1);
    }
    let frame = surface.client_frame.compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire)
        .err().unwrap_or(0);
    let (width, height) = if frame != 0 {
        let (w, h) = (frame & 0xffff, frame >> 16);
        if !surface_size(w, h).is_some_and(|n| n <= capacity) { return; }
        (w, h)
    } else { (width, height) };
    surface.frame_protocol.store(1, Ordering::Release);
    crate::palette::publish(&surface.palette);
    let scale = surface.coordinate_scale.load(Ordering::Acquire).clamp(100, 300);
    let lw = dpi::logical_size(width, scale).max(1);
    let lh = dpi::logical_size(height, scale).max(1);
    let title = fields.next().unwrap_or("Windows");
    // Publish the fallback before the compositor announces the new window.
    // A bootstrap window can close before the next Dock refresh.
    let base = surface.control_base.load(Ordering::Acquire);
    let key_event = key_sender(surface);
    let controls = Rc::new(RefCell::new(crate::controls::Controls::new(
        shm, title, scale, base.max(0x10000), key_event.clone(),
    )));
    let style = surface.window_style.load(Ordering::Acquire);
    let ex_style = surface.window_ex_style.load(Ordering::Acquire);
    let mut flags = Shape::of(style, ex_style).traits & !ui::WIN_FLAG_ALPHA_HIT_TEST;
    if frame != 0 {
        flags |= ui::WIN_FLAG_BORDERLESS;
        if surface.caption_height.load(Ordering::Acquire) != 0 {
            flags |= 0x10000; // WIN_FLAG_CLIENT_CAPTION
        }
    } else if borderless_window(style, surface.window_ex_style.load(Ordering::Acquire)) {
        flags |= ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_ALPHA_HIT_TEST;
    }
    // Inside a window of another process there is no frame, task entry or
    // activation of its own. The compositor follows the containing window.
    let mut embedded = surface.embedded.load(Ordering::Acquire) != 0;
    if embedded {
        flags |= ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_ACTIVATE;
    }
    let background = surface.background.load(Ordering::Acquire) != 0;
    let task_for = move |style| !background && surface.embedded.load(Ordering::Acquire) == 0 && task_visible(
        style,
        surface.window_ex_style.load(Ordering::Acquire),
        surface.window_owned.load(Ordering::Acquire) != 0,
    );
    let mut listed = task_for(style);
    let mut related = (0, false);
    if !listed {
        flags |= ui::WIN_FLAG_SKIP_TASKBAR;
    }
    // Hidden Win32 helpers must not take keyboard focus during creation.
    let nothing = (width, height) == (1, 1) && style & WS_CAPTION == WS_CAPTION;
    let mut visible = style & WS_VISIBLE != 0 && !nothing && !background;
    let mut told = style & WS_VISIBLE != 0;
    if !visible || ex_style & WS_EX_NOACTIVATE != 0 {
        flags |= ui::WIN_FLAG_NO_ACTIVATE;
    }
    // The desktop puts a new window in front, so the hosts of one thread go in
    // the order in which it created the windows. Most never wait here.
    for _ in 0..200 {
        let seen = news::number();
        if surface.closed.load(Ordering::Acquire) != 0 {
            return; // the program has destroyed the window already
        }
        if news::my_turn() {
            break;
        }
        news::wait(seen, 10);
    }
    let win = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        lw,
        lh,
        flags,
    );
    news::placed();
    // Windows sends F10 to the program, which may use it, as debuggers do.
    // The request for a new window has no room for this bit.
    ipc::evt_chan_emit(ui::get_compositor_channel(), &[0x103d, anyos_std::process::getpid(), 0, 0, ui::WIN_FLAG_OWN_F10]);
    if !visible {
        win.minimize();
    }
    if embedded {
        embed(true);
        win.set_color(0); // the containing window shows until the first picture
    }
    win.on_focus(move |_| {
        if surface.foreground.swap(1, Ordering::AcqRel) == 0 {
            surface.push(WM_ACTIVATE, 1, 0); // WA_ACTIVE
        }
    });
    win.on_blur(move |_| {
        surface.keys.clear();
        if surface.foreground.swap(0, Ordering::AcqRel) != 0 {
            surface.push(WM_ACTIVATE, 0, 0); // WA_INACTIVE
        }
    });
    let canvas = ui::Canvas::new(lw, lh);
    if scale != 100 && !canvas.set_pixel_size(width.max(1), height.max(1)) {
        surface.closed.store(1, Ordering::Release);
        ipc::shm_unmap(shm);
        return;
    }
    canvas.set_size(lw, lh);
    canvas.set_interactive(true);
    win.add(&canvas);
    controls.borrow_mut().set_canvas(*canvas);
    // A desktop-mode PE keeps its monitor-sized drawable when the user
    // temporarily leaves fullscreen. Project pointer coordinates through
    // the same viewport as the scaled canvas.
    let viewport = Rc::new(core::cell::Cell::new(None::<(u32, u32, u32, u32)>));
    let input = viewport.clone();
    let xy = move |x: i32, y: i32| {
        let map = |v: i32, size: u32, extent: u32|
            (v as i64 * size as i64 / extent.max(1) as i64) as i32;
        let (x, y) = if let Some((w, h, lw, lh)) = input.get() {
            (map(x, w, lw), map(y, h, lh))
        } else {
            (dpi::edge(x, scale), dpi::edge(y, scale))
        };
        (x as u16 as u32) | ((y as u32) << 16)
    };
    let down = xy.clone();
    let up = xy.clone();
    let wheel_at = xy.clone();
    // EVENT_CHANGE only fires for a drag *outside* the hovered control.
    // EVENT_MOUSE_MOVE covers both paths. The native canvas has already
    // cleared its button by the time the matching mouse-up callback runs.
    static BUTTON: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    canvas.on_mouse_down(move |x, y, button| {
        let message = match button {
            1 => WM_LBUTTONDOWN,
            2 => WM_RBUTTONDOWN,
            3 => WM_MBUTTONDOWN,
            _ => return,
        };
        surface.keys.update(virtual_button(button), true);
        BUTTON.store(button, Ordering::Relaxed);
        surface.push(message, button_flag(button), down(x, y));
    });
    canvas.on_mouse_up(move |x, y, _| {
        let button = BUTTON.swap(0, Ordering::Relaxed);
        surface.keys.update(virtual_button(button), false);
        let message = match button {
            1 => WM_LBUTTONUP,
            2 => WM_RBUTTONUP,
            3 => WM_MBUTTONUP,
            _ => return,
        };
        surface.push(message, 0, up(x, y));
    });
    let pointer = Rc::new(core::cell::Cell::new(None));
    let leave = pointer.clone();
    canvas.on_mouse_leave(move |_| {
        leave.set(None);
        surface.push(0x2a3, 0, 0); // WM_MOUSELEAVE, gated by TrackMouseEvent in the PE
    });
    let motion = pointer.clone();
    let place = pointer.clone();
    canvas.on_mouse_delta(move |mut dx, mut dy| {
        // The upper half of wParam carries the motion as two signed bytes.
        while dx != 0 || dy != 0 {
            let (x, y) = (dx.clamp(-127, 127), dy.clamp(-127, 127));
            let state = button_flag(BUTTON.load(Ordering::Relaxed)) | (x as u8 as u32) << 16 | (y as u8 as u32) << 24;
            surface.push(WM_MOUSEMOVE, state, place.get().unwrap_or(0));
            dx -= x;
            dy -= y;
        }
    });
    canvas.on_mouse_move(move |x, y| {
        motion.set(Some(xy(x, y)));
        surface.push(WM_MOUSEMOVE, button_flag(BUTTON.load(Ordering::Relaxed)), xy(x, y))
    });
    canvas.on_wheel(move |notches| {
        let (x, y, _) = canvas.get_mouse();
        let delta = notches.saturating_mul(120).clamp(-32640, 32640);
        if delta != 0 {
            let state = button_flag(BUTTON.load(Ordering::Relaxed));
            surface.push(WM_MOUSEWHEEL, (delta as u32) << 16 | state, wheel_at(x, y));
        }
    });
    let key_released = key_event.clone();
    let shortcuts = controls.clone();
    win.on_key_down(move |k| {
        if k.alt() && !k.ctrl() {
            if let Some(key) = char::from_u32(k.char_code).filter(|c| !c.is_control()) {
                if shortcuts.try_borrow_mut().is_ok_and(|mut c| c.access_key(surface, key)) {
                    return;
                }
            }
        }
        key_event(k, true, shortcuts.try_borrow().map_or(0, |c| c.focused_window()));
    });
    let releases = controls.clone();
    win.on_key_up(move |k| {
        key_released(k, false, releases.try_borrow().map_or(0, |c| c.focused_window()));
    });
    win.on_close_request(move |_| {
        surface.push(WM_CLOSE, SC_CLOSE, 0);
    });
    let mut child_pixels = alloc::vec::Vec::<u32>::new();
    // Child and size of the picture that `child_pixels` holds so far.
    let mut child_part = (0, 0);
    let mut pixels = anyos_std::vec![0u32; (width * height) as usize];
    let mut dimensions = (width, height);
    let mut clear = false; // the window has no color of its own
    let mut moved_while_hidden = false;
    let mut first_show = true;
    let mut native_position = win.get_position();
    let desktop_scale = ui::theme::get_scale_factor();
    let project = move |(x, y): (i32, i32)| {
        let edge = |v| dpi::edge(dpi::logical_edge(v, desktop_scale), scale) as u32 as u64;
        edge(x) | (edge(y) << 32)
    };
    if surface.move_pending.load(Ordering::Acquire) == 0 {
        // Until the first move this is the place of the content, not of the frame.
        let title = if flags & ui::WIN_FLAG_BORDERLESS == 0 { 28 * desktop_scale as i32 / 100 } else { 0 };
        surface.window_position.store(project((native_position.0, native_position.1 - title)), Ordering::Release);
    }
    let resized = Rc::new(core::cell::Cell::new(false));
    let grown = core::cell::Cell::new(false);
    // The program may add or remove the sizing frame later.
    let signal = resized.clone();
    let maximizes = Rc::new(core::cell::Cell::new(false));
    let grows = maximizes.clone();
    win.on_resize(move |_| {
        if grows.get()
            || surface.window_style.load(Ordering::Acquire) & (WS_THICKFRAME | WS_MAXIMIZEBOX) != 0
        {
            signal.set(true);
        }
    });
    let zoomed = Rc::new(core::cell::Cell::new(false));
    let signal = zoomed.clone();
    win.on_maximized(move |on| {
        surface.maximized.store(on as u32, Ordering::Release);
        signal.set(true);
    });
    let fullscreen_event = Rc::new(core::cell::Cell::new(None));
    let entered = fullscreen_event.clone();
    let exited = fullscreen_event.clone();
    win.on_fullscreen_enter(move |_| entered.set(Some(true)));
    win.on_fullscreen_exit(move |_| exited.set(Some(false)));
    if style & WS_THICKFRAME != 0 {
        win.set_fullscreen_capable(false);
    }
    // Size of the canvas in a window of the size (lw, lh) that fills the screen. What the
    // program has made larger than the screen stays outside and is not squeezed in.
    let filling = move |(w, h): (u32, u32), (lw, lh): (u32, u32)| {
        let screen = match surface.display_mode.load(Ordering::Acquire) {
            0 => (dpi::scale_size(lw, scale), dpi::scale_size(lh, scale)),
            mode => (mode & 0xffff, mode >> 16),
        };
        if !fills_screen((w, h), screen) { return (lw, lh); }
        let part = |length: u32, size: u32, whole: u32| (length as u64 * size as u64 / whole as u64) as u32;
        (part(lw, w, screen.0), part(lh, h, screen.1))
    };
    let mut fullscreen = false;
    // Transitions complete asynchronously. Keep the state the program wants
    // apart from the request in flight, so quick changes are not lost.
    let mut wanted = false;
    let mut asked: Option<(bool, u32)> = None;
    let mut desktop_client = false;
    // Size that the program gave its window while it still covered the monitor.
    let mut back: Option<(u32, u32)> = None;
    // When a desktop-mode window last left full screen without asking.
    let mut left: Option<u32> = None;
    let mut custom_frame = frame != 0;
    let mut shape = Shape::of(style, surface.window_ex_style.load(Ordering::Acquire));
    // Native size while the host carries a lent child.
    let mut carried = None;
    let mut loaned = false;
    // Size, loan and opacity of the picture on the canvas, if it is complete.
    let shown = Cell::new(None);
    let mut pump = move || {
        if surface.closed.load(Ordering::Acquire) != 0 {
            ui::quit();
            return;
        }
        crate::palette::publish(&surface.palette);
        let Ok(mut controls) = controls.try_borrow_mut() else { return };
        let current = dimensions;
        let transition = fullscreen_event.take();
        if let Some(active) = transition {
            fullscreen = active;
            // Without a request of ours the user changed the state.
            if asked.take().is_none_or(|(target, _)| target != active) {
                wanted = active;
                left = (!active && desktop_client).then(anyos_std::sys::uptime_ms);
            }
        }
        if asked.is_some_and(|(_, at)| anyos_std::sys::uptime_ms().wrapping_sub(at) > 1000) {
            asked = None; // the compositor refused the request
            // Only the focused window may cover the monitor. Keep the wish of
            // a window in the background until the user returns to it.
            if fullscreen || surface.foreground.load(Ordering::Acquire) != 0 {
                wanted = fullscreen;
            }
        }
        let mut resize = |w: u32, h: u32, native: bool, desktop: bool| {
            if dimensions != (w, h) {
                if !surface_size(w.max(1), h.max(1)).is_some_and(|size| size <= capacity) {
                    return false;
                }
                let count = (w * h) as usize;
                if pixels.try_reserve(count.saturating_sub(pixels.len())).is_err()
                    || !canvas.set_pixel_size(w.max(1), h.max(1))
                {
                    return false;
                }
                // Discard any undelivered frame with the old stride.
                shown.set(None);
                let _ = surface.frame_ready.compare_exchange(FRAME_ROOT, 0,
                    Ordering::AcqRel, Ordering::Relaxed);
                pixels.resize(count, 0);
                let lw = dpi::logical_size(w, scale).max(1);
                let lh = dpi::logical_size(h, scale).max(1);
                if !native && !desktop && !fullscreen {
                    grown.set(true);
                    win.resize(lw, lh);
                }
                canvas.set_size(lw, lh);
                shown.set(None);
                dimensions = (w, h);
                surface.push(if native { NATIVE_RESIZE } else { WM_SIZE },
                    (native && desktop) as u32, w | (h << 16));
                surface.push(WM_PAINT, 0, 0);
            } else if native && transition.is_some() {
                surface.push(NATIVE_RESIZE, desktop as u32, w | (h << 16));
            }
            true
        };
        // Report the state even when the size stays the same.
        if zoomed.replace(false) && !resized.get() && !fullscreen {
            surface.push(NATIVE_RESIZE, 0, current.0 | (current.1 << 16));
        }
        let next = surface.client_frame.load(Ordering::Acquire);
        if next > 1 && !custom_frame {
            let (w,h) = (next & 0xffff, next >> 16);
            // A maximized window keeps its size here. The compositor fits it
            // to the work area again when the native frame goes away.
            if surface.maximized.load(Ordering::Acquire) != 0 || resize(w,h,false,false) {
                custom_frame = true;
                let mode = if surface.caption_height.load(Ordering::Acquire) != 0 { 3 } else { 2 };
                ipc::evt_chan_emit(ui::get_compositor_channel(),
                    &[0x103d, anyos_std::process::getpid(), mode, 0, 0]);
            }
        }
        if wanted == fullscreen && (resized.replace(false) || transition.is_some()) {
            let (mut lw, mut lh) = win.get_size();
            // The compositor restores the size from before the full screen. The
            // program has asked for another one since then, which counts.
            if transition == Some(false) && !desktop_client && back.take() == Some(current) {
                (lw, lh) = (dpi::logical_size(current.0, scale).max(1), dpi::logical_size(current.1, scale).max(1));
                win.resize(lw, lh);
            }
            if desktop_client {
                // Desktop mode may be the first window request. In that
                // case there are no usable saved windowed bounds to restore.
                if transition == Some(false) && style & WS_THICKFRAME != 0 {
                    let (left, top, aw, ah) = ui::work_area();
                    let available = ah.saturating_sub(28);
                    if aw != 0 && available != 0 {
                        let (w, h) = current;
                        let ratio = (aw * 1000 / w.max(1)).min(available * 1000 / h.max(1));
                        lw = (w * ratio / 1000).max(1);
                        lh = (h * ratio / 1000).max(1);
                        win.resize(lw, lh);
                        win.move_to((left + (aw - lw) / 2) as i32, top as i32);
                    }
                }
                if fullscreen { (lw, lh) = filling(current, (lw, lh)); }
                canvas.set_size(lw, lh);
                shown.set(None);
                viewport.set(Some((current.0, current.1, lw, lh)));
            } else {
                let previous = (dpi::logical_size(current.0, scale).max(1),
                                dpi::logical_size(current.1, scale).max(1));
                if ((lw, lh) != previous || transition.is_some()) && lw != 0 && lh != 0
                    && !resize(dpi::scale_size(lw, scale), dpi::scale_size(lh, scale), true, fullscreen)
                {
                    if fullscreen { wanted = false; }
                    else { win.resize(previous.0, previous.1); }
                }
            }
        }
        controls.poll(&win, surface, |[_, _, w, h, flags, desktop]| {
            if flags & 1 != 0 { return true; }
            let desktop = desktop != 0;
            if desktop && (w, h) == current && !canvas.set_pixel_size(w.max(1), h.max(1)) {
                return false;
            }
            shown.set(None);
            if !resize(w, h, false, desktop) { return false; }
            desktop_client = desktop;
            back = (fullscreen && !desktop).then_some((w, h));
            if desktop && fullscreen {
                // No further transition follows. Keep filling the monitor.
                let (lw, lh) = filling((w, h), win.get_size());
                canvas.set_size(lw, lh);
                shown.set(None);
                viewport.set(Some((w, h, lw, lh)));
            } else {
                viewport.set(None);
            }
            wanted = desktop;
            surface.mark_placed();
            true
        });
        controls.fit_backdrop();
        let style = surface.window_style.load(Ordering::Acquire);
        let lent = surface.lent.load(Ordering::Acquire);
        let loan = (lent != 0 && surface.child_visibility(lent) == Some(true))
            .then(|| surface.child_rect(lent)).flatten();
        // A main window without a size, as Delphi programs have one, is
        // visible for the program only.
        let nothing = dimensions == (1, 1) && style & WS_CAPTION == WS_CAPTION && !fullscreen;
        let show = !background && if lent != 0 { loan.is_some() } else { style & WS_VISIBLE != 0 && !nothing };
        let size = loan.map(|[x, y, w, h]| {
            let end = |at: u32, size: u32, own: u32| (at as i32 + size as i32).max(own as i32).max(1) as u32;
            (end(x, w, dimensions.0), end(y, h, dimensions.1))
        });
        // Only the lent child is on screen, never the picture of its hidden
        // window. What the child leaves open shows the containing window.
        if (lent != 0) != loaned {
            loaned = lent != 0;
            controls.set_loan(loaned);
            if loaned {
                win.set_color(0);
                pixels.fill(0);
                canvas.clear(0);
                shown.set(None);
            } else {
                surface.push(WM_PAINT, 0, 0); // covers the whole window again
            }
        }
        if size != carried && (size.is_some() || lent == 0) {
            let (w, h) = size.unwrap_or(dimensions);
            let (lw, lh) = (dpi::logical_size(w, scale).max(1), dpi::logical_size(h, scale).max(1));
            win.resize(lw, lh);
            // The canvas takes the mouse for the lent child as well. Its picture
            // stays empty, and the size of the hidden window is not changed.
            canvas.set_size(lw, lh);
            shown.set(None);
            carried = size;
        }
        let inside = surface.embedded.load(Ordering::Acquire) != 0;
        if inside != embedded {
            let frame = if inside || flags & ui::WIN_FLAG_BORDERLESS != 0 { 2 } else { 1 };
            ipc::evt_chan_emit(ui::get_compositor_channel(),
                &[0x103d, anyos_std::process::getpid(), frame, 0, 0]);
            embed(inside);
            if inside { win.set_color(0); }
            embedded = inside;
            // Released windows return to their own place on the desktop.
            moved_while_hidden |= !inside;
        }
        // The compositor refuses a new frame while the window is full screen.
        let now = Shape::of(style, surface.window_ex_style.load(Ordering::Acquire));
        if now != shape && !fullscreen && asked.is_none() && !embedded {
            let frame = if custom_frame { 0 } else if now.borderless { 2 } else { 1 };
            ipc::evt_chan_emit(ui::get_compositor_channel(),
                &[0x103d, anyos_std::process::getpid(), frame, 0, 0x8000_0000 | now.traits]);
            shape = now;
        }
        let task = task_for(style);
        if task != listed {
            ui::set_task_visibility(anyos_std::process::getpid(), task);
            listed = task;
        }
        if background && told != (style & WS_VISIBLE != 0) {
            told = !told;
            surface.push(WM_SHOWWINDOW, told as u32, 0);
            if told { surface.push(WM_PAINT, 0, 0); }
        }
        if visible != show {
            if show {
                let ex_style = surface.window_ex_style.load(Ordering::Acquire);
                if surface.passive.load(Ordering::Acquire) != 0 || ex_style & WS_EX_NOACTIVATE != 0 {
                    ipc::evt_chan_emit(ui::get_compositor_channel(),
                        &[0x103d, anyos_std::process::getpid(), 0, 5, 0]);
                } else {
                    ui::focus_by_tid(anyos_std::process::getpid());
                }
            } else {
                win.minimize();
            }
            visible = show;
            // The top-level window itself stays hidden during a loan.
            let own = style & WS_VISIBLE != 0;
            if own == show { surface.push(WM_SHOWWINDOW, show as u32, 0); }
            if show && own {
                surface.push(WM_PAINT, 0, 0);
            }
        }
        // Menus, lists and hints of a program have no caption and stay on
        // top without this.
        let owner = if show && style & WS_CAPTION == WS_CAPTION {
            surface.owner_host.load(Ordering::Acquire)
        } else {
            0
        };
        let relation = (owner, style & WS_DISABLED != 0);
        if relation != related {
            relate(relation);
            related = relation;
        }
        if show {
            // The place that a program sets before it maximizes the window is the
            // one to come back to. Sent afterwards it would move the maximized
            // window, so this request waits for the next pass.
            let place_first = !fullscreen && !desktop_client && !embedded
                && surface.show_request.load(Ordering::Acquire) == 3
                && (moved_while_hidden || surface.move_pending.load(Ordering::Acquire) != 0);
            let request = if place_first { 0 } else { surface.show_request.swap(0, Ordering::AcqRel) };
            if request == 6 { win.minimize(); }
            let action = match request { 3 => 2, 9 => 1, 0xf012 => 3, 0xf030 => 4, _ => 0 };
            // The user cannot maximize a window without these abilities, the
            // program can.
            let limits = ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_NO_MAXIMIZE;
            let lift = action == 2 && shape.traits & limits != 0;
            if action == 2 { maximizes.set(true); }
            let mut frame_command = |action, traits| {
                ipc::evt_chan_emit(ui::get_compositor_channel(),
                    &[0x103d, anyos_std::process::getpid(), 0, action, traits]);
            };
            if action != 0 { frame_command(action, if lift { 0x8000_0000 | (shape.traits & !limits) } else { 0 }); }
            if lift { frame_command(0, 0x8000_0000 | shape.traits); }
        }
        moved_while_hidden |= surface.move_pending.swap(0, Ordering::AcqRel) != 0;
        if visible && !embedded && first_show && moved_while_hidden && !custom_frame && !desktop_client
            && desktop_popup(
                style,
                surface.window_ex_style.load(Ordering::Acquire),
                surface.window_owned.load(Ordering::Acquire) != 0,
                surface.window_position.load(Ordering::Acquire),
                match surface.display_mode.load(Ordering::Acquire) {
                    0 => (dpi::logical_size(dimensions.0, scale), dpi::logical_size(dimensions.1, scale)),
                    _ => dimensions,
                },
                match surface.display_mode.load(Ordering::Acquire) {
                    0 => ui::screen_size(),
                    mode => (mode & 0xffff, mode >> 16),
                },
            )
        {
            desktop_client = true;
            wanted = true;
        }
        if let Some(at) = left {
            if surface.foreground.load(Ordering::Acquire) == 0 {
                // Another window took the focus. Cover the monitor again
                // once the user returns, as an exclusive display mode does.
                left = None;
                wanted = desktop_client;
            } else if anyos_std::sys::uptime_ms().wrapping_sub(at) > 1000 {
                left = None; // the user chose the windowed view
            }
        }
        if wanted != fullscreen && asked.is_none()
            && (!wanted || (visible && surface.foreground.load(Ordering::Acquire) != 0))
        {
            if wanted {
                first_show = false;
                // A display mode of the program's own: Escape is its key.
                if desktop_client {
                    win.enter_fullscreen_with_escape();
                } else {
                    win.set_fullscreen_capable(true);
                }
            } else {
                win.exit_fullscreen();
            }
            asked = Some((wanted, anyos_std::sys::uptime_ms()));
        }
        // A move queued while the PE was hidden refers to its old frame.
        // Never apply it over the compositor's monitor-sized placement.
        if desktop_client || embedded {
            moved_while_hidden = false;
        } else if visible && !fullscreen {
            let current = win.get_position();
            if moved_while_hidden {
                let pos = surface.window_position.load(Ordering::Acquire);
                let x = dpi::logical_edge(pos as i32, scale);
                let mut y = dpi::logical_edge((pos >> 32) as i32, scale);
                // Keep a newly shown caption reachable above the client area.
                // Preserve off-screen helpers and later explicit moves, unless
                // the window fills the work area and so has only one place.
                let (left, top, width, height) = ui::work_area();
                let filling = height != 0 && win.get_size().1 + 28 >= height;
                if (first_show || filling) && flags & ui::WIN_FLAG_BORDERLESS == 0 && x >= 0 && y >= 0 {
                    if (left..left.saturating_add(width)).contains(&(x as u32)) && y < top as i32 {
                        y = top as i32;
                        let adjusted = (pos & 0xffff_ffff) | ((dpi::edge(y, scale) as u64) << 32);
                        let _ = surface.window_position.compare_exchange(
                            pos, adjusted, Ordering::AcqRel, Ordering::Acquire,
                        );
                    }
                }
                win.move_to(x, y);
                moved_while_hidden = false;
            } else if current != native_position {
                let _ = surface.window_position.compare_exchange(
                    project(native_position), project(current), Ordering::AcqRel, Ordering::Acquire,
                );
            }
            // A program may enlarge its window to the whole screen. Fit it
            // between the menu bar and the dock, as at its creation.
            const TITLED: u32 = 0x00c0_0000 | WS_THICKFRAME;
            let (left, top, aw, ah) = ui::work_area();
            let available = ah.saturating_sub(28);
            let (lw, lh) = win.get_size();
            if grown.replace(false) && style & TITLED == TITLED
                && surface.maximized.load(Ordering::Acquire) == 0
                && aw != 0 && available != 0 && (lw > aw || lh > available)
            {
                let (w, h) = (lw.min(aw), lh.min(available));
                win.resize(w, h);
                let place = ((left + (aw - w) / 2) as i32, top as i32);
                let _ = surface.window_position.compare_exchange(
                    project(win.get_position()), project(place), Ordering::AcqRel, Ordering::Acquire,
                );
                win.move_to(place.0, place.1);
                resized.set(true); // the next pass tells the program
            }
            first_show = false;
            native_position = win.get_position();
        }
        let frame = surface.frame_ready.load(Ordering::Acquire);
        if frame == FRAME_CHILD || frame == FRAME_CHILD_ALPHA {
            let target = surface.frame_child.load(Ordering::Relaxed);
            let size = surface.frame_size.load(Ordering::Relaxed);
            let (w, h) = (size & 0xffff, size >> 16);
            let rows = surface.frame_rows.load(Ordering::Relaxed);
            let (top, rows) = (rows & 0xffff, rows >> 16);
            if top == 0 {
                child_pixels.clear();
                child_part = (target, size);
            }
            // Treat the shared header as untrusted. Do not read past this
            // mapping, and keep child frames separate from the root canvas.
            let done = (top * w) as usize;
            if child_frame_rows(w, h, capacity).is_some_and(|most| rows <= most && top + rows <= h)
                && child_part == (target, size) && child_pixels.len() == done
                && child_pixels.try_reserve_exact((w * h) as usize - done).is_ok()
            {
                let count = (rows * w) as usize;
                // This picture belongs to the host until frame_ready is zero.
                unsafe {
                    let src = (addr + PIXELS) as *const u32;
                    core::ptr::copy_nonoverlapping(src, child_pixels.as_mut_ptr().add(done), count);
                    child_pixels.set_len(done + count);
                }
                surface.frame_ready.store(0, Ordering::Release);
                news::tell_owner();
                if top + rows == h {
                    let alpha = frame == FRAME_CHILD_ALPHA;
                    if !alpha {
                        child_pixels.iter_mut().for_each(|p| *p |= 0xff000000);
                    }
                    controls.present_child(target, &child_pixels, w, h, alpha);
                }
                return;
            }
            surface.frame_ready.store(0, Ordering::Release);
            news::tell_owner();
            return;
        }
        if frame != FRAME_ROOT {
            // A PE may create or move a STATIC after presenting its last frame.
            controls.match_label_contrast(&pixels, dimensions.0, false);
            controls.pointer.present(&canvas, &mut pixels, dimensions.0, pointer.get(), None);
            return;
        }
        let size = surface.frame_size.load(Ordering::Relaxed);
        if size != 0 && (size & 0xffff, size >> 16) != dimensions {
            shown.set(None);
            surface.frame_ready.store(0, Ordering::Release);
            news::tell_owner();
            return;
        }
        let src = (addr + PIXELS) as *const u32;
        let supplied = surface.layered.load(Ordering::Relaxed) != 0;
        let mode = if supplied { 0 } else { surface.layer_mode.load(Ordering::Acquire) };
        let key = surface.layer_key.load(Ordering::Relaxed);
        let solid = if supplied || mode != 0 {
            if !clear {
                clear = true;
                win.set_color(0);
            }
            if mode & 2 != 0 { mode >> 8 << 24 } else if mode != 0 { 0xff000000 } else { 0 }
        } else {
            0xff000000
        };
        // The whole picture is there. After one that this window did not take
        // the changed part alone would not be enough.
        let taken = (dimensions, loaned, solid, mode, key);
        let area = surface.frame_area.load(Ordering::Relaxed);
        let area = change::unpack(if shown.replace(Some(taken)) == Some(taken) { area } else { 0 }, dimensions.0, dimensions.1)
            .unwrap_or([0, 0, dimensions.0, dimensions.1]);
        let [left, top, w, h] = area.map(|v| v as usize);
        for y in top..top + h {
            let at = y * dimensions.0 as usize + left;
            let Some(line) = pixels.get_mut(at..at + w) else { break };
            if loaned {
                line.fill(0);
                continue;
            }
            // This picture belongs to the host until frame_ready is zero.
            unsafe { core::ptr::copy_nonoverlapping(src.add(at), line.as_mut_ptr(), w); }
            if mode != 0 {
                for p in line.iter_mut() {
                    let color = *p & 0xffffff;
                    *p = if mode & 1 != 0 && color == key { 0 } else { color | solid };
                }
            } else if solid != 0 {
                line.iter_mut().for_each(|p| *p |= solid);
            }
        }
        surface.frame_ready.store(0, Ordering::Release);
        news::tell_owner();
        if !pixels.is_empty() {
            controls.match_label_contrast(&pixels, dimensions.0, true);
            controls.pointer.present(&canvas, &mut pixels, dimensions.0, pointer.get(), Some(area));
        }
    };
    surface.push(WM_SIZE, 0, width | (height << 16));
    surface.push(WM_PAINT, 0, 0);
    // A synchronous PE call can immediately issue another request. Coalesce
    // short bursts without a complete event-loop pass (or a full timer
    // tick) per query. Never poll speculatively on an idle window. Return
    // to input and composition after at most 5ms or 128 commands.
    let pending = || surface.command.op.load(Ordering::Acquire) != 0;
    let mut busy = 0;
    let mut told = 0;
    // The owner wakes this thread after each command and picture. Input from
    // the desktop does not, so an idle host still looks after it regularly.
    loop {
        let seen = news::number();
        if !ui::run_once() { break; }
        let command = pending();
        if command || surface.frame_ready.load(Ordering::Acquire) != 0 {
            busy = 5;
        }
        let start = anyos_std::sys::uptime_ms();
        pump();
        if command {
            'batch: for _ in 0..128 {
                let since = anyos_std::sys::uptime_ms();
                if since.wrapping_sub(start) >= 5 { break; }
                while !pending() {
                    for _ in 0..64 { core::hint::spin_loop(); }
                    if anyos_std::sys::uptime_ms() != since { break 'batch; }
                }
                pump();
            }
        }
        if surface.queued() != told {
            told = surface.queued();
            news::tell_owner();
        }
        // The program waits for the end of a window that it has closed.
        if pending() || surface.frame_ready.load(Ordering::Acquire) != 0 || surface.closed.load(Ordering::Acquire) != 0 {
            continue;
        }
        news::wait(seen, if busy != 0 { 1 } else { 10 });
        busy = u32::saturating_sub(busy, 1);
    }
    surface.closed.store(1, Ordering::Release);
    ipc::shm_unmap(shm);
}
