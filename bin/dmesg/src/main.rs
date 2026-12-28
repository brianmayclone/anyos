#![no_std]
#![no_main]

use anyos_std::{error, fs::Write};

anyos_std::entry!(main);

// Stdout's Write implementation reports the requested length even when a
// pipe accepted only part of the log. Give write_all the actual count.
struct Output;

impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> error::Result<usize> {
        error::Error::from_syscall(anyos_std::fs::write(1, buf)).map(|n| n as usize)
    }
}

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let mut buf = [0u8; 32 * 1024]; // 32 KiB — matches kernel ring buffer size
    let bytes: &[u8] = if raw.contains("--help") {
        b"dmesg - Print kernel messages\n\nUsage: dmesg\n"
    } else {
        let n = anyos_std::sys::dmesg(&mut buf) as usize;
        let Some(log) = buf.get(..n) else { return 1 };
        log
    };
    Output.write_all(bytes).is_err() as u32
}
