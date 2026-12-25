//! Keeps the desktop running. This process stays root and never touches the
//! screen. The desktop is its child and takes the identity of the user who
//! signs in. An identity cannot be taken back, so the desktop of a standard
//! user ends at sign-out and a new one shows the login screen.

use alloc::format;

use anyos_std::{println, process, sys};

const DESKTOP: &str = "/System/compositor/compositor";
/// Marks a sign-out in the exit code. The rest is the place of the pointer.
const SIGNED_OUT: u32 = 1 << 30;
const COORDINATE: u32 = (1 << 15) - 1;
/// A desktop that ends sooner than this waits before it starts again.
const SHORT_LIFE_MS: u32 = 10_000;
const RETRY_MS: u32 = 2_000;

/// How this process was started
pub(super) struct Start {
    pub setup: bool,
    /// Not the first desktop since the computer started: the services run,
    /// and the pointer appears where it was.
    pub again: Option<(i32, i32)>,
}

/// None in the process that watches the others.
pub(super) fn start() -> Option<Start> {
    let mut buf = [0u8; process::ARGS_MAX];
    let args = process::args(&mut buf);
    let has = |word: &str| args.split_ascii_whitespace().any(|w| w == word);
    let setup = has("setupmode");
    if has("first") {
        return Some(Start { setup, again: None });
    }
    if let Some(code) = args.split_ascii_whitespace().find_map(|w| w.strip_prefix("again=")) {
        let code = code.parse().unwrap_or(0);
        return Some(Start { setup, again: Some(pointer(code)) });
    }
    None
}

fn pointer(code: u32) -> (i32, i32) {
    ((code >> 15 & COORDINATE) as i32, (code & COORDINATE) as i32)
}

/// Ends the desktop with all programs and services of the session.
pub(super) fn sign_out(x: i32, y: i32) -> ! {
    let place = |v: i32| v.clamp(0, COORDINATE as i32) as u32;
    process::exit(SIGNED_OUT | place(x) << 15 | place(y))
}

/// The starter of programs is not a child of the desktop. After a crash it
/// would keep the programs of the user running behind the login screen.
fn end_session() {
    /// Size of an entry, then place and length of the name in it
    const ENTRY: usize = 80;
    const NAME: core::ops::Range<usize> = 8..32;
    for entry in sys::threads().unwrap_or_default().chunks_exact(ENTRY) {
        let name = entry[NAME].split(|&b| b == 0).next().unwrap_or(&[]);
        if name == b"Sessionhost" {
            process::kill(u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]));
        }
    }
}

pub(super) fn watch() {
    let mut buf = [0u8; process::ARGS_MAX];
    let setup = process::args(&mut buf).split_ascii_whitespace().any(|w| w == "setupmode");
    let mode = if setup { " setupmode" } else { "" };
    sys::set_critical();
    let mut args = format!("compositor first{}", mode);
    loop {
        let start = sys::uptime_ms();
        let tid = process::spawn(DESKTOP, &args);
        let code = if tid == 0 || tid == u32::MAX { u32::MAX } else { process::waitpid(tid) };
        let signed_out = code & !(COORDINATE << 15 | COORDINATE) == SIGNED_OUT;
        let reason = if signed_out { "signed out" } else { "failed" };
        println!("compositor: desktop {} ended ({}), starting again", tid, reason);
        end_session();
        if !signed_out && sys::uptime_ms().wrapping_sub(start) < SHORT_LIFE_MS {
            process::sleep(RETRY_MS);
        }
        // The installer has no services and starts from the beginning.
        args = if setup {
            format!("compositor first{}", mode)
        } else {
            format!("compositor again={}", if signed_out { code } else { 0 })
        };
    }
}
