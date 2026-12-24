//! Internet checksum (RFC 1071) -- ones-complement sum of 16-bit words.
//! Used by IP, ICMP, TCP, and UDP headers.

/// Fold a sum of 16-bit words with end-around carry.
pub fn fold(sum: u32) -> u16 {
    let sum = (sum & 0xffff) + (sum >> 16);
    ((sum & 0xffff) + (sum >> 16)) as u16
}

/// Sum of the 16-bit words in network order, folded, not inverted. An odd
/// last byte counts as the high half of a word.
///
/// The order of the bytes does not matter for such a sum (RFC 1071, 2 B), so
/// add in the order of the processor and swap once. Two sums take turns.
pub fn sum(data: &[u8]) -> u16 {
    let word = |b: &[u8]| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) as u64;
    let (mut a, mut b) = (0u64, 0u64);
    let mut blocks = data.chunks_exact(32);
    for block in &mut blocks {
        a += word(&block[0..]) + word(&block[8..]) + word(&block[16..]) + word(&block[24..]);
        b += word(&block[4..]) + word(&block[12..]) + word(&block[20..]) + word(&block[28..]);
    }
    let mut words = blocks.remainder().chunks_exact(4);
    for four in &mut words {
        a += word(four);
    }
    let rest = words.remainder();
    if !rest.is_empty() {
        let mut last = [0u8; 4];
        last[..rest.len()].copy_from_slice(rest);
        b += word(&last);
    }
    let mut sum = a + b;
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    u16::from_be(sum as u16)
}

/// The Internet checksum over a byte slice.
pub fn internet_checksum(data: &[u8]) -> u16 {
    !sum(data)
}

/// Compute the pseudo-header partial sum for TCP/UDP checksum calculation (IPv4).
///
/// The caller must add the segment data to this sum and fold to 16 bits.
pub fn pseudo_header_checksum(src: &[u8; 4], dst: &[u8; 4], protocol: u8, length: u16) -> u32 {
    let mut sum: u32 = 0;
    sum += ((src[0] as u32) << 8) | (src[1] as u32);
    sum += ((src[2] as u32) << 8) | (src[3] as u32);
    sum += ((dst[0] as u32) << 8) | (dst[1] as u32);
    sum += ((dst[2] as u32) << 8) | (dst[3] as u32);
    sum += protocol as u32;
    sum += length as u32;
    sum
}

/// Compute the pseudo-header partial sum for IPv6 TCP/UDP/ICMPv6 checksum (RFC 8200 §8.1).
///
/// IPv6 pseudo-header:
///   Source Address (16 bytes)
///   Destination Address (16 bytes)
///   Upper-Layer Packet Length (4 bytes, u32)
///   zero (3 bytes) + Next Header (1 byte)
pub fn pseudo_header_checksum_v6(
    src: &[u8; 16],
    dst: &[u8; 16],
    next_header: u8,
    length: u32,
) -> u32 {
    let mut sum: u32 = 0;
    // Source address (8 x u16 words)
    for i in (0..16).step_by(2) {
        sum += ((src[i] as u32) << 8) | (src[i + 1] as u32);
    }
    // Destination address (8 x u16 words)
    for i in (0..16).step_by(2) {
        sum += ((dst[i] as u32) << 8) | (dst[i + 1] as u32);
    }
    // Upper-layer packet length (32-bit, 2 x u16 words)
    sum += (length >> 16) & 0xFFFF;
    sum += length & 0xFFFF;
    // Next header (zero-padded to 16-bit word)
    sum += next_header as u32;
    sum
}

/// Verify a complete IPv6 upper-layer message including its checksum.
pub fn valid_v6(src: &[u8; 16], dst: &[u8; 16], protocol: u8, data: &[u8]) -> bool {
    if data.len() > u16::MAX as usize { return false; }
    let mut sum = pseudo_header_checksum_v6(src, dst, protocol, data.len() as u32);
    sum += self::sum(data) as u32;
    while sum >> 16 != 0 { sum = (sum & 0xffff) + (sum >> 16); }
    sum == 0xffff
}
