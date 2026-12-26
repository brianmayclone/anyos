//! Work that a system leaves to its network card: checksums, and splitting a
//! large send into frames. All values come from the guest.
use alloc::vec::Vec;

pub(in crate::vm) const LARGEST_FRAME: usize = 1518;
/// A driver may hand over up to 64 KiB at once.
pub(in crate::vm) const LARGEST_SEND: usize = (64 << 10) + 256;
/// Frames from one send
const MOST_FRAMES: usize = 256;

/// Offsets for checksums and segmentation as a driver hands them over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::vm) struct Context {
    pub ip_start: usize,
    pub ip_sum: usize,
    pub ip_end: usize,
    pub start: usize,
    pub sum: usize,
    pub end: usize,
    pub header: usize,
    pub segment: usize,
    pub tcp: bool,
    pub ipv4: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::vm) struct Offload {
    pub ip: bool,
    pub transport: bool,
    pub segments: bool,
}

/// A frame that may leave, filled up to the smallest size.
pub(in crate::vm) fn finished(mut frame: Vec<u8>) -> Option<Vec<u8>> {
    if !(14..=LARGEST_FRAME).contains(&frame.len()) {
        return None;
    }
    frame.resize(frame.len().max(60), 0);
    Some(frame)
}

/// Splits a large send into frames, each with its own headers. The checksum of
/// the transport holds the sum of the addresses without the length.
pub(in crate::vm) fn split(data: &[u8], c: &Context, offload: Offload) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let transport = if c.tcp { 20 } else { 8 };
    let network = if c.ipv4 { 20 } else { 40 };
    if c.segment == 0
        || c.header > data.len()
        || c.ip_start + network > c.header
        || c.start + transport > c.header
        || c.start < c.ip_start + network
        || c.header + c.segment > LARGEST_FRAME
        || (data.len() - c.header) / c.segment > MOST_FRAMES
    {
        return frames;
    }
    let (header, payload) = data.split_at(c.header);
    let last = payload.len().saturating_sub(1) / c.segment;
    for (index, part) in payload.chunks(c.segment).enumerate() {
        let mut frame = header.to_vec();
        frame.extend_from_slice(part);
        let below = frame.len() - c.start;
        if c.ipv4 {
            put(&mut frame, c.ip_start + 2, (below + c.start - c.ip_start) as u16);
            let id = short(header, c.ip_start + 4).wrapping_add(index as u16);
            put(&mut frame, c.ip_start + 4, id);
        } else {
            put(&mut frame, c.ip_start + 4, (below + c.start - c.ip_start - 40) as u16);
        }
        if c.tcp {
            let at = c.start + 4;
            let sequence = u32::from_be_bytes(header[at..at + 4].try_into().unwrap())
                .wrapping_add((index * c.segment) as u32);
            frame[at..at + 4].copy_from_slice(&sequence.to_be_bytes());
            if index != last {
                frame[c.start + 13] &= !9; // Only the last one ends or pushes
            }
        } else {
            put(&mut frame, c.start + 4, below as u16);
        }
        if offload.ip {
            fill_sum(&mut frame, c.ip_start, c.ip_sum, c.ip_end);
        }
        if offload.transport && c.sum + 2 <= frame.len() {
            // The driver leaves out the length, which differs per frame.
            let seed = add(short(&frame, c.sum).into(), &(below as u16).to_be_bytes());
            put(&mut frame, c.sum, fold(seed));
            fill_sum(&mut frame, c.start, c.sum, 0);
        }
        frames.extend(finished(frame));
    }
    frames
}

pub(in crate::vm) fn short(data: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([data[at], data[at + 1]])
}

pub(in crate::vm) fn put(data: &mut [u8], at: usize, value: u16) {
    data[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

pub(in crate::vm) fn add(sum: u32, data: &[u8]) -> u32 {
    data.chunks(2).fold(sum, |sum, pair| {
        sum + (u32::from(pair[0]) << 8 | u32::from(*pair.get(1).unwrap_or(&0)))
    })
}

pub(in crate::vm) fn fold(sum: u32) -> u16 {
    let sum = (sum & 0xffff) + (sum >> 16);
    (sum + (sum >> 16)) as u16
}

/// Writes the checksum of `start` to `end` inclusive. 0 means everything.
pub(in crate::vm) fn fill_sum(frame: &mut [u8], start: usize, at: usize, end: usize) {
    let end = if end == 0 { frame.len() } else { (end + 1).min(frame.len()) };
    if start < end && at + 2 <= frame.len() {
        let value = !fold(add(0, &frame[start..end]));
        // For UDP, zero would mean that there is no checksum.
        put(frame, at, if value == 0 { 0xffff } else { value });
    }
}
