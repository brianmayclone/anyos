//! exFAT File Directory Entry, sections 7.4.6 through 7.4.10.
//! anyOS writes UTC. A timestamp without a valid offset is treated as UTC,
//! matching previous anyOS images.
use crate::fs::fat::{dos_datetime_to_unix, unix_to_dos_datetime};
use crate::fs::timestamps::{FileTimes, TimeUpdate};

pub(crate) const MIN_SECONDS: u32 = 315_532_800; // 1980-01-01

fn decode(bytes: &[u8], zone: u8) -> u32 {
    let time = u16::from_le_bytes([bytes[0], bytes[1]]);
    let date = u16::from_le_bytes([bytes[2], bytes[3]]);
    // The VFS stores Unix seconds in a u32. Do not wrap past February 2106.
    if time >> 11 > 23 || (time >> 5) & 63 > 59 || time & 31 > 29 || (date, time) > (0xfc47, 0x3387)
    {
        return 0;
    }
    let timestamp = dos_datetime_to_unix(date, time);
    if timestamp == 0 || zone & 0x80 == 0 {
        return timestamp;
    }
    let quarters = ((zone << 1) as i8 >> 1) as i32;
    timestamp.checked_add_signed(-quarters * 900).unwrap_or(0)
}

fn encode(bytes: &mut [u8], seconds: u32) {
    let (date, time) = unix_to_dos_datetime(seconds);
    bytes[..2].copy_from_slice(&time.to_le_bytes());
    bytes[2..4].copy_from_slice(&date.to_le_bytes());
}

pub(super) fn read(entry: &[u8]) -> FileTimes {
    let base = decode(&entry[12..16], entry[23]);
    let tick = if base != 0 && entry[21] < 200 {
        entry[21] as u32
    } else {
        0
    };
    FileTimes {
        atime: decode(&entry[16..20], entry[24]),
        mtime: base + tick / 100,
        mtime_nsec: (tick % 100) * 10_000_000,
    }
}

/// The content of a file changes now. exFAT keeps hundredths of a second, and
/// programs compare the times of files that were written shortly one after the
/// other.
pub(super) fn changed_now(read: bool) -> TimeUpdate {
    let now = crate::time::wall_clock_unix_ns();
    let seconds = u32::try_from(now / 1_000_000_000).unwrap_or(u32::MAX);
    TimeUpdate { atime: read.then_some(seconds), mtime: Some((seconds, (now % 1_000_000_000) as u32)) }
}

pub(super) fn apply(entry: &mut [u8], change: TimeUpdate) -> bool {
    if change.mtime.is_some_and(|(_, ns)| ns >= 1_000_000_000) {
        return false;
    }
    // Archives contain files from 1970. Like on Linux, they get the earliest
    // time that the volume can hold.
    if let Some(seconds) = change.atime.map(|s| s.max(MIN_SECONDS)) {
        encode(&mut entry[16..20], seconds);
        entry[24] = 0x80;
    }
    let earliest = |(s, ns)| if s < MIN_SECONDS { (MIN_SECONDS, 0) } else { (s, ns) };
    if let Some((seconds, nanos)) = change.mtime.map(earliest) {
        encode(&mut entry[12..16], seconds);
        entry[21] = ((seconds & 1) * 100 + nanos / 10_000_000) as u8;
        entry[23] = 0x80;
    }
    true
}
