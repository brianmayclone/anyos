//! searchd — keeps the index for the search for files.
//!
//! It starts with the desktop, runs as the user who signed in and ends with
//! the session. The index is a private file of that user, and whoever
//! searches reads it with their own rights: there is no service to ask.
//! See `docs/searchd-api.md`.

#![no_std]
#![no_main]

mod pace;
mod read;
mod store;
mod walk;

use anyos_std::{process, println, sys, String};

anyos_std::entry!(main);

/// The desktop comes first after signing in.
const FIRST_WAIT_MS: u32 = 45_000;
/// Between two looks at all files
const LOOK_AGAIN_MS: u32 = 5 * 60_000;
/// A look takes at most this part of the time.
const SHARE: u32 = 20;
/// While files wait to be read
const NEXT_PART_MS: u32 = 3_000;

/// An index of all users that older versions kept
const OLD_INDEX: &str = "/System/sysdb/search.db";

fn main() {
    if process::getuid() == 0 {
        anyos_std::fs::unlink(OLD_INDEX);
    }
    // Root passes every check of the rights of a file. This program must
    // not: it would read the files of all users.
    if !process::give_up_administrator() {
        println!("searchd: cannot give up the rights of an administrator, no index");
        return;
    }
    process::set_priority(0, 1);
    let Some(home) = home() else { return };
    let Some(store) = store::Store::open(&home) else {
        println!("searchd: no private folder for the index, or another session keeps it");
        return;
    };
    process::sleep(FIRST_WAIT_MS);
    store.check();
    loop {
        while saving_power() {
            process::sleep(LOOK_AGAIN_MS);
        }
        let start = sys::uptime_ms();
        let done = walk::round(&home, &store);
        let took = sys::uptime_ms().wrapping_sub(start);
        process::sleep(match done {
            walk::Done::MoreToRead => NEXT_PART_MS,
            walk::Done::Complete => LOOK_AGAIN_MS.max(took.saturating_mul(SHARE)),
        });
    }
}

fn home() -> Option<String> {
    let mut buf = [0u8; 256];
    let n = process::gethomedir(process::getuid(), &mut buf) as usize;
    core::str::from_utf8(buf.get(..n)?).ok().filter(|h| h.starts_with('/')).map(String::from)
}

/// A battery that runs low is for the user.
fn saving_power() -> bool {
    sys::power_sources().is_some_and(|p| {
        p.present.is_some_and(|n| n > 0) && p.plugged_in == Some(false) && p.percent.is_none_or(|n| n < 40)
    })
}
