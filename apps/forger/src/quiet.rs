//! Measuring without the log of the system, which slows everything down.
//! With --quiet=SECONDS the reports of the pictures are kept meanwhile and
//! printed afterwards.

use alloc::string::String;
use alloc::vec::Vec;

/// With --measure=SECONDS the game plays so long once its world has loaded, tells
/// how fast it was and who drew it, and ends by itself.
#[derive(Default)]
pub struct Measure {
    left: Option<u32>,
    /// Seconds in the world so far.
    seen: u32,
    frames: u32,
    spent: u32,
    worst: u32,
}

/// Seconds the world gets to load.
const LOADING: u32 = 5;

impl Measure {
    pub fn from(options: &str) -> Self {
        Self { left: crate::options::number(options, "--measure="), ..Self::default() }
    }

    /// Another second is over, with its pictures, its length and the longest picture in ms.
    pub fn second(&mut self, frames: u32, elapsed: u32, worst: u32, card: bool) {
        let Some(left) = self.left else { return };
        self.seen += 1;
        if self.seen <= LOADING {
            return;
        }
        self.frames += frames;
        self.spent += elapsed;
        self.worst = self.worst.max(worst);
        if self.seen < LOADING + left {
            return;
        }
        let tenths = self.frames * 10_000 / self.spent.max(1);
        anyos_std::println!("forger: measured, drawn by the {}", if card { "card" } else { "processor" });
        anyos_std::println!("forger: measured, {}.{} pictures per second, longest picture {} ms", tenths / 10, tenths % 10, self.worst);
        anyos_std::println!("forger: measured, {}", if card { "PASS" } else { "FAIL" });
        anyos_std::process::exit(!card as u32);
    }
}

#[derive(Default)]
pub struct Quiet {
    /// Seconds still to come, `None` where nothing is to be measured.
    left: Option<u32>,
    begun: bool,
    kept: Vec<String>,
}

impl Quiet {
    pub fn from(options: &str) -> Self {
        let left = options.split_whitespace().find_map(|arg| arg.strip_prefix("--quiet=")?.parse().ok());
        Self { left, ..Self::default() }
    }

    /// A line about the last second.
    pub fn say(&mut self, line: String) {
        if self.begun && self.left.is_some() {
            self.kept.push(line);
        } else {
            anyos_std::println!("{}", line);
        }
    }

    /// A second of the game is over.
    pub fn second(&mut self) {
        let Some(left) = self.left else { return };
        if !self.begun {
            self.begun = true;
            anyos_std::println!("forger: quiet for {} s", left);
            anyos_std::sys::set_serial_verbose(false);
        } else if left > 1 {
            self.left = Some(left - 1);
        } else {
            self.left = None;
            anyos_std::sys::set_serial_verbose(true);
            for line in core::mem::take(&mut self.kept) {
                anyos_std::println!("{}", line);
            }
            anyos_std::println!("forger: quiet is over");
        }
    }
}
