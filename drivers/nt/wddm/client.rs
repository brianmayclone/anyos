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
const MEMORY: u32 = 3;
const ADDRESS: u32 = 6;
const VIRTUAL_ADDRESSES: u32 = 12;
const MODEL: u32 = 13;
const TYPE: u32 = 15;
const CAPS_1_3: u32 = 22;
const CAPS_2_0: u32 = 24;
const COUNT: u32 = 30;
const NAMES: u32 = 31;
const TABLES: u32 = 34;
/// The same as TYPE, of the card that draws if another one shows the picture
const TYPE_DRAWING: u32 = 57;
const CAPS_2_7: u32 = 70;

/// `RenderSupported` and `DisplaySupported` of `D3DKMT_ADAPTERTYPE`
const DRAWS: u32 = 1;
const SHOWS_PICTURES: u32 = 2;
/// `D3DKMT_DRIVERVERSION`: WDDM 2.7, as the driver is told
const WDDM_2_7: u32 = 2700;
/// `GpuMmuSupported` of `D3DKMT_WDDM_2_0_CAPS`
const OWN_TABLES: u32 = 2;
/// `D3DKMT_DEVICE_IDS::BusType` is an `INTERFACE_TYPE`.
const PCI_BUS: u32 = 5;

/// What a card with 3D has. It is only there once the card has drawn right.
#[derive(Clone, Copy)]
pub struct Drawing {
    /// Bytes on the card, and those of the computer that it may use
    pub memory: u64,
    pub shared: u64,
    /// `ReadOnlyMemorySupported`, `NoExecuteMemorySupported` and
    /// `CacheCoherentMemorySupported` of `D3DKMT_GPUMMU_CAPS`
    pub tables: u32,
    pub address_bits: u32,
}

/// Facts from the bus
pub struct Card {
    pub draws: Option<Drawing>,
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
            TYPE | TYPE_DRAWING => fill(data, &[SHOWS_PICTURES | if self.draws.is_some() { DRAWS } else { 0 }]),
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
            _ => self.draws.map_or(NOT_SUPPORTED, |d| d.answer(kind, data)),
        }
    }
}
impl Drawing {
    fn answer(&self, kind: u32, data: &mut [u8]) -> Status {
        let halves = |n: u64| [n as u32, (n >> 32) as u32];
        match kind {
            MEMORY => {
                let ([a, b], [c, d]) = (halves(self.memory), halves(self.shared));
                fill(data, &[a, b, 0, 0, c, d])
            }
            VIRTUAL_ADDRESSES => fill(data, &[1]),
            MODEL => fill(data, &[WDDM_2_7]),
            CAPS_2_0 => fill(data, &[OWN_TABLES]),
            // No second card beside it, and no queues that the card plans itself.
            CAPS_1_3 | CAPS_2_7 => fill(data, &[0]),
            // D3DKMT_QUERY_GPUMMU_CAPS starts with the number of the card in a chain.
            TABLES => match data.get(..4) {
                Some([0, 0, 0, 0]) => fill(data, &[0, self.tables, self.address_bits]),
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
