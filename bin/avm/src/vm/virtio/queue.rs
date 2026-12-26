//! Split queues: a table of descriptors, a ring of offered requests and a
//! ring of finished ones (chapter 2.7). All three lie in guest memory and can
//! change at any time, so every value is read once and checked.
use alloc::vec::Vec;
use core::{
    ops::Range,
    sync::atomic::{fence, Ordering},
};

/// Largest number of requests in a queue.
pub(in crate::vm) const SIZE: u16 = 256;
/// Descriptors of one request, also in a table of its own.
const PARTS: usize = 1024;

const NEXT: u16 = 1;
const WRITE: u16 = 2;
const INDIRECT: u16 = 4;
const NO_INTERRUPT: u16 = 1;

/// The driver broke the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Broken;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::vm) struct Queue {
    pub size: u16,
    pub enabled: bool,
    /// Descriptors, offered requests, finished requests
    pub addresses: [u64; 3],
    taken: u16,
    finished: u16,
}

/// Memory of a request. All ranges lie inside the memory of the guest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::vm) struct Request {
    pub head: u16,
    pub read: Vec<Range<usize>>,
    pub write: Vec<Range<usize>>,
}

impl Default for Queue {
    fn default() -> Self {
        Self { size: SIZE, enabled: false, addresses: [0; 3], taken: 0, finished: 0 }
    }
}

fn place(address: u64, offset: usize, bytes: usize, ram: &[u8]) -> Result<Range<usize>, Broken> {
    let start = usize::try_from(address).ok().and_then(|a| a.checked_add(offset)).ok_or(Broken)?;
    let end = start.checked_add(bytes).filter(|&end| end <= ram.len()).ok_or(Broken)?;
    Ok(start..end)
}

fn read_u16(address: u64, offset: usize, ram: &[u8]) -> Result<u16, Broken> {
    let at = place(address, offset, 2, ram)?;
    Ok(u16::from_le_bytes([ram[at.start], ram[at.start + 1]]))
}

impl Queue {
    pub fn next(&mut self, ram: &[u8], indirect: bool) -> Result<Option<Request>, Broken> {
        if !self.enabled {
            return Ok(None);
        }
        let [table, offered, _] = self.addresses;
        let end = read_u16(offered, 2, ram)?;
        if end == self.taken {
            return Ok(None);
        }
        if end.wrapping_sub(self.taken) > self.size {
            return Err(Broken);
        }
        // The entry was written before the index.
        fence(Ordering::Acquire);
        let slot = (self.taken % self.size) as usize;
        let head = read_u16(offered, 4 + 2 * slot, ram)?;
        self.taken = self.taken.wrapping_add(1);
        let mut request = Request { head, ..Request::default() };
        request.collect(ram, table, self.size as usize, head, indirect)?;
        Ok(Some(request))
    }

    /// Returns whether the driver wants an interrupt.
    pub fn finish(&mut self, ram: &mut [u8], head: u16, written: u32) -> Result<bool, Broken> {
        let [_, offered, finished] = self.addresses;
        let entry = place(finished, 4 + 8 * (self.finished % self.size) as usize, 8, ram)?;
        ram[entry.start..entry.start + 4].copy_from_slice(&(head as u32).to_le_bytes());
        ram[entry.start + 4..entry.end].copy_from_slice(&written.to_le_bytes());
        fence(Ordering::Release);
        self.finished = self.finished.wrapping_add(1);
        let index = place(finished, 2, 2, ram)?;
        ram[index].copy_from_slice(&self.finished.to_le_bytes());
        // The driver switches interrupts on and then looks at the index.
        fence(Ordering::SeqCst);
        Ok(read_u16(offered, 0, ram)? & NO_INTERRUPT == 0)
    }
}

impl Request {
    fn collect(&mut self, ram: &[u8], table: u64, size: usize, head: u16, indirect: bool) -> Result<(), Broken> {
        let (mut table, mut size, mut index) = (table, size, head as usize);
        let mut inside = false;
        for _ in 0..PARTS {
            if index >= size {
                return Err(Broken);
            }
            let at = place(table, index * 16, 16, ram)?;
            let entry: [u8; 16] = ram[at].try_into().map_err(|_| Broken)?;
            let address = u64::from_le_bytes(entry[..8].try_into().map_err(|_| Broken)?);
            let bytes = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
            let flags = u16::from_le_bytes([entry[12], entry[13]]);
            if flags & INDIRECT != 0 {
                if !indirect || inside || flags & NEXT != 0 || bytes == 0 || bytes % 16 != 0 {
                    return Err(Broken);
                }
                (table, size, index, inside) = (address, bytes / 16, 0, true);
                continue;
            }
            let part = place(address, 0, bytes, ram)?;
            if flags & WRITE != 0 {
                self.write.push(part);
            } else if self.write.is_empty() {
                self.read.push(part);
            } else {
                // Parts to read come first.
                return Err(Broken);
            }
            if flags & NEXT == 0 {
                return Ok(());
            }
            index = u16::from_le_bytes([entry[14], entry[15]]) as usize;
        }
        // Too long, or a circle.
        Err(Broken)
    }

    /// The bytes from the driver, up to `limit` of them.
    pub fn data(&self, ram: &[u8], limit: usize) -> Vec<u8> {
        let mut data = Vec::new();
        for part in &self.read {
            let bytes = part.len().min(limit - data.len());
            data.extend_from_slice(&ram[part.start..part.start + bytes]);
        }
        data
    }

    /// Answer the driver. Returns how many bytes had room.
    pub fn answer(&self, ram: &mut [u8], mut data: &[u8]) -> u32 {
        let mut written = 0;
        for part in &self.write {
            let bytes = part.len().min(data.len());
            ram[part.start..part.start + bytes].copy_from_slice(&data[..bytes]);
            data = &data[bytes..];
            written += bytes as u32;
        }
        written
    }
}

#[cfg(test)]
pub(in crate::vm) mod tests {
    use super::*;
    use alloc::vec;

    pub fn descriptor(ram: &mut [u8], at: usize, address: u64, bytes: u32, flags: u16, next: u16) {
        ram[at..at + 8].copy_from_slice(&address.to_le_bytes());
        ram[at + 8..at + 12].copy_from_slice(&bytes.to_le_bytes());
        ram[at + 12..at + 14].copy_from_slice(&flags.to_le_bytes());
        ram[at + 14..at + 16].copy_from_slice(&next.to_le_bytes());
    }

    fn queue() -> (Queue, Vec<u8>) {
        (Queue { size: 8, enabled: true, addresses: [0x100, 0x200, 0x300], ..Queue::default() }, vec![0; 0x1000])
    }

    /// Offer the request that begins at descriptor `head`.
    fn offer(ram: &mut [u8], head: u16) {
        let index = u16::from_le_bytes([ram[0x202], ram[0x203]]);
        let slot = 0x204 + 2 * (index as usize % 8);
        ram[slot..slot + 2].copy_from_slice(&head.to_le_bytes());
        ram[0x202..0x204].copy_from_slice(&(index.wrapping_add(1)).to_le_bytes());
    }

    #[test]
    fn requests_come_back_with_their_answer() {
        let (mut q, mut ram) = queue();
        assert_eq!(q.next(&ram, true), Ok(None));
        ram[0x800..0x804].copy_from_slice(b"abcd");
        for round in 0..20u16 {
            descriptor(&mut ram, 0x100, 0x800, 2, NEXT, 3);
            descriptor(&mut ram, 0x130, 0x802, 2, NEXT, 4);
            descriptor(&mut ram, 0x140, 0x900, 3, WRITE | NEXT, 5);
            descriptor(&mut ram, 0x150, 0x910, 9, WRITE, 0);
            offer(&mut ram, 0);
            let request = q.next(&ram, false).unwrap().unwrap();
            assert_eq!(request.data(&ram, 100), b"abcd");
            assert_eq!(request.data(&ram, 3), b"abc");
            assert_eq!(request.answer(&mut ram, b"12345"), 5);
            assert_eq!((&ram[0x900..0x904], &ram[0x910..0x913]), (&b"123\0"[..], &b"45\0"[..]));
            ram[0x200] = (round % 2) as u8;
            assert_eq!(q.finish(&mut ram, request.head, 5), Ok(round % 2 == 0));
            assert_eq!(ram[0x302], round as u8 + 1);
            assert_eq!(ram[0x304 + 8 * (round as usize % 8) + 4], 5);
            assert_eq!(q.next(&ram, false), Ok(None));
        }
    }

    #[test]
    fn a_table_of_its_own_needs_the_feature() {
        for allowed in [true, false] {
            let (mut q, mut ram) = queue();
            descriptor(&mut ram, 0x100, 0x400, 32, INDIRECT, 0);
            descriptor(&mut ram, 0x400, 0x800, 4, NEXT, 1);
            descriptor(&mut ram, 0x410, 0x900, 4, WRITE, 0);
            offer(&mut ram, 0);
            let result = q.next(&ram, allowed);
            assert_eq!(result.is_ok(), allowed);
            if let Ok(Some(request)) = result {
                assert_eq!((request.read, request.write), (vec![0x800..0x804], vec![0x900..0x904]));
            }
        }
    }

    #[test]
    fn broken_requests_are_refused() {
        let cases: [fn(&mut [u8]); 9] = [
            // Outside of the memory, also with an overflow
            |ram| descriptor(ram, 0x100, 0xfff, 2, 0, 0),
            |ram| descriptor(ram, 0x100, u64::MAX, 2, 0, 0),
            // A circle
            |ram| descriptor(ram, 0x100, 0x800, 1, NEXT, 0),
            // Outside of the table
            |ram| descriptor(ram, 0x100, 0x800, 1, NEXT, 8),
            // Reading after writing
            |ram| {
                descriptor(ram, 0x100, 0x800, 1, NEXT | WRITE, 1);
                descriptor(ram, 0x110, 0x800, 1, 0, 0);
            },
            // A table inside a table, an odd one, an empty one, one that goes on
            |ram| {
                descriptor(ram, 0x100, 0x400, 16, INDIRECT, 0);
                descriptor(ram, 0x400, 0x400, 16, INDIRECT, 0);
            },
            |ram| descriptor(ram, 0x100, 0x400, 17, INDIRECT, 0),
            |ram| descriptor(ram, 0x100, 0x400, 0, INDIRECT, 0),
            |ram| descriptor(ram, 0x100, 0x400, 16, INDIRECT | NEXT, 1),
        ];
        for (number, case) in cases.into_iter().enumerate() {
            let (mut q, mut ram) = queue();
            case(&mut ram);
            offer(&mut ram, 0);
            assert_eq!(q.next(&ram, true), Err(Broken), "case {number}");
        }
        let (mut q, mut ram) = queue();
        ram[0x202] = 9;
        assert_eq!(q.next(&ram, true), Err(Broken));
        q.addresses[2] = 0xffe;
        assert_eq!(q.finish(&mut ram, 0, 0), Err(Broken));
    }
}
