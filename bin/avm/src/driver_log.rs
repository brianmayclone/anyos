//! What a driver or kernel developer wants to see of the kernel log of a test system.
use alloc::{format, string::String, vec::Vec};

const LINE: usize = 4096;

pub struct DriverLog {
    /// Show every line, because the kernel itself is under development.
    everything: bool,
    module: String,
    detail: String,
    line: Vec<u8>,
    /// Where in the driver it failed. The kernel says so before the rest.
    place: String,
    panic: bool,
    /// A Linux program uses the driver.
    program: bool,
    /// The kernel has printed everything about its crash.
    pub crashed: bool,
    /// The driver did not start, or did not go away cleanly.
    pub failed: bool,
}

impl DriverLog {
    pub fn new(name: &str, program: bool) -> Self {
        Self {
            everything: false,
            module: format!("[module {name}] "),
            detail: format!("Module {name}: "),
            line: Vec::new(),
            place: String::new(),
            panic: false,
            program,
            crashed: false,
            failed: false,
        }
    }

    pub fn kernel() -> Self {
        Self { everything: true, ..Self::new("", false) }
    }

    /// Takes the next output of the system and returns the part to show.
    pub fn feed(&mut self, bytes: &[u8]) -> String {
        let mut out = String::new();
        for &b in bytes {
            if b != b'\n' {
                if self.line.len() < LINE {
                    self.line.push(b);
                }
                continue;
            }
            let line = core::mem::take(&mut self.line);
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches('\r');
            let shown = self.shown(line);
            if self.everything || shown.is_some() {
                out.push_str(shown.as_deref().filter(|_| !self.everything).unwrap_or(line));
                out.push('\n');
            }
        }
        out
    }

    fn shown(&mut self, line: &str) -> Option<String> {
        // "[milliseconds] text"
        let text = match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
            Some((time, rest)) if time.trim().bytes().all(|b| b.is_ascii_digit()) => rest,
            _ => line,
        };
        // A panic and a fault of the processor look different.
        let fault = text.strip_prefix("EXCEPTION: ");
        if !self.panic && (fault.is_some() || text.starts_with("=== KERNEL PANIC")) {
            self.panic = true;
            self.failed = true;
            let first = format!("error: The test system crashed.{}", core::mem::take(&mut self.place));
            return Some(fault.map_or(first.clone(), |fault| format!("{first}\n{fault}")));
        }
        if self.panic {
            self.crashed |= text.starts_with("=== END PANIC") || text.starts_with("  FATAL:");
            return (!self.crashed).then(|| text.into());
        }
        if text.starts_with("  In the driver: ") {
            self.place = format!("\n{text}");
            return None;
        }
        if let Some(own) = text.strip_prefix(self.module.as_str()) {
            return Some(own.into());
        }
        if let Some(code) = text.strip_prefix("Module: started, result ") {
            self.failed |= code != "0";
            return Some(match code {
                "0" => "The driver is running.".into(),
                _ => format!("error: anyos_module_init returned {code}."),
            });
        }
        if self.program {
            if let Some(output) = text.strip_prefix("[program] ") {
                return Some(output.into());
            }
            if let Some(what) = text.strip_prefix("Program: ") {
                let good = what == "ended with code 0";
                self.failed |= !good;
                return Some(if good { "The test program succeeded.".into() } else { format!("error: The test program {what}.") });
            }
        }
        let detail = text.strip_prefix(self.detail.as_str())?;
        Some(match detail.strip_prefix("unloaded") {
            Some("") => "The driver was unloaded.".into(),
            Some(rest) => {
                self.failed = true;
                format!("warning: The driver was unloaded{rest}.")
            }
            None => {
                self.failed = true;
                format!("error: The driver {detail}.").replace("driver file not found", "file was not found")
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_driver_is_shown() {
        let mut log = DriverLog::new("demo", false);
        assert_eq!(log.feed(b"[1] booting\r\n[986] [module demo] Hel"), "");
        assert_eq!(log.feed(b"lo\r\n[987] [module other] no\n"), "Hello\n");
        assert_eq!(log.feed(b"[990] Module: started, result 0\n"), "The driver is running.\n");
        assert_eq!(log.feed(b"[991] Module demo: unloaded\n"), "The driver was unloaded.\n");
        assert!(!log.failed);
        let text = log.feed(b"[991] Module demo: unloaded, not released: 2 memory blocks\n");
        assert_eq!(text, "warning: The driver was unloaded, not released: 2 memory blocks.\n");
        assert!(log.failed);
    }

    #[test]
    fn the_test_program_decides() {
        let mut log = DriverLog::new("demo", true);
        assert_eq!(log.feed(b"[9] [program] 5! = 120\n"), "5! = 120\n");
        assert_eq!(log.feed(b"[9] Program: ended with code 0\n"), "The test program succeeded.\n");
        assert!(!log.failed);
        assert_eq!(log.feed(b"[9] Program: ended by signal 11\n"), "error: The test program ended by signal 11.\n");
        assert!(log.failed);
    }

    #[test]
    fn everything_of_a_kernel_is_shown() {
        let mut log = DriverLog::kernel();
        let text = "[1] booting\n[5] === KERNEL PANIC ===\n[6] why\n";
        assert_eq!(log.feed(text.as_bytes()), text);
        assert!(log.failed && !log.crashed);
        log.feed(b"[6] === END PANIC ===\n");
        assert!(log.crashed);
    }

    #[test]
    fn a_crash_is_shown_completely() {
        let mut log = DriverLog::new("demo", false);
        let text = log.feed(b"[5] === KERNEL PANIC ===\n[5] panicked\n[5]   RIP: 1\n[6] === END PANIC ===\n[7] x\n");
        assert_eq!(text, "error: The test system crashed.\npanicked\n  RIP: 1\n");
        assert!(log.crashed && log.failed);
        let mut log = DriverLog::new("demo", false);
        let text = log.feed(b"[4]   In the driver: demo + 0x27\n[5] EXCEPTION: Page Fault err=0x2\n[6]   RAX=1\n[7]   FATAL: halting\n");
        assert_eq!(text, "error: The test system crashed.\n  In the driver: demo + 0x27\nPage Fault err=0x2\n  RAX=1\n");
        assert!(log.crashed && log.failed);
    }
}
