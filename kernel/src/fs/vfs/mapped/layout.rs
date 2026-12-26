//! The image of a program, whose sections begin at other places than in the
//! file and not at whole pages of it.
use super::*;

/// Where bytes of the file appear: place, position in the file, length.
type Part = (u64, u64, u64);

#[derive(PartialEq)]
pub(crate) struct Layout {
    /// Sorted, without overlaps. What is between them reads as zero.
    parts: Vec<Part>,
    pub(super) size: u64,
}

impl Layout {
    /// None if a part is not in order or not within the file.
    pub fn new(parts: Vec<Part>, size: u64, file: u64) -> Option<Self> {
        let mut end = 0;
        for &(place, from, len) in &parts {
            if place < end || from.checked_add(len)? > file {
                return None;
            }
            end = place.checked_add(len)?;
        }
        (end <= size.next_multiple_of(4096)).then_some(Self { parts, size })
    }

    pub(super) fn read(&self, slot: FileDescriptor, offset: u64, page: u64, buf: &mut [u8]) -> Option<usize> {
        if page >= self.size {
            return None;
        }
        buf.fill(0);
        let end = offset + buf.len() as u64;
        for &(place, from, len) in &self.parts[self.parts.partition_point(|part| part.0 + part.2 <= offset)..] {
            if place >= end {
                break;
            }
            let (start, stop) = (place.max(offset), (place + len).min(end));
            let mut at = start;
            while at < stop {
                let out = &mut buf[(at - offset) as usize..(stop - offset) as usize];
                match read_at(slot, from + (at - place), out) {
                    Ok(n) if n != 0 => at += n as u64,
                    _ => return None,
                }
            }
        }
        Some((self.size - offset).min(buf.len() as u64) as usize)
    }
}
