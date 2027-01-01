// SPDX-License-Identifier: MIT
//! One card with 3D: joins the books for memory and work with its driver.
//!
//! All of it runs on the control thread of the card, one call after the other.
//! `Ground` is what the system gives, so host tests run the same code. Programs
//! never reach this directly: numbers of allocations and programs are checked
//! here, but whether a program may use them is for the caller to know.
//!
//! | File | Task |
//! | --- | --- |
//! | `books.rs` | What the card and its programs have |
//! | `changes.rs` | Addresses without memory, and changes that wait for work |
//! | `line.rs` | The queue for paging |
//! | `create.rs` | New allocations and groups of them |
//! | `memory.rs` | Allocations and addresses |
//! | `fences.rs` | What programs see directly: fences and locked memory |
//! | `objects.rs` | Mutexes, semaphores and fences that only the card sees, and events |
//! | `driver.rs` | What the driver asks for while it is called |
//! | `own.rs` | Memory of the driver for the system itself |
//! | `jobs.rs` | Work of programs, and resets |
//! | `screen.rs` | The picture that an output shows |
//! | `retired.rs` | Allocations that programs have given up |
//! | `readback.rs` | That picture again, read from the card |
//! | `watches.rs` | Events that are set when fences get there |
//! | `windows.rs` | Where the processor sees memory of the card |
mod books;
mod changes;
mod create;
mod driver;
#[cfg(any(test, feature = "display-escape-test"))]
mod escape;
mod fences;
pub mod history;
mod objects;
mod jobs;
mod line;
mod memory;
mod own;
mod readback;
mod retired;
mod room;
mod screen;
mod watches;
mod windows;

use self::{
    memory::give_back,
    books::{Bell, Block, Books, Context, Fence, Job, Kept, Program},
    jobs::Wait,
    line::{Line, Paper},
    room::{Room, Rooms},
    windows::{Shown, Windows},
};
use super::{
    abi_full::Place as Function,
    memory::{
        abi::{can, mode, Physical, Query, SetRoot},
        paging::{self, Operation, Pager},
        residency::{Memory, Step},
        space::Space,
        tables::{Level, Place, Tables},
        up, Error as MemoryError, Result as MemoryResult, PAGE,
    },
    schedule::{self, abi::*, Scheduler},
    setup::{self, Card},
    work,
};
use alloc::{collections::{BTreeMap, VecDeque}, vec, vec::Vec};
use core::cell::RefCell;

/// The most memory for page tables
const TABLES: u64 = 64 << 20;
/// For those of the system alone
const SYSTEM_TABLES: u64 = 16 << 20;
/// The largest allocation, and the longest private data of a program
const MOST: u64 = 4 << 30;
const MOST_PRIVATE: usize = 64 << 10;
/// Of one program
const MOST_CONTEXTS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Memory(MemoryError),
    Schedule(schedule::Error),
    /// The driver refused with this status.
    Driver(u32),
    /// The card was reset, and this program has to start anew.
    Lost,
    /// The card stays off.
    Off,
}
impl From<MemoryError> for Error {
    fn from(e: MemoryError) -> Self {
        Self::Memory(e)
    }
}
impl From<schedule::Error> for Error {
    fn from(e: schedule::Error) -> Self {
        Self::Schedule(e)
    }
}
pub type Result<T> = core::result::Result<T, Error>;
const INVALID: Error = Error::Memory(MemoryError::Invalid);
const NO_SPACE: Error = Error::Memory(MemoryError::NoSpace);
const CONFLICT: Error = Error::Memory(MemoryError::Conflict);

/// Memory of the computer: cleared, in one piece, and it never moves.
pub trait Pages {
    fn address(&self) -> u64;
    fn physical(&self) -> u64;
}

pub trait Ground: Clone {
    type Pages: Pages;
    /// See Engine::picture_node. Every card has part 0, which draws.
    fn picture_node(&self, _adapter: u64, _nodes: u32) -> u32 {
        0
    }
    /// Functions without a result give anything back.
    fn call(&self, function: Function, handle: u64, argument: u64) -> u32;
    fn pages(&self, bytes: u64) -> Option<Self::Pages>;
    /// Where the processor sees this memory of the card
    fn map(&self, physical: u64, bytes: u64) -> Option<u64>;
    fn unmap(&self, address: u64, bytes: u64);
    /// The same for programs that look at it: whether it belongs to the card. It
    /// stays with the card until it is let go as often.
    fn hold(&self, physical: u64, bytes: u64) -> bool;
    fn let_go(&self, physical: u64, bytes: u64);
    /// The oldest report of the driver that was not taken yet
    fn notice(&self) -> Option<Notice>;
    /// Until this is taken back, the driver may ask this engine for something from
    /// within a call. Returns what was lent before.
    fn lend(&self, engine: *mut ()) -> *mut ();
    /// Lets others run until the card reports something, for a millisecond at most.
    fn rest(&self);
    /// In milliseconds
    fn now(&self) -> u64;
    /// This fence has got to a higher value, which threads may wait for.
    fn reached(&self, fence: u32, value: u64);
    /// The driver wants the lists of a picture with nothing but virtual addresses.
    fn virtual_lists(&self) -> bool {
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// It used this address without having memory there.
    Fault(u64),
    Failed(u32),
    /// It never ends, because the card was reset or its program is gone.
    Lost,
}

/// What a program wants to be made
pub struct Wish {
    /// For the driver, from the vendor's own library. It may change it.
    pub private: Vec<u8>,
    /// For all allocations of one call. Only read.
    pub common: Vec<u8>,
}

pub use books::{Foreign, Keeper, Sound, Trouble};
pub use jobs::Order;
pub use fences::Seen;
pub use readback::UNTOUCHED;
#[allow(unused_imports)]
pub use screen::{Mode, Rect, Scanout, Screen};
pub use memory::Protect;

pub struct Engine<G: Ground> {
    ground: G,
    /// What the driver calls its card
    adapter: u64,
    device: u64,
    books: Books<G::Pages>,
    memory: Memory,
    scheduler: Scheduler,
    line: Line<G::Pages>,
    /// The allocation with the page tables and its place, where it never moves. None
    /// if they lie in memory of the computer.
    tables: Vec<(u32, Place)>,
    jobs: BTreeMap<u64, Job>,
    /// Number for the driver, engine, number of the scheduler, and the job
    running: Vec<(u32, usize, u32, u64)>,
    /// Nodes that were asked to stop, and since when
    stopping: BTreeMap<u32, u64>,
    /// Those with a value in memory. The scheduler has all of them.
    fences: BTreeMap<u32, Fence>,
    fence_blocks: BTreeMap<u32, Block<G::Pages>>,
    retired: Vec<retired::Retired>,
    /// Mutexes, semaphores and fences that no program sees, and whose they are
    unseen: BTreeMap<u32, u32>,
    /// Events of programs. They are in `unseen` as well.
    bells: BTreeMap<u32, Bell>,
    /// Events that wait for fences
    watches: Vec<watches::Watch>,
    /// Changes of addresses that stand in line
    changes: VecDeque<changes::Waiting>,
    /// Memory of the driver that it has not filled yet
    fresh: Vec<u32>,
    /// Addresses of the system that its driver keeps for itself
    system_space: Space,
    windows: RefCell<Windows>,
    /// Where the processor sees the page tables
    tables_shown: Option<Shown>,
    /// Memory of the driver for the context of the system
    own: own::Own,
    /// The card is just coming back from a reset.
    again: bool,
    /// Allocations that ended while the driver holds on to their names
    kept: BTreeMap<u32, Kept<G::Pages>>,
    ended: Vec<(u64, Outcome)>,
    next: u32,
    next_job: u64,
    /// Work that the card itself has reported as done. Work that failed or was
    /// lost does not count, and neither does moving memory.
    pub done: u64,
    off: bool,
}

impl<G: Ground> Engine<G> {
    /// `copy`: how much of the memory moves in one piece.
    pub fn start(ground: G, adapter: u64, copy: u64) -> Result<Self> {
        let card = setup::discover(|q: &Query| ground.call(Function::QueryAdapterInfo, adapter, q as *const Query as u64))?;
        let levels = card.tables();
        let mut memory = card.memory();
        // One piece for all page tables, in the segment that the driver names
        let segment = card.levels[0].segment.index().ok_or(INVALID)?;
        if card.levels.iter().any(|l| l.segment.index() != Some(segment)) {
            return Err(INVALID);
        }
        let on_card = !card.segments[segment as usize].aperture();
        let apart = card.tables_apart()?;
        // The one that the processor writes comes first.
        let mut tables = Vec::new();
        for (segment, most) in apart.map(|s| (s, SYSTEM_TABLES)).into_iter().chain(on_card.then_some((segment, TABLES))) {
            let about = &card.segments[segment as usize];
            let bytes = (about.size / 4).min(most) & !(PAGE - 1);
            let align = card.levels.iter().map(|l| u64::from(l.align)).max().unwrap_or(0).max(about.step());
            let id = memory.create(bytes, align, &[segment])?;
            memory.want(id)?;
            tables.push((id, memory.place(id).ok_or(INVALID)?));
        }
        // Paging buffers lie in memory of the computer. A driver names the aperture for
        // that, and the card finds them through page tables, so they need no place in it.
        let elsewhere = card.paging.paging_segment.index().is_some_and(|i| !card.segments[i as usize].aperture());
        if elsewhere || u64::from(card.paging.paging_bytes) > 1 << 20 {
            return Err(INVALID);
        }
        let (buffer_bytes, private_bytes) = (card.paging.paging_bytes, card.paging.paging_private_bytes);
        if private_bytes as usize > MOST_PRIVATE {
            return Err(INVALID);
        }
        let line = Line {
            pages: ground.pages(buffer_bytes.into()).ok_or(NO_SPACE)?,
            bytes: buffer_bytes,
            private: vec![0; (private_bytes as usize).div_ceil(8)],
            private_bytes,
            address: 0,
            node: card.paging_node.into(),
            context: 0,
            number: 0,
            late: Vec::new(),
        };
        let dummy = ground.pages(PAGE).ok_or(NO_SPACE)?;
        let nodes = card.nodes.into();
        let system_space = Space::new(card.mmu.address_bits)?;
        // Last, because from here on the engine gives it back.
        // The first tables are written by the processor.
        let mut windows = Windows::new(&card);
        let (mut tables_shown, mut room) = (None, Room::in_computer(segment, TABLES));
        if let Some(&(id, base)) = tables.first() {
            let bytes = memory.size(id).ok_or(INVALID)?;
            let shown = windows.open(&ground, adapter, &card, 0, (base.segment, base.offset, bytes))?;
            let Some(window) = ground.map(shown.physical, bytes) else {
                windows.close(&ground, adapter, &card, &shown);
                return Err(NO_SPACE);
            };
            (tables_shown, room) = (Some(shown), Room::on_card(base, bytes, Some(window)));
        }
        let rooms = match tables.get(1) {
            Some(&(id, base)) => {
                let programs = Room::on_card(base, memory.size(id).unwrap_or(0), None);
                Rooms { programs, apart: Some(room) }
            }
            None => Rooms { programs: room, apart: None },
        };
        let mut engine = Self {
            ground,
            adapter,
            device: 0,
            books: Books {
                card, allocations: BTreeMap::new(),
            resources: BTreeMap::new(), programs: BTreeMap::new(), pager: None, process: 0, context: 0,
                tables: rooms, dummy,
            },
            memory,
            scheduler: Scheduler::new(nodes),
            line,
            tables,
            jobs: BTreeMap::new(),
            running: Vec::new(),
            stopping: BTreeMap::new(),
            fences: BTreeMap::new(),
            fence_blocks: BTreeMap::new(),
            retired: Vec::new(),
            unseen: BTreeMap::new(),
            watches: Vec::new(),
            bells: BTreeMap::new(),
            changes: VecDeque::new(),
            fresh: Vec::new(),
            system_space,
            windows: RefCell::new(windows),
            tables_shown,
            own: BTreeMap::new(),
            again: false,
            kept: BTreeMap::new(),
            ended: Vec::new(),
            next: 1,
            next_job: 1,
            done: 0,
            off: false,
        };
        let result = engine.system(&levels, copy);
        if let Err(why) = result {
            engine.leave_system();
            return Err(why);
        }
        Ok(engine)
    }

    /// The process that moves memory
    fn system(&mut self, levels: &[Level], copy: u64) -> Result<()> {
        self.books.process = self.create_process(driver::SYSTEM, PROCESS_SYSTEM)?;
        let root = self.table(levels.last().ok_or(INVALID)?.bytes)?;
        let buffers = up(self.line.bytes.into(), PAGE).ok_or(INVALID)? + self.room_to_show();
        let bits = self.books.card.mmu.address_bits;
        // The driver chose first, and may insist on certain addresses.
        let room = Pager::room(copy, buffers);
        // AMD's driver keeps addresses at the start and enters its own tables for them as soon
        // as there is a table above. So these lie beside them, and share that one.
        let low = if self.books.card.mmu.update_mode == mode::CARD_VIRTUAL { PAGE } else { 1 << 30 };
        let start = self.system_space.find(room, 1 << 21, low, 0).or_else(|_| self.system_space.find(room, PAGE, 0, 0))?;
        self.system_space.reserve(start, room)?;
        let (pager, _) = Pager::new(levels, bits, root, start, (copy, buffers), |b| self.table(b), |p, b| self.give(p, b))?;
        self.books.pager = Some(pager);
        // From here on the driver may ask for memory of its own.
        self.device = self.create_device(driver::SYSTEM, self.books.process, DEVICE_SYSTEM)?;
        self.write_system(true)?;
        self.books.context = self.create_context(driver::SYSTEM, self.device, self.line.node, CONTEXT_SYSTEM | CONTEXT_VIRTUAL, &[])?.handle;
        self.line.context = self.books.context;
        // Some drivers write nothing without this context and still report success.
        self.write_system(true)?;
        self.set_root(self.books.context, root);
        if !self.system_written() {
            // The driver may have entries of its own in the root now.
            self.write_system(false)?;
        }
        // With empty tables the card would only run into faults.
        if self.system_written() { self.fill_own() } else { Err(INVALID) }
    }

    /// Does the memory of the card hold something in each table that points further?
    /// The top one does not count, as the driver writes there too.
    fn system_written(&self) -> bool {
        let Some(pager) = self.books.pager.as_ref() else { return false };
        pager.tables().again().iter().filter(|u| u.level + 1 < self.books.card.levels.len()).all(|update| {
            let start = update.table.offset - self.books.tables.system().base().offset;
            (0..u64::from(self.books.card.levels[update.level].bytes) / 8).any(|i| self.books.tables.system().read(start + i * 8).is_some_and(|v| v != 0))
        })
    }

    /// Writes all page tables of the system, for a card that has none of them.
    /// `clean`: also empties the top one.
    fn write_system(&mut self, clean: bool) -> Result<()> {
        let books = &self.books;
        let pager = books.pager.as_ref().ok_or(INVALID)?;
        let mut list = Vec::new();
        if clean {
            list.push(paging::empty(pager.tables(), None, books)?);
        }
        list.extend(paging::pointers(pager.tables(), &pager.tables().again(), None, books)?);
        let memory = Physical::computer(self.line.pages.physical());
        let bytes = up(self.line.bytes.into(), PAGE).ok_or(INVALID)?;
        let (address, seen) = pager.buffer(0, memory, bytes, books)?;
        list.extend(seen);
        if self.room_to_show() != 0 {
            // All of them, so a new table needs no change before its own first one.
            let (mut after, mut places) = (bytes, Vec::new());
            for (all, size) in books.tables.whole().ok_or(INVALID)? {
                let (at, seen) = pager.buffer(after, all, size, books)?;
                list.extend(seen);
                places.push(at);
                after += size;
            }
            books.tables.show(&places);
        }
        list.extend(self.own_views()?);
        self.line.address = address;
        self.at_once(list)
    }
    /// How much memory of page tables the system has to see, because the card changes them
    /// through its addresses. The first ones of the system come from the processor.
    fn room_to_show(&self) -> u64 {
        let virtually = self.books.card.mmu.update_mode == mode::CARD_VIRTUAL;
        if virtually { self.books.tables.all().map(|room| room.size()).sum() } else { 0 }
    }
    fn write_now(&mut self, list: &[Operation]) -> Result<()> {
        let private = self.line.private_bytes;
        let mut paper = Paper { ground: &self.ground, adapter: self.adapter, line: &mut self.line };
        work::now(list, &self.books, &mut paper, private).map_err(driver)
    }

    /// For the system
    fn table(&self, bytes: u64) -> MemoryResult<Place> {
        self.books.tables.system().take(&self.ground, bytes)
    }
    fn give(&self, place: Place, bytes: u64) {
        self.books.tables.give(place, bytes);
    }

    fn call<T>(&self, function: Function, handle: u64, argument: &mut T) -> Result<()> {
        match self.ground.call(function, handle, argument as *mut T as u64) {
            0 => Ok(()),
            status => Err(Error::Driver(status)),
        }
    }
    /// A call from which the driver may ask for more, see `driver.rs`. All books
    /// have to be in order before it, and may have changed after it.
    fn open_call(&mut self, function: Function, handle: u64, argument: u64) -> Result<()> {
        let ground = self.ground.clone();
        let before = ground.lend(self as *mut Self as *mut ());
        let status = ground.call(function, handle, argument);
        ground.lend(before);
        if status == 0 { Ok(()) } else { Err(Error::Driver(status)) }
    }
    /// A call about modes and outputs, with the status of the driver
    pub fn ask_mode(&mut self, function: Function, argument: u64) -> u32 {
        match self.open_call(function, self.adapter, argument) {
            Err(Error::Driver(status)) => status,
            _ => 0,
        }
    }
    fn create_process(&mut self, ours: u64, flags: u32) -> Result<u64> {
        let mut p = CreateProcess { ours, flags, ..Default::default() };
        self.open_call(Function::CreateProcess, self.adapter, &raw mut p as u64)?;
        Ok(p.theirs)
    }
    fn create_device(&mut self, ours: u64, process: u64, flags: u64) -> Result<u64> {
        let mut d = CreateDevice { handle: ours, process, flags_or_info: flags, ..Default::default() };
        self.open_call(Function::CreateDevice, self.adapter, &raw mut d as u64)?;
        Ok(d.handle)
    }
    fn create_context(&mut self, ours: u64, device: u64, node: u32, flags: u32, private: &[u8]) -> Result<Context> {
        let (at, private_bytes) = (list(private), private.len() as u32);
        let handle = ours;
        let mut c = CreateContext { handle, node, engines: 1, flags, private: at, private_bytes, ..Default::default() };
        self.open_call(Function::CreateContext, device, &raw mut c as u64)?;
        Ok(Context { handle: c.handle, wants: c.info })
    }
    fn set_root(&self, context: u64, root: Place) {
        let levels = &self.books.card.levels;
        let entries = levels.last().map_or(0, |l| 1 << l.index_bits);
        let Some(table) = self.books.tables.physical(root) else { return };
        let _ = self.call(Function::SetRootPageTable, self.adapter, &mut SetRoot { context, table, entries });
    }

    /// Lets the card do this, and waits for it. If that fails, nobody knows what
    /// the card has done, so it is reset.
    fn run(&mut self, list: &[Operation], steps: &[Step]) -> Result<()> {
        if self.off {
            return Err(Error::Off);
        }
        if list.is_empty() {
            return Ok(());
        }
        self.wait(Wait::Node(self.line.node), steps)?;
        if self.books.card.mmu.flags & can::ONLY_IDLE != 0 {
            for operation in list {
                if let Operation::Update { space: Some(program), .. } = operation {
                    self.wait(Wait::Program(*program), steps)?;
                }
            }
        }
        let mut paper = Paper { ground: &self.ground, adapter: self.adapter, line: &mut self.line };
        let result = work::run(list, &self.books, &mut paper);
        result.map_err(|_| self.reset(steps))
    }
    fn steps(&mut self, steps: &[Step]) -> Result<()> {
        let pager = self.books.pager.as_ref().ok_or(INVALID)?;
        match pager.operations(steps, &self.books) {
            Ok(list) => self.run(&list, steps),
            Err(_) => Err(self.reset(steps)),
        }
    }

    fn program(&self, id: u32) -> Result<&Program> {
        if self.off {
            return Err(Error::Off);
        }
        let program = self.books.programs.get(&id).ok_or(INVALID)?;
        if program.lost || program.failed { Err(Error::Lost) } else { Ok(program) }
    }
    /// The program has to start anew, or it is gone.
    pub fn lost(&self, program: u32) -> bool {
        self.program(program).is_err()
    }
    /// What went wrong with its work first, if anything did. It can still go on.
    pub fn trouble(&self, program: u32) -> Option<Trouble> {
        self.books.programs.get(&program)?.trouble
    }
    fn owned(&self, program: u32, allocation: u32) -> Result<()> {
        self.program(program)?;
        let found = self.books.allocations.get(&allocation).filter(|a| a.owner == program && !a.retired);
        found.map(|_| ()).ok_or(INVALID)
    }

    pub fn add_program(&mut self) -> Result<u32> {
        if self.off {
            return Err(Error::Off);
        }
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        let (levels, bits) = (self.books.card.tables(), self.books.card.mmu.address_bits);
        let space = Space::new(bits)?;
        let root = self.books.tables.programs.take(&self.ground, levels.last().ok_or(INVALID)?.bytes)?;
        let tables = Tables::new(&levels, bits, root).inspect_err(|_| self.give(root, levels[levels.len() - 1].bytes))?;
        let program = Program { space, tables, process: 0, device: 0, contexts: BTreeMap::new(), aside: Vec::new(), reserved: Vec::new(), lost: false, failed: false, waiting: 0, trouble: None };
        // From here on the driver may ask for memory of this program.
        self.books.programs.insert(id, program);
        if let Err(why) = self.begin(id) {
            self.remove_program(id);
            return Err(why);
        }
        Ok(id)
    }
    fn begin(&mut self, id: u32) -> Result<()> {
        let process = self.create_process(id.into(), 0)?;
        self.books.programs.get_mut(&id).ok_or(INVALID)?.process = process;
        // The card must not follow what is left in this memory.
        let first = paging::empty(&self.books.programs[&id].tables, Some(id), &self.books)?;
        self.run(&[first], &[])?;
        let device = self.create_device(id.into(), process, 0)?;
        self.books.programs.get_mut(&id).ok_or(INVALID)?.device = device;
        self.fill_new(id)
    }

    /// Ends all it has. Safe for a program that was lost.
    pub fn remove_program(&mut self, id: u32) {
        let Some(program) = self.books.programs.get(&id) else { return };
        let contexts: Vec<u32> = program.contexts.keys().copied().collect();
        contexts.into_iter().for_each(|c| self.remove_context(id, c));
        self.end_views(id);
        self.forget_retired(id);
        let fences: Vec<u32> = self.fences.iter().filter(|(_, f)| f.owner == id).map(|(&f, _)| f).collect();
        fences.into_iter().for_each(|f| self.remove_fence(f));
        self.end_blocks(id);
        let unseen: Vec<u32> = self.unseen.iter().filter(|(_, owner)| **owner == id).map(|(&o, _)| o).collect();
        unseen.into_iter().for_each(|o| self.remove_object(o));
        self.end_own_watches(id);
        let own = self.books.allocations.iter().filter(|(_, a)| a.owner == id && !a.inner);
        let own: Vec<u32> = own.map(|(&a, _)| a).collect();
        own.into_iter().for_each(|a| self.drop_allocation(a));
        let Some(&Program { device, process, .. }) = self.books.programs.get(&id) else { return };
        if device != 0 {
            let _ = self.open_call(Function::DestroyDevice, device, 0);
        }
        // What the driver should have given back by now
        self.drop_all(id);
        if process != 0 {
            let _ = self.open_call(Function::DestroyProcess, self.adapter, process);
        }
        let Some(program) = self.books.programs.remove(&id) else { return };
        let root = self.books.card.levels.last().map_or(0, |l| l.bytes.into());
        program.tables.all().for_each(|(place, bytes)| self.give(place, bytes));
        self.give(program.tables.root(), root);
    }

    /// `private`: from the vendor's library
    pub fn add_context(&mut self, program: u32, node: u32, private: &[u8]) -> Result<u32> {
        self.new_context(program, node, CONTEXT_VIRTUAL, private)
    }
    fn new_context(&mut self, program: u32, node: u32, flags: u32, private: &[u8]) -> Result<u32> {
        let p = self.program(program)?;
        if node >= self.books.card.nodes.into() || private.len() > MOST_PRIVATE {
            return Err(INVALID);
        }
        if p.contexts.len() >= MOST_CONTEXTS {
            return Err(NO_SPACE);
        }
        let (device, root) = (p.device, p.tables.root());
        let id = self.next;
        self.next = id.checked_add(1).ok_or(NO_SPACE)?;
        let context = self.create_context(id.into(), device, node, flags, private)?;
        // The first content of its memory may already be work for this context.
        self.set_root(context.handle, root);
        // The card may have been reset meanwhile.
        let ready = self.program(program).map(|_| ()).and_then(|_| self.fill_new(program));
        if let Err(why) = ready.and_then(|_| Ok(self.scheduler.add_context(id, node as usize, 0)?)) {
            let _ = self.open_call(Function::DestroyContext, context.handle, 0);
            return Err(why);
        }
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.contexts.insert(id, context);
        }
        Ok(id)
    }

    pub fn remove_context(&mut self, program: u32, id: u32) {
        let Some(&Context { handle: context, .. }) = self.books.programs.get(&program).and_then(|p| p.contexts.get(&id)) else { return };
        self.end_changes(id);
        self.end_bells(id);
        for job in self.scheduler.remove_context(id) {
            self.finish(job, Outcome::Lost);
        }
        self.quiet(program);
        if let Some(p) = self.books.programs.get_mut(&program) {
            p.contexts.remove(&id);
        }
        let _ = self.open_call(Function::DestroyContext, context, 0);
    }

    /// Lets others run until the card reports something, for a millisecond at most.
    pub fn rest(&self) {
        self.ground.rest();
    }
    pub fn off(&self) -> bool {
        self.off
    }
    /// Where an allocation is on the card now, for tests and pictures
    pub fn place(&self, id: u32) -> Option<Place> {
        self.memory.place(id)
    }
    /// Bytes of a program on the card, or `shared` in the memory of the computer
    pub fn used(&self, program: u32, shared: bool) -> u64 {
        let segments = &self.books.card.segments;
        let away = |id: &u32| self.memory.place(*id).and_then(|p| segments.get(p.segment as usize)).is_none_or(|s| s.aperture());
        let own = self.books.allocations.iter().filter(|(id, a)| a.owner == program && away(id) == shared);
        own.map(|(_, a)| a.bytes).sum()
    }
    /// Its pages in the memory of the computer
    pub fn pages(&self, id: u32) -> Option<&[G::Pages]> {
        Some(&self.books.allocations.get(&id)?.pages)
    }
    /// Addresses of the system: its windows, its paging buffer. Then in the memory of
    /// the card its first table and all tables, and where the processor sees those.
    pub fn layout(&self) -> (u64, u64, u64, u64, u64, u64) {
        let (start, end) = self.books.pager.as_ref().map_or((0, 0), |p| p.windows());
        let root = self.books.pager.as_ref().map_or(0, |p| p.tables().root().offset);
        let shown = self.tables_shown.map_or(0, |s| s.physical);
        (start, end, self.line.address, root, self.books.tables.system().base().offset, shown)
    }
    /// Entries of page tables as the card has them: offset and value of those that are
    /// not empty. Only reads, and only what the processor sees.
    pub fn tables_seen(&self, bytes: u64) -> impl Iterator<Item = (u64, u64)> + '_ {
        let bytes = bytes.min(self.books.tables.system().size());
        (0..bytes / 8).map(|i| (i * 8, self.books.tables.system().read(i * 8).unwrap_or(0))).filter(|(_, value)| *value != 0)
    }
    /// The part of the card that copies the picture of an output
    pub fn picture_node(&self) -> u32 {
        self.ground.picture_node(self.adapter, self.books.card.nodes.into())
    }
    pub fn card(&self) -> &Card {
        &self.books.card
    }

    /// How many allocations the driver has never let go of, and their pages. Those stay taken.
    pub fn stop(mut self) -> (usize, usize) {
        let programs: Vec<u32> = self.books.programs.keys().copied().collect();
        programs.into_iter().for_each(|p| self.remove_program(p));
        if let Some(pager) = self.books.pager.take() {
            let root = self.books.card.levels.last().map_or(0, |l| l.bytes.into());
            pager.tables().all().for_each(|(place, bytes)| self.give(place, bytes));
            self.give(pager.tables().root(), root);
        }
        debug_assert!(self.books.tables.all().all(|room| room.empty()), "lost memory for page tables");
        self.leave_system();
        // The driver has never let go of these.
        let left = core::mem::take(&mut self.kept);
        let pages = |k: &Kept<G::Pages>| k.pages.len() + k.foreign.as_ref().map_or(0, |f| f.pages.len());
        let told = (left.len(), left.values().map(pages).sum());
        left.into_values().for_each(|k| give_back(k.pages, k.foreign, true));
        if self.off {
            // Nobody knows whether the card still writes. Its memory stays taken.
            core::mem::forget(self);
        }
        told
    }
    fn leave_system(&mut self) {
        if self.books.context != 0 {
            let _ = self.open_call(Function::DestroyContext, self.books.context, 0);
        }
        if self.device != 0 {
            let _ = self.open_call(Function::DestroyDevice, self.device, 0);
        }
        if self.books.process != 0 {
            let _ = self.open_call(Function::DestroyProcess, self.adapter, self.books.process);
        }
        let room = self.books.tables.system();
        if let Some(window) = room.window() {
            self.ground.unmap(window, room.size());
        }
        if let Some(shown) = &self.tables_shown {
            self.close_shown(shown);
        }
    }
    /// The driver of a dead card is not asked any more. The addresses stay taken.
    fn close_shown(&self, shown: &Shown) {
        if !self.off {
            self.windows.borrow_mut().close(&self.ground, self.adapter, &self.books.card, shown);
        }
    }
}

fn driver_status(status: u32) -> Result<()> {
    if status == 0 { Ok(()) } else { Err(Error::Driver(status)) }
}

fn driver(e: work::Error) -> Error {
    match e {
        work::Error::Failed(status) => Error::Driver(status),
        _ => INVALID,
    }
}
