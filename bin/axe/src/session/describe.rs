//! What the installer learns about a package from Android itself.
use super::protocol::{message, text, word, MAX_MESSAGE};
use super::{BASE, ROOTFS};
use anyos_std::net::{LxeStream, LXE_MAX_FDS};
use anyos_std::{format, fs, println, process, sys, String, Vec};

/// What the installer wants to know about a package.
pub struct Description {
    pub title: String,
    pub icon: Option<Vec<u8>>,
    pub files: Accepted,
}

/// Which files an app opens, and takes when they are shared with it.
#[derive(Default)]
pub struct Accepted {
    /// Extensions of the files it can show, separated by commas, or `*`.
    pub opens: String,
    /// The same for files that are shared with it: one file, and several at once.
    pub shares: [String; 2],
    /// Endings with their MIME types for the `Info.conf`, see docs/file-types.md.
    pub types: String,
}
pub(super) fn accepted(data: &[u8]) -> Accepted {
    let mut lists = data.split(|b| *b == b'\n');
    let mut next = |also: &str| -> String {
        lists.next().unwrap_or_default().iter().take(12288).map(|b| *b as char)
            .filter(|c| c.is_ascii_alphanumeric() || "*-_+".contains(*c) || also.contains(*c)).collect()
    };
    let (opens, shares) = (next(","), [next(","), next(",")]);
    let mut types = next(" ./=");
    // An entry that was cut off at the end would be wrong.
    if types.len() == 12288 {
        types.truncate(types.rfind(' ').unwrap_or(0));
    }
    Accepted { opens, shares, types }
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
        return Err(crate::apps::NO_RUNTIME.into());
    }
    let (mut input, mut chunk) = (Vec::new(), [0; 16384]);
    let (mut stream, mut status) = (None::<LxeStream>, process::STILL_RUNNING);
    let start = sys::uptime_ms();
    let mut late = false;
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
            late = true;
            process::kill(tid);
        }
        process::sleep(5);
        status = process::try_waitpid(tid);
    }
    fs::unlink(&endpoint);
    let (mut title, mut icon, mut files, mut failure) = (String::new(), None, Accepted::default(), String::new());
    let mut rest = &input[..];
    while let (Some(kind), Some(length)) = (word(rest, 0), word(rest, 1)) {
        let Some(data) = rest.get(8..).and_then(|r| r.get(..length as usize)) else { break };
        match kind {
            message::TITLE => title = String::from(text(data, 60).trim()),
            message::ICON if data.len() == 128 * 128 * 4 => icon = Some(data.to_vec()),
            message::OPENS => {
                files = accepted(data);
            }
            message::FAILED => failure = text(data, 300),
            _ => {}
        }
        rest = &rest[8 + length as usize..];
    }
    if status != 0 {
        println!("AXE_DESCRIBE {} {}", status, failure);
        return Err(if late {
            "Checking the app took too long. Try again when the computer is less busy.".into()
        } else {
            "Android cannot read this app.".into()
        });
    }
    Ok(Description { title, icon, files })
}
