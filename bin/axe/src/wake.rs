//! An app without a window. It takes the messages that wait for it, shows
//! notifications and ends. Nothing else it asks for is carried out.
use crate::running::Running;
use crate::session::{badge, event, message, network, system, word, Notices, BASE, MAX_MESSAGE, NOTICE, ROOTFS, SHOWN_MS};
use anyos_std::net::{LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, String, Vec};
use libanyui_client as ui;

/// The app ends by itself long before.
const LIMIT_MS: u32 = 150_000;
/// When the user opens the app, it has this time to save.
const CLOSE_MS: u32 = 4_000;

pub fn run(package: &str) -> Result<(), String> {
    // It runs, and gets its messages there.
    let Some(running) = Running::unseen(package) else { return Ok(()) };
    let record = crate::apps::verified(package)?;
    let _ = anyos_std::ui::window::compositor_channel();
    if !ui::init() {
        return Err("Display unavailable".into());
    }
    let icon = libaxe::store_dir()
        .and_then(|store| crate::store::desktop::icon_of(&store, package))
        .and_then(|path| ui::Icon::from_ico_bytes(&fs::read_to_vec(&path).ok()?, 128))
        .filter(|icon| icon.width == 128 && icon.height == 128)
        .map(|icon| badge(&icon.pixels.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>()));
    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let listener = LxeStream::listen(&socket).map_err(|code| format!("Connection failed ({code})"))?;
    let args = format!(
        "{BASE}/tree /home/axe-{}/{package} installed {socket} 420 800 160 {} +WAKE=1",
        process::getuid(),
        system(network())
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        fs::unlink(&endpoint);
        return Err("The Android runtime is not installed.".into());
    }
    let mut stream = None::<LxeStream>;
    let mut input = Vec::new();
    let mut notices = Notices::new();
    let start = sys::uptime_ms();
    let mut asked = None;
    let mut shown = None;
    let status = loop {
        if let Some(other) = listener.accept().ok().flatten() {
            if stream.is_none() {
                stream = Some(other);
            } else {
                crate::services::answer(&other, false);
            }
        }
        let status = process::try_waitpid(tid);
        if let Some(stream) = &stream {
            if receive(stream, &mut input).is_none() {
                process::kill(tid);
            }
            while let Some((kind, data)) = next(&mut input) {
                if kind == message::NOTIFY {
                    println!("AXE_WAKE_NOTICE {}", package);
                    notices.show(&record.title, icon.as_ref(), &data);
                    shown = Some(sys::uptime_ms());
                }
            }
        }
        // Looked for messages once more after the end.
        if status != process::STILL_RUNNING {
            break status;
        }
        if let Some(number) = notices.clicked() {
            open(package, number);
        }
        let now = sys::uptime_ms();
        if asked.is_none() && running.wanted() {
            asked = Some(now);
            let mut close = [0; 32];
            close[..4].copy_from_slice(&event::CLOSE.to_le_bytes());
            if !stream.as_ref().is_some_and(|s| s.write(&close) == 32) {
                process::kill(tid);
            }
        }
        if now.wrapping_sub(start) > LIMIT_MS || asked.is_some_and(|since| now.wrapping_sub(since) > CLOSE_MS) {
            process::kill(tid);
        }
        process::sleep(50);
    };
    fs::unlink(&endpoint);
    println!("AXE_WAKE_ENDED {} {}", package, status);
    // The app can start again while its notification is still there.
    drop(running);
    while shown.is_some_and(|since| sys::uptime_ms().wrapping_sub(since) < SHOWN_MS + 1_000) {
        if let Some(number) = notices.clicked() {
            open(package, number);
            break;
        }
        process::sleep(50);
    }
    Ok(())
}

/// Start the app with its window. It waits until the one without has ended.
fn open(package: &str, number: u32) {
    println!("AXE_WAKE_OPEN {}", package);
    let tid = process::spawn("/System/bin/axe", &format!("axe open-with {package} {NOTICE}{number}"));
    if tid != 0 && tid != u32::MAX {
        process::detach(tid);
    }
}

/// None if the app breaks the rules.
fn receive(stream: &LxeStream, input: &mut Vec<u8>) -> Option<()> {
    let mut chunk = [0; 16384];
    while stream.available().is_some_and(|n| n > 0) {
        let mut fds = [0; LXE_MAX_FDS];
        let Ok((n, count)) = stream.receive(&mut chunk, &mut fds) else { break };
        fds[..count].iter().for_each(|fd| {
            fs::close(*fd);
        });
        if n == 0 {
            break;
        }
        input.extend_from_slice(&chunk[..n]);
        if input.len() > 2 * MAX_MESSAGE {
            return None;
        }
    }
    Some(())
}

fn next(input: &mut Vec<u8>) -> Option<(u32, Vec<u8>)> {
    let (kind, length) = (word(input, 0)?, word(input, 1)? as usize);
    if length > MAX_MESSAGE {
        input.clear();
        return None;
    }
    let data = input.get(8..8 + length)?.to_vec();
    input.drain(..8 + length);
    Some((kind, data))
}
