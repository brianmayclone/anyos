//! Throughput from completed I/O bytes and monotonic elapsed milliseconds.
pub fn rate(bytes: u64, ms: u32) -> u64 {
    if ms == 0 {
        0
    } else {
        ((bytes as u128 * 1000) / ms as u128).min(u64::MAX as u128) as u64
    }
}
pub fn classification(bytes_per_second: u64) -> &'static str {
    match bytes_per_second.saturating_mul(8) / 1_000_000 {
        0..=9 => "Unter 10 Mbit/s",
        10..=89 => "Unter Fast-Ethernet-Niveau",
        90..=199 => "Fast-Ethernet-Niveau",
        200..=899 => "Schnelles WLAN / LAN",
        900..=1100 => "Gigabit-Niveau",
        _ => "Über Gigabit-Niveau",
    }
}
/// Versioned peer greeting prevents bulk data from being sent to unrelated services.
pub const GREETING: &[u8; 8] = b"ASONAR01";
pub fn greeting_valid(bytes: &[u8]) -> bool {
    bytes == GREETING
}
/// Finite identity response required for bounded measurements.
pub fn download_length(header: &[u8]) -> Option<u64> {
    let text = core::str::from_utf8(header).ok()?;
    let mut lines = text.split("\r\n");
    let status = lines.next()?;
    if !(status.starts_with("HTTP/1.0 200 ") || status.starts_with("HTTP/1.1 200 ")) {
        return None;
    }
    let mut length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            if line.is_empty() {
                continue;
            }
            return None;
        };
        if name.eq_ignore_ascii_case("transfer-encoding")
            || name.eq_ignore_ascii_case("content-encoding")
        {
            return None;
        }
        if name.eq_ignore_ascii_case("content-length") {
            if length.is_some() {
                return None;
            }
            let value = value.trim();
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            length = Some(value.parse().ok()?);
        }
    }
    length
}
