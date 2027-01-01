// SPDX-License-Identifier: MIT
//! What the card and its programs have, and how the driver calls it.
use super::{
    super::{
        memory::{
            self,
            abi::{mode, Physical},
            paging::{Book, Pager},
            space::{Range, Space},
            tables::{Place, Tables, Update},
        },
        schedule::abi::{ContextInfo, Fault},
        setup::Card,
        work,
    },
    room::Rooms,
    windows::Shown,
    Pages,
};
use alloc::{boxed::Box, collections::BTreeMap, sync::Arc, vec::Vec};

pub(super) struct Allocation<P> {
    pub(super) owner: u32,
    pub(super) bytes: u64,
    /// The driver's names, for the card and for the device of the program
    pub(super) handle: u64,
    pub(super) opened: u64,
    /// The driver asked for it itself, and ends it as well.
    pub(super) inner: bool,
    /// Its program has given it up, see `retired.rs`.
    pub(super) retired: bool,
    /// It has the address that the system knows in the space of its program as well,
    /// because the driver wants that.
    pub(super) both: bool,
    /// The driver wants to hear where it is.
    pub(super) told: bool,
    /// The driver allows programs to look at it.
    pub(super) visible: bool,
    /// How often the driver holds on to its name
    pub(super) kept: u32,
    /// The group it was made in, or 0
    pub(super) resource: u32,
    /// Memory of the card that somebody looks at while it is locked
    pub(super) seen: Option<Shown>,
    /// Parts of the card use it without page tables.
    pub(super) physical: bool,
    /// Each has one page, or the first one has them all.
    pub(super) pages: Vec<P>,
    /// Where the processor sees all of it, if the driver relies on that
    pub(super) whole: Option<u64>,
    /// Instead of `pages`: those of somebody else, and what keeps them there
    pub(super) foreign: Option<Foreign>,
    /// The pages as an MDL
    pub(super) list: Vec<u64>,
}

/// Pages that belong to a program or somebody else. `keeper` is dropped once the
/// card cannot reach them any more, and never if that is not certain. Only the
/// driver knows how many it needs, so there may be more than that.
pub struct Foreign {
    pub pages: Vec<u64>,
    pub keeper: Box<dyn Keeper>,
}

pub trait Keeper {
    /// Only the first ones are needed. The others may go at once.
    fn shorten(&mut self, pages: usize);
    /// The allocation has ended. `stay`: the card may still write to these pages, so they
    /// are never given back. Otherwise they go back as soon as this is dropped.
    fn ended(&mut self, stay: bool) {
        let _ = stay;
    }
}

impl<P: Pages> Allocation<P> {
    pub(super) fn page(&self, index: usize) -> Option<u64> {
        match &self.foreign {
            Some(foreign) => foreign.pages.get(index).copied(),
            None if self.whole.is_some() => {
                let inside = (index as u64) < self.bytes / memory::PAGE;
                self.pages.first().filter(|_| inside).map(|p| p.physical() + index as u64 * memory::PAGE)
            }
            None => self.pages.get(index).map(|p| p.physical()),
        }
    }
    pub(super) fn clear(&self) {
        let bytes = if self.whole.is_some() { self.bytes } else { memory::PAGE };
        // SAFETY: each piece is that long and belongs to this allocation.
        self.pages.iter().for_each(|p| unsafe { (p.address() as *mut u8).write_bytes(0, bytes as usize) });
    }
}

/// The driver's name of a context, and the buffers it wants for its work
#[derive(Clone, Copy)]
pub(super) struct Context {
    pub(super) handle: u64,
    pub(super) wants: ContextInfo,
}

/// The card could not finish work of a program.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    Failed,
    Fault(Fault),
}

pub(super) struct Program {
    pub(super) space: Space,
    pub(super) tables: Tables,
    pub(super) process: u64,
    pub(super) device: u64,
    /// Our number, and the driver's name
    pub(super) contexts: BTreeMap<u32, Context>,
    /// Addresses that the driver keeps for its own memory: start and end
    pub(super) aside: Vec<(u64, u64)>,
    /// Those that the program has reserved. They stay when an allocation goes.
    pub(super) reserved: Vec<(u64, u64)>,
    /// The card was reset and has forgotten all addresses.
    pub(super) lost: bool,
    /// The program gets nothing more, but the card still knows its addresses.
    pub(super) failed: bool,
    /// Bytes that its work takes in the kernel until the card has done it
    pub(super) waiting: usize,
    /// What the card has reported about its work, the first time
    pub(super) trouble: Option<Trouble>,
}

impl Program {
    /// The driver keeps all of this for itself.
    pub(super) fn inside(&self, at: u64, end: u64) -> bool {
        self.aside.iter().any(|&(low, high)| low <= at && end <= high)
    }
    /// It stays reserved when nothing is mapped there any more.
    pub(super) fn keeps(&self, at: u64, end: u64) -> bool {
        self.inside(at, end) || self.reserved.iter().any(|&(low, high)| low <= at && end <= high)
    }
    /// Neighbours become one, because an allocation may lie across them.
    pub(super) fn keep(&mut self, at: u64, end: u64) {
        let (mut low, mut high) = (at, end);
        self.reserved.retain(|&(start, end)| {
            let beside = start <= high && low <= end;
            if beside {
                (low, high) = (low.min(start), high.max(end));
            }
            !beside
        });
        self.reserved.push((low, high));
    }
    /// The program does not need its reservation any more, or not this part.
    pub(super) fn give_up(&mut self, at: u64, end: u64) {
        let parts = |&(low, high): &(u64, u64)| [(low, high.min(at)), (low.max(end), high)];
        self.reserved = self.reserved.iter().flat_map(parts).filter(|(low, high)| low < high).collect();
    }
    pub(super) fn touches(&self, at: u64, end: u64) -> bool {
        self.aside.iter().any(|&(low, high)| low < end && at < high)
    }
}

/// What the driver has for a group of allocations
pub(super) struct Resource {
    pub(super) handle: u64,
    pub(super) left: u32,
}

/// An allocation that ended while the driver holds on to its name. As long as that
/// lasts the driver may take its pages for valid, so nobody else gets them.
pub(super) struct Kept<P> {
    pub(super) handle: u64,
    pub(super) resource: u32,
    pub(super) count: u32,
    pub(super) pages: Vec<P>,
    pub(super) foreign: Option<Foreign>,
}

/// An event of a program. It stays as long as somebody has this, also after the
/// program has closed its handle.
pub trait Sound: Send + Sync {
    /// Never with a lock held
    fn ring(self: Arc<Self>);
}
pub(super) struct Bell {
    pub(super) owner: u32,
    pub(super) sound: Arc<dyn Sound>,
    /// Gone once it has rung, or one of these contexts has. Empty for one that stays.
    pub(super) once: Vec<u32>,
}

/// A fence whose value lies in memory that the program and the card see
pub(super) struct Fence {
    pub(super) owner: u32,
    /// Its page: the block and the place in there
    pub(super) block: u32,
    pub(super) index: u64,
    /// Where the kernel sees the page, as long as the block is there
    pub(super) page: u64,
    /// What the page had when it was last compared with the books
    pub(super) told: u64,
}

/// Pages for the fences of one program, which the card knows until the program ends
pub(super) struct Block<P> {
    pub(super) owner: u32,
    pub(super) pages: P,
    pub(super) at: u64,
    pub(super) bytes: u64,
    /// Those that nobody has
    pub(super) free: Vec<u64>,
    /// Those whose fence is gone, each with the number of the first job after that. Older
    /// work of the program may still write there, also if it has not started yet.
    pub(super) used: Vec<(u64, u64)>,
}

/// Bytes that the work of one program may take in the kernel
pub(super) const WAITING: usize = 16 << 20;

pub(super) struct Job {
    pub(super) program: u32,
    pub(super) context: u64,
    pub(super) address: u64,
    pub(super) bytes: u32,
    /// As long as the driver wants it, and how much of it came from the program
    pub(super) private: Vec<u8>,
    pub(super) from_program: u32,
    /// It was stopped half-way before.
    pub(super) again: bool,
    /// The driver only acts as if the card did it.
    pub(super) idle: bool,
}

impl Job {
    /// What it takes, with this much private data
    pub(super) fn bytes(private: usize) -> usize {
        private + core::mem::size_of::<Self>()
    }
}

/// What the parts below look things up in
pub(super) struct Books<P> {
    pub(super) card: Card,
    pub(super) allocations: BTreeMap<u32, Allocation<P>>,
    pub(super) resources: BTreeMap<u32, Resource>,
    pub(super) programs: BTreeMap<u32, Program>,
    /// None only while it is made
    pub(super) pager: Option<Pager>,
    pub(super) process: u64,
    pub(super) context: u64,
    pub(super) tables: Rooms<P>,
    pub(super) dummy: P,
}

impl<P: Pages> Book for Books<P> {
    fn bytes(&self, allocation: u32) -> Option<u64> {
        Some(self.allocations.get(&allocation)?.bytes)
    }
    fn page(&self, allocation: u32, index: u64) -> Option<u64> {
        self.allocations.get(&allocation)?.page(index as usize)
    }
    fn uses(&self, allocation: u32) -> Vec<(u32, Range)> {
        // Nobody else sees it: sharing is not there yet.
        let Some(a) = self.allocations.get(&allocation) else { return Vec::new() };
        let Some(program) = self.programs.get(&a.owner).filter(|p| !p.lost) else { return Vec::new() };
        program.space.uses(allocation).map(|r| (a.owner, *r)).collect()
    }
    fn leaves(&self, space: Option<u32>, at: u64, end: u64) -> memory::Result<Vec<Update>> {
        let tables = match space {
            Some(space) => self.programs.get(&space).map(|p| &p.tables),
            None => self.pager.as_ref().map(|p| p.tables()),
        };
        tables.ok_or(memory::Error::Invalid)?.leaves(at, end)
    }
    fn aperture(&self, segment: u32) -> bool {
        self.card.segments.get(segment as usize).is_some_and(|s| s.aperture())
    }
    fn physical(&self, allocation: u32) -> bool {
        self.allocations.get(&allocation).is_some_and(|a| a.physical)
    }
    /// The driver hears about its own memory together with its first content.
    fn told(&self, allocation: u32) -> bool {
        self.allocations.get(&allocation).is_some_and(|a| a.told && !a.inner)
    }
    fn table(&self, place: Place) -> Option<Physical> {
        self.tables.physical(place)
    }
}

impl<P: Pages> work::Names for Books<P> {
    fn allocation(&self, id: u32) -> Option<u64> {
        Some(self.allocations.get(&id)?.handle)
    }
    fn process(&self, space: Option<u32>) -> Option<u64> {
        match space {
            Some(space) => Some(self.programs.get(&space)?.process),
            None => Some(self.process),
        }
    }
    fn root(&self, space: Option<u32>) -> Option<Physical> {
        let tables = match space {
            Some(space) => &self.programs.get(&space)?.tables,
            None => self.pager.as_ref()?.tables(),
        };
        self.tables.physical(tables.root())
    }
    fn mode(&self) -> u32 {
        self.card.mmu.update_mode
    }
    fn can(&self) -> u32 {
        self.card.mmu.flags
    }
    fn table(&self, table: Physical, wanted: u32) -> Option<Physical> {
        match wanted {
            mode::PROCESSOR => Some(Physical::address(self.tables.seen(table)?)),
            mode::CARD_VIRTUAL => Some(Physical::address(self.tables.shown(table)?)),
            _ => Some(table),
        }
    }
    fn seen(&self, allocation: u32) -> Option<u64> {
        self.allocations.get(&allocation)?.whole
    }
    fn list(&self, allocation: u32) -> Option<u64> {
        Some(self.allocations.get(&allocation)?.list.as_ptr() as u64)
    }
    fn dummy(&self) -> u64 {
        self.dummy.physical()
    }
    fn context(&self) -> u64 {
        self.context
    }
}
