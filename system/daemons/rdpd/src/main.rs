//! Single-session RDP server for the current interactive anyOS desktop.
#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::{ipc, net, println, process, sys, String};
use core::fmt::Write;
use libconf_schema::{manifest, RegistryScope, ServiceSchema};
use libsvc::ServiceLifecycle;

use librdp_config as config;
mod desktop;
mod protocol;
mod transport;

const MANIFEST: libconf_schema::RegistryManifest<'static> =
    manifest("rdpd", RegistryScope::System, 1, &[], &[], &[]);
const REGISTRY: ServiceSchema<'static> = ServiceSchema::new("rdpd", &MANIFEST);
const INVALID: u32 = u32::MAX;

fn authenticate(policy: &config::Policy, token: u32, name: &str, password: &str) -> bool {
    let uid = token as u16;
    if name.is_empty()
        || name.len() > 32
        || name.contains('\0')
        || password.is_empty()
        || password.len() > 64
        || password.contains('\0')
        || !policy.allows(uid, name)
        || process::desktop_session() != Some(token)
    {
        return false;
    }
    let mut buffer = [0; 33];
    let len = process::getusername(uid, &mut buffer);
    buffer.get(..len as usize) == Some(name.as_bytes())
        && config::load() == *policy
        && process::authenticate(name, password)
        && process::getuid() == uid
        && process::desktop_session() == Some(token)
}

fn serve(
    id: u32,
    policy: &config::Policy,
    token: u32,
    active: &mut bool,
) -> Result<(), &'static str> {
    let socket = transport::Socket::new(id, token);
    let mut link = transport::Transport::new(&socket);
    let mut screen = desktop::Desktop::new(token)?;
    let (width, height) = screen.size();
    #[cfg(target_os = "none")]
    let _ = libvideo_encoder::anyos::register();
    // Advertise the graphics channel only after a local encoder opens.
    // The portable encoder is for explicit interop testing on machines
    // without video hardware and can cost more bandwidth than bitmaps.
    let mut encoder = if policy.software_avc {
        libvideo_encoder::Encoder::new(width, height)
    } else {
        libvideo_encoder::Encoder::hardware(width, height)
    }
    .ok();
    let auth = |name: &str, password: &str| authenticate(policy, token, name, password);
    let mut session = if encoder.is_some() {
        protocol::Session::accept_with_avc420(&mut link, width, height, auth)?
    } else {
        protocol::Session::accept(&mut link, width, height, auth)?
    };
    let mut using_avc = false;
    *active = true;
    println!(
        "rdpd: active {}x{} TLS={}",
        width,
        height,
        if socket.accelerated() {
            "AES-GCM (AES-NI + PCLMUL)"
        } else {
            "portable"
        }
    );
    let mut last = sys::uptime_ms().wrapping_sub(1000);
    let mut last_input = sys::uptime_ms();
    let mut frame = process::desktop_frame();
    while process::desktop_session() == Some(token) {
        // Drain bursts before capture, with a bound to avoid starving display.
        for _ in 0..32 {
            if !socket.readable() {
                break;
            }
            socket.timeout(2500);
            session.read_input(&mut link, |input| screen.input(input))?;
            last_input = sys::uptime_ms();
        }
        let now = sys::uptime_ms();
        let current = process::desktop_frame();
        let avc = session.avc420_ready();
        if avc != using_avc {
            using_avc = avc;
            // The new surface has no frame history. Start with an IDR or
            // a complete bitmap even if the foreground app is stationary.
            screen.input(protocol::Input::Refresh);
            let mode = match (avc, encoder.as_ref()) {
                (false, _) => "bitmap",
                (true, Some(device)) if device.is_hardware() => "AVC420 hardware",
                (true, Some(_)) => "AVC420 software",
                _ => return Err("AVC420 negotiated without encoder"),
            };
            println!("rdpd: graphics {}", mode);
        }
        // Follow the compositor instead of running a second 60 Hz timer
        // out of phase. Periodically recheck direct scanouts and mode changes.
        if current != frame || screen.needs_refresh() || now.wrapping_sub(last) >= 500 {
            frame = current;
            last = now;
            socket.timeout(10_000);
            if using_avc {
                let enc = encoder.as_mut().ok_or("missing video encoder")?;
                screen.update_video(|pixels, previous, stride, key| {
                    let unit = enc
                        .encode_against(pixels, previous, stride, key)
                        .map_err(|_| "AVC420 encode failed")?;
                    if process::desktop_session() != Some(token) {
                        return Err("session changed");
                    }
                    session.send_avc420(&mut link, unit, 0)
                })?;
            } else {
                screen.update(&mut session, &mut link)?;
            }
        }
        if !socket.readable() {
            process::sleep(if now.wrapping_sub(last_input) < 300 {
                1
            } else {
                4
            });
        }
    }
    Ok(())
}

fn open(port: u16) -> Result<u32, &'static str> {
    let bytes = transport::new_identity().ok_or("rng_unavailable")?;
    let mut fingerprint = String::new();
    for b in bytes {
        let _ = write!(fingerprint, "{:02x}", b);
    }
    let listener = net::tcp_listen(port, 2);
    if listener == INVALID {
        return Err("listen_failed");
    }
    if REGISTRY.write_string("fingerprint", &fingerprint).is_err() {
        net::tcp_close(listener);
        return Err("fingerprint_unavailable");
    }
    println!("rdpd: listening on TCP {} (TLS)", port);
    Ok(listener)
}

struct Child {
    tid: u32,
    socket: u32,
    token: u32,
}

fn main() {
    if process::getuid() != 0 {
        return;
    }
    let mut lifecycle = ServiceLifecycle::connect("rdpd").ok();
    let pipe = ipc::pipe_create("rdpd");
    if pipe == INVALID || pipe == 0 {
        return;
    }
    if let Some(svc) = lifecycle.as_mut() {
        let _ = svc.notify_ready();
        let _ = svc.set_health("disabled");
    }
    let mut policy = config::Policy::default();
    let mut listener = INVALID;
    let mut child: Option<Child> = None;
    let mut checked = sys::uptime_ms().wrapping_sub(10_000);
    let mut retry = checked;
    let mut failures = 0u32;
    let mut throttle = checked;
    let mut first = true;
    loop {
        let mut buf = [0; 64];
        let n = ipc::pipe_read(pipe, &mut buf) as usize;
        let reload = buf
            .get(..n)
            .is_some_and(|s| s.windows(6).any(|w| w == b"reload"));
        let now = sys::uptime_ms();
        let mut revoke = false;
        if reload || now.wrapping_sub(checked) >= if policy.enabled { 1000 } else { 5000 } {
            checked = now;
            let fresh = config::load();
            if first || policy != fresh {
                first = false;
                revoke = true;
                if listener != INVALID {
                    net::tcp_close(listener);
                    listener = INVALID;
                }
                transport::clear();
                let _ = REGISTRY.write_string("fingerprint", "");
                policy = fresh;
                retry = now.wrapping_sub(10_000);
                if !policy.enabled {
                    println!("rdpd: disabled");
                    if let Some(svc) = lifecycle.as_mut() {
                        let _ = svc.set_health("disabled");
                    }
                }
            }
        }
        // anyOS uses system-wide socket IDs. The parent is the sole closer,
        // including after forced logout or a failed handshake in the child.
        if let Some(ref c) = child {
            let code = process::try_waitpid(c.tid);
            if code != process::STILL_RUNNING
                || revoke
                || process::desktop_session() != Some(c.token)
            {
                if code == process::STILL_RUNNING {
                    process::kill(c.tid);
                    process::waitpid(c.tid);
                }
                net::tcp_close(c.socket);
                child = None;
                if code == 0 || revoke {
                    failures = 0;
                } else {
                    failures = (failures + 1).min(5);
                    throttle = now;
                }
            }
        }
        if policy.enabled && listener == INVALID && now.wrapping_sub(retry) >= 5000 {
            retry = now;
            let status = match open(policy.port) {
                Ok(id) => {
                    listener = id;
                    "listening"
                }
                Err(reason) => {
                    transport::clear();
                    println!("rdpd: {}", reason);
                    reason
                }
            };
            if let Some(svc) = lifecycle.as_mut() {
                let _ = svc.set_health(status);
            }
        }
        if listener == INVALID {
            process::sleep(200);
            continue;
        }
        let (id, _, _) = net::tcp_accept_nowait(listener);
        if id == INVALID {
            process::sleep(20);
            continue;
        }
        let Some(token) = process::desktop_session() else {
            net::tcp_close(id);
            continue;
        };
        if child.is_some()
            || !policy.users.iter().any(|(uid, _)| *uid == token as u16)
            || (failures != 0 && now.wrapping_sub(throttle) < (250 << failures))
        {
            net::tcp_close(id);
            continue;
        }
        match process::fork() {
            0 => {
                let mut active = false;
                if let Err(reason) = serve(id, &policy, token, &mut active) {
                    println!("rdpd: session ended ({})", reason);
                }
                process::exit(if active { 0 } else { 1 });
            }
            INVALID => {
                net::tcp_close(id);
            }
            tid => {
                child = Some(Child {
                    tid,
                    socket: id,
                    token,
                })
            }
        }
    }
}
