// SPDX-License-Identifier: MIT
//! What the driver asks for while it is called: memory of its own for a device or
//! a context, addresses, and its own names for things. It asks in the middle of
//! our call to it, so the engine is lent for that time, see `Engine::open_call`.
//!
//! Such memory stays on the card until the driver gives it back. It belongs to a
//! program, but the program can neither move, map nor remove it.
use super::{
    memory::give_back,
    super::memory::{
        self,
        abi::{protect, AllocationInfo, DriverAllocation, DriverMap, DriverRange, DriverUpdate, MAP_ADDRESS},
        paging::Operation,
        space::What,
        tables::Place,
        PAGE,
    },
    Engine, Error, Ground, Result, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::vec::Vec;

/// Our name for the process, device and context of the system. No program has it.
pub(super) const SYSTEM: u64 = u32::MAX as u64;

/// AllowUserModeMapping in DXGKARGCB_RESERVEGPUVIRTUALADDRESSRANGE
const FOR_PROGRAMS: u32 = 1;

/// What a mapping shows, and its length
pub(super) fn what_of(id: u32, wish: &DriverMap) -> Result<(What, u64)> {
    let what = What::Memory {
        allocation: id,
        offset: wish.first_page.checked_mul(PAGE).ok_or(INVALID)?,
        write: wish.protection & protect::WRITE != 0,
        execute: wish.protection & protect::EXECUTE != 0,
        protection: wish.driver_protection,
    };
    Ok((what, wish.pages.checked_mul(PAGE).filter(|b| *b != 0).ok_or(INVALID)?))
}

impl<G: Ground> Engine<G> {
    /// DxgkCbCreateContextAllocation
    pub fn driver_allocation(&mut self, wish: &mut DriverAllocation) -> Result<()> {
        let info = AllocationInfo {
            size: wish.size,
            // Behind it the low half may be a size of pages, which is a power of two as well.
            align: if wish.align.is_power_of_two() { wish.align } else { 0 },
            segments: wish.segments,
            preferred: wish.preferred,
            handle: wish.theirs,
            flags: wish.flags,
            ..Default::default()
        };
        let program = match (wish.device, wish.context) {
            (0 | SYSTEM, 0 | SYSTEM) => {
                wish.ours = self.own_allocation(&info)?.into();
                return Ok(());
            }
            (0, context) => self.books.programs.iter().find(|(_, p)| p.contexts.contains_key(&(context as u32))).map(|(&id, _)| id),
            (device, _) => u32::try_from(device).ok(),
        };
        let program = program.ok_or(INVALID)?;
        self.program(program)?;
        let id = self.hold_inner(program, &info)?;
        if let Some(a) = self.books.allocations.get_mut(&id) {
            a.inner = true;
            a.both = wish.kind & MAP_ADDRESS != 0;
            a.visible = false;
        }
        let there = self.memory.want(id).map_err(Error::from).and_then(|steps| self.steps(&steps));
        if let Err(why) = there {
            self.drop_allocation(id);
            return Err(why);
        }
        // The card uses it whenever it works for this context, so it never moves.
        if let Err(why) = self.memory.hold(id) {
            self.drop_allocation(id);
            return Err(why.into());
        }
        self.fresh.push(id);
        wish.ours = id.into();
        Ok(())
    }

    fn inner(&self, ours: u64) -> Result<(u32, u32)> {
        let id = u32::try_from(ours).map_err(|_| INVALID)?;
        let a = self.books.allocations.get(&id).filter(|a| a.inner).ok_or(INVALID)?;
        Ok((id, a.owner))
    }

    /// DxgkCbDestroyContextAllocation
    pub fn end_driver_allocation(&mut self, ours: u64) -> Result<()> {
        let (id, owner) = self.inner(ours)?;
        // That of the system goes with the card.
        if owner != SYSTEM as u32 {
            // At once: later the driver does not know this memory any more, and it still
            // has to hear that it goes.
            self.drop_allocation(id);
        }
        Ok(())
    }

    /// DxgkCbMapContextAllocation. Returns the address for the program's process.
    pub fn driver_map(&mut self, wish: &DriverMap) -> Result<u64> {
        let (id, program) = self.inner(wish.allocation)?;
        if program == SYSTEM as u32 {
            return self.own_map(id, wish);
        }
        self.program(program)?;
        let (what, bytes) = what_of(id, wish)?;
        self.place_at(program, id, what, bytes, (wish.base, wish.low, wish.high))
    }

    /// DxgkCbUpdateContextAllocation. It is done when this returns.
    pub fn driver_update(&mut self, wish: &DriverUpdate) -> Result<()> {
        let (id, program) = self.inner(wish.allocation)?;
        if program == SYSTEM as u32 {
            return self.own_update(id, wish);
        }
        self.program(program)?;
        if wish.private_bytes as usize > MOST_PRIVATE {
            return Err(INVALID);
        }
        // The driver fills all of it, so it needs nothing before that.
        self.fresh.retain(|f| *f != id);
        let bytes = self.books.allocations[&id].bytes;
        self.show_and(id, |_, address| Operation::Context {
            address, bytes, private: wish.private, private_bytes: wish.private_bytes,
        })
    }

    /// Lets the driver write what its new memory starts with.
    pub(super) fn fill_new(&mut self, program: u32) -> Result<()> {
        let mut all = core::mem::take(&mut self.fresh);
        let owner = |id: &u32| self.books.allocations.get(id).map(|a| a.owner);
        all.retain(|id| owner(id).is_some());
        let (own, others): (Vec<u32>, Vec<u32>) = all.into_iter().partition(|id| owner(id) == Some(program));
        self.fresh = others;
        // All of it is there before the first one begins, and it is one piece of work.
        let (mut list, mut first) = (Vec::new(), Vec::new());
        for id in own {
            let at = self.memory.place(id).ok_or(INVALID)?;
            let (address, views) = self.lasting(id, at)?;
            list.extend(views);
            // Without it the driver takes the start of the card's memory for its place.
            if self.books.allocations[&id].told {
                list.push(Operation::Residency { allocation: id, at: Some(at) });
            }
            first.push(Operation::Init { allocation: id, at, address });
        }
        list.append(&mut first);
        self.run(&list, &[])
    }

    pub(super) fn show_and(&mut self, id: u32, then: impl FnOnce(Place, u64) -> Operation) -> Result<()> {
        let place = self.memory.place(id).ok_or(INVALID)?;
        let (address, mut list) = self.lasting(id, place)?;
        // Once for each place. That of the system is filled again after a reset.
        let told = self.books.allocations.get(&id).is_some_and(|a| a.told && (a.owner == SYSTEM as u32 || !list.is_empty()));
        if told {
            list.push(Operation::Residency { allocation: id, at: Some(place) });
        }
        list.push(then(place, address));
        self.run(&list, &[])
    }

    /// DxgkCbReserveGpuVirtualAddressRange: addresses that no program gets
    pub fn driver_range(&mut self, wish: &mut DriverRange) -> Result<()> {
        let (space, aside) = match wish.process {
            SYSTEM => (&mut self.system_space, None),
            process => {
                let id = u32::try_from(process).map_err(|_| INVALID)?;
                let p = self.books.programs.get_mut(&id).ok_or(INVALID)?;
                (&mut p.space, Some(&mut p.aside))
            }
        };
        let bytes = memory::up(wish.bytes, PAGE).ok_or(INVALID)?;
        let align = u64::from(wish.align.max(1));
        let start = if wish.base != 0 { wish.base } else { space.find(bytes, align, 0, 0)? };
        space.reserve(start, bytes)?;
        if let Some(aside) = aside.filter(|_| wish.flags & FOR_PROGRAMS == 0) {
            aside.push((start, start + bytes));
        }
        wish.start = start;
        Ok(())
    }

    /// DxgkCbGetHandleData: the driver's own name for an allocation. `opened`: the
    /// one that belongs to the device.
    pub fn driver_name(&self, ours: u32, opened: bool) -> Option<u64> {
        if let Some(a) = self.books.allocations.get(&ours) {
            return Some(if opened { a.opened } else { a.handle });
        }
        self.kept.get(&ours).filter(|_| !opened).map(|k| k.handle)
    }
    /// DxgkCbAcquireHandleData: it stays valid until it is let go as often.
    pub fn keep_name(&mut self, ours: u32, opened: bool) -> Option<u64> {
        let name = self.driver_name(ours, opened)?;
        let count = match self.books.allocations.get_mut(&ours) {
            Some(a) => &mut a.kept,
            None => &mut self.kept.get_mut(&ours)?.count,
        };
        *count = count.checked_add(1)?;
        Some(name)
    }
    pub fn let_name_go(&mut self, ours: u32) {
        if let Some(a) = self.books.allocations.get_mut(&ours) {
            a.kept = a.kept.saturating_sub(1);
        } else if let Some(kept) = self.kept.get_mut(&ours) {
            kept.count -= 1;
            if kept.count == 0 {
                let Some(kept) = self.kept.remove(&ours) else { return };
                self.destroy_handle(kept.handle, kept.resource);
                give_back(kept.pages, kept.foreign, self.off);
            }
        }
    }

    /// What a driver forgot to give back
    pub(super) fn drop_all(&mut self, program: u32) {
        let own = self.books.allocations.iter().filter(|(_, a)| a.owner == program);
        let own: Vec<u32> = own.map(|(&id, _)| id).collect();
        own.into_iter().for_each(|id| self.drop_allocation(id));
    }

    pub fn status(result: &Result<()>) -> u32 {
        match *result {
            Ok(()) => 0,
            Err(NO_SPACE) => 0xc000_009a,           // STATUS_NO_MEMORY
            Err(Error::Driver(status)) => status,
            Err(Error::Lost | Error::Off) => 0xc01e_0003, // STATUS_GRAPHICS_ADAPTER_WAS_RESET
            Err(_) => 0xc000_000d,
        }
    }
}
