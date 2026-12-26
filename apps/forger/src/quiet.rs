//! Measuring without the log of the system, which slows everything down.
//! With --quiet=SECONDS the reports of the pictures are kept meanwhile and
//! printed afterwards.

use alloc::string::String;
use alloc::vec::Vec;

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
