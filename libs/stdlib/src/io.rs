use core::fmt::{self, Write as FmtWrite};

/// Standard output handle.
pub struct Stdout;

impl FmtWrite for Stdout {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        crate::fs::write(1, s.as_bytes());
        Ok(())
    }
}

impl crate::fs::Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> crate::error::Result<usize> {
        crate::fs::write(1, buf);
        Ok(buf.len())
    }
}

/// Get a handle to standard output.
pub fn stdout() -> Stdout {
    Stdout
}

/// Collects the parts of one message. Written on their own, each would be a
/// system call, and the lines of several threads would mix.
struct Message {
    text: [u8; 512],
    len: usize,
}

impl Message {
    fn send(&mut self) {
        if self.len != 0 {
            crate::fs::write(1, &self.text[..self.len]);
            self.len = 0;
        }
    }
}

impl FmtWrite for Message {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        let part = part.as_bytes();
        if self.len + part.len() > self.text.len() {
            self.send();
        }
        if part.len() > self.text.len() {
            crate::fs::write(1, part);
        } else {
            self.text[self.len..self.len + part.len()].copy_from_slice(part);
            self.len += part.len();
        }
        Ok(())
    }
}

/// Internal: print formatted arguments to stdout.
pub fn _print(args: fmt::Arguments) {
    if let Some(text) = args.as_str() {
        crate::fs::write(1, text.as_bytes());
        return;
    }
    let mut message = Message { text: [0; 512], len: 0 };
    let _ = message.write_fmt(args);
    message.send();
}

/// Internal: print a panic message to stdout.
pub fn _print_panic(info: &core::panic::PanicInfo) {
    let _ = write!(Stdout, "PANIC: {}\n", info);
}

/// Internal: print a raw string to stdout.
pub fn _print_str(s: &str) {
    crate::fs::write(1, s.as_bytes());
}

// print!/println! macros are defined in lib.rs (shared between host and anyOS modes).
