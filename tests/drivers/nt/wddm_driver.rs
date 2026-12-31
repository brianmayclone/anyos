// SPDX-License-Identifier: MIT
//! All parts for memory and work together with a real display driver interface:
//! gpusim.c is called as Windows calls a driver, and its card exists in memory.
//!     cc -O2 -w -c tests/drivers/nt/gpusim.c -o build/gpusim.o
//!     rustc --edition 2021 --test -C link-arg=build/gpusim.o tests/drivers/nt/wddm_driver.rs -o build/wddm-driver
extern crate alloc;
#[path = "../../../drivers/nt/wddm/abi_full.rs"]
#[allow(dead_code)]
mod abi_full;
#[path = "../../../drivers/nt/wddm/memory/mod.rs"]
#[allow(dead_code)]
mod memory;
#[path = "../../../drivers/nt/wddm/schedule/mod.rs"]
#[allow(dead_code)]
mod schedule;
#[path = "../../../drivers/nt/wddm/setup.rs"]
mod setup;
#[path = "../../../drivers/nt/wddm/work.rs"]
#[allow(dead_code)]
mod work;

use abi_full::{Place as Function, Table};
use memory::{abi::*, paging, paging::*, residency::*, space::*, tables::*, Error, PAGE};
use schedule::{abi::*, Action, Item, Scheduler};
use std::{cell::RefCell, collections::HashMap};

extern "C" {
    fn gpusim_table(table: *mut u64);
}
macro_rules! call {
    ($table:expr, $place:ident, $($argument:expr),*) => {{
        let f: extern "win64" fn($(call!(@ $argument)),*) -> u32 =
            unsafe { core::mem::transmute($table.get(Function::$place).unwrap()) };
        f($($argument as u64),*)
    }};
    (@ $argument:expr) => { u64 };
}

thread_local!(static NOTICES: RefCell<Vec<Notice>> = const { RefCell::new(Vec::new()) });
extern "win64" fn notify(_: u64, data: *const [u8; Notice::BYTES]) {
    NOTICES.with_borrow_mut(|n| n.push(Notice::read(unsafe { &*data }).unwrap()));
}
extern "win64" fn later(_: u64) -> u8 {
    1
}

#[repr(C, align(4096))]
struct Page([u32; 1024]);

/// One line of the card, as in gpusim.c
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Line {
    kind: u32,
    count: u32,
    a: u64,
    b: u64,
    c: u64,
}
const COPY: u32 = 4;
const FILL: u32 = 5;
const HANG: u32 = 7;

struct Allocation {
    handle: u64,
    pages: Vec<Box<Page>>,
    /// Header of an MDL, then the numbers of the pages
    list: Vec<u64>,
}
struct Program {
    space: Space,
    tables: Tables,
    process: u64,
    context: u64,
    /// Where its commands are
    commands: (u32, u64),
}

struct Kernel {
    driver: Table,
    card: setup::Card,
    memory: Memory,
    /// Memory for page tables, one allocation that never moves
    room: RefCell<memory::heap::Heap>,
    base: u64,
    allocations: HashMap<u32, Allocation>,
    programs: Vec<Program>,
    pager: Option<Pager>,
    system: (u64, u64),
    device: u64,
    number: u32,
    buffers: Vec<Vec<u64>>,
    scheduler: Scheduler,
}

impl Book for Kernel {
    fn bytes(&self, allocation: u32) -> Option<u64> {
        Some(self.allocations.get(&allocation)?.pages.len() as u64 * PAGE)
    }
    fn page(&self, allocation: u32, index: u64) -> Option<u64> {
        Some(&**self.allocations.get(&allocation)?.pages.get(index as usize)? as *const Page as u64)
    }
    fn uses(&self, allocation: u32) -> Vec<(u32, Range)> {
        let all = self.programs.iter().enumerate();
        all.flat_map(|(i, p)| p.space.uses(allocation).map(move |r| (i as u32, *r))).collect()
    }
    fn leaves(&self, space: u32, at: u64, end: u64) -> memory::Result<Vec<Update>> {
        self.programs[space as usize].tables.leaves(at, end)
    }
    fn table(&self, place: Place) -> Option<Physical> {
        Physical::card(place)
    }
}

impl work::Names for Kernel {
    fn allocation(&self, id: u32) -> Option<u64> {
        Some(self.allocations.get(&id)?.handle)
    }
    fn process(&self, space: Option<u32>) -> Option<u64> {
        Some(space.map_or(self.system.0, |s| self.programs[s as usize].process))
    }
    fn root(&self, space: Option<u32>) -> Option<Physical> {
        let tables = space.map_or(self.pager.as_ref()?.tables(), |s| &self.programs[s as usize].tables);
        Physical::card(tables.root())
    }
    fn mode(&self) -> u32 {
        self.card.mmu.update_mode
    }
    fn table(&self, table: Physical, mode: u32) -> Option<Physical> {
        let processor = || Physical::address(self.card.segments[0].cpu + table.offset());
        Some(if mode == mode::PROCESSOR { processor() } else { table })
    }
    fn list(&self, allocation: u32) -> Option<u64> {
        Some(self.allocations.get(&allocation)?.list.as_ptr() as u64)
    }
    fn dummy(&self) -> u64 {
        0
    }
    fn context(&self) -> u64 {
        self.system.1
    }
}

struct Paper<'a> {
    driver: &'a Table,
    context: u64,
    number: &'a mut u32,
    buffers: &'a mut Vec<Vec<u64>>,
}
impl work::Queue for Paper<'_> {
    fn build(&mut self, paging: &mut Paging) -> u32 {
        call!(self.driver, BuildPagingBuffer, 1, paging as *mut Paging)
    }
    fn buffer(&mut self) -> Option<work::Buffer> {
        // Small ones, so that most work needs several
        let memory = self.buffers.pop().unwrap_or_else(|| vec![0u64; 40]);
        let at = Box::leak(memory.into_boxed_slice()).as_mut_ptr() as u64;
        Some(work::Buffer { memory: at, bytes: 320, address: 0, private: 0x7000, private_bytes: 256 })
    }
    fn submit(&mut self, buffer: work::Buffer, bytes: u32, _: u32) -> Result<(), work::Error> {
        *self.number += 1;
        let submit = Submit {
            context: self.context, physical: buffer.memory, bytes: buffer.bytes, end: bytes, number: *self.number,
            flags: SUBMIT_PAGING, ..Default::default()
        };
        let status = call!(self.driver, SubmitCommand, 1, &submit as *const Submit);
        self.give_back(buffer);
        if status != 0 {
            return Err(work::Error::Failed(status));
        }
        let done = Notice::Done { number: *self.number, node: 0, engine: 0 };
        NOTICES.with_borrow_mut(|n| assert_eq!(std::mem::take(n), [done], "paging must never fault"));
        Ok(())
    }
    fn give_back(&mut self, buffer: work::Buffer) {
        let slice = std::ptr::slice_from_raw_parts_mut(buffer.memory as *mut u64, 40);
        self.buffers.push(unsafe { Box::from_raw(slice) }.into_vec());
    }
    fn idle(&mut self) -> Result<(), work::Error> {
        Ok(())
    }
}

impl Kernel {
    fn start() -> Self {
        let mut raw = [0u64; 192];
        unsafe { gpusim_table(raw.as_mut_ptr()) };
        let driver = Table::new(0xc004, |i| raw[i], |f| f != 0).unwrap();
        let mut interface = [0u64; 72];
        interface[2 + 14] = notify as *const () as u64;
        interface[2 + 4] = later as *const () as u64;
        interface[2 + 15] = later as *const () as u64;
        let (mut sources, mut children) = (9u32, 9u32);
        assert_eq!(call!(driver, StartDevice, 1, 0, &interface as *const _, &mut sources as *mut u32, &mut children as *mut u32), 0);
        let card = setup::discover(|q| call!(driver, QueryAdapterInfo, 1, q as *const Query)).unwrap();
        assert_eq!((card.segments.len(), card.levels.len(), card.mmu.address_bits), (2, 3, 39));

        let mut memory = card.memory();
        // Page tables: one piece of the card that nobody moves
        let bytes = 256 * PAGE;
        let room = memory.create(bytes, PAGE, &[0]).unwrap();
        memory.want(room).unwrap();
        let base = memory.place(room).unwrap().offset;
        let mut kernel = Self {
            driver, card, memory, base,
            room: RefCell::new(memory::heap::Heap::new(bytes)),
            allocations: HashMap::new(),
            programs: Vec::new(),
            pager: None,
            system: (0, 0),
            device: 0,
            number: 0,
            buffers: Vec::new(),
            scheduler: Scheduler::new(1),
        };
        let mut device = CreateDevice::default();
        assert_eq!(call!(kernel.driver, CreateDevice, 1, &mut device as *mut _), 0);
        kernel.device = device.handle;
        kernel.system.0 = kernel.process();
        let root = kernel.table(PAGE).unwrap();
        let (pager, made) = Pager::new(
            &kernel.card.tables(), 39, root, 7 * PAGE, |b| kernel.table(b), |p, b| kernel.give(p, b),
        ).unwrap();
        let mut list = vec![paging::empty(pager.tables(), None, &kernel).unwrap()];
        list.extend(pointers(pager.tables(), &made, None, &kernel).unwrap());
        kernel.pager = Some(pager);
        kernel.now(&list);
        kernel.system.1 = kernel.context(CONTEXT_SYSTEM | CONTEXT_VIRTUAL, root);
        for _ in 0..2 {
            kernel.program();
        }
        kernel
    }

    fn table(&self, bytes: u64) -> memory::Result<Place> {
        Ok(Place { segment: 0, offset: self.base + self.room.borrow_mut().take(bytes, PAGE)? })
    }
    fn give(&self, place: Place, bytes: u64) {
        self.room.borrow_mut().give(place.offset - self.base, bytes).unwrap();
    }
    fn process(&self) -> u64 {
        let mut p = CreateProcess::default();
        assert_eq!(call!(self.driver, CreateProcess, 1, &mut p as *mut _), 0);
        p.theirs
    }
    fn context(&self, flags: u32, root: Place) -> u64 {
        let mut c = CreateContext { flags, ..Default::default() };
        assert_eq!(call!(self.driver, CreateContext, self.device, &mut c as *mut _), 0);
        let set = SetRoot { context: c.handle, table: Physical::card(root).unwrap(), entries: 512 };
        call!(self.driver, SetRootPageTable, 1, &set as *const _);
        c.handle
    }
    fn now(&mut self, list: &[Operation]) {
        self.with(|kernel, paper| work::now(list, kernel, paper));
    }
    fn run(&mut self, list: &[Operation]) {
        self.with(|kernel, paper| work::run(list, kernel, paper));
    }
    fn with(&mut self, f: impl FnOnce(&Self, &mut Paper) -> Result<(), work::Error>) {
        let (mut number, mut buffers) = (self.number, std::mem::take(&mut self.buffers));
        let mut paper = Paper { driver: &self.driver, context: self.system.1, number: &mut number, buffers: &mut buffers };
        f(self, &mut paper).unwrap();
        (self.number, self.buffers) = (number, buffers);
    }
    fn steps(&mut self, steps: &[Step]) {
        let list = self.pager.as_ref().unwrap().operations(steps, self).unwrap();
        self.run(&list);
    }

    fn program(&mut self) {
        let root = self.table(PAGE).unwrap();
        let tables = Tables::new(&self.card.tables(), 39, root).unwrap();
        let number = self.programs.len() as u32;
        let first = paging::empty(&tables, Some(number), self).unwrap();
        let (process, context) = (self.process(), 0);
        self.programs.push(Program { space: Space::new(39).unwrap(), tables, process, context, commands: (0, 0) });
        self.run(&[first]);
        self.programs[number as usize].context = self.context(CONTEXT_VIRTUAL, root);
        self.scheduler.add_context(number, 0, 0).unwrap();
        // Its commands stay on the card.
        let id = self.create(1, 1);
        let steps = self.memory.want(id).unwrap();
        self.steps(&steps);
        self.programs[number as usize].commands = (id, self.map(number, id, 0, PAGE, 0));
    }

    fn create(&mut self, pages: u64, segments: u32) -> u32 {
        let wish = [pages * PAGE, segments.into()];
        let mut info = AllocationInfo { private: wish.as_ptr() as u64, private_bytes: 16, ..Default::default() };
        let mut create = CreateAllocation { count: 1, list: &mut info as *mut _ as u64, ..Default::default() };
        assert_eq!(call!(self.driver, CreateAllocation, 1, &mut create as *mut _), 0);
        let allowed: Vec<u32> = (0..32).filter(|i| info.segments & 1 << i != 0).collect();
        let id = self.memory.create(info.size, info.align.into(), &allowed).unwrap();
        let pages: Vec<Box<Page>> = (0..pages).map(|_| Box::new(Page([0; 1024]))).collect();
        let mut list = vec![0; 6];
        list.extend(pages.iter().map(|p| &**p as *const Page as u64 / PAGE));
        self.allocations.insert(id, Allocation { handle: info.handle, pages, list });
        id
    }

    fn destroy(&mut self, id: u32) {
        let steps = self.memory.end(id).unwrap();
        assert_eq!(steps.last(), Some(&Step::Gone { allocation: id }));
        self.steps(&steps);
        for (space, range) in self.uses(id) {
            let program = &mut self.programs[space as usize];
            program.space.free(range.start, range.size).unwrap();
            let (low, high) = program.space.gap(range.start).unwrap();
            let (updates, gone) = program.tables.drop_empty(low, high).unwrap();
            let list = pointers(&self.programs[space as usize].tables, &updates, Some(space), self).unwrap();
            self.run(&list);
            gone.into_iter().for_each(|(place, bytes)| self.give(place, bytes));
        }
        let handles = [self.allocations[&id].handle];
        let destroy = [1u64, handles.as_ptr() as u64, 0, 0];
        assert_eq!(call!(self.driver, DestroyAllocation, 1, destroy.as_ptr()), 0);
        self.allocations.remove(&id);
    }

    fn map(&mut self, number: u32, id: u32, offset: u64, size: u64, shift: u64) -> u64 {
        let limit = self.memory.size(id).unwrap();
        let program = &mut self.programs[number as usize];
        let at = program.space.find(size + 512 * PAGE, PAGE, 0, 0).unwrap() + shift * PAGE;
        program.space.reserve(at, size).unwrap();
        let what = What::Memory { allocation: id, offset, write: true, execute: false, protection: 0 };
        program.space.set(at, size, what, limit).unwrap();
        let mut tables = Tables::new(&self.card.tables(), 39, program.tables.root()).unwrap();
        std::mem::swap(&mut tables, &mut self.programs[number as usize].tables);
        let made = tables.cover(at, at + size, |b| self.table(b), |p, b| self.give(p, b)).unwrap();
        self.programs[number as usize].tables = tables;
        let mut list = pointers(&self.programs[number as usize].tables, &made, Some(number), self).unwrap();
        view(&mut list, self, number, &Range { start: at, size, what }, self.memory.place(id)).unwrap();
        self.run(&list);
        at
    }

    /// Where the processor sees a page of an allocation now
    fn seen(&self, id: u32, page: u64) -> *mut u32 {
        match self.memory.place(id) {
            Some(at) if at.segment == 0 => (self.card.segments[0].cpu + at.offset + page * PAGE) as *mut u32,
            _ => Book::page(self, id, page).unwrap() as *mut u32,
        }
    }

    /// A program lets the card do something. Returns what the driver reports.
    fn draw(&mut self, number: u32, line: Line, now: u64) -> Option<Notice> {
        let (id, address) = self.programs[number as usize].commands;
        unsafe { (self.seen(id, 0) as *mut Line).write(line) };
        self.scheduler.push(number, Item::Run { job: 7 }).unwrap();
        let start = self.scheduler.next(now)[0];
        let submit = SubmitVirtual {
            context: self.programs[number as usize].context, address, bytes: size_of::<Line>() as u32,
            number: 0x8000_0000 + start.number, ..Default::default()
        };
        assert_eq!(call!(self.driver, SubmitCommandVirtual, 1, &submit as *const _), 0);
        let notice = NOTICES.with_borrow_mut(|n| n.pop())?;
        self.scheduler.done(0, start.number).unwrap();
        Some(notice)
    }

    /// After a hang: the card has forgotten everything, and starts anew.
    fn reset(&mut self, now: u64) -> Vec<u32> {
        assert_eq!(call!(self.driver, ResetFromTimeout, 1), 0);
        let lost = self.memory.forget(&[]);
        assert!(self.scheduler.reset(now).1);
        assert_eq!(call!(self.driver, RestartFromTimeout, 1), 0);
        for id in &lost {
            if let Some(a) = self.allocations.get_mut(id) {
                a.pages.iter_mut().for_each(|p| p.0.fill(0));
            }
        }
        // The page tables come first, at the same place as before.
        let room = *lost.iter().find(|id| !self.allocations.contains_key(id)).unwrap();
        self.memory.want(room).unwrap();
        assert_eq!(self.memory.place(room).unwrap().offset, self.base);
        let tables = self.pager.as_ref().unwrap().tables();
        let mut list = vec![paging::empty(tables, None, self).unwrap()];
        list.extend(pointers(tables, &tables.again(), None, self).unwrap());
        self.now(&list);
        for i in 0..self.programs.len() as u32 {
            let tables = &self.programs[i as usize].tables;
            let mut list = vec![paging::empty(tables, Some(i), self).unwrap()];
            list.extend(pointers(tables, &tables.again(), Some(i), self).unwrap());
            self.run(&list);
            // Its queue is lost. The driver keeps the context itself.
            self.scheduler.remove_context(i);
            self.scheduler.add_context(i, 0, 0).unwrap();
            let steps = self.memory.want(self.programs[i as usize].commands.0).unwrap();
            self.steps(&steps);
        }
        lost
    }
}

/// The driver has only one card, so all of this runs in one test.
#[test]
fn programs_draw_through_a_driver() {
    let mut kernel = Kernel::start();
    let mut state = 0x1357_9bdfu64;
    let mut random = move |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let mut letters: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut wanted: HashMap<u32, u32> = HashMap::new();
    let (mut letter, mut faults, mut resets, mut moves, mut full) = (1, 0, 0, 0, 0);
    let mut clock = 0;
    for _ in 0..12_000 {
        clock += 10;
        let mut ids: Vec<u32> = letters.keys().copied().collect();
        ids.sort();
        let id = if ids.is_empty() { 0 } else { ids[random(ids.len() as u64) as usize] };
        let spot = |kernel: &Kernel, random: &mut dyn FnMut(u64) -> u64, id| {
            let uses = kernel.uses(id);
            let (space, range) = *uses.get(random(uses.len().max(1) as u64) as usize)?;
            let i = random(range.size / PAGE);
            let What::Memory { offset, .. } = range.what else { panic!() };
            Some((space, range.start + i * PAGE, (offset / PAGE + i) as usize))
        };
        match random(12) {
            0 if ids.len() < 14 => {
                let count = 1 + random(60);
                let count = if random(4) == 0 { 1 + count % 20 } else { count };
                let allowed = if count <= 20 { 1 + random(3) as u32 } else { 1 };
                let id = kernel.create(count, allowed);
                letters.insert(id, vec![0; count as usize]);
                wanted.insert(id, 0);
            }
            1 | 2 if id != 0 && kernel.uses(id).len() < 4 => {
                let count = letters[&id].len() as u64;
                let first = random(count);
                kernel.map(random(2) as u32, id, first * PAGE, (1 + random(count - first)) * PAGE, random(512));
            }
            3..=5 if id != 0 => match kernel.memory.want(id) {
                Ok(steps) => {
                    moves += steps.iter().filter(|s| matches!(s, Step::Save { .. })).count();
                    kernel.steps(&steps);
                    *wanted.get_mut(&id).unwrap() += 1;
                }
                Err(e) => {
                    assert_eq!(e, Error::NoSpace);
                    full += 1;
                }
            },
            6 | 7 if id != 0 && wanted[&id] > 0 => {
                kernel.memory.release(id).unwrap();
                *wanted.get_mut(&id).unwrap() -= 1;
            }
            8 if id != 0 && random(5) == 0 => {
                kernel.destroy(id);
                (letters.remove(&id), wanted.remove(&id));
            }
            9 if random(60) == 0 => {
                assert_eq!(kernel.draw(random(2) as u32, Line { kind: HANG, ..Default::default() }, clock), None);
                clock += schedule::PATIENCE_MS;
                assert_eq!(kernel.scheduler.check(clock), [Action::Preempt { engine: 0 }]);
                clock += schedule::PATIENCE_MS;
                assert!(matches!(kernel.scheduler.check(clock)[..], [Action::Reset { engine: 0, .. }]));
                clock += 60_000;
                let lost = kernel.reset(clock);
                resets += 1;
                wanted.values_mut().for_each(|w| *w = 0);
                lost.iter().filter_map(|id| letters.get_mut(id).map(|l| l.fill(0))).count();
            }
            10 => {
                // One allocation to another, if the same program sees both
                let other = if ids.is_empty() { 0 } else { ids[random(ids.len() as u64) as usize] };
                let (Some(from), Some(to)) = (spot(&kernel, &mut random, id), spot(&kernel, &mut random, other)) else {
                    continue;
                };
                if from.0 != to.0 || kernel.memory.place(id).is_none() || kernel.memory.place(other).is_none() {
                    continue;
                }
                let line = Line { kind: COPY, count: 1, a: from.1, b: to.1, c: 0 };
                assert!(matches!(kernel.draw(from.0, line, clock), Some(Notice::Done { .. })));
                letters.get_mut(&other).unwrap()[to.2] = letters[&id][from.2];
            }
            _ => {
                let Some((space, address, page)) = spot(&kernel, &mut random, id) else { continue };
                letter += 1;
                let twice = u64::from(letter) << 32 | u64::from(letter);
                let notice = kernel.draw(space, Line { kind: FILL, count: 1, a: 0, b: address, c: twice }, clock);
                if kernel.memory.place(id).is_some() {
                    assert!(matches!(notice, Some(Notice::Done { .. })), "{notice:?}");
                    letters.get_mut(&id).unwrap()[page] = letter;
                } else {
                    let Some(Notice::PageFault { address: at, .. }) = notice else { panic!("{notice:?}") };
                    assert_eq!(at, address);
                    faults += 1;
                }
            }
        }
        for (&id, letters) in &letters {
            for (i, letter) in letters.iter().enumerate() {
                let words = unsafe { std::slice::from_raw_parts(kernel.seen(id, i as u64), 1024) };
                assert!(words[0] == *letter && words[1023] == *letter, "allocation {id}, page {i}: {} not {letter}", words[0]);
            }
        }
    }
    assert_eq!(kernel.card.paging.paging_bytes, 8192);
    println!("{moves} moved out, {full} times full, {faults} faults, {resets} resets, {} paging buffers", kernel.number);
    assert!(moves > 50 && full > 50 && faults > 50 && resets > 3);
}

#[test]
fn cards_that_make_no_sense_are_refused() {
    let good = |q: &Query, change: &dyn Fn(u32, &mut [u32])| {
        let words = |bytes: u32| bytes as usize / 4;
        let out = unsafe { std::slice::from_raw_parts_mut(q.output as *mut u32, words(q.output_bytes)) };
        match q.kind {
            query::GPU_MMU_CAPS => out[..5].copy_from_slice(&[0, 2, 39, 0, 3]),
            query::PAGE_TABLE_LEVEL => out.copy_from_slice(&[9, 1, 1, 4096, 4096]),
            query::SEGMENTS => {
                let s = unsafe { &mut *(q.output as *mut Segments) };
                (s.count, s.paging_bytes) = (1, 4096);
                if s.list != 0 {
                    unsafe { (*(s.list as *mut memory::abi::Segment)).size = 1 << 20 };
                }
            }
            _ => return 0xc000_00bb,
        }
        change(q.kind, out);
        0
    };
    let with = |change: &dyn Fn(u32, &mut [u32])| setup::discover(|q| good(q, change)).is_ok();
    assert!(with(&|_, _| ()));
    let set = |kind: u32, at: usize, value: u32| {
        with(&move |k, out: &mut [u32]| if k == kind { out[at] = value })
    };
    assert!(!set(query::GPU_MMU_CAPS, 4, 0) && !set(query::GPU_MMU_CAPS, 4, 99), "levels");
    assert!(!set(query::GPU_MMU_CAPS, 2, 48), "the widths do not add up");
    assert!(!set(query::GPU_MMU_CAPS, 1, 1), "tables through addresses of the card");
    assert!(!set(query::PAGE_TABLE_LEVEL, 1, 7) && !set(query::PAGE_TABLE_LEVEL, 1, 0), "no such segment");
    assert!(!set(query::PAGE_TABLE_LEVEL, 3, 100) && !set(query::PAGE_TABLE_LEVEL, 4, 3));
    assert!(!set(query::SEGMENTS, 0, 0) && !set(query::SEGMENTS, 0, u32::MAX), "segments");
    assert!(!set(query::SEGMENTS, 4, 9), "paging buffers in a segment that is not there");
    assert!(!set(query::SEGMENTS, 8, 1 << 20), "a stride beyond the list");
    assert!(setup::discover(|_| 0xc000_00bb).is_err());
}
