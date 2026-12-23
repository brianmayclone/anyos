extern crate alloc;
use alloc::rc::Rc;
use anyos_std::ipc;
use core::cell::RefCell;
use core::sync::atomic::Ordering;
use libanyui_client::{self as ui, dpi, Widget};
use libwxeui::*;

#[path = "caption.rs"]
mod caption;
use caption::caption_buttons;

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
    let controls = Rc::new(RefCell::new(crate::controls::Controls::new(shm, title, scale, base.max(0x10000))));
    let style = surface.window_style.load(Ordering::Acquire);
    let mut flags = 0;
    if style & WS_THICKFRAME == 0 {
        flags |= ui::WIN_FLAG_NOT_RESIZABLE;
    }
    if style & WS_MAXIMIZEBOX == 0 {
        flags |= ui::WIN_FLAG_NO_MAXIMIZE;
    }
    if style & 0x20000 == 0 { flags |= ui::WIN_FLAG_NO_MINIMIZE; }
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
    let task_for = move |style| surface.embedded.load(Ordering::Acquire) == 0 && task_visible(
        style,
        surface.window_ex_style.load(Ordering::Acquire),
        surface.window_owned.load(Ordering::Acquire) != 0,
    );
    let mut listed = task_for(style);
    if !listed {
        flags |= ui::WIN_FLAG_SKIP_TASKBAR;
    }
    // Hidden Win32 helpers must not take keyboard focus during creation.
    let mut visible = style & WS_VISIBLE != 0;
    if !visible {
        flags |= ui::WIN_FLAG_NO_ACTIVATE;
    }
    let win = ui::Window::new_with_flags(
        title,
        -1,
        -1,
        lw,
        lh,
        flags,
    );
    if !visible {
        win.minimize();
    }
    if embedded {
        embed(true);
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
    // EVENT_CHANGE only fires for a drag *outside* the hovered control.
    // EVENT_MOUSE_MOVE covers both paths. The native canvas has already
    // cleared its button by the time the matching mouse-up callback runs.
    static BUTTON: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
    // anyUI follows a wheel event with an emulated press of button 2 or 3.
    // Win32 programs receive WM_MOUSEWHEEL and must never see that press.
    let emulated = Rc::new(core::cell::Cell::new(false));
    let wheel = emulated.clone();
    canvas.on_mouse_down(move |x, y, button| {
        if emulated.take() {
            return;
        }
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
    canvas.on_mouse_move(move |x, y| {
        motion.set(Some(xy(x, y)));
        surface.push(WM_MOUSEMOVE, button_flag(BUTTON.load(Ordering::Relaxed)), xy(x, y))
    });
    let position = pointer.clone();
    canvas.on_wheel(move |notches| {
        wheel.set(true);
        let delta = notches.saturating_mul(120).clamp(-32640, 32640);
        if delta != 0 {
            let state = button_flag(BUTTON.load(Ordering::Relaxed));
            surface.push(WM_MOUSEWHEEL, (delta as u32) << 16 | state, position.get().unwrap_or(0));
        }
    });
    let key_event = move |k: &ui::KeyEvent, down: bool, target: u32| {
        surface.keys.update(0x10, k.shift());
        surface.keys.update(0x11, k.ctrl());
        surface.keys.update(0x12, k.alt());
        let vk = match k.keycode {
            ui::KEY_BACKSPACE => 8,
            ui::KEY_TAB => 9,
            ui::KEY_ENTER => 13,
            ui::KEY_ESCAPE => 27,
            ui::KEY_PAGE_UP => 0x21,
            ui::KEY_PAGE_DOWN => 0x22,
            ui::KEY_END => 0x23,
            ui::KEY_HOME => 0x24,
            ui::KEY_DELETE => 0x2e,
            ui::KEY_F1..=ui::KEY_F12 => 0x70 + k.keycode - ui::KEY_F1,
            ui::KEY_LEFT => 37,
            ui::KEY_UP => 38,
            ui::KEY_RIGHT => 39,
            ui::KEY_DOWN => 40,
            // Modifier-only events carry a raw set-1 code and no text.
            // A standalone Alt must reach SDL before its shortcut key.
            0x2a | 0x36 if k.char_code == 0 => 0x10,
            0x1d if k.char_code == 0 => 0x11,
            0x38 if k.char_code == 0 => 0x12,
            _ if k.char_code == b'+' as u32 => 0xbb, // VK_OEM_PLUS
            _ if k.char_code == b',' as u32 => 0xbc, // VK_OEM_COMMA
            _ if k.char_code == b'-' as u32 => 0xbd,
            _ if k.char_code == b'.' as u32 => 0xbe,
            _ if k.char_code == 0 && (1..=127).contains(&k.keycode) => (k.keycode as u8).to_ascii_uppercase() as u32,
            // The UI can deliver a translated Unicode character without a
            // physical key. Preserve BMP text as VK_PACKET for TranslateMessage.
            _ if (0x80..=0xffff).contains(&k.char_code) => 0xe7,
            _ if k.char_code == 0 => return,
            _ if k.ctrl() && k.char_code <= 26 => k.char_code + 64,
            _ if k.char_code <= 127 => (k.char_code as u8).to_ascii_uppercase() as u32,
            _ => return,
        };
        surface.keys.update(vk, down);
        // Preserve the translated character until TranslateMessage. The
        // kernel publishes the normal Win32 repeat count in MSG.lParam.
        let ch = match vk {
            8 | 9 | 13 | 27 => vk,
            // A Ctrl-letter chord produces a control code, never the literal
            // shortcut letter. Preserve translated AltGr text (Ctrl+Alt).
            0x41..=0x5a if k.ctrl() && !k.alt() => vk - 0x40,
            _ => k.char_code,
        };
        // Preserve Shift, Control and Alt on the event itself. Looking up
        // current state after a delayed dequeue loses short key chords.
        let flags = (k.shift() as u32) << 2 | (k.ctrl() as u32) << 3 | (k.alt() as u32) << 4;
        if down {
            surface.push_to(target, WM_KEYDOWN, vk | (flags << 16), ch);
        } else {
            surface.push_to(target, WM_KEYUP, vk, 0xc0000001);
        }
    };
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
        key_event(k, false, releases.try_borrow().map_or(0, |c| c.focused_window()));
    });
    win.on_close_request(move |_| {
        surface.push(WM_CLOSE, 0, 0);
    });
    let mut child_pixels = alloc::vec::Vec::new();
    let mut pixels = anyos_std::vec![0u32; (width * height) as usize];
    let mut dimensions = (width, height);
    let mut moved_while_hidden = false;
    let mut first_show = true;
    let mut native_position = win.get_position();
    let desktop_scale = ui::theme::get_scale_factor();
    let project = move |(x, y): (i32, i32)| {
        let edge = |v| dpi::edge(dpi::logical_edge(v, desktop_scale), scale) as u32 as u64;
        edge(x) | (edge(y) << 32)
    };
    if surface.move_pending.load(Ordering::Acquire) == 0 {
        surface.window_position.store(project(native_position), Ordering::Release);
    }
    let resized = Rc::new(core::cell::Cell::new(false));
    if style & (WS_THICKFRAME | WS_MAXIMIZEBOX) != 0 {
        let signal = resized.clone();
        win.on_resize(move |_| signal.set(true));
    }
    let fullscreen_event = Rc::new(core::cell::Cell::new(None));
    let entered = fullscreen_event.clone();
    let exited = fullscreen_event.clone();
    win.on_fullscreen_enter(move |_| entered.set(Some(true)));
    win.on_fullscreen_exit(move |_| exited.set(Some(false)));
    if style & WS_THICKFRAME != 0 {
        win.set_fullscreen_capable(false);
    }
    let mut fullscreen = false;
    // Transitions complete asynchronously. Keep the state the program wants
    // apart from the request in flight, so quick changes are not lost.
    let mut wanted = false;
    let mut asked: Option<(bool, u32)> = None;
    let mut desktop_client = false;
    // When a desktop-mode window last left full screen without asking.
    let mut left: Option<u32> = None;
    let mut custom_frame = frame != 0;
    // Native size while the host carries a lent child.
    let mut carried = None;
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
                let _ = surface.frame_ready.compare_exchange(FRAME_ROOT, 0,
                    Ordering::AcqRel, Ordering::Relaxed);
                pixels.resize(count, 0);
                let lw = dpi::logical_size(w, scale).max(1);
                let lh = dpi::logical_size(h, scale).max(1);
                if !native && !desktop && !fullscreen {
                    win.resize(lw, lh);
                }
                canvas.set_size(lw, lh);
                dimensions = (w, h);
                surface.push(if native { NATIVE_RESIZE } else { WM_SIZE },
                    (native && desktop) as u32, w | (h << 16));
                surface.push(WM_PAINT, 0, 0);
            } else if native && transition.is_some() {
                surface.push(NATIVE_RESIZE, desktop as u32, w | (h << 16));
            }
            true
        };
        let next = surface.client_frame.load(Ordering::Acquire);
        if next > 1 && !custom_frame {
            let (w,h) = (next & 0xffff, next >> 16);
            if resize(w,h,false,false) {
                custom_frame = true;
                let mode = if surface.caption_height.load(Ordering::Acquire) != 0 { 3 } else { 2 };
                ipc::evt_chan_emit(ui::get_compositor_channel(),
                    &[0x103d, anyos_std::process::getpid(), mode, 0, 0]);
            }
        }
        if wanted == fullscreen && (resized.replace(false) || transition.is_some()) {
            let (mut lw, mut lh) = win.get_size();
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
                canvas.set_size(lw, lh);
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
            if !resize(w, h, false, desktop) { return false; }
            desktop_client = desktop;
            if desktop && fullscreen {
                // No further transition follows. Keep filling the monitor.
                let (lw, lh) = win.get_size();
                canvas.set_size(lw, lh);
                viewport.set(Some((w, h, lw, lh)));
            } else {
                viewport.set(None);
            }
            wanted = desktop;
            surface.mark_placed();
            true
        });
        let style = surface.window_style.load(Ordering::Acquire);
        let lent = surface.lent.load(Ordering::Acquire);
        let loan = (lent != 0 && surface.child_visibility(lent) == Some(true))
            .then(|| surface.child_rect(lent)).flatten();
        let show = if lent != 0 { loan.is_some() } else { style & WS_VISIBLE != 0 };
        let size = loan.map(|[x, y, w, h]| {
            let end = |at: u32, size: u32, own: u32| (at as i32 + size as i32).max(own as i32).max(1) as u32;
            (end(x, w, dimensions.0), end(y, h, dimensions.1))
        });
        if size != carried && (size.is_some() || lent == 0) {
            let (w, h) = size.unwrap_or(dimensions);
            win.resize(dpi::logical_size(w, scale).max(1), dpi::logical_size(h, scale).max(1));
            carried = size;
        }
        let inside = surface.embedded.load(Ordering::Acquire) != 0;
        if inside != embedded {
            let frame = if inside || flags & ui::WIN_FLAG_BORDERLESS != 0 { 2 } else { 1 };
            ipc::evt_chan_emit(ui::get_compositor_channel(),
                &[0x103d, anyos_std::process::getpid(), frame, 0, 0]);
            embed(inside);
            embedded = inside;
            // Released windows return to their own place on the desktop.
            moved_while_hidden |= !inside;
        }
        let task = task_for(style);
        if task != listed {
            ui::set_task_visibility(anyos_std::process::getpid(), task);
            listed = task;
        }
        if visible != show {
            if show {
                ui::focus_by_tid(anyos_std::process::getpid());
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
        if show {
            let request = surface.show_request.swap(0, Ordering::AcqRel);
            let action = match request { 3 => 2, 9 => 1, 0xf012 => 3, 0xf030 => 4, _ => 0 };
            if action != 0 {
                ipc::evt_chan_emit(ui::get_compositor_channel(),
                    &[0x103d, anyos_std::process::getpid(), 0, action, 0]);
            }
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
                // Preserve off-screen helpers and later explicit moves.
                if first_show && flags & ui::WIN_FLAG_BORDERLESS == 0 && x >= 0 && y >= 0 {
                    let (left, top, width, _) = ui::work_area();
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
            first_show = false;
            native_position = current;
        }
        let frame = surface.frame_ready.load(Ordering::Acquire);
        if frame == FRAME_CHILD {
            let target = surface.frame_child.load(Ordering::Relaxed);
            let size = surface.frame_size.load(Ordering::Relaxed);
            let (w, h) = (size & 0xffff, size >> 16);
            // Treat the shared header as untrusted. Do not read past this
            // mapping, and keep child frames separate from the root canvas.
            if let Some(bytes) = child_frame_bytes(w, h, capacity) {
                let count = bytes / 4;
                child_pixels.clear();
                if child_pixels.try_reserve(count).is_ok() {
                    let src = (addr + PIXELS) as *const u32;
                    for i in 0..count {
                        child_pixels.push(unsafe { src.add(i).read_volatile() } | 0xff000000);
                    }
                    surface.frame_ready.store(0, Ordering::Release);
                    // A client may paint its title in a nested window, above the root canvas.
                    let caption = surface.caption_height.load(Ordering::Acquire);
                    if custom_frame && caption != 0 {
                        if let Some([x, y, cw, ch]) = surface.child_rect(target) {
                            if (cw, ch) == (w, h) && (y as i32) < caption as i32 {
                                let zoomed = dimensions.0 == dpi::scale_size(ui::work_area().2, scale);
                                caption_buttons(&mut child_pixels, w, (x as i32, y as i32),
                                    dimensions.0, caption, scale, style, zoomed);
                            }
                        }
                    }
                    controls.present_child(target, &child_pixels, w, h);
                    return;
                }
            }
            surface.frame_ready.store(0, Ordering::Release);
            return;
        }
        if frame != FRAME_ROOT {
            // A PE may create or move a STATIC after presenting its last frame.
            controls.match_label_contrast(&pixels, dimensions.0, false);
            controls.pointer.present(&canvas, &mut pixels, dimensions.0, pointer.get(), false);
            return;
        }
        let size = surface.frame_size.load(Ordering::Relaxed);
        if size != 0 && (size & 0xffff, size >> 16) != dimensions {
            surface.frame_ready.store(0, Ordering::Release);
            return;
        }
        let src = (addr + PIXELS) as *const u32;
        for (i, p) in pixels.iter_mut().enumerate() {
            *p = unsafe { src.add(i).read_volatile() } | 0xff000000;
        }
        surface.frame_ready.store(0, Ordering::Release);
        if !pixels.is_empty() {
            let caption = surface.caption_height.load(Ordering::Acquire);
            if custom_frame && caption != 0 {
                let zoomed = dimensions.0 == dpi::scale_size(ui::work_area().2,scale);
                caption_buttons(&mut pixels, dimensions.0, (0, 0), dimensions.0, caption, scale, style, zoomed);
            }
            controls.match_label_contrast(&pixels, dimensions.0, true);
            controls.pointer.present(&canvas, &mut pixels, dimensions.0, pointer.get(), true);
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
    while ui::run_once() {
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
        if pending() || surface.frame_ready.load(Ordering::Acquire) != 0 {
            continue;
        }
        if busy != 0 {
            busy -= 1;
            anyos_std::process::sleep(1);
        } else {
            anyos_std::process::sleep(10);
        }
    }
    surface.closed.store(1, Ordering::Release);
    ipc::shm_unmap(shm);
}
