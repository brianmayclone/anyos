//! The folder for Linux programs of root belonged to user 1000 in older
//! versions, and that is also the number of the first account. Everything in it
//! gets the user that is only for these programs.
//!
//! The folder itself says how far this is, also after a power failure:
//! user 1000: not begun, with any mode. Root with 0500: begun, and nobody else
//! gets in.
//! Root with 0700: only the last step is left. `ADMINISTRATOR`: finished.
use super::{folder, names, private, ADMINISTRATOR, DIRECTORY};
use crate::{config::LxeConfig, posix};
use alloc::{collections::VecDeque, format, string::String, vec};
use anyos_std::{fs::{self, Read, Write}, net, println, process};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const BEFORE: u32 = 1000;
/// A copy that has not replaced its file yet
const COPY: &str = ".anyos-new-owner";

const IDLE: u32 = 0;
const MOVING: u32 = 1;
const FAILED: u32 = 2;
const IN_USE: u32 = 3;
/// An earlier start began this, so copies can be left.
static RESUMED: AtomicBool = AtomicBool::new(false);
/// Seconds until the user hears that a program still uses the folder
const PATIENCE: u32 = 60;
static STATE: AtomicU32 = AtomicU32::new(IDLE);

/// What the user reads after `Wait::Failed`
pub const FAILED_TEXT: &str = "Your Linux programs cannot start, because their folder could not be prepared. All files are still there. Free some space, check the disk and restart the computer.";

/// The same for `Wait::InUse`
pub const IN_USE_TEXT: &str = "Your Linux programs cannot start yet, because a program still uses files in their folder. All files are still there. Close it or restart the computer.";

/// Which of both an answer of lxed contains
pub fn explanation(answer: &str) -> Option<&'static str> {
    [FAILED_TEXT, IN_USE_TEXT].into_iter().find(|text| answer.contains(text))
}

/// Why programs of root cannot start, if they cannot.
pub enum Wait {
    Moving,
    Failed,
    /// It goes on by itself as soon as nobody uses the folder.
    InUse,
}

pub fn waiting() -> Option<Wait> {
    match STATE.load(Ordering::Acquire) {
        MOVING => Some(Wait::Moving),
        FAILED => Some(Wait::Failed),
        IN_USE => Some(Wait::InUse),
        _ => None,
    }
}

fn path(config: &LxeConfig) -> String {
    format!("{}/home/lxe-0", config.rootfs)
}

fn closed(st: &[u32; 7]) -> bool {
    st[3] == 0 && posix::shown(st[5] as u16, true) & 0o777 == 0o500
}

/// Whether `prepare` must leave the folder alone.
pub(super) fn unfinished(st: &[u32; 7]) -> bool {
    closed(st) || st[3] == BEFORE
}

/// Call before the first program since the start of the computer. Closes the
/// folder at once. True if `finish` has to follow, which can take long.
pub fn begin(config: &LxeConfig) -> bool {
    let path = path(config);
    let Some(st) = folder(&path).filter(unfinished) else { return false };
    STATE.store(MOVING, Ordering::Release);
    RESUMED.store(closed(&st), Ordering::Relaxed);
    if !closed(&st) {
        // The mode first: root with the old mode would mean that only the last
        // step is left. Until the owner changes, user 1000 can still set
        // another mode, so look at both afterwards.
        let done = fs::chmod(&path, posix::encode(0o500, true)) == 0 && {
            fs::sync();
            fs::chown(&path, 0, 0) == 0
        };
        let sure = done && (folder(&path).is_some_and(|st| closed(&st))
            || fs::chmod(&path, posix::encode(0o500, true)) == 0 && folder(&path).is_some_and(|st| closed(&st)));
        if !sure {
            println!("lxed: cannot close {}", path);
            STATE.store(FAILED, Ordering::Release);
            return false;
        }
        // Before the first file changes
        fs::sync();
    }
    true
}

pub fn finish(config: &LxeConfig) {
    let done = give(config);
    println!("lxed: the folder for Linux programs of root {}", if done { "has its own user now" } else { "is not finished" });
    STATE.store(if done { IDLE } else { FAILED }, Ordering::Release);
}

fn give(config: &LxeConfig) -> bool {
    let path = path(config);
    let mut waited = 0;
    let (left, folders) = loop {
        match net::lxe_give_home() {
            Ok(found) => break found,
            // Somebody still has a file in it open from before.
            Err(net::HOME_IN_USE) => {
                process::sleep(1000);
                waited += 1;
                if waited == PATIENCE {
                    println!("lxed: a program still uses {}", path);
                    STATE.store(IN_USE, Ordering::Release);
                }
            }
            Err(error) => {
                println!("lxed: cannot change the owner in {}: {}", path, error);
                return false;
            }
        }
    };
    STATE.store(MOVING, Ordering::Release);
    if (left != 0 || RESUMED.load(Ordering::Relaxed)) && !separate(&path, folders) {
        return false;
    }
    fs::sync();
    if fs::chmod(&path, posix::encode(0o700, true)) != 0 {
        return false;
    }
    fs::chown(&path, ADMINISTRATOR, ADMINISTRATOR) == 0 && folder(&path).is_some_and(|st| private(&st, ADMINISTRATOR))
}

/// Directly under the new name, and on the disk before anything else happens.
fn copy_contents(from: &str, to: &str) -> bool {
    let (Ok(mut from), Ok(mut to)) = (fs::File::open(from), fs::File::create(to)) else { return false };
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return fs::fsync(to.fd() as i32),
            Ok(n) if to.write_all(&buf[..n]).is_ok() => {}
            _ => return false,
        }
    }
}

/// Folders within folders that `separate` looks at
const DEPTH: u32 = 128;

/// Files that also have a name outside get a copy of their own. Otherwise
/// whoever has the other name could still change them.
///
/// On a damaged disk some names lead nowhere, and folders can contain each
/// other. So it looks at no more folders than the kernel has counted. What it
/// cannot reach stays as it is and does not stop the rest. Returns false if a
/// copy is not possible.
fn separate(top: &str, folders: u32) -> bool {
    let mut waiting = VecDeque::from([(String::from(top), 0u32)]);
    let (mut seen, mut unreached, mut done) = (0u32, 0u32, true);
    while let Some((dir, depth)) = waiting.pop_front() {
        seen += 1;
        let Some(names) = names(&dir) else { unreached += 1; continue };
        let copy = format!("{dir}/{COPY}");
        let _ = fs::unlink(&copy);
        for name in names.iter().filter(|name| *name != COPY) {
            let path = format!("{dir}/{name}");
            let mut st = [0u32; 7];
            if fs::lstat(&path, &mut st) != 0 {
                unreached += 1;
            } else if st[2] & 1 != 0 {
                continue;
            } else if st[0] == DIRECTORY {
                if depth < DEPTH && seen + (waiting.len() as u32) < folders {
                    waiting.push_back((path, depth + 1));
                } else {
                    unreached += 1;
                }
            } else if st[3] == BEFORE {
                // It never gets the rights of its owner for others.
                let mode = posix::shown(st[5] as u16, false) & 0o755;
                let replaced = copy_contents(&path, &copy)
                    && fs::chown(&copy, ADMINISTRATOR, ADMINISTRATOR) == 0
                    && fs::chmod(&copy, posix::encode(mode, false)) == 0
                    && net::lxe_before_rename(&copy)
                    && fs::rename(&copy, &path) == 0;
                if !replaced {
                    println!("lxed: cannot copy {}", path);
                    let _ = fs::unlink(&copy);
                }
                done &= replaced;
            }
        }
    }
    if unreached != 0 {
        println!("lxed: {} entries in {} cannot be reached and stay as they are", unreached, top);
    }
    done
}
