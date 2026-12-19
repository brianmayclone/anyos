//! Native window for the bundled AXE test activity. Only the child renders.
use crate::store::profile::Profile;
use anyos_std::{format, ipc, println, process, vec, Vec};
use libanyui_client as ui;
const WIDTH: u32 = 256;
const HEIGHT: u32 = 160;

struct State {
    canvas: ui::Canvas,
    size: (u32, u32),
    session: Option<process::AxeWindow>,
    dirty: bool,
    next_frame: u32,
    input: u32,
    output: u32,
    tid: u32,
    exit_status: Option<u32>,
    bytes: Vec<u8>,
    pixels: Vec<u32>,
    received: usize,
    pending: bool,
    focused: bool,
    frame: u32,
    notification: &'static str,
}
anyos_std::global_app_state!(State);

fn send(kind: i32, x: i32, y: i32) {
    let mut event = [0; 12];
    for (dst, value) in event.chunks_exact_mut(4).zip([kind, x, y]) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
    let a = app();
    let written = if let Some(session) = &a.session {
        if kind != 1 {
            a.dirty = true;
        }
        anyos_std::fs::write(session.events, &event)
    } else {
        ipc::pipe_write(a.input, &event)
    };
    if written != 12 {
        ui::quit();
    }
}
fn pointer(kind: i32, x: i32, y: i32) {
    if !app().focused {
        return;
    }
    let (w, h) = app().canvas.get_size();
    if (x as u32) < w && (y as u32) < h {
        send(
            kind,
            x * app().size.0 as i32 / w as i32,
            y * app().size.1 as i32 / h as i32,
        );
    }
}
// One fixed record per toast. The title is supplied by the registered
// host profile, never by the Android application.
fn show_toast(fd: u32, title: &'static str) {
    let count = ipc::pipe_bytes_available_fd(fd);
    if !(256..=u32::MAX - 2).contains(&count) {
        return;
    }
    let mut packet = [0u8; 256];
    if anyos_std::fs::read(fd, &mut packet) != 256 || packet[0] > 1 {
        return;
    }
    let len = packet[1] as usize;
    if !(1..=128).contains(&len) {
        return;
    }
    let Ok(body) = core::str::from_utf8(&packet[2..2 + len]) else {
        return;
    };
    if body.chars().any(|c| c.is_control()) {
        return;
    }
    println!("AXE_TOAST_RECEIVED");
    anyos_std::ui::window::show_notification(title, body, if packet[0] == 0 { 2000 } else { 3500 });
}
fn poll() {
    let a = app();
    if let Some(session) = &a.session {
        show_toast(session.notifications, a.notification);
    }
    let status = process::try_waitpid(a.tid);
    if status != process::STILL_RUNNING {
        a.tid = 0;
        a.exit_status = Some(status);
        println!("AXE activity exited ({})", status);
        ui::quit();
        return;
    }
    for _ in 0..512 {
        if !a.pending {
            break;
        }
        let n = if let Some(session) = &a.session {
            let count = ipc::pipe_bytes_available_fd(session.frames);
            if count >= u32::MAX - 1 {
                break;
            }
            if count == 0 {
                if a.received == 0 {
                    break;
                }
                process::yield_cpu();
                continue;
            }
            let end = (a.received + count as usize).min(a.bytes.len());
            anyos_std::fs::read(session.frames, &mut a.bytes[a.received..end])
        } else {
            ipc::pipe_read(a.output, &mut a.bytes[a.received..])
        };
        if n == 0 {
            break;
        }
        if n == u32::MAX {
            ui::quit();
            return;
        }
        a.received += n as usize;
        if a.received == a.bytes.len() {
            for (dst, src) in a.pixels.iter_mut().zip(a.bytes.chunks_exact(4)) {
                *dst = u32::from_le_bytes([src[2], src[1], src[0], src[3]]);
            }
            a.canvas.copy_pixels_from(&a.pixels);
            a.frame = a.frame.wrapping_add(1);
            a.canvas.set_state(a.frame);
            a.received = 0;
            a.pending = false;
        }
    }
    let now = anyos_std::sys::uptime_ms();
    if a.focused
        && !a.pending
        && (a.session.is_none() || a.dirty || now.wrapping_sub(a.next_frame) as i32 >= 0)
    {
        a.next_frame = now.wrapping_add(100);
        a.dirty = false;
        a.pending = true;
        send(1, 0, 0);
    }
}
pub fn aegis(toast: bool) {
    window(None, toast, "com.beemdevelopment.aegis")
}
pub fn start(sample: libaxe::Sample) {
    window(Some(sample), false, "")
}
fn native(sample: libaxe::Sample) -> (u32, u32, u32) {
    let Some((offset, length)) = sample.library() else {
        println!("axe: missing or invalid system APK");
        process::exit(1)
    };
    let pid = process::getpid();
    let input = ipc::pipe_create(&format!("axe-i-{pid}"));
    let output = ipc::pipe_create(&format!("axe-o-{pid}"));
    let tid = if input == 0 || output == 0 {
        0
    } else {
        process::axe_spawn_activity(
            libaxe::ACTIVITY,
            sample.name(),
            offset,
            length,
            input,
            output,
        )
    };
    if tid == 0 || tid == u32::MAX {
        if input != 0 {
            ipc::pipe_close(input);
        }
        if output != 0 {
            ipc::pipe_close(output);
        }
        println!("axe: cannot start activity");
        process::exit(1)
    }
    (input, output, tid)
}
pub const UNCIV: &str = "org.anyos.axe.fdroid.unciv";
pub fn store_unciv() -> Result<(), &'static str> {
    window_profile(None, false, UNCIV, None)
}
pub const TWO_FAS: &str = "org.anyos.axe.upstream.twofas";
pub const AEGIS: &str = "org.anyos.axe.fdroid.aegis";
pub fn store_twofas(profile: Profile) -> Result<(), &'static str> {
    window_profile(None, false, TWO_FAS, Some(profile))
}
pub fn store_aegis() {
    window(None, false, AEGIS)
}
fn window(sample: Option<libaxe::Sample>, toast: bool, package: &str) {
    let _ = window_profile(sample, toast, package, None);
}
fn window_profile(
    sample: Option<libaxe::Sample>,
    toast: bool,
    package: &str,
    mut profile: Option<Profile>,
) -> Result<(), &'static str> {
    let java = sample.is_none();
    let mut storage = None;
    let (width, height) = if java { (360, 640) } else { (WIDTH, HEIGHT) };
    let (w, h) = if java { (width, height) } else { (512, 320) };
    let pixels = (width * height) as usize;
    // Initialize the notification channel before anyUI registers the
    // window event receiver. Re-registering later would steal its input.
    if java {
        let _ = anyos_std::ui::window::compositor_channel();
    }
    if !ui::init() {
        println!("axe: display unavailable");
        process::exit(1)
    }
    let win = ui::Window::new(
        match sample {
            None if package == UNCIV => "Unciv · AXE (session only)",
            None if package == TWO_FAS => "2FAS · AXE (test accounts only)",
            None => "Aegis · AXE (experimental)",
            Some(libaxe::Sample::Orbit) => "Orbit · AXE (experimental) — Tap the planet",
            Some(libaxe::Sample::Colors) => "NDK Native Activity · AXE (experimental)",
        },
        -1,
        -1,
        w,
        h,
    );
    win.set_min_size(width, height);
    let canvas = ui::Canvas::new(w, h);
    win.set_color(0xff101018);
    canvas.set_interactive(true);
    win.add(&canvas);
    if !canvas.set_pixel_size(width, height) {
        println!("axe: canvas unavailable");
        process::exit(1)
    }
    let (input, output, tid, session) = if let Some(sample) = sample {
        let (input, output, tid) = native(sample);
        (input, output, tid, None)
    } else {
        let spawned = if let Some(data) = profile.as_mut() {
            process::axe_window_with_profile(package).and_then(|(window, pipes)| {
                if let Err(message) = data.restore(&pipes) {
                    println!("axe: {}", message);
                    process::kill(window.tid);
                    return None;
                }
                storage = Some(pipes);
                Some(window)
            })
        } else {
            process::axe_window(package)
        };
        let Some(streams) = spawned else {
            println!("axe: cannot start Android window");
            process::exit(1)
        };
        (0, 0, streams.tid, Some(streams))
    };
    canvas.on_mouse_down(|x, y, _| pointer(4, x, y));
    canvas.on_mouse_up(|x, y, _| pointer(5, x, y));
    unsafe {
        APP = Some(State {
            canvas,
            session,
            size: (width, height),
            dirty: true,
            next_frame: 0,
            input,
            output,
            tid,
            exit_status: None,
            bytes: vec![0; 4 * pixels],
            pixels: vec![0; pixels],
            received: 0,
            pending: false,
            focused: true,
            frame: 0,
            notification: if package == UNCIV {
                "Unciv · AXE"
            } else if package == TWO_FAS {
                "2FAS Auth · AXE"
            } else {
                "Aegis · AXE"
            },
        });
    }
    win.on_resize(|event| {
        // Keep the Android surface in its native aspect ratio. Pointer events
        // are canvas-local, so the margins cannot generate Android taps.
        let (w, h) = ui::Window::from_id(event.id).get_size();
        if w == 0 || h == 0 {
            return;
        }
        let (sw, sh) = app().size;
        let width = w.min(h.saturating_mul(sw) / sh).max(1);
        let height = h.min(w.saturating_mul(sh) / sw).max(1);
        let canvas = &app().canvas;
        canvas.set_position(((w - width) / 2) as i32, ((h - height) / 2) as i32);
        canvas.set_size(width, height);
    });
    win.on_focus(|_| {
        app().focused = true;
        send(2, 0, 0);
    });
    win.on_blur(|_| {
        app().focused = false;
        send(3, 0, 0);
    });
    if package == TWO_FAS {
        // Host text goes only to the focused Android input connection.
        win.on_key_down(|key| {
            if !app().focused || key.ctrl() || key.alt() {
                return;
            }
            match key.keycode {
                ui::KEY_BACKSPACE => send(8, 0, 1),
                ui::KEY_ENTER => send(8, 0, 2),
                ui::KEY_ESCAPE => send(8, 0, 3),
                _ => {
                    if let Some(ch) = char::from_u32(key.char_code) {
                        if !ch.is_control() {
                            send(8, ch as i32, 0);
                        }
                    }
                }
            }
        });
    }
    win.on_close(|_| ui::quit());
    if toast {
        send(7, 0, 0);
    }
    ui::set_timer(if java { 5 } else { 33 }, poll);
    let _dock = if package == UNCIV {
        crate::dock_icon::publish(128, 128, &game_icon())
    } else {
        dock_icon(java)
    };
    ui::run();
    let mut result = if profile.is_some() {
        Err("2FAS stopped before saving. Previous profile retained.")
    } else {
        Ok(())
    };
    if app().tid != 0 {
        send(6, 0, 0);
        app().focused = false;
        let mut clean = false;
        for _ in 0..if java { 1800 } else { 50 } {
            if let (Some(data), Some(pipes)) = (profile.as_mut(), storage.as_ref()) {
                if let Err(message) = data.receive(pipes) {
                    println!("axe: {}", message);
                    break;
                }
            }
            if java && app().pending {
                poll();
                if app().tid == 0 {
                    clean = app().exit_status == Some(0);
                    break;
                }
            }
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING {
                clean = code == 0;
                app().tid = 0;
                break;
            }
            process::sleep(5);
        }
        if app().tid != 0 {
            process::kill(tid);
        }
        if let (Some(data), Some(pipes)) = (profile, storage) {
            result = if clean {
                data.save(&pipes).map_err(|detail| {
                    println!("axe: {}", detail);
                    "2FAS save failed. Previous profile retained."
                })
            } else {
                Err("2FAS did not close normally. Previous profile retained.")
            };
        }
    }
    if app().session.take().is_none() {
        ipc::pipe_close(input);
        ipc::pipe_close(output);
    }
    result
}

fn dock_icon(java: bool) -> Option<crate::dock_icon::Published> {
    crate::dock_icon::publish(128, 128, &icon_pixels(java))
}

pub(crate) fn game_icon() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(128 * 128 * 4);
    for y in -64i32..64 {
        for x in -64i32..64 {
            let u = (x.abs() - 36).max(0);
            let v = (y.abs() - 36).max(0);
            let mut color: u32 = if u * u + v * v > 26 * 26 {
                0
            } else {
                0xff123957
            };
            for (cx, cy, tile) in [
                (0, -19, 0xffffd274),
                (-22, 19, 0xff55d798),
                (22, 19, 0xff69b8ff),
            ] {
                let dx = (x - cx).abs();
                if dx <= 19 && dx + 2 * (y - cy).abs() <= 44 {
                    color = tile;
                }
            }
            pixels.extend_from_slice(&color.to_le_bytes());
        }
    }
    pixels
}

pub(crate) fn icon_pixels(java: bool) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(128 * 128 * 4);
    for y in -64i32..64 {
        for x in -64i32..64 {
            let u = (x.abs() - 36).max(0);
            let v = (y.abs() - 36).max(0);
            let r = x * x + y * y;
            let ring = x * x + 16 * (y + x / 3) * (y + x / 3);
            let color: u32 = if u * u + v * v > 26 * 26 {
                0
            } else if java {
                let key =
                    x * x + (y + 6) * (y + 6) < 110 || (x.abs() <= 5 && (0..=17).contains(&y));
                if !key && x.abs() < 35 && y >= -43 + x.abs() / 3 && y < 45 - x.abs() * x.abs() / 35
                {
                    0xffffffff
                } else {
                    0xff2856bd
                }
            } else if (2000..3200).contains(&ring) && (y + x / 3 > 0 || r > 32 * 32) {
                0xffffffaa
            } else if (x + 11) * (x + 11) + (y + 14) * (y + 14) < 45 {
                0xffffffce
            } else if r < 32 * 32 {
                0xffffaa32
            } else if (x - 35) * (x - 35) + (y + 37) * (y + 37) < 26 {
                0xff96fada
            } else {
                0xff100f2b
            };
            pixels.extend_from_slice(&color.to_le_bytes());
        }
    }
    pixels
}
