// SPDX-License-Identifier: MIT
//! Keeps the App Store of the signed-in user current. It only decides when
//! something is due. The program of each source loads, checks and installs.
#![no_std]
#![no_main]
use anyos_std::{fs, process, sys};

anyos_std::entry!(main);

mod schedule;
mod source;

use schedule::Schedule;
use source::SOURCES;

/// Leave the first minutes after signing in to the user. New catalogs are large.
const SETTLE_MS: u32 = 10 * 60_000;
const TICK_MS: u32 = 30_000;
const LOW_PRIORITY: u8 = 20;

/// Seconds since boot, also after the milliseconds have wrapped around.
struct Clock {
    seconds: u64,
    rest: u32,
    last: u32,
}
impl Clock {
    fn now(&mut self) -> u64 {
        let ms = sys::uptime_ms();
        let passed = ms.wrapping_sub(self.last) as u64 + self.rest as u64;
        self.last = ms;
        self.rest = (passed % 1000) as u32;
        self.seconds += passed / 1000;
        self.seconds
    }
}

fn main() {
    // One keeper for each user, also with several sessions.
    let mut home = [0; 160];
    let len = process::gethomedir(process::getuid(), &mut home) as usize;
    let Some(home) = home.get(..len).and_then(|h| core::str::from_utf8(h).ok()).filter(|h| h.starts_with('/')) else {
        return;
    };
    let path = anyos_std::format!("{}/.storekeeper", home.trim_end_matches('/'));
    if fs::stat(&path, &mut [0; 7]) != 0 && fs::write_bytes(&path, b"").is_err() {
        return;
    }
    let Ok(_only) = fs::File::open_with(&path, fs::O_EXLOCK) else { return };
    process::set_priority(0, LOW_PRIORITY);
    process::sleep(SETTLE_MS);
    let mut clock = Clock { seconds: 0, rest: 0, last: sys::uptime_ms() };
    let mut plans = [const { Schedule::new() }; SOURCES.len()];
    loop {
        for (source, plan) in SOURCES.iter().zip(&mut plans) {
            if plan.due(clock.now()) && source.available() {
                let ok = source.run();
                plan.done(clock.now(), ok);
            }
        }
        process::sleep(TICK_MS);
    }
}
