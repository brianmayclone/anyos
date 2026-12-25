//! Where the time of a frame goes when the processor draws it. Only counts
//! with --fps-log, as it has to finish every step before the next begins.

use libgl_client as gl;

pub const NAMES: [&str; 11] = ["world", "shadow", "sky", "terrain", "water", "glass", "weather", "present", "wait", "rules", "chunks"];

#[derive(Default)]
pub struct Phases {
    pub on: bool,
    last: u64,
    spent: [u64; NAMES.len()],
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

impl Phases {
    /// Everything since the last mark belongs to this step.
    pub fn mark(&mut self, step: usize) {
        if !self.on || gl::get_hw_backend() {
            return;
        }
        gl::flush();
        let now = ticks();
        if self.last != 0 {
            self.spent[step] += now.wrapping_sub(self.last);
        }
        self.last = now;
    }

    /// Print milliseconds per frame and begin again.
    pub fn report(&mut self, elapsed: u32, frames: u32) {
        let all: u64 = self.spent.iter().sum();
        if !self.on || all == 0 || frames == 0 {
            return;
        }
        anyos_std::print!("[forger/phases]");
        for (name, spent) in NAMES.iter().zip(self.spent) {
            let tenths = spent as u128 * elapsed as u128 * 10 / all as u128 / frames as u128;
            anyos_std::print!(" {}={}.{}", name, tenths / 10, tenths % 10);
        }
        anyos_std::println!(" ms");
        self.spent = [0; NAMES.len()];
    }
}
