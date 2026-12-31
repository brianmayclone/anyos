// SPDX-License-Identifier: MIT
//! What the kernel itself knows about a card that a program has opened: whose
//! handle it is, and the answers that need no driver. Works on plain data, so
//! the same code runs in host tests. Layouts are from d3dkmthk.h.
use super::user::{Luid, Status, INVALID_PARAMETER, NOT_SUPPORTED, SUCCESS};
use alloc::vec::Vec;

/// Handles that one program may have open. A program that forgets to close
/// them cannot fill the memory of the kernel.
const LIMIT: usize = 1024;
const NO_MEMORY: Status = 0xc000_0017;

struct Handle {
    number: u32,
    /// The address space of the program
    owner: u64,
    luid: Luid,
}

/// Open cards of all programs
pub struct Handles {
    list: Vec<Handle>,
    last: u32,
}
impl Handles {
    pub const fn new() -> Self {
        Self { list: Vec::new(), last: 0 }
    }
    pub fn open(&mut self, owner: u64, luid: Luid) -> Result<u32, Status> {
        if self.list.iter().filter(|h| h.owner == owner).count() >= LIMIT || self.list.try_reserve(1).is_err() {
            return Err(NO_MEMORY);
        }
        // Handles of Windows are multiples of 0x40. A number in use is skipped.
        loop {
            self.last = self.last.wrapping_add(0x40);
            if self.last != 0 && self.list.iter().all(|h| h.number != self.last) {
                break;
            }
        }
        self.list.push(Handle { number: self.last, owner, luid });
        Ok(self.last)
    }
    /// The card behind a handle, only for the program that opened it
    pub fn card(&self, owner: u64, number: u32) -> Option<Luid> {
        self.list.iter().find(|h| h.number == number && h.owner == owner).map(|h| h.luid)
    }
    pub fn close(&mut self, owner: u64, number: u32) -> Status {
        match self.list.iter().position(|h| h.number == number && h.owner == owner) {
            Some(i) => {
                self.list.swap_remove(i);
                SUCCESS
            }
            None => INVALID_PARAMETER,
        }
    }
    /// The program has ended.
    pub fn forget(&mut self, owner: u64) {
        self.list.retain(|h| h.owner != owner);
    }
}

/// `KMTQUERYADAPTERINFOTYPE`, the kinds that are answered
pub const PRIVATE: u32 = 0;
const ADDRESS: u32 = 6;
const TYPE: u32 = 15;
const COUNT: u32 = 30;
const NAMES: u32 = 31;

/// A card without 3D: `DisplaySupported` of `D3DKMT_ADAPTERTYPE`
const SHOWS_PICTURES: u32 = 2;
/// `D3DKMT_DEVICE_IDS::BusType` is an `INTERFACE_TYPE`.
const PCI_BUS: u32 = 5;

/// Facts from the bus
pub struct Card {
    pub place: [u8; 3],
    pub vendor: u16,
    pub device: u16,
    /// Vendor of the board, then its number
    pub board: [u16; 2],
    pub revision: u8,
}
impl Card {
    /// Answers a question that is not for the driver.
    pub fn answer(&self, kind: u32, data: &mut [u8]) -> Status {
        match kind {
            ADDRESS => fill(data, &self.place.map(u32::from)),
            TYPE => fill(data, &[SHOWS_PICTURES]),
            COUNT => fill(data, &[1]),
            NAMES => match data.get(..4) {
                Some([0, 0, 0, 0]) => {
                    let [vendor, board] = self.board.map(u32::from);
                    let device = [self.vendor.into(), self.device.into(), vendor, board];
                    let [a, b, c, d] = device;
                    fill(data, &[0, a, b, c, d, self.revision.into(), PCI_BUS])
                }
                _ => INVALID_PARAMETER,
            },
            _ => NOT_SUPPORTED,
        }
    }
}

/// The program must ask with exactly the size of the answer.
fn fill(data: &mut [u8], words: &[u32]) -> Status {
    if data.len() != words.len() * 4 {
        return INVALID_PARAMETER;
    }
    for (place, word) in data.chunks_exact_mut(4).zip(words) {
        place.copy_from_slice(&word.to_le_bytes());
    }
    SUCCESS
}
