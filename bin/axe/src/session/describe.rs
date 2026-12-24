//! What the installer learns about a package from Android itself.
use super::protocol::{message, text, word, MAX_MESSAGE};
use super::{BASE, ROOTFS};
use anyos_std::net::{LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, String, Vec};

/// What the installer wants to know about a package.
pub struct Description {
    pub title: String,
    pub icon: Option<Vec<u8>>,
    /// Extensions of the files it can show, separated by commas, or `*`.
    pub opens: String,
    /// The same for files that are shared with it: one file, and several at once.
    pub shares: [String; 2],
}

/// Extensions of the files an app opens, and takes when they are shared with it.
pub(super) fn accepted(data: &[u8]) -> (String, [String; 2]) {
    let mut lists = data.split(|b| *b == b'\n').map(|list| {
        list.iter().take(8192).map(|b| *b as char)
            .filter(|c| c.is_ascii_alphanumeric() || "*,-_+".contains(*c)).collect::<String>()
    });
    let mut next = || lists.next().unwrap_or_default();
    (next(), [next(), next()])
}

/// Read name, icon and file types of a package. Its own code does not run.
pub fn describe(package: &str, apk: &str) -> Result<Description, String> {
    let socket = format!("/tmp/axe-{}", process::getpid());
    let endpoint = format!("{ROOTFS}{socket}");
    fs::unlink(&endpoint);
    let listener = LxeStream::listen(&socket).map_err(|code| format!("The Android runtime is not reachable ({code})."))?;
    let args = format!(
        "{BASE}/tree /home/axe-{}/{package} {apk} {socket} 420 800 320 AXE_DESCRIBE=1",
        process::getuid()
    );
    let tid = process::lxe_spawn(&format!("{ROOTFS}{BASE}/enter"), &args);
    if tid == 0 || tid == u32::MAX {
        fs::unlink(&endpoint);
        return Err("The Android runtime is not installed.".into());
    }
    let (mut input, mut chunk) = (Vec::new(), [0; 16384]);
    let (mut stream, mut status) = (None::<LxeStream>, process::STILL_RUNNING);
    let start = sys::uptime_ms();
    loop {
        let ended = status != process::STILL_RUNNING;
        if stream.is_none() {
            stream = listener.accept().ok().flatten();
        }
        if let Some(stream) = &stream {
            while stream.available().is_some_and(|n| n > 0) && input.len() < MAX_MESSAGE {
                let mut fds = [0; LXE_MAX_FDS];
                let Ok((n, count)) = stream.receive(&mut chunk, &mut fds) else { break };
                fds[..count].iter().for_each(|fd| {
                    fs::close(*fd);
                });
                if n == 0 {
                    break;
                }
                input.extend_from_slice(&chunk[..n]);
            }
        }
        // Read once more after the end: the last message may still wait.
        if ended {
            break;
        }
        if sys::uptime_ms().wrapping_sub(start) > 60_000 {
            process::kill(tid);
        }
        process::sleep(5);
        status = process::try_waitpid(tid);
    }
    fs::unlink(&endpoint);
    let (mut title, mut icon, mut opens, mut shares, mut failure) = (String::new(), None, String::new(), <[String; 2]>::default(), String::new());
    let mut rest = &input[..];
    while let (Some(kind), Some(length)) = (word(rest, 0), word(rest, 1)) {
        let Some(data) = rest.get(8..).and_then(|r| r.get(..length as usize)) else { break };
        match kind {
            message::TITLE => title = String::from(text(data, 60).trim()),
            message::ICON if data.len() == 128 * 128 * 4 => icon = Some(data.to_vec()),
            message::OPENS => {
                (opens, shares) = accepted(data);
            }
            message::FAILED => failure = text(data, 300),
            _ => {}
        }
        rest = &rest[8 + length as usize..];
    }
    if status != 0 {
        println!("AXE_DESCRIBE {} {}", status, failure);
        return Err("Android cannot read this app.".into());
    }
    Ok(Description { title, icon, opens, shares })
}
