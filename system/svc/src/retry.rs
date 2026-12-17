//! Pure bounded retry policy and conservative process snapshot checks.
pub(super) fn consecutive(attempts: u32, ready: bool, started: u32, now: u32) -> u32 {
    if ready && now.wrapping_sub(started) >= 60_000 {
        0
    } else {
        attempts
    }
}

pub(super) fn delay(attempts: u32) -> Option<u32> {
    [1_000, 2_000, 4_000].get(attempts as usize).copied()
}

/// 0 means definitely absent. A full table may be truncated by the
/// scheduler even if the caller supplied a larger buffer. A suspended
/// logger is still present. Never replace or signal an ambiguous target.
pub(super) fn logger_tid(snapshot: &[u8], count: usize) -> Option<u32> {
    if count == 0 || count >= 256 || count > snapshot.len() / 80 {
        return None;
    }
    let mut found = 0;
    for entry in snapshot.chunks_exact(80).take(count) {
        if entry[7] & 1 != 0 || &entry[8..13] != b"logd\0" || entry[5] == 3 {
            continue;
        }
        if found != 0 || entry[56..58] != [0, 0] {
            return None;
        }
        found = u32::from_le_bytes(entry[..4].try_into().ok()?);
        if found == 0 {
            return None;
        }
    }
    Some(found)
}
