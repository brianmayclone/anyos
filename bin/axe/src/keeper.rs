//! Looks after the services that all apps share. They run while an app needs
//! them, and all the time if the user allowed messages. Then an app that is
//! closed starts without a window when a message for it arrives.
use crate::running::Running;
use crate::services::NAME;
use crate::session::{event, message, network, system, text, word, BASE, ROOTFS};
use libaxe::messages;
use anyos_std::net::{LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, String, Vec};

/// Leave the first moments after signing in to the desktop.
const SETTLE_MS: u32 = 15_000;
const TICK_MS: u32 = 200;
const LOOK_MS: u32 = 2_000;
/// Services that fail start again after this time, then after twice the time.
const AGAIN_MS: u32 = 5_000;
const AGAIN_MAX_MS: u32 = 600_000;
/// So many apps without a window at the same time are enough.
const MAX_APPS: usize = 4;
/// The services only send names.
const MAX_LENGTH: usize = 256;

/// `login`: the desktop has just started, and nobody needs the services now.
pub fn run(login: bool) {
    if login {
        process::sleep(SETTLE_MS);
        // Only does something after an update of anyOS.
        crate::ahead::start();
        if messages() != Some(true) {
            return;
        }
    }
    // One for each user. It hears of further starts.
    let Ok(Some(only)) = Running::enter("keeper", "") else { return };
    let mut wait = AGAIN_MS;
    loop {
        let start = sys::uptime_ms();
        let status = keep(&only);
        println!("AXE_SERVICES_ENDED {}", status);
        let ran = sys::uptime_ms().wrapping_sub(start);
        if only.requests().is_empty() {
            if messages() != Some(true) {
                return;
            }
            // An app that needs them does not wait for the rest of the time.
            let end = sys::uptime_ms();
            while sys::uptime_ms().wrapping_sub(end) < wait && only.requests().is_empty() {
                process::sleep(500);
            }
        } else if ran < 1_000 {
            process::sleep(500);
        }
        wait = if ran > AGAIN_MAX_MS { AGAIN_MS } else { (wait * 2).min(AGAIN_MAX_MS) };
    }
}

fn tell(stream: &LxeStream, kind: i32, value: i32) {
    let mut bytes = [0; 32];
    bytes[..4].copy_from_slice(&kind.to_le_bytes());
    bytes[4..8].copy_from_slice(&value.to_le_bytes());
    // Short and rare, so there is always room.
    if stream.write(&bytes) != 32 {
        println!("AXE_KEEPER_NOT_HEARD {}", kind);
    }
}

/// Run the services until they end by themselves.
fn keep(only: &Running) -> u32 {
    if crate::apps::prepare_start().is_err() {
        return u32::MAX;
    }
    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let Ok(listener) = LxeStream::listen(&socket) else { return u32::MAX };
    let (mut online, mut allowed) = (network(), messages());
    let args = format!(
        "{BASE}/tree /home/axe-{}/{NAME} {BASE}/tree/product/app/gms/gms.apk {socket} 420 800 160 +SERVICES=1 {}",
        process::getuid(),
        system(online)
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        fs::unlink(&endpoint);
        return u32::MAX;
    }
    let mut stream = None::<LxeStream>;
    let mut input = Vec::new();
    let mut apps: Vec<(u32, String)> = Vec::new();
    let mut looked = sys::uptime_ms();
    let status = loop {
        if stream.is_none() {
            stream = listener.accept().ok().flatten();
        }
        let now = sys::uptime_ms();
        let look = now.wrapping_sub(looked) > LOOK_MS;
        if look {
            looked = now;
            // They already run.
            only.requests();
        }
        if let Some(stream) = &stream {
            receive(stream, &mut input);
            while let Some(package) = next(&mut input) {
                wake(package, &mut apps);
            }
            if look {
                if network() != online {
                    online = network();
                    tell(stream, event::NETWORK, online);
                }
                if messages() != allowed {
                    allowed = messages();
                    tell(stream, event::MESSAGES, (allowed == Some(true)) as i32);
                }
            }
        }
        apps.retain(|(tid, _)| process::try_waitpid(*tid) == process::STILL_RUNNING);
        let status = process::try_waitpid(tid);
        if status != process::STILL_RUNNING {
            break status;
        }
        process::sleep(TICK_MS);
    };
    fs::unlink(&endpoint);
    status
}

fn receive(stream: &LxeStream, input: &mut Vec<u8>) {
    let mut chunk = [0; 1024];
    while stream.available().is_some_and(|n| n > 0) && input.len() < 1 << 16 {
        let mut fds = [0; LXE_MAX_FDS];
        let Ok((n, count)) = stream.receive(&mut chunk, &mut fds) else { return };
        fds[..count].iter().for_each(|fd| {
            fs::close(*fd);
        });
        if n == 0 {
            return;
        }
        input.extend_from_slice(&chunk[..n]);
    }
}

/// The next app to wake. Everything else the services may send is dropped.
fn next(input: &mut Vec<u8>) -> Option<String> {
    while let (Some(kind), Some(length)) = (word(input, 0), word(input, 1)) {
        let length = length as usize;
        if length > MAX_LENGTH {
            input.clear();
            return None;
        }
        let name = text(input.get(8..8 + length)?, MAX_LENGTH);
        input.drain(..8 + length);
        if kind == message::WAKE {
            return Some(name);
        }
    }
    None
}

fn wake(package: String, apps: &mut Vec<(u32, String)>) {
    if !crate::repo::valid_id(&package) || crate::apps::find(&package).is_none() {
        println!("AXE_WAKE_UNKNOWN");
        return;
    }
    if apps.len() >= MAX_APPS || apps.iter().any(|(_, name)| *name == package) {
        return;
    }
    let tid = process::spawn("/System/bin/axe", &format!("axe wake {}", package));
    if tid != 0 && tid != u32::MAX {
        println!("AXE_WAKE {}", package);
        apps.push((tid, package));
    }
}
