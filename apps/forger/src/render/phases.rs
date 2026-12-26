//! Where the time of a frame goes. Only counts with --fps-log. Without a
//! graphics card every step is finished before the next begins; with one it
//! is the time of the processor, and the card shows up where one waits for it.

use alloc::string::String;
use core::fmt::Write;

use libgl_client as gl;

/// `card` is the end of a picture: what the graphics card still draws, and the
/// way back. `present` hands it to the window, `wait` is all between pictures.
pub const NAMES: [&str; 15] = ["world", "shadow", "sky", "terrain", "water", "glass", "weather", "present", "wait", "rules", "chunks", "near", "distant", "movers", "card"];

#[derive(Default)]
pub struct Phases {
    pub on: bool,
    last: u64,
    spent: [u64; NAMES.len()],
    /// The picture under way, and the slowest one since the last report.
    present: [u64; NAMES.len()],
    slowest: [u64; NAMES.len()],
}

#[cfg(target_arch = "aarch64")]
fn ticks() -> u64 {
    let now: u64;
    // SAFETY: programs may read the counter of the system.
    unsafe { core::arch::asm!("mrs {}, cntvct_el0", out(reg) now, options(nomem, nostack)) };
    now
}

#[cfg(target_arch = "x86_64")]
fn ticks() -> u64 {
    // SAFETY: the counter belongs to every x86-64 processor.
    unsafe { core::arch::x86_64::_rdtsc() }
}

/// Browsers have no counter that is finer and cheap.
#[cfg(target_arch = "wasm32")]
fn ticks() -> u64 {
    anyos_std::sys::uptime_ms() as u64
}

impl Phases {
    /// Everything since the last mark belongs to this step.
    pub fn mark(&mut self, step: usize) {
        if !self.on {
            return;
        }
        if !gl::get_hw_backend() {
            gl::flush();
        }
        let now = ticks();
        if self.last != 0 {
            let spent = now.wrapping_sub(self.last);
            self.spent[step] += spent;
            self.present[step] += spent;
        }
        self.last = now;
    }

    /// A picture is finished.
    pub fn next(&mut self) {
        let done = core::mem::take(&mut self.present);
        if done.iter().sum::<u64>() > self.slowest.iter().sum() {
            self.slowest = done;
        }
    }

    /// Milliseconds per frame as a line, and begin again.
    pub fn report(&mut self, elapsed: u32, frames: u32) -> Option<String> {
        let all: u64 = self.spent.iter().sum();
        if !self.on || all == 0 || frames == 0 {
            return None;
        }
        let mut line = String::from("[forger/phases]");
        for (name, spent) in NAMES.iter().zip(self.spent) {
            let tenths = spent as u128 * elapsed as u128 * 10 / all as u128 / frames as u128;
            let _ = write!(line, " {}={}.{}", name, tenths / 10, tenths % 10);
        }
        let _ = write!(line, " ms, slowest");
        for (name, spent) in NAMES.iter().zip(core::mem::take(&mut self.slowest)) {
            let whole = spent as u128 * elapsed as u128 / all as u128;
            if whole > 2 {
                let _ = write!(line, " {}={}", name, whole);
            }
        }
        self.spent = [0; NAMES.len()];
        Some(line)
    }
}
