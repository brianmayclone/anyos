//! Progress for the current transaction. Zero is indeterminate.
use core::sync::atomic::{AtomicU32, Ordering};

static CURRENT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    Install,
    Android,
    Setup,
    Download,
    Fetch,
    Unpack,
    Resolve,
    UpdateApps,
    Remove,
    Finish,
    /// LXE is set up, the program follows.
    Next,
}

// The Store serializes transactions. Only the worker writes the stage
// after start. Each stage is a complete installer command, never an archive.
static STEP: AtomicU32 = AtomicU32::new(0);
static STEPS: AtomicU32 = AtomicU32::new(1);

pub fn begin(steps: u32) {
    STEP.store(0, Ordering::Relaxed);
    STEPS.store(steps.max(1), Ordering::Relaxed);
    CURRENT.store(0, Ordering::Release);
}

pub fn first_step() -> bool {
    STEP.load(Ordering::Relaxed) == 0
}

pub fn advance() {
    STEP.fetch_add(1, Ordering::Relaxed);
    publish(Phase::Install, 0, 0);
}

/// Estimated share of each command, based on the package plan. Per-file
/// downloads from LXE belong inside Fetch and must not reset its progress.
/// Only verified worker completion is allowed to represent 100%.
fn estimate(phase: Phase, done: u32, total: u32) -> u32 {
    let fraction = |weight| {
        if total == 0 {
            0
        } else {
            (done.min(total) as u64 * weight as u64 / total as u64) as u32
        }
    };
    match phase {
        Phase::Android => fraction(100),
        Phase::Fetch | Phase::Download => fraction(50),
        Phase::Unpack => 50 + fraction(47),
        Phase::UpdateApps | Phase::Finish => 98,
        _ => 0,
    }
}

pub fn publish(phase: Phase, done: u32, total: u32) {
    let step = STEP.load(Ordering::Relaxed);
    let steps = STEPS.load(Ordering::Relaxed);
    let estimate = (step * 100 + estimate(phase, done, total)) / steps;
    CURRENT.fetch_max(estimate.min(99), Ordering::Release);
}

pub fn busy(phase: Phase) {
    publish(phase, 0, 0);
}

pub fn read() -> Option<u32> {
    let value = CURRENT.load(Ordering::Acquire);
    (value > 0).then_some(value)
}

/// Tells since when the progress stands still.
#[derive(Default)]
pub struct Stall {
    percent: Option<u32>,
    since: u32,
}

impl Stall {
    const LONG_MS: u32 = 5000;

    /// True if nothing has moved for a while.
    pub fn check(&mut self, percent: Option<u32>, now: u32) -> bool {
        if self.percent != percent || self.since == 0 {
            *self = Self { percent, since: now.max(1) };
        }
        now.wrapping_sub(self.since) >= Self::LONG_MS
    }
}

/// Only the transfer reports byte counts. Verification, authorization and
/// external setup do not report a fraction, so resume indeterminate progress.
pub fn windows_download(done: u32, total: u32) {
    let percent = if total == 0 || done >= total {
        0
    } else {
        (u64::from(done) * 100 / u64::from(total)) as u32
    };
    CURRENT.store(percent, Ordering::Release);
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
        self.records(data, |(phase, done, total)| {
            if phase == Phase::Next {
                advance();
            } else if phase != Phase::Download {
                publish(phase, done, total);
            }
        });
    }

    pub fn records(&mut self, data: &[u8], mut accept: impl FnMut((Phase, u32, u32))) {
        for &byte in data {
            if byte == b'\n' {
                if let Some(record) = self.line.get(..self.len).and_then(parse) {
                    accept(record);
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
    // AXE and MXE tell the percentage of the whole installation.
    if let Some(payload) = line.strip_prefix(b"AXE-PROGRESS ").or_else(|| line.strip_prefix(b"MXE-PROGRESS ")) {
        let n = core::str::from_utf8(payload)
            .ok()?
            .split_ascii_whitespace()
            .next()?
            .parse::<u32>()
            .ok()?;
        return (n <= 100).then_some((Phase::Android, n, 100));
    }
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
        "next" => Phase::Next,
        _ => return None,
    };
    let done = fields.next()?.parse().ok()?;
    let total = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some((phase, done, total))
}

/// When to ask again for pictures that did not arrive. The pause grows, so a
/// server that stays silent is not bothered, and starts over with the network.
#[derive(Default)]
pub struct Retry {
    connected: bool,
    pause: u32,
    at: u32,
}

impl Retry {
    const FIRST: u32 = 3_000;
    const LONGEST: u32 = 300_000;

    pub fn offline(&mut self) {
        self.connected = false;
    }

    pub fn due(&mut self, connected: bool, now: u32) -> bool {
        if connected && (!self.connected || self.pause == 0) {
            self.pause = Self::FIRST;
            self.at = now.wrapping_add(self.pause);
        }
        self.connected = connected;
        if !connected || (now.wrapping_sub(self.at) as i32) < 0 {
            return false;
        }
        self.pause = (self.pause * 2).min(Self::LONGEST);
        self.at = now.wrapping_add(self.pause);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_and_app_have_one_monotonic_progress_bar() {
        begin(2);
        let mut decoder = Decoder::new();
        decoder.feed(b"normal log\nLXE-PROGRESS fetch 8 ");
        assert_eq!(read(), None);
        decoder.feed(b"32\r\nLXE-PROGRESS other 0 1\n");
        assert_eq!(read(), Some(6));
        decoder.feed(b"LXE-PROGRESS download 1 1\nLXE-PROGRESS fetch 0 32\n");
        assert_eq!(read(), Some(6));
        decoder.feed(&[b'x'; 200]);
        decoder.feed(b"LXE-PROGRESS finish 0 0\nLXE-PROGRESS unpack 0 12\n");
        assert_eq!(read(), Some(25));
        decoder.feed(b"LXE-PROGRESS finish 0 0\n");
        assert_eq!(read(), Some(49));
        assert!(first_step());
        decoder.feed(b"LXE-PROGRESS next 0 0\n");
        assert!(!first_step());
        assert_eq!(read(), Some(50));
        download(u32::MAX, u32::MAX, 0);
        assert_eq!(read(), Some(75));
        busy(Phase::Finish);
        assert_eq!(read(), Some(99));
        begin(1);
        assert_eq!(read(), None);
        decoder.feed(b"AXE-PROGRESS 101 invalid\nAXE-PROG");
        assert_eq!(read(), None);
        decoder.feed(b"RESS 73 checking\nMXE-PROGRESS 74 checking\nAXE-PROGRESS 15 late\n");
        assert_eq!(read(), Some(74));
        decoder.feed(b"AXE-PROGRESS 100 done\n");
        assert_eq!(read(), Some(99));

        begin(1);
        windows_download(2048, 0);
        assert_eq!(read(), None);
        windows_download(2048, 8192);
        assert_eq!(read(), Some(25));
        windows_download(u32::MAX - 1, u32::MAX);
        assert_eq!(read(), Some(99));
        windows_download(u32::MAX, u32::MAX);
        assert_eq!(read(), None);
    }
}

#[cfg(test)]
#[test]
fn catalog_accepts_split_records_without_updating_installation() {
    let mut decoder = Decoder::new();
    let mut samples = alloc::vec::Vec::new();
    decoder.records(b"AXE-PROGRESS 31 Receiving pack", |r| samples.push(r));
    assert!(samples.is_empty());
    decoder.records(b"age data\nAXE-PROGRESS 105 invalid\nAXE-PROGRESS 92 Updating Android catalog\n",
                    |r| samples.push(r));
    assert_eq!(samples, [(Phase::Android, 31, 100), (Phase::Android, 92, 100)]);
}

#[cfg(test)]
#[test]
fn a_standstill_ends_with_the_next_percent() {
    let mut stall = Stall::default();
    assert!(!stall.check(Some(75), 90_000));
    assert!(!stall.check(Some(75), 94_000));
    assert!(stall.check(Some(75), 95_000));
    assert!(!stall.check(Some(76), 95_100));
    assert!(!stall.check(None, 200_000));
}

#[test]
fn pictures_are_asked_for_again_when_the_network_is_there() {
    let mut retry = Retry::default();
    retry.offline();
    assert!(!retry.due(false, 1_000_000));
    // The network needs a moment for its address.
    assert!(!retry.due(true, 1_000_000));
    assert!(!retry.due(true, 1_002_999));
    assert!(retry.due(true, 1_003_000));
    // The pause grows as long as the server is silent.
    assert!(!retry.due(true, 1_008_999));
    assert!(retry.due(true, 1_009_000));
    let mut now = 1_009_000u32;
    for _ in 0..12 {
        now = now.wrapping_add(Retry::LONGEST);
        assert!(retry.due(true, now));
    }
    assert!(!retry.due(true, now.wrapping_add(Retry::LONGEST - 1)));
    // A new connection starts over.
    assert!(!retry.due(false, now));
    assert!(!retry.due(true, now));
    assert!(retry.due(true, now.wrapping_add(Retry::FIRST)));
}
