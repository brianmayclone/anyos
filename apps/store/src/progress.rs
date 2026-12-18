//! A single atomic snapshot keeps phase and percentage consistent across
//! the Store's installer thread and the UI timer. Zero means unknown total.
use core::sync::atomic::{AtomicU32, Ordering};

static CURRENT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Install,
    Setup,
    Download,
    Fetch,
    Unpack,
    Resolve,
    UpdateApps,
    Remove,
    Finish,
}

pub fn publish(phase: Phase, done: u32, total: u32) {
    let value = if total == 0 {
        0
    } else {
        1 + (100 * done as u64 / total as u64).min(100) as u32
    };
    CURRENT.store((phase as u32) << 8 | value, Ordering::Release);
}

pub fn busy(phase: Phase) {
    publish(phase, 0, 0);
}

pub fn read() -> (&'static str, Option<u32>) {
    let word = CURRENT.load(Ordering::Acquire);
    let phase = word >> 8;
    let label = match phase {
        n if n == Phase::Setup as u32 => "Installing LXE",
        n if n == Phase::Download as u32 => "Downloading",
        n if n == Phase::Fetch as u32 => "Downloading packages",
        n if n == Phase::Unpack as u32 => "Unpacking packages",
        n if n == Phase::Resolve as u32 => "Resolving dependencies",
        n if n == Phase::UpdateApps as u32 => "Updating Applications",
        n if n == Phase::Remove as u32 => "Removing",
        n if n == Phase::Finish as u32 => "Finishing installation",
        _ => "Installing",
    };
    (label, (word & 255).checked_sub(1))
}

pub extern "C" fn download(done: u32, total: u32, _: u64) {
    publish(Phase::Download, done, total);
}

/// Ignore normal CLI output, invalid records, and overlong lines. Pipe
/// boundaries need not coincide with a progress record.
pub struct Decoder {
    line: [u8; 64],
    len: usize,
}

impl Decoder {
    pub fn new() -> Self {
        Self {
            line: [0; 64],
            len: 0,
        }
    }

    pub fn feed(&mut self, data: &[u8]) {
        for &byte in data {
            if byte == b'\n' {
                if let Some(record) = self.line.get(..self.len).and_then(parse) {
                    publish(record.0, record.1, record.2);
                }
                self.len = 0;
            } else if self.len <= self.line.len() {
                if let Some(out) = self.line.get_mut(self.len) {
                    *out = byte;
                }
                self.len += 1;
            }
        }
    }
}

fn parse(line: &[u8]) -> Option<(Phase, u32, u32)> {
    let mut fields = core::str::from_utf8(line)
        .ok()?
        .strip_prefix("LXE-PROGRESS ")?
        .split_ascii_whitespace();
    let phase = match fields.next()? {
        "resolve" => Phase::Resolve,
        "fetch" => Phase::Fetch,
        "download" => Phase::Download,
        "unpack" => Phase::Unpack,
        "finish" => Phase::Finish,
        _ => return None,
    };
    let done = fields.next()?.parse().ok()?;
    let total = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some((phase, done, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_chunk_boundaries_unknown_lengths_and_large_downloads() {
        busy(Phase::Setup);
        let mut decoder = Decoder::new();
        decoder.feed(b"normal log\nLXE-PROGRESS fetch 8 ");
        assert_eq!(read(), ("Installing LXE", None));
        decoder.feed(b"32\r\nLXE-PROGRESS other 0 1\n");
        assert_eq!(read(), ("Downloading packages", Some(25)));
        decoder.feed(&[b'x'; 200]);
        decoder.feed(b"LXE-PROGRESS finish 0 0\nLXE-PROGRESS unpack 0 12\n");
        assert_eq!(read(), ("Unpacking packages", Some(0)));
        download(u32::MAX, u32::MAX, 0);
        assert_eq!(read().1, Some(100));
        decoder.feed(b"LXE-PROGRESS finish 0 0\n");
        assert_eq!(read().1, None);
    }
}
