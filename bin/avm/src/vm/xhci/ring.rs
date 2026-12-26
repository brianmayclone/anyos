//! Rings of requests (TRBs) in the memory of the guest, chapter 4.9 of
//! "eXtensible Host Controller Interface for Universal Serial Bus".
use alloc::vec::Vec;

pub(super) const BYTES: u64 = 16;
/// Links that lead from one to the next without a request in between.
const LINKS: usize = 4;

pub(super) const NORMAL: u8 = 1;
pub(super) const SETUP: u8 = 2;
pub(super) const DATA: u8 = 3;
pub(super) const STATUS: u8 = 4;
const LINK: u8 = 6;
pub(super) const EVENT_DATA: u8 = 7;
pub(super) const NOTHING: u8 = 8;

const CYCLE: u32 = 1;
const TOGGLE: u32 = 2;
/// Report when less arrived than there is room.
pub(super) const SHORT: u32 = 4;
pub(super) const CHAIN: u32 = 16;
pub(super) const REPORT: u32 = 32;
/// The data is in the place of the address.
pub(super) const IMMEDIATE: u32 = 64;
/// Report without an interrupt.
pub(super) const QUIET: u32 = 1 << 9;

pub(super) fn read32(ram: &[u8], at: u64) -> Option<u32> {
    let at = usize::try_from(at).ok()?;
    Some(u32::from_le_bytes(ram.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
pub(super) fn read64(ram: &[u8], at: u64) -> Option<u64> {
    Some(read32(ram, at)? as u64 | (read32(ram, at.checked_add(4)?)? as u64) << 32)
}
pub(super) fn write32(ram: &mut [u8], at: u64, value: u32) -> Option<()> {
    let at = usize::try_from(at).ok()?;
    ram.get_mut(at..at.checked_add(4)?)?.copy_from_slice(&value.to_le_bytes());
    Some(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Trb {
    pub at: u64,
    pub parameter: u64,
    pub status: u32,
    pub control: u32,
}

impl Trb {
    pub fn kind(&self) -> u8 {
        (self.control >> 10 & 63) as u8
    }
    /// Bytes that a request with data moves.
    pub fn length(&self) -> usize {
        match self.kind() {
            NORMAL | DATA => (self.status & 0x1_ffff) as usize,
            _ => 0,
        }
    }
    pub fn has(&self, flag: u32) -> bool {
        self.control & flag != 0
    }
}

/// The guest told something that cannot be.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Broken;

/// Where the controller reads next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Ring {
    pub at: u64,
    pub cycle: bool,
}

impl Ring {
    /// As registers and contexts write it: the cycle is the lowest bit.
    pub fn new(pointer: u64) -> Self {
        Self { at: pointer & !15, cycle: pointer & 1 != 0 }
    }
    pub fn pointer(self) -> u64 {
        self.at | self.cycle as u64
    }

    /// The next request, if the guest has written it already.
    pub fn next(&mut self, ram: &[u8]) -> Result<Option<Trb>, Broken> {
        let mut ring = *self;
        for _ in 0..=LINKS {
            let word = |i: u64| read32(ram, ring.at.checked_add(4 * i).ok_or(Broken)?).ok_or(Broken);
            // The guest writes this word last.
            let control = word(3)?;
            if (control & CYCLE != 0) != ring.cycle {
                return Ok(None);
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::Acquire);
            let parameter = word(0)? as u64 | (word(1)? as u64) << 32;
            let trb = Trb { at: ring.at, parameter, status: word(2)?, control };
            if trb.kind() != LINK {
                ring.at += BYTES;
                *self = ring;
                return Ok(Some(trb));
            }
            ring = Self { at: parameter & !15, cycle: ring.cycle ^ trb.has(TOGGLE) };
        }
        Err(Broken)
    }
}

/// Requests that belong together, at most so many
const MOST: usize = 512;

/// The requests of the next transfer. None if the guest has not written all.
/// A control transfer goes from the setup to the end of its status.
pub(super) fn transfer(ring: &mut Ring, ram: &[u8], control: bool) -> Result<Option<Vec<Trb>>, Broken> {
    let (mut trbs, mut here) = (Vec::new(), *ring);
    let mut status = false;
    while trbs.len() < MOST {
        let Some(trb) = here.next(ram)? else { return Ok(None) };
        let fits = match trb.kind() {
            // Only the first one, and always the first one
            SETUP => control && trbs.is_empty() && trb.has(IMMEDIATE),
            NORMAL | DATA | EVENT_DATA | STATUS => !control || !trbs.is_empty(),
            NOTHING => true,
            _ => false,
        };
        if !fits {
            return Err(Broken);
        }
        status |= trb.kind() == STATUS;
        let alone = trb.kind() == NOTHING && trbs.is_empty();
        trbs.push(trb);
        if !trb.has(CHAIN) && (!control || status || alone) {
            *ring = here;
            return Ok(Some(trbs));
        }
    }
    Err(Broken)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn put(ram: &mut [u8], at: u64, parameter: u64, status: u32, control: u32) {
        for (i, value) in [parameter as u32, (parameter >> 32) as u32, status, control].into_iter().enumerate() {
            write32(ram, at + 4 * i as u64, value).unwrap();
        }
    }

    #[test]
    fn links_lead_on_and_turn_the_cycle() {
        let mut ram = alloc::vec![0; 0x400];
        put(&mut ram, 0x100, 7, 0, (NORMAL as u32) << 10 | 1);
        put(&mut ram, 0x110, 0x200, 0, (LINK as u32) << 10 | TOGGLE | 1);
        let mut ring = Ring::new(0x101);
        assert_eq!(ring.next(&ram).unwrap().unwrap().parameter, 7);
        put(&mut ram, 0x200, 8, 0, (NORMAL as u32) << 10 | 1);
        // This one is left from the last round.
        assert_eq!((ring.next(&ram), ring.pointer()), (Ok(None), 0x111));
        put(&mut ram, 0x200, 8, 0, (NORMAL as u32) << 10);
        assert_eq!(ring.next(&ram).unwrap().unwrap().at, 0x200);
        assert_eq!(ring.pointer(), 0x210);
        // A link to itself, and places without memory
        put(&mut ram, 0x300, 0x300, 0, (LINK as u32) << 10 | 1);
        assert_eq!(Ring::new(0x301).next(&ram), Err(Broken));
        for at in [0x3f8, 0x400, u64::MAX - 8] {
            assert_eq!(Ring { at, cycle: true }.next(&ram), Err(Broken));
        }
    }

    #[test]
    fn a_transfer_waits_for_all_of_its_parts() {
        let mut ram = alloc::vec![0; 0x4000];
        let normal = (NORMAL as u32) << 10 | 1;
        put(&mut ram, 0, 0, 5, normal | CHAIN);
        let mut ring = Ring::new(1);
        assert_eq!((transfer(&mut ring, &ram, false), ring.at), (Ok(None), 0));
        put(&mut ram, 16, 0, 5, normal);
        assert_eq!(transfer(&mut ring, &ram, false).unwrap().unwrap().len(), 2);
        assert_eq!(ring.at, 32);
        // One without end
        for i in 0..0x3ff {
            put(&mut ram, i * 16, 0, 5, normal | CHAIN);
        }
        assert_eq!(transfer(&mut Ring::new(1), &ram, false), Err(Broken));
        assert_eq!(transfer(&mut Ring::new(1), &ram, true), Err(Broken));
    }
}
