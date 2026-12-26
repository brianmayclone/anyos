//! The image of a program, whose sections begin at other places than in the
//! file and not at whole pages of it.
use super::*;

/// Where bytes of the file appear: place, position in the file, length.
type Part = (u64, u64, u64);

/// A library that a program runs at an address of its own choice: the addresses
/// at these places, in order and apart from each other, move by `delta`.
#[derive(PartialEq)]
struct Moved {
    delta: u64,
    places: Vec<u32>,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Layout {
    /// Sorted, without overlaps. What is between them reads as zero.
    parts: Vec<Part>,
    pub(super) size: u64,
    moved: Option<Arc<Moved>>,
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
        (end <= size.next_multiple_of(4096)).then_some(Self { parts, size, moved: None })
    }

    /// The image of a library that is loaded at `delta` from its own address.
    /// None if two of the addresses in it overlap.
    pub fn library(self, delta: u64, places: Vec<u32>) -> Option<Self> {
        let apart = places.windows(2).all(|pair| pair[0].checked_add(8).is_some_and(|end| end <= pair[1]));
        let inside = places.last().is_none_or(|&last| u64::from(last) + 8 <= self.size);
        (apart && inside).then(|| Self { moved: Some(Arc::new(Moved { delta, places })), ..self })
    }

    pub(super) fn is_library(&self) -> bool {
        self.moved.is_some()
    }

    pub(super) fn read(&self, slot: FileDescriptor, offset: u64, page: u64, buf: &mut [u8]) -> Option<usize> {
        let n = self.stored(slot, offset, page, buf)?;
        let Some(moved) = self.moved.as_ref().filter(|moved| moved.delta != 0) else { return Some(n) };
        let end = offset + buf.len() as u64;
        for &place in &moved.places[moved.places.partition_point(|&place| u64::from(place) + 8 <= offset)..] {
            let place = u64::from(place);
            if place >= end {
                break;
            }
            let (first, last) = (place.max(offset), (place + 8).min(end));
            let mut word = [0u8; 8];
            if last - first == 8 {
                word.copy_from_slice(&buf[(first - offset) as usize..(last - offset) as usize]);
            } else {
                // It goes on in a page that is not read now.
                self.stored(slot, place, place, &mut word)?;
            }
            let word = u64::from_le_bytes(word).wrapping_add(moved.delta).to_le_bytes();
            buf[(first - offset) as usize..(last - offset) as usize]
                .copy_from_slice(&word[(first - place) as usize..(last - place) as usize]);
        }
        Some(n)
    }

    fn stored(&self, slot: FileDescriptor, offset: u64, page: u64, buf: &mut [u8]) -> Option<usize> {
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
