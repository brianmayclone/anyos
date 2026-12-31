// SPDX-License-Identifier: MIT
//! New allocations, one or several at once, and their end at the driver.
use super::{
    super::{
        abi_full::Place as Function,
        memory::abi::{AllocationInfo, CreateAllocation, HandleList, OpenAllocation, OpenInfo},
        schedule::abi::list_mut,
    },
    books::{Foreign, Resource},
    Engine, Ground, Result, Wish, INVALID, MOST_PRIVATE, NO_SPACE,
};
use alloc::{vec, vec::Vec};

/// Resource, DestroyResource and Create in the flags of the three calls
const RESOURCE: u32 = 1;
const CREATE: u32 = 1;
const MOST_AT_ONCE: usize = 1024;

impl<G: Ground> Engine<G> {
    /// Its number, and the private data as the driver left it
    pub fn add_allocation(&mut self, program: u32, wish: Wish) -> Result<(u32, Vec<u8>)> {
        self.add_allocations(program, vec![wish.private], wish.common, false)?.pop().ok_or(INVALID)
    }

    /// Several with common data: all of them or none. `resource`: the driver keeps
    /// something for the whole group until its last one is gone.
    pub fn add_allocations(
        &mut self, program: u32, private: Vec<Vec<u8>>, common: Vec<u8>, resource: bool,
    ) -> Result<Vec<(u32, Vec<u8>)>> {
        self.create(program, private, common, resource, &mut None)
    }

    /// One allocation on pages that are there already. The driver has to allow an
    /// aperture for it. All pages must stay until the keeper is dropped, and the
    /// program must be allowed to write to them: not every card can prevent that.
    pub fn add_foreign(&mut self, program: u32, wish: Wish, foreign: Foreign) -> Result<(u32, Vec<u8>)> {
        self.create(program, vec![wish.private], wish.common, false, &mut Some(foreign))?.pop().ok_or(INVALID)
    }

    fn create(
        &mut self, program: u32, mut private: Vec<Vec<u8>>, mut common: Vec<u8>, resource: bool,
        foreign: &mut Option<Foreign>,
    ) -> Result<Vec<(u32, Vec<u8>)>> {
        self.program(program)?;
        let small = |v: &Vec<u8>| v.len() <= MOST_PRIVATE;
        if !(1..=MOST_AT_ONCE).contains(&private.len()) || !private.iter().all(small) || !small(&common) {
            return Err(INVALID);
        }
        let info = |p: &mut Vec<u8>| AllocationInfo {
            private: list_mut(p),
            private_bytes: p.len() as u32,
            ..Default::default()
        };
        let mut all: Vec<AllocationInfo> = private.iter_mut().map(info).collect();
        let count = all.len() as u32;
        let mut create = CreateAllocation {
            private: list_mut(&mut common),
            private_bytes: common.len() as u32,
            count,
            list: all.as_mut_ptr() as u64,
            resource: 0,
            flags: if resource { RESOURCE } else { 0 },
        };
        let own: Vec<(u64, u32)> = all.iter().map(|info| (info.private, info.private_bytes)).collect();
        self.open_call(Function::CreateAllocation, self.adapter, &raw mut create as u64)?;
        // Some drivers clear these fields, and they are needed once more.
        for (info, (private, private_bytes)) in all.iter_mut().zip(own) {
            (info.private, info.private_bytes) = (private, private_bytes);
        }
        let group = if resource { self.next } else { 0 };
        if resource {
            let Some(next) = group.checked_add(1) else { return Err(NO_SPACE) };
            self.next = next;
            self.books.resources.insert(group, Resource { handle: create.resource, left: count });
        }
        let mut made = Vec::new();
        let result = all.iter().try_for_each(|info| {
            let id = self.hold_pages(program, info, foreign)?;
            made.push(id);
            self.books.allocations.get_mut(&id).ok_or(INVALID)?.resource = group;
            Ok(())
        });
        let result = result.and_then(|_| self.open(program, &made, &mut private, &mut common));
        if let Err(why) = result {
            for id in made {
                self.books.allocations.remove(&id);
                // It never was on the card.
                let _ = self.memory.end(id);
            }
            all.iter().for_each(|info| self.destroy_handle(info.handle, group));
            return Err(why);
        }
        // The driver may have asked for memory of its own in between.
        if let Err(why) = self.fill_new(program) {
            made.into_iter().for_each(|id| self.drop_allocation(id));
            return Err(why);
        }
        Ok(made.into_iter().zip(private).collect())
    }

    /// The driver looks up its own names meanwhile.
    fn open(&mut self, program: u32, made: &[u32], private: &mut [Vec<u8>], common: &mut [u8]) -> Result<()> {
        let device = self.program(program)?.device;
        // From our own list: a driver may have cleared the pointers in the one it got.
        let info = |(&ours, p): (&u32, &mut Vec<u8>)| OpenInfo {
            ours,
            private: list_mut(p),
            private_bytes: p.len() as u32,
            handle: 0,
        };
        let mut list: Vec<OpenInfo> = made.iter().zip(private).map(info).collect();
        let mut open = OpenAllocation {
            count: list.len() as u32,
            list: list.as_mut_ptr() as u64,
            private: list_mut(common),
            private_bytes: common.len() as u32,
            flags: CREATE,
            ..Default::default()
        };
        self.open_call(Function::OpenAllocation, device, &raw mut open as u64)?;
        // Not by the numbers in the list, which the driver could have changed.
        for (id, info) in made.iter().zip(&list) {
            self.books.allocations.get_mut(id).ok_or(INVALID)?.opened = info.handle;
        }
        Ok(())
    }

    /// The last one takes its resource along.
    pub(super) fn destroy_handle(&mut self, handle: u64, resource: u32) {
        let mut last = None;
        if let Some(group) = self.books.resources.get_mut(&resource) {
            group.left = group.left.saturating_sub(1);
            if group.left == 0 {
                last = self.books.resources.remove(&resource).map(|g| g.handle);
            }
        }
        let handles = [handle];
        let mut list = HandleList {
            count: 1,
            list: handles.as_ptr() as u64,
            resource: last.unwrap_or(0),
            flags: if last.is_some() { RESOURCE } else { 0 },
        };
        let _ = self.open_call(Function::DestroyAllocation, self.adapter, &raw mut list as u64);
    }
}
