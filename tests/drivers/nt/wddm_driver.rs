// SPDX-License-Identifier: MIT
//! The engine for memory and work with a real display driver interface: gpusim.c
//! is called as Windows calls a driver, and its card exists in memory.
//!     cc -O2 -fno-strict-aliasing -w -c tests/drivers/nt/gpusim.c -o build/gpusim.o
//!     rustc --edition 2021 --test -C link-arg=build/gpusim.o tests/drivers/nt/wddm_driver.rs -o build/wddm-driver
extern crate alloc;
#[path = "../../../drivers/nt/wddm/abi_full.rs"]
#[allow(dead_code)]
mod abi_full;
#[path = "../../../drivers/nt/wddm/engine/mod.rs"]
#[allow(dead_code)]
mod engine;
#[path = "../../../drivers/nt/wddm/memory/mod.rs"]
#[allow(dead_code)]
mod memory;
#[path = "../../../drivers/nt/wddm/change.rs"]
mod change;
// The engine only takes the kinds of objects from there.
mod objects {
    #[derive(Clone, Copy)]
    pub enum Object {
        Mutex { owned: bool },
        Semaphore { most: u32, free: u32 },
        Fence { value: u64 },
    }
}
#[path = "../../../drivers/nt/wddm/schedule/mod.rs"]
#[allow(dead_code)]
mod schedule;
#[path = "../../../drivers/nt/wddm/sounds.rs"]
mod sounds;
#[path = "../../../drivers/nt/wddm/setup.rs"]
mod setup;
#[path = "../../../drivers/nt/wddm/work.rs"]
#[allow(dead_code)]
mod work;

use abi_full::{Place as Function, Table};
use engine::{UNTOUCHED, Mode, Order, Rect, Engine, Error, Foreign, Ground, Keeper, Outcome, Pages, Protect, Seen, Sound, Trouble, Wish};
use memory::{abi::*, PAGE};
use schedule::{abi::Notice, Item};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    rc::Rc,
    sync::{atomic::{AtomicUsize, Ordering}, Arc},
};

extern "C" {
    fn gpusim_table(table: *mut u64);
    static mut gpusim_resources: u64;
    static mut gpusim_lazy: i32;
    static mut gpusim_torn: i32;
    static mut gpusim_large: i32;
    static mut gpusim_bare: i32;
    static mut gpusim_no_zeros: i32;
    static mut gpusim_shared: i32;
    static mut gpusim_virtual: i32;
    static mut gpusim_hidden: i32;
    static mut gpusim_windows: i32;
    static mut gpusim_no_window: i32;
    static gpusim_vram: *mut u8;
}

thread_local! {
    static NOTICES: RefCell<VecDeque<Notice>> = const { RefCell::new(VecDeque::new()) };
    static CLOCK: Cell<u64> = const { Cell::new(0) };
    /// What threads that wait were told
    static REACHED: RefCell<Vec<(u32, u64)>> = const { RefCell::new(Vec::new()) };
    /// How many times the computer still has memory, and how often it was asked
    static SUBMITTED: Cell<u32> = const { Cell::new(0) };
    static LEFT: Cell<u32> = const { Cell::new(u32::MAX) };
    static MAPPED: Cell<u32> = const { Cell::new(0) };
    static LENT: Cell<*mut ()> = const { Cell::new(std::ptr::null_mut()) };
}
extern "win64" fn notify(_: u64, data: *const [u8; Notice::BYTES]) {
    NOTICES.with_borrow_mut(|n| n.push_back(Notice::read(unsafe { &*data }).unwrap()));
}
extern "win64" fn later(_: u64) -> u8 {
    1
}

#[repr(C, align(4096))]
struct Page([u8; 4096]);
struct Run(Vec<Page>);
static FREED: AtomicUsize = AtomicUsize::new(0);
impl Drop for Run {
    fn drop(&mut self) {
        FREED.fetch_add(1, Ordering::Relaxed);
    }
}
impl Pages for Run {
    fn address(&self) -> u64 {
        self.0.as_ptr() as u64
    }
    fn physical(&self) -> u64 {
        self.address()
    }
}

/// The engine that a call to the driver has lent
fn lent<T>(work: impl FnOnce(&mut Engine<Computer>) -> T) -> T {
    let engine = LENT.get().cast::<Engine<Computer>>();
    assert!(!engine.is_null(), "asked at a wrong time");
    work(unsafe { &mut *engine })
}
type Machine = Engine<Computer>;
extern "win64" fn new(wish: *mut DriverAllocation) -> u32 {
    Machine::status(&lent(|e| e.driver_allocation(unsafe { &mut *wish })))
}
extern "win64" fn end(_: u64, ours: u64) -> u32 {
    Machine::status(&lent(|e| e.end_driver_allocation(ours)))
}
extern "win64" fn map(_: u64, wish: *const DriverMap) -> u64 {
    lent(|e| e.driver_map(unsafe { &*wish })).unwrap_or(0)
}
extern "win64" fn update(_: u64, wish: *const DriverUpdate) -> u32 {
    Machine::status(&lent(|e| e.driver_update(unsafe { &*wish })))
}
extern "win64" fn range(_: u64, wish: *mut DriverRange) -> u32 {
    Machine::status(&lent(|e| e.driver_range(unsafe { &mut *wish })))
}
extern "win64" fn name(wish: *const [u32; 3]) -> u64 {
    let wish = unsafe { *wish };
    lent(|e| e.driver_name(wish[0], wish[2] & 1 != 0)).unwrap_or(0)
}

/// The driver and the clock, which only runs while somebody waits
#[derive(Clone)]
struct Computer {
    driver: Rc<Table>,
}
impl Ground for Computer {
    type Pages = Run;
    fn call(&self, function: Function, handle: u64, argument: u64) -> u32 {
        if function == Function::SubmitCommandVirtual {
            SUBMITTED.set(SUBMITTED.get() + 1);
        }
        let f = self.driver.get(function).unwrap();
        let f: extern "win64" fn(u64, u64) -> u32 = unsafe { core::mem::transmute(f) };
        f(handle, argument)
    }
    fn pages(&self, bytes: u64) -> Option<Run> {
        LEFT.set(LEFT.get().checked_sub(1)?);
        Some(Run((0..bytes.div_ceil(PAGE)).map(|_| Page([0; 4096])).collect()))
    }
    fn map(&self, physical: u64, _: u64) -> Option<u64> {
        MAPPED.set(MAPPED.get() + 1);
        Some(physical)
    }
    fn unmap(&self, _: u64, _: u64) {
        MAPPED.set(MAPPED.get() - 1);
    }
    fn hold(&self, _: u64, _: u64) -> bool {
        MAPPED.set(MAPPED.get() + 1);
        true
    }
    fn let_go(&self, _: u64, _: u64) {
        MAPPED.set(MAPPED.get() - 1);
    }
    fn notice(&self) -> Option<Notice> {
        NOTICES.with_borrow_mut(|n| n.pop_front())
    }
    fn lend(&self, engine: *mut ()) -> *mut () {
        LENT.replace(engine)
    }
    fn rest(&self) {
        CLOCK.set(CLOCK.get() + 1);
    }
    fn now(&self) -> u64 {
        CLOCK.get()
    }
    fn reached(&self, fence: u32, value: u64) {
        REACHED.with_borrow_mut(|all| all.push((fence, value)));
    }
}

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
/// Until it is stopped, and for ever even after a reset
const SLOW: u32 = 8;
const BROKEN: u32 = 9;
/// Of a picture, which the driver does not take from a program
const PART: u32 = 10;

struct Program {
    id: u32,
    context: u32,
    /// Where its commands are
    commands: (u32, u64),
}

struct Test {
    driver: Rc<Table>,
    engine: Engine<Computer>,
    programs: Vec<Program>,
    /// Of each allocation: its program, where it is seen and from which page on,
    /// what each page has to show, and how often it was wanted
    all: HashMap<u32, Known>,
}
struct Known {
    program: usize,
    views: Vec<(u64, u64, u64)>,
    letters: Vec<u32>,
    wanted: u32,
}

/// Not where the engine finds it, but behind its back
fn card_memory() -> u64 {
    unsafe { gpusim_vram as u64 }
}

impl Test {
    /// The number of the segment on the card. The other one is the aperture.
    fn card(&self) -> u32 {
        unsafe { gpusim_large as u32 }
    }
    /// Entries of page tables that lead somewhere, also those that the engine cannot see
    fn entries(&self) -> usize {
        let hidden = if unsafe { gpusim_hidden } != 0 { 2 << 20 } else { 0u64 };
        let word = |i: u64| unsafe { ((card_memory() + (2 << 20) + i * 8) as *const u64).read_volatile() };
        let seen = self.engine.tables_seen(u64::MAX).filter(|(_, v)| v & 1 != 0).count();
        seen + (0..hidden / 8).filter(|i| word(*i) & 1 != 0).count()
    }
    /// How many pages the card gives at once
    fn grain(&self) -> u64 {
        if self.card() == 0 { 1 } else { 16 }
    }
    fn start() -> Self {
        let mut raw = [0u64; 192];
        unsafe { gpusim_table(raw.as_mut_ptr()) };
        let driver = Rc::new(Table::new(0xc004, |i| raw[i], |f| f != 0).unwrap());
        let mut interface = [0u64; 72];
        interface[2 + 14] = notify as *const () as u64;
        interface[2 + 4] = later as *const () as u64;
        interface[2 + 15] = later as *const () as u64;
        interface[2 + 11] = name as *const () as u64;
        interface[2 + 21] = new as *const () as u64;
        interface[2 + 22] = end as *const () as u64;
        interface[2 + 31] = map as *const () as u64;
        interface[2 + 32] = update as *const () as u64;
        interface[2 + 33] = range as *const () as u64;
        let (mut sources, mut children) = (9u32, 9u32);
        let start: extern "win64" fn(u64, u64, *const u64, *mut u32, *mut u32) -> u32 =
            unsafe { core::mem::transmute(driver.get(Function::StartDevice).unwrap()) };
        assert_eq!(start(1, 0, interface.as_ptr(), &mut sources, &mut children), 0);
        // Small windows, so that most work needs several rounds. Two of them hold the
        // state of a context.
        let copy = if unsafe { gpusim_large } == 0 { 7 } else { 9 };
        let engine = Engine::start(Computer { driver: driver.clone() }, 1, copy * PAGE).unwrap();
        let card = engine.card();
        assert_eq!((card.segments.len(), card.levels.len(), card.mmu.address_bits), (2 + unsafe { gpusim_hidden } as usize, 3, 39));
        let mut test = Self { driver, engine, programs: Vec::new(), all: HashMap::new() };
        (0..2).for_each(|_| test.add_program());
        test
    }

    fn add_program(&mut self) {
        let id = self.engine.add_program().unwrap();
        let context = self.engine.add_context(id, 0, &[]).unwrap();
        // Its commands stay on the card.
        let commands = self.create(id, 1, 1).unwrap();
        self.engine.want(id, commands).unwrap();
        let at = self.engine.map(id, commands, 0, PAGE, 0, false).unwrap();
        self.programs.push(Program { id, context, commands: (commands, at) });
    }

    fn create(&mut self, program: u32, pages: u64, segments: u32) -> Result<u32, Error> {
        let private = [pages * PAGE, segments.into()].iter().flat_map(|w| w.to_le_bytes()).collect();
        self.engine.add_allocation(program, Wish { private, common: Vec::new() }).map(|(id, _)| id)
    }

    /// Where the processor sees a page of an allocation now
    fn seen(&self, id: u32, page: u64) -> *mut u32 {
        match self.engine.place(id) {
            Some(at) if at.segment == self.card() => (card_memory() + at.offset + page * PAGE) as *mut u32,
            _ => self.engine.pages(id).unwrap()[page as usize].address() as *mut u32,
        }
    }

    /// A program lets the card do something. Returns what became of it.
    fn draw(&mut self, program: usize, line: Line) -> Outcome {
        let Program { id, context, commands: (allocation, address) } = self.programs[program];
        unsafe { (self.seen(allocation, 0) as *mut Line).write(line) };
        let job = self.engine.submit(id, context, address, size_of::<Line>() as u32, Vec::new()).unwrap();
        for _ in 0..10_000 {
            let ended = self.engine.poll();
            if let Some(&(name, outcome)) = ended.first() {
                assert_eq!((name, ended.len()), (job, 1));
                return outcome;
            }
            CLOCK.set(CLOCK.get() + 10);
        }
        panic!("work never ends");
    }
}

// The simulated card and its driver table are process globals.
static CARD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
mod wddm_lifecycle;

#[test]
fn programs_draw_through_a_driver() {
    let _card = CARD_LOCK.lock().unwrap();
    contexts_for_one();
    for (large, shared, seen, hidden) in [(0, 0, 0, 0), (1, 0, 0, 0), (0, 0, 1, 0), (1, 0, 1, 0), (0, 0, 1, 1), (0, 1, 0, 0)] {
        unsafe { (gpusim_large, gpusim_shared, gpusim_virtual, gpusim_hidden) = (large, shared, seen, hidden) };
        tables_for_all();
        waiting_for_all();
        together();
        everything();
    }
    unsafe { gpusim_no_zeros = 1 };
    no_zeros();
    unsafe { gpusim_no_zeros = 0 };
}

/// The same work in several contexts, and what the program hears when some of it fails
fn together() {
    let mut test = Test::start();
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let (own, foreign) = (test.programs[0].context, test.programs[1].context);
    let second = test.engine.add_context(a, 0, &[]).unwrap();
    let (fence, at) = test.engine.add_seen_fence(a, 0).unwrap();
    let value = test.engine.fence_page(a, fence).unwrap() as *const u64;
    let (commands, address) = test.programs[0].commands;
    let write = |test: &Test, c: u64| unsafe {
        (test.seen(commands, 0) as *mut Line).write(Line { kind: FILL, count: 1, b: at, c, a: 0 })
    };
    let order = Order { address, bytes: size_of::<Line>() as u32, idle: false };
    let all = |test: &mut Test| (0..8).flat_map(|_| test.engine.poll()).map(|e| e.1).collect::<Vec<_>>();
    write(&test, 7);
    test.engine.submit_all(a, &[own, second], order, &[]).unwrap();
    assert_eq!((all(&mut test), unsafe { value.read_volatile() }), (vec![Outcome::Done; 2], 7));
    // Wrong in one of them is wrong in all.
    let bad = Err(Error::Memory(memory::Error::Invalid));
    for wrong in [&[][..], &[own, own], &[own, foreign], &[own, 9999]] {
        assert_eq!(test.engine.submit_all(a, wrong, order, &[]), bad, "{wrong:?}");
    }
    assert_eq!(test.engine.submit_all(a, &[own], Order { bytes: 0, ..order }, &[]), bad);
    // Without commands it needs a message for the driver.
    let none = Order { address: 0, bytes: 0, ..order };
    assert_eq!(test.engine.submit_all(a, &[own], none, &[]), bad);
    assert_eq!(test.engine.submit_all(a, &[own], Order { bytes: 0, ..order }, &[1; 8]), bad);
    test.engine.submit_all(a, &[own], none, &[1; 8]).unwrap();
    assert_eq!(all(&mut test), [Outcome::Done]);
    // It waits for what is before it, and what comes after it goes on.
    let (gate, _) = test.engine.add_seen_fence(a, 0).unwrap();
    let (after, _) = test.engine.add_seen_fence(a, 0).unwrap();
    test.engine.push(a, own, Item::Wait { fence: gate, value: 1 }).unwrap();
    test.engine.submit_all(a, &[own], none, &[1; 8]).unwrap();
    test.engine.push(a, own, Item::Signal { fence: after, value: 5 }).unwrap();
    test.engine.submit_all(a, &[own], order, &[]).unwrap();
    assert_eq!((all(&mut test), test.engine.fence(after)), (vec![], Some(0)));
    test.engine.signal(gate, 1).unwrap();
    assert_eq!((all(&mut test), test.engine.fence(after)), (vec![Outcome::Done; 2], Some(5)));
    // One queue is full.
    test.engine.push(a, second, Item::Wait { fence, value: 50 }).unwrap();
    while test.engine.push(a, second, Item::Wait { fence, value: 1 }).is_ok() {}
    assert_eq!(test.engine.submit_all(a, &[own, second], order, &[]), Err(Error::Schedule(schedule::Error::Full)));
    assert_eq!(all(&mut test), []);
    test.engine.signal(fence, 50).unwrap();
    assert_eq!(all(&mut test), []);
    // All waiting work of a program together has a limit, and others have their own.
    let third = test.engine.add_context(a, 0, &[]).unwrap();
    let (large, full) = (vec![0; 64 << 10], Err(Error::Schedule(schedule::Error::Full)));
    for round in 0..2 {
        let wait = Item::Wait { fence, value: 51 + round };
        test.engine.push(a, own, wait).unwrap();
        test.engine.push(a, third, wait).unwrap();
        let more = test.engine.add_context(a, 0, &[]).unwrap();
        test.engine.push(a, more, wait).unwrap();
        // 255 of them fit into 16 MiB, so the last pair does not fit as a whole.
        let pairs = (0..).take_while(|_| test.engine.submit_all(a, &[own, more], order, &large).is_ok()).count();
        assert_eq!(pairs, 127, "{round}");
        test.engine.submit_all(a, &[third], order, &large).unwrap();
        assert_eq!(test.engine.submit_all(a, &[third], order, &large), full);
        assert_eq!(test.engine.submit(a, third, address, order.bytes, large.clone()), full.map(|_| 0));
        test.engine.push(b, foreign, wait).unwrap();
        test.engine.submit_all(b, &[foreign], order, &large).unwrap();
        // Work that never runs gives its room back, and so does work that has ended.
        test.engine.remove_context(a, more);
        (0..127).for_each(|_| test.engine.submit_all(a, &[own], order, &large).unwrap());
        assert_eq!(test.engine.submit_all(a, &[own], order, &large), full);
        test.engine.signal(fence, 51 + round).unwrap();
        for _ in 0..600 {
            test.engine.poll();
        }
    }
    assert_eq!(test.engine.fence(fence), Some(52));
    // It ends like other work, but nothing was written.
    write(&test, 60);
    test.engine.submit_all(a, &[own], Order { idle: true, ..order }, &[]).unwrap();
    assert_eq!((all(&mut test), unsafe { value.read_volatile() }), (vec![Outcome::Done], 52));

    // The first wrong address is kept, and only for its own program.
    assert_eq!((test.engine.trouble(a), test.engine.trouble(b)), (None, None));
    let wrong = |at| Line { kind: FILL, count: 1, b: at, ..Default::default() };
    assert_eq!(test.draw(0, wrong(77 << 32)), Outcome::Fault(77 << 32));
    assert_eq!(test.draw(0, wrong(78 << 32)), Outcome::Fault(78 << 32));
    assert!(matches!(test.engine.trouble(a), Some(Trouble::Fault(f)) if f.address == 77 << 32));
    assert_eq!((test.engine.trouble(b), test.engine.lost(a)), (None, false));
    assert!(matches!(test.draw(1, Line { kind: PART, ..Default::default() }), Outcome::Failed(_)));
    assert_eq!(test.engine.trouble(b), Some(Trouble::Failed));
    // Two pages and one: the driver lets go of the second, and never of the first.
    let [held, over] = [2, 1].map(|pages| test.create(a, pages, 1).unwrap());
    let pages = test.engine.pages(held).unwrap().len();
    test.engine.keep_name(held, false).unwrap();
    test.engine.keep_name(over, false).unwrap();
    [held, over].iter().for_each(|i| test.engine.remove_allocation(a, *i).unwrap());
    test.engine.let_name_go(over);
    assert_eq!(test.engine.stop(), (1, pages));
}

/// What a program may have waiting, in all its contexts together
fn waiting_for_all() {
    let mut test = Test::start();
    let c = test.engine.add_program().unwrap();
    let full = Err(Error::Schedule(schedule::Error::Full));
    let more: Vec<u32> = (0..6).map(|_| test.engine.add_context(c, 0, &[]).unwrap()).collect();
    let (never, _) = test.engine.add_seen_fence(c, 0).unwrap();
    let wait = Item::Wait { fence: never, value: 9 };
    let all = vec![wait; 4000];
    let took: Vec<bool> = more[..5].iter().map(|m| test.engine.push_all(c, *m, &all).is_ok()).collect();
    assert_eq!(took, [true, true, true, true, false]);
    let signal = Item::Signal { fence: never, value: 1 };
    assert_eq!(test.engine.meet(c, &more[4..], &vec![signal; 192]), full);
    assert_eq!(test.engine.meet(c, &more[4..], &vec![signal; 90]), Ok(()));
    assert_eq!(test.engine.push_all(c, more[4], &vec![wait; 203]), full);
    assert_eq!(test.engine.push_all(c, more[4], &vec![wait; 202]), Ok(()));
    assert_eq!(test.engine.push(c, more[4], wait), full);
    more[..4].iter().chain(&more[5..]).for_each(|m| test.engine.remove_context(c, *m));
    test.engine.remove_context(c, more[4]);
    let last = test.engine.add_context(c, 0, &[]).unwrap();
    assert_eq!(test.engine.push_all(c, last, &all), Ok(()), "what is gone does not count");
    test.engine.remove_context(c, last);
    test.engine.remove_fence(never);
    assert_eq!(test.engine.stop(), (0, 0));
}

/// How many contexts a program may have. What is gone does not count.
fn contexts_for_one() {
    // Whatever card the test before had.
    unsafe { (gpusim_large, gpusim_shared, gpusim_virtual, gpusim_hidden, gpusim_bare) = (0, 0, 0, 0, 1) };
    let mut test = Test::start();
    let (c, other) = (test.engine.add_program().unwrap(), test.engine.add_program().unwrap());
    let all: Vec<u32> = (0..256).map(|_| test.engine.add_context(c, 0, &[]).unwrap()).collect();
    let full = Err(Error::Memory(memory::Error::NoSpace));
    assert_eq!(test.engine.add_context(c, 0, &[]), full);
    assert!(test.engine.add_context(other, 0, &[]).is_ok(), "only that program");
    test.engine.remove_context(c, all[7]);
    assert!(test.engine.add_context(c, 0, &[]).is_ok());
    assert_eq!(test.engine.add_context(c, 0, &[]), full);
    test.engine.stop();
    unsafe { gpusim_bare = 0 };
}

/// Page tables are for all programs.
fn tables_for_all() {
    let mut test = Test::start();
    // Addresses without anything need no tables, however many they are.
    let entries = Test::entries;
    let (b, c) = (test.engine.add_program().unwrap(), test.engine.add_program().unwrap());
    let before = entries(&test);
    let big = test.engine.set_aside(c, 64 << 30, (0, 0, 0), false, 0).unwrap();
    assert_eq!(entries(&test), before);
    test.engine.unmap(c, big, 64 << 30).unwrap();
    // And one that takes all the tables it gets leaves some for the others.
    let step = 2 << 20;
    let many = (0..100_000).take_while(|i| test.engine.set_aside(c, PAGE, (big + i * step, 0, 0), true, 0).is_ok()).count();
    assert!((16..100_000).contains(&many), "{many}");
    let theirs: Vec<u64> = (0..8).map(|i| test.engine.set_aside(b, PAGE, ((20 << 33) + i * step, 0, 0), true, 0).unwrap()).collect();
    theirs.into_iter().for_each(|at| test.engine.unmap(b, at, PAGE).unwrap());
    test.engine.stop();
}

/// A card that has no pages of zeros says so, and does nothing of what it was asked.
fn no_zeros() {
    let mut test = Test::start();
    if test.programs.is_empty() {
        test.add_program();
    }
    let (a, context) = (test.programs[0].id, test.programs[0].context);
    let refused = Error::Driver(0xc000_00bb);
    let at = test.engine.reserve(a, 4 * PAGE, (0, 0, 0)).unwrap();
    assert_eq!(test.engine.set_aside(a, PAGE, (at, 0, 0), true, 0), Err(refused));
    assert_eq!(test.engine.set_aside(a, PAGE, (at, 0, 0), false, 0), Ok(at));
    let (fence, _) = test.engine.add_seen_fence(a, 0).unwrap();
    let clear = |zero| vec![change::Change::Clear { at, bytes: PAGE, zero }];
    assert_eq!(test.engine.change(a, context, (fence, 0, false), clear(true)), Err(refused));
    assert_eq!(test.engine.fence(fence), Some(0));
    assert_eq!(test.engine.change(a, context, (fence, 0, false), clear(false)), Ok(()));
    assert_eq!(test.engine.fence(fence), Some(1));
    // The fence goes back right after the value that a change waits for. The change for 20
    // did not get there, and neither does the one behind it.
    for value in [10, 20, 10] {
        test.engine.change(a, context, (fence, value, true), clear(false)).unwrap();
    }
    let back = Item::SignalAs { fence, value: 3, early: false, back: true };
    test.engine.push_all(a, context, &[Item::Signal { fence, value: 10 }, back]).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.fence(fence), Some(11));
    assert!(REACHED.take().contains(&(fence, 10)), "a thread that waited for 10 hears of it");
    test.engine.signal(fence, 20).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.fence(fence), Some(21));
    test.engine.stop();
}

fn everything() {
    let mut test = Test::start();
    let mut state = 0x1357_9bdfu64;
    let mut random = move |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    let (mut letter, mut faults, mut resets, mut full, mut kept) = (1, 0, 0, 0, 0);
    for _ in 0..12_000 {
        let mut ids: Vec<u32> = test.all.keys().copied().collect();
        ids.sort();
        let id = if ids.is_empty() { 0 } else { ids[random(ids.len() as u64) as usize] };
        let spot = |test: &Test, random: &mut dyn FnMut(u64) -> u64, id: u32| {
            let known = test.all.get(&id)?;
            let &(at, first, count) = known.views.get(random(known.views.len().max(1) as u64) as usize)?;
            let i = random(count);
            Some((known.program, at + i * PAGE, (first + i) as usize))
        };
        match random(12) {
            0 if ids.len() < 14 => {
                let count = 1 + random(60);
                let count = if random(4) == 0 { 1 + count % 20 } else { count };
                let allowed = if count <= 20 { 1 + random(3) as u32 } else { 1 };
                let program = random(2) as usize;
                let id = test.create(test.programs[program].id, count, allowed | (random(3) as u32) << 16).unwrap();
                test.all.insert(id, Known { program, views: vec![], letters: vec![0; count as usize], wanted: 0 });
            }
            1 | 2 if id != 0 && test.all[&id].views.len() < 4 => {
                let program = test.programs[test.all[&id].program].id;
                let count = test.all[&id].letters.len() as u64;
                let first = random(count);
                let pages = 1 + random(count - first);
                let at = (1 << 32) + random(1 << 14) * 64 * PAGE;
                match test.engine.map(program, id, first * PAGE, pages * PAGE, at, true) {
                    Ok(_) => test.all.get_mut(&id).unwrap().views.push((at, first, pages)),
                    Err(e) => assert!(matches!(e, Error::Memory(memory::Error::Conflict | memory::Error::NoSpace)), "{e:?}"),
                }
            }
            3..=5 if id != 0 => match test.engine.want(test.programs[test.all[&id].program].id, id) {
                Ok(()) => test.all.get_mut(&id).unwrap().wanted += 1,
                Err(e) => {
                    assert_eq!(e, Error::Memory(memory::Error::NoSpace));
                    full += 1;
                }
            },
            6 | 7 if id != 0 && test.all[&id].wanted > 0 => {
                test.engine.release(test.programs[test.all[&id].program].id, id).unwrap();
                test.all.get_mut(&id).unwrap().wanted -= 1;
            }
            8 if id != 0 && random(5) == 0 => {
                let program = test.programs[test.all[&id].program].id;
                if random(2) == 0 {
                    test.engine.remove_allocation(program, id).unwrap();
                    assert_eq!(test.engine.remove_allocation(program, id), Err(Error::Memory(memory::Error::Invalid)));
                    test.all.remove(&id);
                } else if let Some((at, _, pages)) = test.all.get_mut(&id).unwrap().views.pop() {
                    test.engine.unmap(program, at, pages * PAGE).unwrap();
                    let line = Line { kind: FILL, count: 1, b: at, ..Default::default() };
                    assert_eq!(test.draw(test.all[&id].program, line), Outcome::Fault(at), "it still sees this");
                }
            }
            9 if random(60) == 0 => {
                let by = random(2) as usize;
                assert_eq!(test.draw(by, Line { kind: HANG, ..Default::default() }), Outcome::Lost);
                resets += 1;
                assert_eq!(test.engine.want(test.programs[by].id, test.programs[by].commands.0), Err(Error::Lost));
                for program in std::mem::take(&mut test.programs) {
                    test.engine.remove_program(program.id);
                }
                test.all.clear();
                CLOCK.set(CLOCK.get() + 60_000);
                (0..2).for_each(|_| test.add_program());
            }
            10 => {
                // One allocation to another of the same program
                let other = if ids.is_empty() { 0 } else { ids[random(ids.len() as u64) as usize] };
                let (Some(from), Some(to)) = (spot(&test, &mut random, id), spot(&test, &mut random, other)) else {
                    continue;
                };
                if from.0 != to.0 || test.engine.place(id).is_none() || test.engine.place(other).is_none() {
                    continue;
                }
                let line = Line { kind: COPY, count: 1, a: from.1, b: to.1, c: 0 };
                assert_eq!(test.draw(from.0, line), Outcome::Done);
                let letter = test.all[&id].letters[from.2];
                test.all.get_mut(&other).unwrap().letters[to.2] = letter;
            }
            _ => {
                let Some((program, address, page)) = spot(&test, &mut random, id) else { continue };
                letter += 1;
                let twice = u64::from(letter) << 32 | u64::from(letter);
                let line = Line { kind: FILL, count: 1, a: 0, b: address, c: twice };
                // The other program has nothing there, or something of its own.
                let theirs = test.all.values().filter(|k| k.program != program);
                let mut theirs = theirs.flat_map(|k| &k.views);
                if !theirs.any(|v| (v.0..v.0 + v.2 * PAGE).contains(&address)) {
                    assert_eq!(test.draw(1 - program, line), Outcome::Fault(address), "foreign memory");
                    kept += 1;
                }
                let outcome = test.draw(program, line);
                if test.engine.place(id).is_some() {
                    assert_eq!(outcome, Outcome::Done);
                    test.all.get_mut(&id).unwrap().letters[page] = letter;
                } else {
                    assert_eq!(outcome, Outcome::Fault(address));
                    faults += 1;
                }
            }
        }
        for (&id, known) in &test.all {
            for (i, letter) in known.letters.iter().enumerate() {
                let words = unsafe { std::slice::from_raw_parts(test.seen(id, i as u64), 1024) };
                assert!(words[0] == *letter && words[1023] == *letter, "allocation {id}, page {i}: {} not {letter}", words[0]);
            }
        }
    }
    println!("{full} times full, {faults} faults, {kept} tries at foreign memory, {resets} resets");
    assert!(full > 50 && faults > 50 && kept > 50 && resets > 3);
    // Leaves room on the card for the others.
    for (&id, known) in &mut test.all {
        let program = test.programs[known.program].id;
        (0..core::mem::take(&mut known.wanted)).for_each(|_| test.engine.release(program, id).unwrap());
    }
    changes_in_line(&mut test);
    fences_and_foreign_numbers(&mut test);
    objects_of_programs(&mut test);
    events_of_programs(&mut test);
    events_of_fences(&mut test);
    fences_in_memory(&mut test);
    late_work_keeps_its_page(&mut test);
    reserved_addresses(&mut test);
    groups(&mut test);
    pages_of_a_program(&mut test);
    screens(&mut test);
    locked_memory(&mut test);
    private_data(&mut test);
    long_work_makes_room(&mut test);
    a_lost_screen(&mut test);
    no_memory_for_a_program(&mut test);
    a_dead_card_keeps_its_memory(test);
}

impl Test {
    fn begin(&mut self, program: usize, kind: u32) -> u64 {
        self.begin_line(program, Line { kind, ..Default::default() })
    }
    fn begin_line(&mut self, program: usize, line: Line) -> u64 {
        let Program { id, context, commands: (allocation, address) } = self.programs[program];
        unsafe { (self.seen(allocation, 0) as *mut Line).write(line) };
        self.engine.submit(id, context, address, size_of::<Line>() as u32, Vec::new()).unwrap()
    }
}

/// The card raises a fence by writing, and the program just reads it.
fn fences_in_memory(test: &mut Test) {
    let bad = Err(Error::Memory(memory::Error::Invalid));
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let (fence, at) = test.engine.add_seen_fence(a, 5).unwrap();
    assert_eq!(test.engine.fence_page(b, fence), None);
    let value = test.engine.fence_page(a, fence).unwrap() as *const u64;
    let value = || unsafe { value.read_volatile() };
    assert_eq!(value(), 5);
    // Another program waits for what this one writes.
    let context = test.programs[1].context;
    test.engine.push(b, context, Item::Wait { fence, value: 7 }).unwrap();
    let job = test.begin(1, FILL);
    let raise = |c| Line { kind: FILL, count: 1, b: at, c, a: 0 };
    assert_eq!(test.engine.poll(), []);
    let before = test.engine.done;
    let own = test.begin_line(0, raise(8));
    let ended: Vec<_> = (0..4).flat_map(|_| test.engine.poll()).collect();
    assert_eq!(ended, [(own, Outcome::Done), (job, Outcome::Done)]);
    assert_eq!(test.engine.done, before + 2);
    assert_eq!((value(), test.engine.fence(fence)), (8, Some(8)));
    // It never goes back, and a signal of the program shows as well.
    assert_eq!(test.draw(0, raise(2)), Outcome::Done);
    test.engine.poll();
    assert_eq!((value(), test.engine.fence(fence)), (8, Some(8)));
    test.engine.signal(fence, 11).unwrap();
    assert_eq!(value(), 11);
    test.engine.push(a, test.programs[0].context, Item::Signal { fence, value: 12 }).unwrap();
    test.engine.poll();
    assert_eq!(value(), 12);
    // The card writes just before the program raises it to less.
    unsafe { (test.engine.fence_page(a, fence).unwrap() as *mut u64).write_volatile(20) };
    test.engine.signal(fence, 13).unwrap();
    assert_eq!((value(), test.engine.fence(fence)), (20, Some(20)));
    // Threads that wait hear of each higher value once, whoever wrote it.
    test.engine.poll();
    let told: Vec<_> = REACHED.take().into_iter().filter(|r| r.0 == fence).map(|r| r.1).collect();
    assert_eq!(told[told.iter().position(|v| *v == 8).unwrap()..], [8, 11, 12, 20]);
    assert_eq!(test.engine.unmap(a, at, PAGE), bad);
    // Another program may have pages of its own at the same address, but never reaches these.
    test.draw(1, raise(99));
    test.engine.poll();
    assert_eq!((value(), test.engine.fence(fence)), (20, Some(20)), "a foreign fence");
    let more: Vec<_> = (0..40).map(|_| test.engine.add_seen_fence(a, 1).unwrap()).collect();
    let (last, far) = *more.last().unwrap();
    let before = test.engine.done;
    let line = Line { kind: FILL, count: 1, b: far, c: 99, a: 0 };
    assert_eq!(test.draw(1, line), Outcome::Fault(far), "it has nothing there");
    assert_eq!(test.engine.done, before, "it was not done");
    assert_eq!(test.engine.fence(last), Some(1));
    more.into_iter().for_each(|(id, _)| test.engine.remove_fence(id));
    // Late work of the program itself does not reach the next fence that gets the page.
    test.engine.remove_fence(fence);
    assert_eq!(test.draw(0, raise(13)), Outcome::Done);
    let next: Vec<_> = (0..48).map(|_| test.engine.add_seen_fence(a, 2).unwrap()).collect();
    assert!(next.iter().any(|f| f.1 == at), "the page is used again");
    test.engine.poll();
    assert!(next.iter().all(|f| test.engine.fence(f.0) == Some(2)));
    next.into_iter().for_each(|(id, _)| test.engine.remove_fence(id));
}

/// Work that waits in a queue, or was stopped there, still writes to a fence that is gone.
fn late_work_keeps_its_page(test: &mut Test) {
    let (a, context) = (test.programs[0].id, test.programs[0].context);
    // More than are in the stock, so that each free page is among them
    let many = |test: &mut Test, value, count: u32| -> Vec<(u32, u64)> {
        (0..count).map(|_| test.engine.add_seen_fence(a, value).unwrap()).collect()
    };
    for (stopped, count) in [(false, 300), (true, 900)] {
        let (gate, _) = test.engine.add_seen_fence(a, 0).unwrap();
        let (fence, at) = test.engine.add_seen_fence(a, 5).unwrap();
        // Long work that the card stops for others, or work that has not started at all
        let job = if stopped {
            test.begin(0, SLOW)
        } else {
            test.engine.push(a, context, Item::Wait { fence: gate, value: 1 }).unwrap();
            test.begin_line(0, Line { kind: FILL, count: 1, b: at, c: 13, a: 0 })
        };
        test.engine.remove_fence(fence);
        if stopped {
            // Taking memory away needs a card without this program.
            let (short, _) = test.engine.add_seen_fence(a, 0).unwrap();
            test.engine.remove_fence(short);
            test.engine.quiet(a);
        }
        let next = many(test, 2, count);
        assert!(next.iter().all(|f| f.1 != at), "stopped: {stopped}");
        test.engine.signal(gate, 1).unwrap();
        let mut ended = Vec::new();
        for _ in 0..1000 {
            ended.extend(test.engine.poll());
            if ended.iter().any(|e| e.0 == job) {
                break;
            }
            CLOCK.set(CLOCK.get() + 10);
        }
        assert!(ended.contains(&(job, Outcome::Done)), "{ended:?}");
        assert!(next.iter().all(|f| test.engine.fence(f.0) == Some(2)), "a new fence was raised");
        // Afterwards it is free.
        next.into_iter().for_each(|f| test.engine.remove_fence(f.0));
        let more = many(test, 3, count);
        assert!(more.iter().any(|f| f.1 == at), "stopped: {stopped}");
        more.into_iter().for_each(|f| test.engine.remove_fence(f.0));
        test.engine.remove_fence(gate);
    }
}

/// The computer runs out of memory at each place while a program gets its context.
/// That program fails, all others go on, and nothing is left of it.
fn no_memory_for_a_program(test: &mut Test) {
    let (mapped, mut failed) = (MAPPED.get(), 0);
    for left in 0.. {
        LEFT.set(left);
        let made = test.engine.add_program().and_then(|id| {
            let context = test.engine.add_context(id, 0, &[]);
            if context.is_err() {
                test.engine.remove_program(id);
            }
            context.map(|_| id)
        });
        LEFT.set(u32::MAX);
        match &made {
            Ok(id) => test.engine.remove_program(*id),
            Err(why) => {
                assert!(!matches!(why, Error::Lost | Error::Off), "{why:?} without memory for {left}");
                failed += 1;
            }
        }
        assert_eq!(MAPPED.get(), mapped, "after memory for {left}");
        for program in 0..test.programs.len() {
            assert_eq!(test.draw(program, Line { kind: COPY, ..Default::default() }), Outcome::Done);
        }
        if made.is_ok() {
            break;
        }
    }
    println!("{failed} places without memory");
    assert!(failed > 0);
}

fn pages_of_a_program(test: &mut Test) {
    let id = test.programs[0].id;
    let wish = |pages: u64, segments: u64| Wish {
        private: [pages * PAGE, segments].iter().flat_map(|w| w.to_le_bytes()).collect(),
        common: Vec::new(),
    };
    let own = Rc::new([Page([3; 4096]), Page([4; 4096]), Page([5; 4096])]);
    let at = |i: usize| own[i].0.as_ptr() as u64;
    struct Lent(#[allow(dead_code)] Rc<[Page; 3]>, Rc<Cell<usize>>);
    impl Keeper for Lent {
        fn shorten(&mut self, pages: usize) {
            self.1.set(pages);
        }
        fn ended(&mut self, stay: bool) {
            assert!(!stay);
            self.1.set(77);
        }
    }
    let needed = Rc::new(Cell::new(9));
    let lend = |pages: Vec<u64>| Foreign { pages, keeper: Box::new(Lent(own.clone(), needed.clone())) };
    // They cannot be copied to the card, and there have to be enough.
    assert!(test.engine.add_foreign(id, wish(2, 1), false, lend(vec![at(2), at(0)])).is_err());
    assert!(test.engine.add_foreign(id, wish(3, 3), false, lend(vec![at(2), at(0)])).is_err());
    assert!(test.engine.add_foreign(id, wish(2, 3), false, lend(vec![at(2), at(0) + 8])).is_err());
    assert_eq!(Rc::strong_count(&own), 1);
    let (new, _) = test.engine.add_foreign(id, wish(2, 3), false, lend(vec![at(2), at(0)])).unwrap();
    test.engine.want(id, new).unwrap();
    assert_eq!(test.engine.place(new).unwrap().segment, 1 - test.card());
    assert_eq!(test.engine.lock(id, new), Ok(Seen::Pages(vec![at(2), at(0)])));
    test.engine.unlock(id, new).unwrap();
    let seen = test.engine.map(id, new, 0, 2 * PAGE, 0, true).unwrap();
    let copy = Line { kind: COPY, count: 1, a: seen, b: seen + PAGE, c: 0 };
    assert_eq!(test.draw(0, copy), Outcome::Done);
    let first = |i: usize| unsafe { (at(i) as *const u8).read_volatile() };
    assert_eq!((first(0), first(1), first(2)), (5, 4, 5));
    test.engine.remove_allocation(id, new).unwrap();
    assert_eq!((Rc::strong_count(&own), needed.get()), (1, 77), "the card is done with it");
    // The card does not get more of them than the driver wants.
    let (one, _) = test.engine.add_foreign(id, wish(1, 3), false, lend(vec![at(1), at(0)])).unwrap();
    assert_eq!(test.engine.lock(id, one), Ok(Seen::Pages(vec![at(1)])));
    assert_eq!(needed.get(), 1, "the other pages go back");
    test.engine.unlock(id, one).unwrap();
    test.engine.remove_allocation(id, one).unwrap();
    // The driver keeps its name for it, twice, so the pages stay although all else is gone.
    let (named, _) = test.engine.add_foreign(id, wish(2, 3), false, lend(vec![at(2), at(0)])).unwrap();
    test.engine.want(id, named).unwrap();
    let name = test.engine.keep_name(named, false).unwrap();
    needed.set(0);
    test.engine.remove_allocation(id, named).unwrap();
    assert_eq!((Rc::strong_count(&own), needed.get()), (2, 0));
    assert_eq!(test.engine.keep_name(named, false), Some(name));
    test.engine.let_name_go(named);
    assert_eq!((Rc::strong_count(&own), needed.get()), (2, 0), "once more");
    test.engine.let_name_go(named);
    assert_eq!((Rc::strong_count(&own), needed.get(), test.engine.driver_name(named, false)), (1, 77, None));
    // The same with pages of the system
    let plain = test.create(id, 2, 1).unwrap();
    test.engine.keep_name(plain, false).unwrap();
    let before = FREED.load(Ordering::Relaxed);
    test.engine.remove_allocation(id, plain).unwrap();
    assert_eq!(FREED.load(Ordering::Relaxed), before);
    test.engine.let_name_go(plain);
    assert!(FREED.load(Ordering::Relaxed) >= before + 2);
    // As a resource the driver keeps something for it, until it is gone.
    let (own_group, _) = test.engine.add_foreign(id, wish(2, 3), true, lend(vec![at(2), at(0)])).unwrap();
    assert_eq!(test.engine.lock(id, own_group), Ok(Seen::Pages(vec![at(2), at(0)])));
    test.engine.unlock(id, own_group).unwrap();
    assert_eq!(unsafe { (&raw const gpusim_resources).read_volatile() }, 1);
    test.engine.remove_allocation(id, own_group).unwrap();
    assert_eq!((Rc::strong_count(&own), unsafe { (&raw const gpusim_resources).read_volatile() }), (1, 0));
    // The program ends, and nobody has given it back.
    let ends = test.engine.add_program().unwrap();
    let (left, _) = test.engine.add_foreign(ends, wish(2, 3), true, lend(vec![at(2), at(0)])).unwrap();
    test.engine.want(ends, left).unwrap();
    test.engine.map(ends, left, 0, 2 * PAGE, 0, true).unwrap();
    assert_eq!(Rc::strong_count(&own), 2);
    test.engine.remove_program(ends);
    assert_eq!((Rc::strong_count(&own), unsafe { (&raw const gpusim_resources).read_volatile() }), (1, 0));
    assert_eq!(Rc::strong_count(&own), 1);
    assert_eq!(test.draw(0, copy), Outcome::Fault(seen + PAGE));
}

fn screens(test: &mut Test) {
    let bad = Error::Memory(memory::Error::Invalid);
    let mapped = (MAPPED.get(), unsafe { gpusim_windows });
    // Make room.
    for (id, known) in &mut test.all {
        let program = test.programs[known.program].id;
        (0..core::mem::take(&mut known.wanted)).for_each(|_| test.engine.release(program, *id).unwrap());
    }
    // The second picture lies in an aperture, and on the card. It takes a third of the
    // aperture, so another one fits wherever it lies. Its rows go across pages.
    for (width, height) in [(150u32, 40u32), (77, 33)] {
        let mode = Mode { width, height, refresh: (60, 1), source: 0, node: 0 };
        assert_eq!(test.engine.add_screen(Mode { width: 0, ..mode }).err(), Some(bad));
        assert_eq!(test.engine.add_screen(Mode { node: 21, ..mode }).err(), Some(bad));
        let mut screen = test.engine.add_screen(mode).unwrap();
        let out = test.engine.scanout(&screen).unwrap();
        assert_eq!((out.segment.index(), out.address % PAGE), (Some(test.card()), 0));
        let base = card_memory() + out.address;
        let row = u64::from(width * 4).next_multiple_of(256) + 256;
        let shown = |x: u32, y: u32| unsafe { ((base + u64::from(y) * row + u64::from(x) * 4) as *const u32).read_volatile() };
        let settle = |test: &mut Test| while test.engine.poll().is_empty() {};
        let mut want = vec![0u32; (width * height) as usize];
        let check = |want: &[u32]| {
            for y in 0..height {
                (0..width).for_each(|x| assert_eq!(shown(x, y), want[(y * width + x) as usize], "{x} {y}"));
            }
        };
        let new: Vec<u32> = (0..width * height).map(|i| i * 77 + 1).collect();
        let (w, h) = (width as i32, height as i32);
        for wrong in [[-1, 0, 2, 2], [0, 0, w + 1, 2], [0, 5, 3, 5], [0, 0, 1, h + 1]] {
            assert_eq!(test.engine.draw_screen(&mut screen, &new, &[wrong]), Err(bad));
        }
        assert_eq!(test.engine.draw_screen(&mut screen, &new[1..], &[[0, 0, 1, 1]]), Err(bad));
        assert_eq!(test.engine.draw_screen(&mut screen, &new, &[]), Ok(true));
        assert_eq!(test.engine.draw_screen(&mut screen, &new, &[[0, 0, w, h]]), Ok(true));
        settle(test);
        want.copy_from_slice(&new);
        check(&want);
        // More parts than fit into one buffer. All else stays as it is.
        let new: Vec<u32> = new.iter().map(|p| !p).collect();
        let parts: Vec<Rect> = (0..11).map(|i| [i * 5 + 1, i * 2, i * 5 + 4, i * 2 + 3]).collect();
        assert_eq!(test.engine.draw_screen(&mut screen, &new, &parts), Ok(true));
        settle(test);
        for r in &parts {
            for y in r[1]..r[3] {
                (r[0]..r[2]).for_each(|x| want[(y * w + x) as usize] = new[(y * w + x) as usize]);
            }
        }
        check(&want);
        // While the card is busy with something else, nothing gets lost.
        let long = test.begin(0, SLOW);
        assert_eq!(test.engine.draw_screen(&mut screen, &new, &[[0, 0, w, h]]), Ok(true));
        assert_eq!(test.engine.draw_screen(&mut screen, &want, &[[0, 0, w, h]]), Ok(false));
        let mut ended = Vec::new();
        while ended.len() < 2 {
            ended.extend(test.engine.poll());
            CLOCK.set(CLOCK.get() + 10);
        }
        assert!(ended.contains(&(long, Outcome::Done)) && ended.iter().all(|e| e.1 == Outcome::Done), "{ended:?}");
        check(&new);
        // What the card has, by way of the card
        let mut back = vec![0; want.len()];
        assert_eq!(test.engine.read_screen(&mut screen, &mut back[1..]), Err(bad));
        assert_eq!(test.engine.read_screen(&mut screen, &mut back), Ok(()));
        assert_eq!(back, new);
        // It waits for what was drawn last, and does not hide its end.
        assert_eq!(test.engine.draw_screen(&mut screen, &want, &[[0, 0, w, h]]), Ok(true));
        assert_eq!(test.engine.read_screen(&mut screen, &mut back), Ok(()));
        assert_eq!(back, want);
        assert_eq!(test.engine.poll().len(), 1);
        // One wrong point is seen, and a driver that only says so.
        let at = (base + 3 * row + 5 * 4) as *mut u32;
        unsafe { at.write_volatile(!at.read_volatile()) };
        assert_eq!(test.engine.read_screen(&mut screen, &mut back), Ok(()));
        assert_eq!(back.iter().zip(&want).filter(|(a, b)| a != b).count(), 1);
        unsafe { gpusim_lazy = 1 };
        assert_eq!(test.engine.read_screen(&mut screen, &mut back), Ok(()));
        unsafe { gpusim_lazy = 0 };
        assert!(back.iter().all(|p| *p == UNTOUCHED));
        assert!(test.engine.poll().is_empty());
        // Two pictures take turns: what is seen stays as it is, and each one is whole.
        let seen = test.engine.scanout(&screen).unwrap().address;
        test.engine.take_turns(&mut screen).unwrap();
        let other = test.engine.scanout(&screen).unwrap().address;
        assert_ne!(seen, other);
        let point = |at: u64, i: u32| {
            let at = card_memory() + at + u64::from(i / width) * row + u64::from(i % width) * 4;
            unsafe { (at as *const u32).read_volatile() }
        };
        let whole = |at: u64| -> Vec<u32> { (0..width * height).map(|i| point(at, i)).collect() };
        let mut before = whole(seen);
        let mut now = vec![5u32; (width * height) as usize];
        for (round, part) in [[0, 0, w, h], [1, 1, 4, 3], [6, 2, 9, 5], [2, 0, 3, h]].into_iter().enumerate() {
            let (hidden, lit) = if round % 2 == 0 { (other, seen) } else { (seen, other) };
            assert_eq!(test.engine.scanout(&screen).unwrap().address, hidden);
            for y in part[1]..part[3] {
                (part[0]..part[2]).for_each(|x| now[(y * w + x) as usize] = 100 + round as u32);
            }
            assert_eq!(test.engine.draw_screen(&mut screen, &now, &[part]), Ok(true));
            settle(test);
            assert!(test.engine.drawn(&screen));
            assert!(whole(lit) == before && whole(hidden) == now, "round {round}");
            screen.turn();
            before = now.clone();
            let others = now.iter().filter(|p| **p != now[0]).count();
            assert_eq!(test.engine.wrong_points(&mut screen), Ok((0, others)));
            assert!(whole(hidden) == now && test.engine.scanout(&screen).unwrap().address == lit, "nothing has changed");
        }
        // The card fails at a picture, and at the next try. Until it is whole, nobody turns to it.
        let hidden = test.engine.scanout(&screen).unwrap().address;
        assert_eq!(test.engine.draw_again(&mut screen, false), Ok(false));
        now[3] = 7;
        unsafe { gpusim_torn = 2 };
        assert_eq!(test.engine.draw_screen(&mut screen, &now, &[[3, 0, 4, 1]]), Ok(true));
        for again in [true, true, false] {
            settle(test);
            assert!(test.engine.drawn(&screen));
            assert_eq!(whole(hidden) == now, !again);
            assert_eq!(test.engine.draw_again(&mut screen, false), Ok(again));
        }
        screen.turn();
        assert_eq!(test.engine.wrong_points(&mut screen).map(|(wrong, _)| wrong), Ok(0));
        // The other picture gets all of it as well.
        let hidden = test.engine.scanout(&screen).unwrap().address;
        assert_eq!(test.engine.draw_screen(&mut screen, &now, &[[0, 0, 1, 1]]), Ok(true));
        settle(test);
        assert!(whole(hidden) == now);
        screen.turn();
        // After too many failures it gives up, and draws nothing more.
        unsafe { gpusim_torn = 1 };
        assert_eq!(test.engine.draw_screen(&mut screen, &now, &[[0, 0, 1, 1]]), Ok(true));
        settle(test);
        assert_eq!(test.engine.draw_again(&mut screen, true), Err(Error::Lost));
        assert!(test.engine.drawn(&screen));
        // One point of the picture on the monitor is damaged.
        let hidden = test.engine.scanout(&screen).unwrap().address;
        let lit = if hidden == seen { other } else { seen };
        unsafe { ((card_memory() + lit + 4) as *mut u32).write_volatile(0xff_0000) };
        assert_eq!(test.engine.wrong_points(&mut screen).map(|(wrong, _)| wrong), Ok(1));
        // A picture of one colour is as it was given, and the second number tells.
        now.fill(0xff00_0000);
        assert_eq!(test.engine.draw_screen(&mut screen, &now, &[[0, 0, w, h]]), Ok(true));
        settle(test);
        screen.turn();
        assert_eq!(test.engine.wrong_points(&mut screen), Ok((0, 0)));
        test.engine.remove_screen(screen);
        assert_eq!((MAPPED.get(), unsafe { gpusim_windows }), mapped);
    }
}

/// After a reset the screen is lost, and a new one works.
fn a_lost_screen(test: &mut Test) {
    let mapped = MAPPED.get();
    let mode = Mode { width: 33, height: 11, refresh: (60, 1), source: 0, node: 0 };
    let mut screen = test.engine.add_screen(mode).unwrap();
    test.begin(0, HANG);
    let engine = &mut test.engine;
    while !engine.lost(test.programs[0].id) {
        engine.poll();
        CLOCK.set(CLOCK.get() + 10);
    }
    let points = vec![7; 33 * 11];
    let all = [[0, 0, 33, 11]];
    assert_eq!(engine.draw_screen(&mut screen, &points, &all), Err(Error::Lost));
    assert_eq!(engine.scanout(&screen), Err(Error::Lost));
    assert_eq!(engine.read_screen(&mut screen, &mut vec![0; 33 * 11]), Err(Error::Lost));
    engine.remove_screen(screen);
    let mut screen = engine.add_screen(mode).unwrap();
    assert_eq!(engine.draw_screen(&mut screen, &points, &all), Ok(true));
    while engine.poll().is_empty() {}
    let base = card_memory() + engine.scanout(&screen).unwrap().address;
    assert_eq!(unsafe { ((base + 10 * 512 + 32 * 4) as *const u32).read_volatile() }, 7);
    engine.remove_screen(screen);
    assert_eq!(MAPPED.get(), mapped);
    std::mem::take(&mut test.programs).iter().for_each(|p| test.engine.remove_program(p.id));
    (0..2).for_each(|_| test.add_program());
}

fn groups(test: &mut Test) {
    let open = || unsafe { (&raw const gpusim_resources).read_volatile() };
    let id = test.programs[0].id;
    let wish = |pages: &[u64]| -> Vec<Vec<u8>> {
        pages.iter().map(|p| [p * PAGE, 1].iter().flat_map(|w| w.to_le_bytes()).collect()).collect()
    };
    let made = test.engine.add_allocations(id, wish(&[1, 2, 3]), vec![7; 5], true).unwrap();
    let ids: Vec<u32> = made.iter().map(|m| m.0).collect();
    assert_eq!((ids.len(), open()), (3, 1));
    for (i, &a) in ids.iter().enumerate() {
        assert_eq!(test.engine.pages(a).unwrap().len(), (i + 1).next_multiple_of(test.grain() as usize));
        test.engine.want(id, a).unwrap();
        let at = test.engine.map(id, a, 0, PAGE, 0, true).unwrap();
        assert_eq!(test.draw(0, Line { kind: FILL, count: 1, b: at, ..Default::default() }), Outcome::Done);
    }
    for (left, &a) in ids.iter().enumerate() {
        assert_eq!(open(), 1, "{left} are gone");
        test.engine.remove_allocation(id, a).unwrap();
    }
    assert_eq!(open(), 0);
    // One of them is too large for the card, so none is made.
    let before = FREED.load(Ordering::Relaxed);
    assert!(test.engine.add_allocations(id, wish(&[1, 2, 2000]), Vec::new(), true).is_err());
    assert_eq!((open(), FREED.load(Ordering::Relaxed) - before), (0, if test.card() == 0 { 3 } else { 32 }));
    assert!(test.engine.add_allocations(id, Vec::new(), Vec::new(), true).is_err());
    test.engine.add_allocations(id, wish(&[1; 200]), Vec::new(), false).unwrap().into_iter().for_each(|(a, _)| {
        test.engine.remove_allocation(id, a).unwrap();
    });
}

fn reserved_addresses(test: &mut Test) {
    let bad = Error::Memory(memory::Error::Invalid);
    let conflict = Error::Memory(memory::Error::Conflict);
    let id = test.programs[0].id;
    let new = test.create(id, 4, 1).unwrap();
    test.engine.want(id, new).unwrap();
    let write = Protect { write: true, ..Default::default() };
    let at = test.engine.reserve(id, 64 * PAGE, (0, 3 << 34, 3 << 35)).unwrap();
    assert_eq!(at, 3 << 34);
    assert_eq!(test.engine.reserve(id, PAGE, (at + PAGE, 0, 0)), Err(conflict));
    let fill = |b| Line { kind: FILL, count: 1, b, ..Default::default() };
    assert_eq!(test.draw(0, fill(at)), Outcome::Fault(at));
    let inside = at + 5 * PAGE;
    assert_eq!(test.engine.map_between(id, new, (0, (test.grain().max(4) + 5) * PAGE), (inside, 0, 0), write), Err(bad), "more than it has");
    assert_eq!(test.engine.map_between(id, new, (0, 4 * PAGE), (at + 62 * PAGE, 0, 0), write), Err(conflict));
    assert_eq!(test.engine.map_between(id, new, (0, 4 * PAGE), (inside, 0, 0), write), Ok(inside));
    assert_eq!(test.draw(0, fill(inside)), Outcome::Done);
    assert_eq!(test.draw(0, fill(at)), Outcome::Fault(at), "only reserved");
    test.engine.unmap(id, at, 64 * PAGE).unwrap();
    assert_eq!(test.draw(0, fill(inside)), Outcome::Fault(inside));
    assert_eq!(test.engine.reserve(id, 64 * PAGE, (at, 0, 0)), Ok(at), "all of it is free again");
    test.engine.unmap(id, at, 64 * PAGE).unwrap();
    // The reservation outlives an allocation in it, and takes the next one in pieces.
    assert_eq!(test.engine.reserve(id, 8 * PAGE - 5, (at, 0, 0)), Ok(at));
    let gone = test.create(id, 4, 1).unwrap();
    test.engine.map_between(id, gone, (0, 4 * PAGE), (at + 2 * PAGE, 0, 0), write).unwrap();
    test.engine.remove_allocation(id, gone).unwrap();
    assert_eq!(test.engine.reserve(id, PAGE, (at + 3 * PAGE, 0, 0)), Err(conflict));
    test.engine.map_between(id, new, (0, 4 * PAGE), (at + PAGE, 0, 0), write).unwrap();
    test.engine.unmap(id, at, 8 * PAGE).unwrap();
    assert_eq!(test.engine.reserve(id, 8 * PAGE, (at, 0, 0)), Ok(at));
    test.engine.unmap(id, at, 8 * PAGE).unwrap();
    // Across three that lie side by side, the middle one last
    for i in [0, 2, 1] {
        test.engine.reserve(id, 2 * PAGE, (at + i * 2 * PAGE, 0, 0)).unwrap();
    }
    let gone = test.create(id, 4, 1).unwrap();
    test.engine.map_between(id, gone, (0, 4 * PAGE), (at + PAGE, 0, 0), write).unwrap();
    test.engine.remove_allocation(id, gone).unwrap();
    assert_eq!(test.engine.reserve(id, PAGE, (at + 3 * PAGE, 0, 0)), Err(conflict));
    test.engine.unmap(id, at, 6 * PAGE).unwrap();
    let low = test.engine.map_between(id, new, (0, PAGE), (0, 5 << 33, 6 << 33), write).unwrap();
    assert_eq!(low, 5 << 33);
    // What the driver keeps for itself stays free of programs, also in its gaps.
    let theirs = 7 << 33;
    for place in [theirs, theirs + 47 * PAGE] {
        assert!(test.engine.map_between(id, new, (0, PAGE), (place, 0, 0), write).is_err());
        assert_eq!(test.engine.unmap(id, place, PAGE), Err(bad));
    }
    let context = test.engine.add_context(id, 0, &[]).unwrap();
    test.engine.remove_context(id, context);
    assert!(test.engine.reserve(id, 48 * PAGE, (theirs, 0, 0)).is_err());
    assert_eq!(test.draw(0, fill(low)), Outcome::Done, "its context still has its state");
    test.engine.remove_allocation(id, new).unwrap();
}

/// Changes of addresses that wait for work, and who may see what afterwards
fn changes_in_line(test: &mut Test) {
    use change::Change::{self, Clear, Copy};
    let bad = Err(Error::Memory(memory::Error::Invalid));
    let conflict = Err(Error::Memory(memory::Error::Conflict));
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let context = test.programs[0].context;
    let grain = test.grain().max(4);
    let new = |test: &mut Test, program, letter: u64| {
        let id = test.create(program, grain, 1).unwrap();
        test.engine.want(program, id).unwrap();
        unsafe { (test.seen(id, 0) as *mut u64).write(letter) };
        id
    };
    let map = |at, pages, allocation, size| Change::Map {
        at, bytes: pages * PAGE, allocation, offset: 0, size: size * PAGE, write: true, execute: false, protection: 0,
    };
    let fill = |b| Line { kind: FILL, count: 1, b, c: 0x66, ..Default::default() };
    let (x, y) = (new(test, a, 0x11), new(test, a, 0x22));
    let at = test.engine.reserve(a, 64 * PAGE, (0, 9 << 33, 10 << 33)).unwrap();
    let (fence, _) = test.engine.add_seen_fence(a, 0).unwrap();
    let out = test.create(a, 1, 1).unwrap();
    test.engine.want(a, out).unwrap();
    let out_at = test.engine.map(a, out, 0, PAGE, 0, true).unwrap();
    // What the card of this program reads there
    let read = |test: &mut Test, from| {
        let outcome = test.draw(0, Line { kind: COPY, count: 1, a: from, b: out_at, ..Default::default() });
        (outcome, unsafe { (test.seen(out, 0) as *const u64).read() })
    };

    // It waits for its value, and the next one for the one before it.
    test.engine.change(a, context, (fence, 1, true), vec![map(at, 1, x, 1)]).unwrap();
    test.engine.change(a, context, (fence, 0, false), vec![map(at + PAGE, 1, x, 1)]).unwrap();
    test.engine.poll();
    assert_eq!((read(test, at).0, read(test, at + PAGE).0), (Outcome::Fault(at), Outcome::Fault(at + PAGE)));
    test.engine.push(a, context, Item::Signal { fence, value: 1 }).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.fence(fence), Some(2), "one more than it waited for");
    assert_eq!((read(test, at), read(test, at + PAGE)), ((Outcome::Done, 0x11), (Outcome::Done, 0x11)));

    // The same page again and again, zeros, nothing, and copies that overlap
    let go = |test: &mut Test, list| test.engine.change(a, context, (fence, 0, false), list);
    go(test, vec![map(at, 6, y, 2), Clear { at: at + PAGE, bytes: PAGE, zero: true }]).unwrap();
    assert_eq!([0, 2, 4].map(|i| read(test, at + i * PAGE).1), [0x22; 3]);
    assert_eq!(read(test, at + PAGE), (Outcome::Done, 0));
    assert_eq!(test.draw(0, fill(at + PAGE)), Outcome::Done);
    assert_eq!(read(test, at + PAGE), (Outcome::Done, 0), "what is written there is lost");
    go(test, vec![Copy { from: at, at: at + PAGE, bytes: 4 * PAGE }, Clear { at, bytes: PAGE, zero: false }]).unwrap();
    assert_eq!([1, 2, 3].map(|i| read(test, at + i * PAGE).1), [0x22, 0, 0x22]);
    assert_eq!(read(test, at).0, Outcome::Fault(at));

    // Nothing of somebody else, nothing beyond, and then nothing of it happens
    let theirs = new(test, b, 0x33);
    let good = map(at + 9 * PAGE, 1, x, 1);
    for (wrong, why) in [
        (map(at, 1, theirs, 1), bad), (map(at, 1, 0xffff, 1), bad), (map(at, 2 * grain, x, 2 * grain), bad),
        (map(at + 64 * PAGE, 1, x, 1), conflict), (map(at + 63 * PAGE, 2, x, 1), conflict), (map(at + 8, 1, x, 1), bad),
        (Change::Map { at, bytes: PAGE, allocation: x, offset: u64::MAX - 4095, size: PAGE, write: true, execute: false, protection: 0 }, bad),
        (Copy { from: out_at, at, bytes: PAGE }, conflict), (Copy { from: at, at: out_at, bytes: PAGE }, conflict),
        (Copy { from: u64::MAX - 4095, at, bytes: 2 * PAGE }, bad), (Clear { at: 7 << 33, bytes: PAGE, zero: false }, bad),
        (Clear { at, bytes: 0, zero: false }, bad),
    ] {
        assert_eq!(go(test, vec![good, wrong]), why, "{wrong:?}");
    }
    assert_eq!(read(test, at + 9 * PAGE).0, Outcome::Fault(at + 9 * PAGE));
    let (foreign, _) = test.engine.add_seen_fence(b, 0).unwrap();
    // With nothing to change, only the numbers can be wrong.
    assert_eq!(test.engine.change(b, test.programs[1].context, (foreign, 0, false), vec![]), Ok(()));
    assert_eq!(test.engine.change(b, context, (foreign, 0, false), vec![]), bad, "a foreign context");
    assert_eq!(test.engine.change(a, context, (foreign, 0, false), vec![good]), bad, "a foreign fence");
    assert_eq!(test.engine.change(a, context, (fence, u64::MAX - 1, false), vec![good]), bad);

    // Memory that goes is out of reach at each place, also where it was copied to, and
    // where it would have come later.
    go(test, vec![map(at, 2, x, 1), Copy { from: at, at: at + 20 * PAGE, bytes: PAGE }]).unwrap();
    test.engine.change(a, context, (fence, 10, true), vec![map(at + 30 * PAGE, 1, x, 1)]).unwrap();
    test.engine.remove_allocation(a, x).unwrap();
    let secret = new(test, b, 0x5ec);
    test.engine.signal(fence, 10).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.fence(fence), Some(11));
    for i in [0, 1, 20, 30] {
        assert_eq!(read(test, at + i * PAGE).0, Outcome::Fault(at + i * PAGE), "{i}");
    }
    test.engine.remove_allocation(b, secret).unwrap();
    test.engine.remove_allocation(b, theirs).unwrap();

    // Without memory: in its own range, at a new place, and never over the driver
    assert_eq!(test.engine.set_aside(a, 8 * PAGE, (at, 0, 0), true, 5), Ok(at));
    assert_eq!(read(test, at + PAGE), (Outcome::Done, 0));
    assert_eq!(test.engine.set_aside(a, 8 * PAGE, (at, 0, 0), false, 5), Ok(at));
    assert_eq!(read(test, at + PAGE).0, Outcome::Fault(at + PAGE));
    let write = Protect { write: true, ..Default::default() };
    assert_eq!(test.engine.map_between(a, y, (0, PAGE), (at + PAGE, 0, 0), write), Ok(at + PAGE));
    assert_eq!(read(test, at + PAGE), (Outcome::Done, 0x22));
    assert_eq!(test.engine.set_aside(a, 2 * PAGE, (at + 63 * PAGE, 0, 0), false, 0).map(|_| ()), conflict);
    assert_eq!(test.engine.set_aside(a, PAGE, (7 << 33, 0, 0), false, 0).map(|_| ()), bad);
    let free = test.engine.set_aside(a, 2 * PAGE, (0, 11 << 33, 12 << 33), true, 0).unwrap();
    assert_eq!(read(test, free), (Outcome::Done, 0));
    test.engine.unmap(a, free, 2 * PAGE).unwrap();
    assert_eq!(read(test, free).0, Outcome::Fault(free));

    // No more than 128 stand in line, and a context takes its own with it.
    let other = test.engine.add_context(a, 0, &[]).unwrap();
    for _ in 0..128 {
        test.engine.change(a, other, (fence, 1 << 40, true), vec![good_for(at, y)]).unwrap();
    }
    assert_eq!(go(test, vec![good_for(at, y)]), Err(Error::Schedule(schedule::Error::Full)));
    test.engine.remove_context(a, other);
    go(test, vec![good_for(at, y)]).unwrap();
    test.engine.remove_allocation(a, out).unwrap();
    test.engine.unmap(a, at, 64 * PAGE).unwrap();
    assert!(go(test, vec![good_for(at, y)]).is_err(), "the range is gone");
    test.engine.remove_allocation(a, y).unwrap();
    test.engine.remove_fence(fence);
    test.engine.remove_fence(foreign);

    // The change cannot be made when its turn comes. The program is told, all that wait wake
    // up, and its memory still leaves the page tables before somebody else gets it.
    test.add_program();
    let Program { id: c, context, commands } = test.programs.pop().unwrap();
    let z = new(test, c, 0x44);
    let at = test.engine.reserve(c, 4096 * PAGE, (0, 10 << 33, 11 << 33)).unwrap();
    let (fence, _) = test.engine.add_seen_fence(c, 0).unwrap();
    // By then each copy has 2048 pieces.
    let pieces = Change::Map { at, bytes: 2048 * PAGE, allocation: z, offset: 0, size: PAGE, write: true, execute: false, protection: 0 };
    let copy = Copy { from: at, at: at + 2048 * PAGE, bytes: 2048 * PAGE };
    test.engine.change(c, context, (fence, 1, true), vec![pieces]).unwrap();
    test.engine.change(c, context, (fence, 2, true), vec![copy; 3]).unwrap();
    let seen = test.engine.map(c, z, 0, PAGE, 0, true).unwrap();
    // Work that waits for the change must not come to the card without it.
    test.engine.push(c, context, Item::Wait { fence, value: 3 }).unwrap();
    unsafe { (test.seen(commands.0, 0) as *mut Line).write(fill(seen)) };
    let job = test.engine.submit(c, context, commands.1, size_of::<Line>() as u32, Vec::new()).unwrap();
    let (mine, other) = ([0; 2].map(|_| Arc::new(Heard::default())), Arc::new(Heard::default()));
    let bell = test.engine.add_event(c, mine[0].clone()).unwrap();
    test.engine.push_all(c, context, &[Item::Ring { bell }]).unwrap();
    test.engine.tell(c, &[context], mine[1].clone()).unwrap();
    let theirs = test.engine.add_event(a, other.clone()).unwrap();
    assert_eq!(test.engine.poll(), []);
    assert_eq!(mine.each_ref().map(|h| h.0.load(Ordering::Relaxed)), [0; 2]);
    test.engine.signal(fence, 1).unwrap();
    assert_eq!((0..4).flat_map(|_| test.engine.poll()).collect::<Vec<_>>(), [(job, Outcome::Lost)]);
    assert_eq!(unsafe { (test.seen(z, 0) as *const u64).read() }, 0x44);
    assert_eq!(test.engine.fence(fence), Some(u64::MAX));
    assert!(test.engine.lost(c) && !test.engine.lost(a), "only this program");
    assert_eq!(mine.each_ref().map(|h| (h.0.load(Ordering::Relaxed), Arc::strong_count(h))), [(1, 2), (1, 1)]);
    assert_eq!(other.0.load(Ordering::Relaxed), 0);
    test.engine.remove_object(theirs);
    let entries = Test::entries;
    let before = entries(test);
    test.engine.remove_allocation(c, z).unwrap();
    assert!(entries(test) < before, "{seen:#x} still leads to memory that is free");
    test.engine.remove_program(c);
    addresses_go_first(test);
    fences_from_stock(test);
    ends_at_once(test);
    given_up_memory(test);
    changes_have_limits(test);
}

/// As in Windows: what waits for addresses that are given back is left out, and whoever
/// gets them next finds nothing of it. The program goes on.
fn addresses_go_first(test: &mut Test) {
    use change::Change::{Clear, Copy};
    test.add_program();
    let Program { id: c, context, .. } = *test.programs.last().unwrap();
    let who = test.programs.len() - 1;
    let z = test.create(c, test.grain(), 1).unwrap();
    test.engine.want(c, z).unwrap();
    let limits = (0, 10 << 33, 11 << 33);
    let (kept, gone) = (test.engine.reserve(c, 8 * PAGE, limits).unwrap(), test.engine.reserve(c, 8 * PAGE, limits).unwrap());
    let (fence, _) = test.engine.add_seen_fence(c, 0).unwrap();
    test.engine.change(c, context, (fence, 1, true), vec![good_for(gone, z), good_for(kept, z)]).unwrap();
    let rest = vec![
        Copy { from: gone, at: kept + PAGE, bytes: PAGE },
        Copy { from: kept, at: gone + PAGE, bytes: PAGE },
        Clear { at: gone, bytes: 8 * PAGE, zero: false },
        good_for(kept + 2 * PAGE, z),
    ];
    test.engine.change(c, context, (fence, 2, true), rest).unwrap();
    test.engine.unmap(c, gone, 8 * PAGE).unwrap();
    // Somebody has them again before the turn of the changes comes.
    assert_eq!(test.engine.reserve(c, 8 * PAGE, (gone, 0, 0)), Ok(gone));
    test.engine.signal(fence, 1).unwrap();
    (0..4).for_each(|_| drop(test.engine.poll()));
    assert!(!test.engine.lost(c), "it has only given back its addresses");
    assert_eq!(test.engine.fence(fence), Some(3), "all have had their turn");
    let fill = |b| Line { kind: FILL, count: 1, b, c: 0x66, ..Default::default() };
    for (at, there) in [(kept, true), (kept + PAGE, false), (kept + 2 * PAGE, true), (gone, false), (gone + PAGE, false)] {
        let wanted = if there { Outcome::Done } else { Outcome::Fault(at) };
        assert_eq!(test.draw(who, fill(at)), wanted, "{at:#x}");
    }

    // Only a part goes, in the middle of memory that comes again every two pages.
    let y = test.create(c, test.grain().max(2), 1).unwrap();
    test.engine.want(c, y).unwrap();
    for (page, letter) in [(0, 0x77), (1, 0x88)] {
        unsafe { ((test.seen(y, 0) as u64 + page * PAGE) as *mut u64).write(letter) };
    }
    let out = test.create(c, 1, 1).unwrap();
    test.engine.want(c, out).unwrap();
    let out_at = test.engine.map(c, out, 0, PAGE, 0, true).unwrap();
    let many = change::Change::Map { at: gone, bytes: 8 * PAGE, allocation: y, offset: 0, size: 2 * PAGE, write: true, execute: false, protection: 0 };
    test.engine.change(c, context, (fence, 10, true), vec![many, Clear { at: gone + 7 * PAGE, bytes: PAGE, zero: false }]).unwrap();
    test.engine.unmap(c, gone + 3 * PAGE, 2 * PAGE).unwrap();
    test.engine.signal(fence, 10).unwrap();
    (0..4).for_each(|_| drop(test.engine.poll()));
    assert!(!test.engine.lost(c) && test.engine.fence(fence) == Some(11));
    for (page, letter) in [(0, 0x77), (1, 0x88), (2, 0x77), (3, 0), (4, 0), (5, 0x88), (6, 0x77), (7, 0)] {
        let at = gone + page * PAGE;
        let outcome = test.draw(who, Line { kind: COPY, count: 1, a: at, b: out_at, ..Default::default() });
        if letter == 0 {
            assert_eq!(outcome, Outcome::Fault(at), "{page}");
        } else {
            assert_eq!((outcome, unsafe { (test.seen(out, 0) as *const u64).read() }), (Outcome::Done, letter), "{page}");
        }
    }
    test.programs.pop();
    test.engine.remove_program(c);
}

/// Many fences take little time of the card, and a page that had one before is like new.
fn fences_from_stock(test: &mut Test) {
    let c = test.engine.add_program().unwrap();
    let before = SUBMITTED.get();
    let all: Vec<(u32, u64)> = (0..64).map(|i| test.engine.add_seen_fence(c, i).unwrap()).collect();
    assert!(SUBMITTED.get() - before <= 12, "{} pieces of work", SUBMITTED.get() - before);
    let places: std::collections::BTreeSet<u64> = all.iter().map(|f| f.1).collect();
    assert_eq!(places.len(), 64, "each has its own page");
    let value = |test: &Test, id| unsafe { (test.engine.fence_page(c, id).unwrap() as *const u64).read() };
    for (i, (id, _)) in all.iter().enumerate() {
        assert_eq!(value(test, *id), i as u64);
    }
    // One goes back and leaves its history, then all of them go.
    test.engine.signal(all[5].0, 900).unwrap();
    test.engine.set_fence(all[5].0, 7).unwrap();
    let inside = test.engine.unmap(c, all[5].1, PAGE);
    assert!(inside.is_err(), "a program does not take them out itself");
    let before = SUBMITTED.get();
    all.iter().for_each(|(id, _)| test.engine.remove_fence(*id));
    let again: Vec<(u32, u64)> = (0..64).map(|_| test.engine.add_seen_fence(c, 3).unwrap()).collect();
    assert_eq!(SUBMITTED.get(), before, "no work of the card");
    assert_eq!(again.iter().map(|f| f.1).collect::<std::collections::BTreeSet<_>>(), places);
    for (id, _) in &again {
        let page = test.engine.fence_page(c, *id).unwrap() as *const [u64; 512];
        let page = unsafe { page.read() };
        assert!(page[0] == 3 && page[1..].iter().all(|w| *w == 0));
    }
    test.engine.remove_program(c);
}

/// The end of one program takes little time of the card, however much it had there.
fn ends_at_once(test: &mut Test) {
    let count = |test: &mut Test, things: u32| {
        test.add_program();
        let Program { id: c, .. } = test.programs.pop().unwrap();
        let z = test.create(c, 1, 1).unwrap();
        test.engine.want(c, z).unwrap();
        for _ in 0..things {
            test.engine.add_seen_fence(c, 0).unwrap();
            test.engine.map(c, z, 0, PAGE, 0, true).unwrap();
        }
        let before = SUBMITTED.get();
        test.engine.remove_program(c);
        SUBMITTED.get() - before
    };
    let (few, many) = (count(test, 1), count(test, 60));
    assert!(many <= few + 3, "{few} and {many} pieces of work");
}

/// A program gives memory up while its work may still use it, as each picture does.
fn given_up_memory(test: &mut Test) {
    let bad = Err(Error::Memory(memory::Error::Invalid));
    test.add_program();
    let index = test.programs.len() - 1;
    let Program { id: c, context, .. } = test.programs[index];
    let grain = test.grain();
    let make = |test: &mut Test| {
        let z = test.create(c, grain, 1).unwrap();
        test.engine.want(c, z).unwrap();
        (z, test.engine.map(c, z, 0, PAGE, 0, true).unwrap())
    };
    let (gate, _) = test.engine.add_seen_fence(c, 0).unwrap();
    let all: Vec<(u32, u64)> = (0..3).map(|_| make(test)).collect();
    // Work that waits in the queue and writes to each of them
    test.engine.push(c, context, Item::Wait { fence: gate, value: 1 }).unwrap();
    let jobs: Vec<u64> = all.iter().map(|&(_, at)| {
        test.begin_line(index, Line { kind: FILL, count: 1, b: at, c: 9, a: 0 })
    }).collect();
    let (ids, before) = (all.iter().map(|a| a.0).collect::<Vec<u32>>(), SUBMITTED.get());
    assert_eq!(test.engine.retire(c, &ids), Ok(()));
    assert_eq!(SUBMITTED.get(), before, "the program does not wait for the card");
    // It has no name for them any more, and nobody else gets their addresses.
    assert_eq!(test.engine.want(c, ids[0]), bad);
    assert_eq!(test.engine.retire(c, &ids[..1]), bad);
    assert_eq!(test.engine.remove_allocation(c, ids[0]), bad);
    let (new, other) = make(test);
    assert!(all.iter().all(|a| a.1 != other));
    (0..3).for_each(|_| drop(test.engine.poll()));
    assert!(ids.iter().all(|id| test.engine.place(*id).is_some()), "the work still needs them");
    test.engine.signal(gate, 1).unwrap();
    let mut ended = Vec::new();
    while ended.len() < jobs.len() {
        ended.extend(test.engine.poll());
        CLOCK.set(CLOCK.get() + 1);
    }
    assert!(ended.iter().all(|e| e.1 == Outcome::Done), "{ended:?}");
    test.engine.poll();
    assert!(ids.iter().all(|id| test.engine.place(*id).is_none()), "nothing needs them");
    // One piece for all of them, beside the three of the program
    assert!(SUBMITTED.get() - before <= 3 + 6, "{} pieces of work", SUBMITTED.get() - before);
    for (_, at) in &all {
        assert_eq!(test.draw(index, Line { kind: FILL, count: 1, b: *at, c: 1, a: 0 }), Outcome::Fault(*at));
    }
    // Neither an address that the program wants nor its wish to wait takes memory away from
    // work that has not started. Afterwards both are free.
    let (gate, _) = test.engine.add_seen_fence(c, 0).unwrap();
    test.engine.push(c, context, Item::Wait { fence: gate, value: 1 }).unwrap();
    let job = test.begin_line(index, Line { kind: FILL, count: 1, b: other, c: 5, a: 0 });
    test.engine.retire(c, &[new]).unwrap();
    assert!(test.engine.map(c, new, 0, PAGE, 0, true).is_err());
    let z = test.create(c, grain, 1).unwrap();
    test.engine.want(c, z).unwrap();
    assert!(test.engine.map(c, z, 0, PAGE, other, true).is_err(), "older work still uses this address");
    test.engine.settle(c);
    assert!(test.engine.place(new).is_some(), "the work still needs it");
    test.engine.signal(gate, 1).unwrap();
    let end = loop {
        if let Some(e) = test.engine.poll().into_iter().find(|e| e.0 == job) {
            break e.1;
        }
        CLOCK.set(CLOCK.get() + 1);
    };
    assert_eq!(end, Outcome::Done, "work that was there before finds its memory");
    assert_eq!(test.engine.map(c, z, 0, PAGE, other, true), Ok(other), "a fixed address is free again");
    // A program may end with some of them left, and a second one sees nothing of that.
    test.engine.retire(c, &[z]).unwrap();
    test.programs.pop();
    test.engine.remove_program(c);
    test.engine.poll();
}

/// What a program can take from the driver, the kernel and others with its changes: nothing
fn changes_have_limits(test: &mut Test) {
    use change::Change::{self, Clear, Copy};
    let bad = Err(Error::Memory(memory::Error::Invalid));
    // The driver puts its memory for a context where the program has reserved addresses.
    let c = test.engine.add_program().unwrap();
    let context = test.engine.add_context(c, 0, &[]).unwrap();
    let z = test.create(c, test.grain(), 1).unwrap();
    test.engine.want(c, z).unwrap();
    let at = test.engine.reserve(c, 4 * PAGE, (0, 9 << 33, 10 << 33)).unwrap();
    let wish = |id| DriverMap { base: at, allocation: id, pages: 1, protection: protect::WRITE, ..Default::default() };
    // Its number is the last one before that of the context's program.
    assert!((1..=u64::from(z)).rev().any(|id| test.engine.driver_map(&wish(id)).is_ok()));
    let write = Protect { write: true, ..Default::default() };
    assert_eq!(test.engine.map_between(c, z, (0, PAGE), (at, 0, 0), write), Err(Error::Memory(memory::Error::Invalid)));
    assert!(test.engine.map_between(c, z, (0, PAGE), (at + PAGE, 0, 0), write).is_ok());
    assert_eq!(test.engine.set_aside(c, PAGE, (at, 0, 0), false, 0).map(|_| ()), bad);

    // Nor for so many tables in one call
    let wide = test.engine.set_aside(c, 48 << 30, (0, 0, 0), false, 0).unwrap();
    let (fence, _) = test.engine.add_seen_fence(c, 0).unwrap();
    let all = |zero| vec![Clear { at: wide, bytes: 48 << 30, zero }; 2];
    assert_eq!(test.engine.change(c, context, (fence, 0, false), all(true)), bad);
    assert_eq!(test.engine.change(c, context, (fence, 0, false), all(false)), Ok(()));
    test.engine.unmap(c, wide, 48 << 30).unwrap();

    // Nor for a call that looks at the same pieces again and again
    let wide = test.engine.reserve(c, 8192 * PAGE, (0, 12 << 33, 13 << 33)).unwrap();
    for i in 0..2 {
        let at = wide + i * 4096 * PAGE;
        let many = Change::Map { at, bytes: 4096 * PAGE, allocation: z, offset: 0, size: PAGE, write: true, execute: false, protection: 0 };
        test.engine.change(c, context, (fence, 0, false), vec![many]).unwrap();
    }
    let same = |times| vec![Clear { at: wide, bytes: 8192 * PAGE, zero: false }; times];
    assert_eq!(test.engine.change(c, context, (fence, 0, false), same(33)), bad);
    assert_eq!(test.engine.change(c, context, (fence, 0, false), same(32)), Ok(()));
    test.engine.unmap(c, wide, 8192 * PAGE).unwrap();

    // A copy counts as many pieces as it copies, also if they came after it stood in line.
    let (fence, _) = test.engine.add_seen_fence(c, 0).unwrap();
    let at = test.engine.reserve(c, 4096 * PAGE, (0, 10 << 33, 11 << 33)).unwrap();
    let pieces = |allocation| Change::Map {
        at, bytes: 2048 * PAGE, allocation, offset: 0, size: PAGE, write: true, execute: false, protection: 0,
    };
    let copy = Copy { from: at, at: at + 2048 * PAGE, bytes: 2048 * PAGE };
    let now = (fence, 0, false);
    test.engine.change(c, context, now, vec![pieces(z)]).unwrap();
    assert_eq!(test.engine.change(c, context, now, vec![copy; 3]), bad);
    assert_eq!(test.engine.change(c, context, now, vec![copy; 2]), Ok(()));
    test.engine.change(c, context, now, vec![Clear { at, bytes: 4096 * PAGE, zero: false }]).unwrap();
    test.engine.change(c, context, (fence, 5, true), vec![pieces(z)]).unwrap();
    test.engine.change(c, context, (fence, 6, true), vec![copy; 3]).unwrap();
    test.engine.signal(fence, 5).unwrap();
    test.engine.poll();
    assert!(test.engine.lost(c) && test.engine.fence(fence) == Some(u64::MAX));
    test.engine.remove_program(c);
}
fn good_for(at: u64, allocation: u32) -> change::Change {
    change::Change::Map { at, bytes: PAGE, allocation, offset: 0, size: PAGE, write: true, execute: false, protection: 0 }
}

/// The card cannot show more memory to the processor. What may lie in an aperture moves
/// there with its content, and card and program go on with the same addresses.
fn no_window_left(test: &mut Test, id: u32, (card, to, physical): (u32, u64, u64)) {
    let both = test.create(id, 2, 3 | 1 << 16).unwrap();
    test.engine.want(id, both).unwrap();
    assert_eq!(test.engine.place(both).unwrap().segment, test.card());
    let from = test.engine.map(id, both, 0, 2 * PAGE, 0, true).unwrap();
    unsafe { (physical as *mut u64).write(0x99) };
    assert_eq!(test.draw(0, Line { kind: COPY, count: 1, a: to, b: from + PAGE, c: 0 }), Outcome::Done);
    let only = test.create(id, 2, 1).unwrap();
    unsafe { gpusim_no_window = 1 };
    assert!(test.engine.lock(id, only).is_err(), "that one cannot lie anywhere else");
    let job = test.begin(0, SLOW);
    test.engine.poll();
    let Ok(Seen::Pages(pages)) = test.engine.lock(id, both) else { panic!("it has to move") };
    unsafe { gpusim_no_window = 0 };
    let ended: Vec<_> = (0..4).flat_map(|_| test.engine.poll()).collect();
    assert_eq!(ended, [(job, Outcome::Done)], "work of before goes on");
    assert_eq!(test.engine.place(both).unwrap().segment, 1 - test.card());
    let word = pages[1] as *mut u64;
    assert_eq!(unsafe { word.read() }, 0x99, "its content came along");
    unsafe { word.write(0xaa) };
    assert_eq!(test.draw(0, Line { kind: COPY, count: 1, a: from + PAGE, b: to, c: 0 }), Outcome::Done);
    assert_eq!(unsafe { (physical as *const u64).read() }, 0xaa, "the card reads what the program wrote");
    test.engine.unlock(id, both).unwrap();
    assert!(test.engine.place(card).is_some());
    test.engine.remove_allocation(id, both).unwrap();
    test.engine.remove_allocation(id, only).unwrap();
    // The aperture is full, but only of what the program has given up.
    let both = test.create(id, 2, 3 | 1 << 16).unwrap();
    test.engine.want(id, both).unwrap();
    assert_eq!(test.engine.place(both).unwrap().segment, test.card());
    let mut others = Vec::new();
    loop {
        let other = test.create(id, 1, 2).unwrap();
        if test.engine.want(id, other).is_err() {
            test.engine.remove_allocation(id, other).unwrap();
            break;
        }
        others.push(other);
    }
    unsafe { gpusim_no_window = 1 };
    assert!(test.engine.lock(id, both).is_err(), "others still want all of it");
    assert_eq!(test.engine.place(both).unwrap().segment, test.card(), "it stays where it was");
    test.engine.retire(id, &others).unwrap();
    assert!(matches!(test.engine.lock(id, both), Ok(Seen::Pages(_))), "what was given up makes room");
    unsafe { gpusim_no_window = 0 };
    test.engine.unlock(id, both).unwrap();
    test.engine.remove_allocation(id, both).unwrap();
}

fn locked_memory(test: &mut Test) {
    let conflict = Err(Error::Memory(memory::Error::Conflict));
    let id = test.programs[0].id;
    let foreign = test.programs[1].id;
    let windows = || unsafe { gpusim_windows };
    let before = windows();
    // Only on the card: it is brought there and stays.
    let card = test.create(id, 3, 1).unwrap();
    let Ok(Seen::Card { physical, bytes }) = test.engine.lock(id, card) else { panic!() };
    if test.card() == 0 {
        assert_eq!((physical as *mut u32, bytes), (test.seen(card, 0), 3 * PAGE));
    } else {
        // Through a window that is there only while somebody looks, in whole pages of
        // the card. What is written there arrives.
        assert_eq!((bytes, windows()), (16 * PAGE, before + 1));
        unsafe { (physical as *mut u32).add(5000).write_volatile(0x4711) };
        assert_eq!(unsafe { test.seen(card, 0).add(5000).read_volatile() }, 0x4711);
        assert_eq!(test.engine.lock(id, card), Ok(Seen::Card { physical, bytes }), "the same place again");
        test.engine.unlock(id, card).unwrap();
    }
    assert!(test.engine.lock(foreign, card).is_err() && test.engine.unlock(foreign, card).is_err());
    assert_eq!(test.engine.remove_allocation(id, card), conflict);
    let place = test.engine.place(card);
    let mut others = Vec::new();
    loop {
        let other = test.create(id, 20, 1).unwrap();
        others.push(other);
        if test.engine.want(id, other).is_err() {
            break;
        }
    }
    assert_eq!(test.engine.place(card), place);
    others.into_iter().for_each(|o| test.engine.remove_allocation(id, o).unwrap());
    // With an aperture the pages stay the same wherever it is.
    let both = test.create(id, 2, 3).unwrap();
    let Ok(Seen::Pages(pages)) = test.engine.lock(id, both) else { panic!() };
    unsafe { (pages[1] as *mut [u64; 512]).write([0x77; 512]) };
    test.engine.want(id, both).unwrap();
    assert_eq!(test.engine.place(both).unwrap().segment, 1 - test.card());
    let (from, to) = (test.engine.map(id, both, 0, 2 * PAGE, 0, false).unwrap(), test.engine.map(id, card, 0, PAGE, 0, true).unwrap());
    let line = Line { kind: COPY, count: 1, a: from + PAGE, b: to, c: 0 };
    assert_eq!(test.draw(0, line), Outcome::Done);
    assert_eq!(unsafe { (physical as *const u64).read() }, 0x77);
    test.engine.unlock(id, both).unwrap();
    assert_eq!(test.engine.unlock(id, both), conflict);
    test.engine.remove_allocation(id, both).unwrap();
    // What the driver prefers comes first, and what was written before goes along.
    for (wish, segment) in [(1, test.card()), (2, 1 - test.card())] {
        let both = test.create(id, 2, 3 | wish << 16).unwrap();
        let Ok(Seen::Pages(pages)) = test.engine.lock(id, both) else { panic!() };
        unsafe { (pages[1] as *mut [u64; 512]).write([0x88 + u64::from(wish); 512]) };
        test.engine.unlock(id, both).unwrap();
        test.engine.want(id, both).unwrap();
        assert_eq!(test.engine.place(both).unwrap().segment, segment, "the preferred segment");
        let from = test.engine.map(id, both, 0, 2 * PAGE, 0, false).unwrap();
        assert_eq!(test.draw(0, Line { kind: COPY, count: 1, a: from + PAGE, b: to, c: 0 }), Outcome::Done);
        assert_eq!(unsafe { (physical as *const u64).read() }, 0x88 + u64::from(wish));
        // The processor reads what the card has written there.
        unsafe { (physical as *mut [u64; 512]).write([0x99; 512]) };
        let (from, into) = (to, test.engine.map(id, both, 0, 2 * PAGE, 0, true).unwrap());
        assert_eq!(test.draw(0, Line { kind: COPY, count: 1, a: from, b: into, c: 0 }), Outcome::Done);
        let first = match test.engine.lock(id, both).unwrap() {
            Seen::Card { physical, .. } => physical,
            Seen::Pages(pages) => pages[0],
        };
        assert_eq!(unsafe { (first as *const u64).read() }, 0x99);
        test.engine.unlock(id, both).unwrap();
        test.engine.remove_allocation(id, both).unwrap();
    }
    // No room on the card: it goes into the other segment, and nothing is refused.
    let mut others = Vec::new();
    loop {
        let other = test.create(id, 20, 1).unwrap();
        others.push(other);
        if test.engine.want(id, other).is_err() {
            break;
        }
    }
    let both = test.create(id, 20, 3 | 1 << 16).unwrap();
    test.engine.want(id, both).unwrap();
    assert_eq!(test.engine.place(both).unwrap().segment, 1 - test.card(), "the card is full");
    test.engine.remove_allocation(id, both).unwrap();
    others.into_iter().for_each(|o| test.engine.remove_allocation(id, o).unwrap());
    if test.card() == 1 {
        no_window_left(test, id, (card, to, physical));
    }

    // After a reset the program still looks there, so nobody else may get it.
    let hang = Line { kind: HANG, ..Default::default() };
    let (fence, _) = test.engine.add_seen_fence(id, 1).unwrap();
    let value = test.engine.fence_page(id, fence).unwrap() as *const u64;
    let heard = Arc::new(Heard::default());
    test.engine.add_event(id, heard.clone()).unwrap();
    assert_eq!(test.draw(1, hang), Outcome::Lost);
    CLOCK.set(CLOCK.get() + 60_000);
    assert_eq!(heard.0.load(Ordering::Relaxed), 1);
    assert_eq!(unsafe { value.read_volatile() }, u64::MAX, "who waits has to wake up");
    let new = test.engine.add_program().unwrap();
    let mut taken = Vec::new();
    loop {
        let other = test.create(new, 3, 1).unwrap();
        if test.engine.want(new, other).is_err() {
            break;
        }
        taken.push(test.engine.place(other).unwrap().offset);
    }
    let old = place.unwrap().offset;
    assert!(taken.len() > if test.card() == 0 { 100 } else { 20 } && taken.iter().all(|t| !(old..old + bytes).contains(t)), "it sees memory of others");
    test.engine.unlock(id, card).unwrap();
    let other = test.create(new, 3, 1).unwrap();
    test.engine.want(new, other).unwrap();
    let at = test.engine.place(other).unwrap().offset;
    assert!(at < old + bytes && old < at + bytes, "its room is free now");
    test.engine.remove_program(new);
    for program in std::mem::take(&mut test.programs) {
        test.engine.remove_program(program.id);
    }
    test.all.clear();
    (0..2).for_each(|_| test.add_program());
}

/// Memory of one program changes while another one, or itself, works for long.
/// Private data gets to the driver with its own names, and only with those of
/// the program that sends it.
fn private_data(test: &mut Test) {
    let [one, two] = [0, 1].map(|i| (test.programs[i].id, test.programs[i].context));
    let sent: Vec<u8> = (0..37).collect();
    let mut escape = |program, device, context, flags| {
        let mut data = sent.clone();
        let result = test.engine.escape(program, device, context, flags, &mut data);
        let changed = data[0];
        assert!(data.iter().zip(&sent).all(|(a, b)| a ^ b == changed));
        result.map(|_| changed)
    };
    assert_eq!(escape(Some(one.0), true, Some(one.1), 1), Ok(0xff));
    assert_eq!(escape(Some(one.0), true, None, 0), Ok(0x0f));
    assert_eq!(escape(Some(one.0), false, None, 8), Ok(0xf0));
    assert_eq!(escape(None, false, None, 0), Ok(0xf0));
    let refused = Err(Error::Memory(memory::Error::Invalid));
    assert_eq!(escape(Some(one.0), true, Some(two.1), 0), refused);
    assert_eq!(escape(None, true, None, 0), refused);
    assert_eq!(escape(None, false, Some(one.1), 0), refused);
    for flags in [2, 4, 0x20, 1 << 31] {
        assert_eq!(escape(Some(one.0), true, None, flags), refused);
    }
}

fn long_work_makes_room(test: &mut Test) {
    for other in [1, 0] {
        let job = test.begin(0, SLOW);
        assert_eq!(test.engine.poll(), []);
        let start = CLOCK.get();
        let id = test.programs[other].id;
        let new = test.create(id, 20, 1).unwrap();
        test.engine.want(id, new).unwrap();
        let at = test.engine.map(id, new, 0, 20 * PAGE, 0, true).unwrap();
        test.engine.unmap(id, at, 20 * PAGE).unwrap();
        test.engine.remove_allocation(id, new).unwrap();
        assert!(CLOCK.get() - start < schedule::PATIENCE_MS, "waited too long");
        if test.card() == 1 && other == 1 {
            // Memory moves on a node of its own there, so nobody had to stop it.
            assert_eq!(test.engine.poll(), []);
            CLOCK.set(CLOCK.get() + schedule::PATIENCE_MS);
        }
        let ended: Vec<_> = (0..3).flat_map(|_| test.engine.poll()).collect();
        assert_eq!(ended, [(job, Outcome::Done)], "it went on, and nobody was lost");
    }
    // Nobody waits for it, so it is stopped only when its time is over.
    let job = test.begin(1, SLOW);
    CLOCK.set(CLOCK.get() + schedule::PATIENCE_MS);
    let ended: Vec<_> = (0..3).flat_map(|_| test.engine.poll()).collect();
    assert_eq!(ended, [(job, Outcome::Done)]);
}

fn a_dead_card_keeps_its_memory(mut test: Test) {
    let id = test.programs[1].id;
    // The driver says that it can show pages of a program only in an aperture.
    let lent = Rc::new(Page([3; 4096]));
    struct Lent(#[allow(dead_code)] Rc<Page>);
    impl Keeper for Lent {
        fn shorten(&mut self, _: usize) {}
    }
    let wish = Wish { private: [PAGE, 2].iter().flat_map(|w| w.to_le_bytes()).collect(), common: Vec::new() };
    let foreign = Foreign { pages: vec![lent.0.as_ptr() as u64], keeper: Box::new(Lent(lent.clone())) };
    let (shown, _) = test.engine.add_foreign(id, wish, true, foreign).unwrap();
    test.engine.want(id, shown).unwrap();
    test.begin(0, BROKEN);
    let freed = FREED.load(Ordering::Relaxed);
    let own = test.programs[1].commands.0;
    test.engine.release(id, own).unwrap();
    if test.card() == 1 {
        // The node that moves memory still works, so only who waits for the other finds out.
        assert_eq!(test.engine.unmap(test.programs[0].id, test.programs[0].commands.1, PAGE), Err(Error::Off));
    }
    assert_eq!(test.engine.unmap(id, test.programs[1].commands.1, PAGE), Err(Error::Off));
    assert!(test.engine.off() && test.engine.add_program() == Err(Error::Off));
    for program in std::mem::take(&mut test.programs) {
        test.engine.remove_program(program.id);
    }
    let large = test.card() == 1;
    test.engine.stop();
    assert_eq!(FREED.load(Ordering::Relaxed), freed, "the card may still write there");
    assert_eq!(Rc::strong_count(&lent), 2, "nor does a page of a program get to others");
    // Nor is its driver asked to close the window with the page tables.
    assert_eq!((MAPPED.get(), unsafe { gpusim_windows } != 0), (0, large));
}

fn fences_and_foreign_numbers(test: &mut Test) {
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let theirs = test.programs[1].commands.0;
    let bad = Err(Error::Memory(memory::Error::Invalid));
    assert_eq!(test.engine.want(a, theirs), bad);
    assert_eq!(test.engine.remove_allocation(a, theirs), bad);
    assert_eq!(test.engine.map(a, theirs, 0, PAGE, 0, true).map(|_| ()), bad);
    let context = test.programs[1].context;
    assert_eq!(test.engine.submit(a, context, PAGE, 32, Vec::new()).map(|_| ()), bad);
    // Work behind a fence starts only when somebody raises it.
    let fence = test.engine.add_fence(0).unwrap();
    test.engine.push(b, context, Item::Wait { fence, value: 3 }).unwrap();
    let (allocation, address) = test.programs[1].commands;
    unsafe { (test.seen(allocation, 0) as *mut Line).write(Line { kind: FILL, ..Default::default() }) };
    let job = test.engine.submit(b, context, address, 32, Vec::new()).unwrap();
    test.engine.push(b, context, Item::Signal { fence, value: 4 }).unwrap();
    assert_eq!(test.engine.poll(), []);
    test.engine.signal(fence, 3).unwrap();
    assert_eq!(test.engine.poll(), []);
    assert_eq!(test.engine.poll(), [(job, Outcome::Done)]);
    assert_eq!(test.engine.fence(fence), Some(4));
    // Back, in the page as well, and up again from there
    let (fence, _) = test.engine.add_seen_fence(b, 4).unwrap();
    let value = test.engine.fence_page(b, fence).unwrap() as *mut u64;
    let page = |_: &Test, i: usize| unsafe { value.add(i).read_volatile() };
    let history = || unsafe { engine::history::History::of(value as u64) };
    let back = |value| Item::SignalAs { fence, value, early: false, back: true };
    test.engine.push(b, context, back(2)).unwrap();
    test.engine.poll();
    assert_eq!((test.engine.fence(fence), [0, 1, 2].map(|i| page(test, i))), (Some(2), [2, 0, 0]));
    assert_eq!((history().had(0, 4), history().had(0, 5), history().had(1, 1)), (true, false, false));
    test.engine.signal(fence, 3).unwrap();
    test.engine.poll();
    assert_eq!((test.engine.fence(fence), page(test, 0)), (Some(3), 3));
    test.engine.set_fence(fence, 1).unwrap();
    assert_eq!((test.engine.fence(fence), page(test, 0)), (Some(1), 1));
    // 4, then 3: the thread may have looked at neither.
    assert_eq!((history().had(0, 4), history().had(1, 4), history().had(1, 3)), (true, false, true));
    // What the card has written until then was reached before it goes back.
    unsafe { value.write_volatile(9) };
    test.engine.push(b, context, back(0)).unwrap();
    test.engine.poll();
    assert_eq!((test.engine.fence(fence), page(test, 0), history().had(2, 9)), (Some(0), 0, true));
    // The card is gone at the same moment.
    test.engine.push(b, context, back(0)).unwrap();
    test.engine.signal(fence, u64::MAX).unwrap();
    test.engine.poll();
    assert_eq!((test.engine.fence(fence), page(test, 0)), (Some(u64::MAX), u64::MAX));
    test.engine.remove_fence(fence);
}

/// Work behind a mutex, a semaphore and an older fence, and what stays when its program ends
fn objects_of_programs(test: &mut Test) {
    use objects::Object;
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let context = test.programs[1].context;
    let mutex = test.engine.add_object(b, Object::Mutex { owned: true }).unwrap();
    let semaphore = test.engine.add_object(b, Object::Semaphore { most: 2, free: 1 }).unwrap();
    let fence = test.engine.add_object(b, Object::Fence { value: 6 }).unwrap();
    assert!(test.engine.add_object(b, Object::Semaphore { most: 1, free: 2 }).is_err());
    let all = [Item::Take { gate: semaphore }, Item::Wait { fence, value: 6 }, Item::Take { gate: mutex }];
    test.engine.push_all(b, context, &all).unwrap();
    assert!(test.engine.push_all(a, context, &all).is_err(), "the context of another program");
    let (allocation, address) = test.programs[1].commands;
    unsafe { (test.seen(allocation, 0) as *mut Line).write(Line { kind: FILL, ..Default::default() }) };
    let job = test.engine.submit(b, context, address, 32, Vec::new()).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.poll(), []);
    // Another context of the program gives the mutex back.
    let other = test.engine.add_context(b, 0, &[]).unwrap();
    test.engine.push_all(b, other, &[Item::Give { gate: mutex }]).unwrap();
    test.engine.poll();
    assert_eq!(test.engine.poll(), [(job, Outcome::Done)]);
    test.engine.remove_context(b, other);
    test.engine.remove_object(semaphore);
    assert!(test.engine.push_all(b, context, &all).is_err());
}

/// How often an event was set
#[derive(Default)]
struct Heard(AtomicUsize);
impl Sound for Heard {
    fn ring(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}
#[test]
fn an_event_is_in_the_books_once() {
    let (mut all, cards) = (sounds::Sounds::new(), [[1, 0], [2, 0]]);
    let heard = [0; 2].map(|_| Arc::new(Heard::default()));
    let dynamic = heard.clone().map(|h| h as Arc<dyn Sound>);
    for _ in 0..100_000 {
        all.add(cards[0], &dynamic[0]);
    }
    all.add(cards[0], &dynamic[1]);
    all.add(cards[1], &dynamic[0]);
    assert_eq!(all.len(), 3);
    // Those that have gone do not fill it either.
    for _ in 0..1000 {
        let sound: Arc<dyn Sound> = Arc::new(Heard::default());
        all.add(cards[0], &sound);
    }
    assert!((3..=17).contains(&all.len()), "{}", all.len());
    let all_of = |all: &mut sounds::Sounds, card| all.take(card).into_iter().map(|s| s.ring()).count();
    assert_eq!((all_of(&mut all, cards[0]), all_of(&mut all, cards[0])), (2, 0));
    assert_eq!(heard.each_ref().map(|h| h.0.load(Ordering::Relaxed)), [1, 1]);
    assert_eq!((all_of(&mut all, cards[1]), all.len()), (1, 0));
}
fn events_of_programs(test: &mut Test) {
    use objects::Object;
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let (stays, once) = (Arc::new(Heard::default()), Arc::new(Heard::default()));
    let heard = || (stays.0.load(Ordering::Relaxed), once.0.load(Ordering::Relaxed));
    let contexts = [0, 1].map(|_| test.engine.add_context(b, 0, &[]).unwrap());
    let gate = test.engine.add_object(b, Object::Semaphore { most: 1, free: 0 }).unwrap();
    let bell = test.engine.add_event(b, stays.clone()).unwrap();
    let ring = Item::Ring { bell };
    // Only the program that has it, and only its own contexts
    let theirs = test.programs[0].context;
    assert!(test.engine.push_all(a, theirs, &[ring]).is_err());
    assert!(test.engine.push_all(b, contexts[0], &[Item::Ring { bell: gate }]).is_err());
    assert!(test.engine.tell(b, &[contexts[0], theirs], once.clone()).is_err());
    assert!(test.engine.tell(b, &[theirs], once.clone()).is_err());
    assert_eq!(Arc::strong_count(&once), 1);
    test.engine.push_all(b, contexts[0], &[Item::Take { gate }, ring]).unwrap();
    test.engine.tell(b, &contexts, once.clone()).unwrap();
    test.engine.poll();
    assert_eq!(heard(), (0, 0));
    test.engine.push_all(b, contexts[1], &[Item::Give { gate }]).unwrap();
    test.engine.poll();
    assert_eq!((heard(), Arc::strong_count(&once)), ((1, 1), 1));
    // A context that ends is never there, and lets go of the event.
    test.engine.push_all(b, contexts[0], &[Item::Take { gate }, ring]).unwrap();
    test.engine.tell(b, &contexts, once.clone()).unwrap();
    test.engine.remove_context(b, contexts[0]);
    test.engine.poll();
    assert_eq!((heard(), Arc::strong_count(&once)), ((1, 1), 1));
    test.engine.push_all(b, contexts[1], &[ring]).unwrap();
    test.engine.poll();
    assert_eq!(heard(), (2, 1));
    // Nothing comes of an object that has gone, and the limit holds.
    test.engine.push_all(b, contexts[1], &[Item::Take { gate }, ring]).unwrap();
    test.engine.remove_object(bell);
    assert_eq!(Arc::strong_count(&stays), 1);
    // The limit is for the program, not only for one context.
    let more = test.engine.add_context(b, 0, &[]).unwrap();
    test.engine.push_all(b, more, &[Item::Take { gate }]).unwrap();
    let mut all = 0;
    let why = loop {
        match test.engine.tell(b, &[[contexts[1], more][all % 2]], once.clone()) {
            Ok(()) => all += 1,
            Err(why) => break why,
        }
    };
    assert!((3000..=4096).contains(&all) && why == Error::Schedule(schedule::Error::Full), "{all} {why:?}");
    test.engine.remove_context(b, more);
    test.engine.remove_context(b, contexts[1]);
    test.engine.remove_object(gate);
    test.engine.poll();
    assert_eq!((heard(), Arc::strong_count(&once)), ((2, 1), 1));
}
/// Events that are set when fences get there, without a thread that waits
fn events_of_fences(test: &mut Test) {
    let (a, b) = (test.programs[0].id, test.programs[1].id);
    let heard = Arc::new(Heard::default());
    let times = || heard.0.load(Ordering::Relaxed);
    let [x, y] = [0, 1].map(|_| test.engine.add_seen_fence(b, 0).unwrap().0);
    // All of them, or one
    test.engine.watch(b, vec![(x, 1), (y, 1)], false, heard.clone()).unwrap();
    test.engine.watch(b, vec![(x, 1), (y, 2)], true, heard.clone()).unwrap();
    assert_eq!(times(), 0);
    test.engine.signal(x, 1).unwrap();
    assert_eq!(times(), 1);
    test.engine.signal(y, 1).unwrap();
    assert_eq!((times(), Arc::strong_count(&heard)), (2, 1));
    // It is there already, so the event is set at once.
    test.engine.watch(b, vec![(x, 1)], false, heard.clone()).unwrap();
    test.engine.watch(b, vec![(x, 9), (y, 1)], true, heard.clone()).unwrap();
    assert_eq!((times(), Arc::strong_count(&heard)), (4, 1));
    // Both had their value, but never at the same time.
    test.engine.watch(b, vec![(x, 5), (y, 5)], false, heard.clone()).unwrap();
    test.engine.signal(x, 5).unwrap();
    test.engine.set_fence(x, 2).unwrap();
    assert_eq!(times(), 4);
    test.engine.signal(y, 5).unwrap();
    assert_eq!(times(), 5);
    // The card writes the value itself.
    test.engine.watch(b, vec![(x, 7)], false, heard.clone()).unwrap();
    unsafe { (test.engine.fence_page(b, x).unwrap() as *mut u64).write_volatile(7) };
    test.engine.poll();
    assert_eq!(times(), 6);
    // A fence or a program that goes wakes whoever waits.
    test.engine.watch(b, vec![(x, 100), (y, 100)], false, heard.clone()).unwrap();
    test.engine.remove_fence(x);
    assert_eq!((times(), Arc::strong_count(&heard)), (7, 1));
    assert!(test.engine.watch(b, vec![(x, 1)], false, heard.clone()).is_err());
    assert!(test.engine.watch(b, vec![], false, heard.clone()).is_err());
    let other = test.engine.add_seen_fence(a, 0).unwrap().0;
    let c = test.engine.add_program().unwrap();
    test.engine.watch(c, vec![(other, 1)], false, heard.clone()).unwrap();
    test.engine.remove_program(c);
    assert_eq!((times(), Arc::strong_count(&heard)), (8, 1));
    test.engine.remove_fence(other);
    // There is a limit for the program.
    let all = (0..5000).take_while(|_| test.engine.watch(b, vec![(y, 100)], false, heard.clone()).is_ok()).count();
    assert_eq!(all, 4096);
    test.engine.remove_fence(y);
    assert_eq!((times(), Arc::strong_count(&heard)), (8 + 4096, 1));
}

#[test]
fn cards_that_make_no_sense_are_refused() {
    let good = |q: &Query, change: &dyn Fn(u32, &mut [u32])| {
        let words = |bytes: u32| bytes as usize / 4;
        let out = unsafe { std::slice::from_raw_parts_mut(q.output as *mut u32, words(q.output_bytes)) };
        match q.kind {
            query::GPU_MMU_CAPS => out[..5].copy_from_slice(&[0, 2, 39, 0, 3]),
            query::PAGE_TABLE_LEVEL => out.copy_from_slice(&[9, 1, 1, 4096, 4096]),
            query::PHYSICAL_ADAPTER => out[0] = 2,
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
    // Protected video at the end stays free, and has to lie on the card.
    let protected = |start: u64, bytes: u64| {
        setup::discover(|q| {
            let status = good(q, &|_, _| ());
            if q.kind == query::SEGMENTS {
                let list = unsafe { (*(q.output as *mut Segments)).list as *mut memory::abi::Segment };
                if !list.is_null() {
                    unsafe { ((*list).protected_start, (*list).protected_size) = (start, bytes) };
                }
            }
            status
        })
    };
    let card = protected(0xc_0000, 0x4_0000).unwrap();
    let mut memory = card.memory();
    assert!(memory.create(0xc_0000, PAGE, &[0]).and_then(|id| memory.want(id)).is_ok());
    assert!(memory.create(PAGE, PAGE, &[0]).and_then(|id| memory.want(id)).is_err());
    assert!(protected(0xc_0000, 0x5_0000).is_err() && protected(u64::MAX - 4095, 8192).is_err() && protected(12, 4096).is_err());
    assert!(with(&|_, _| ()));
    let set = |kind: u32, at: usize, value: u32| {
        with(&move |k, out: &mut [u32]| if k == kind { out[at] = value })
    };
    assert!(!set(query::GPU_MMU_CAPS, 4, 0) && !set(query::GPU_MMU_CAPS, 4, 99), "levels");
    assert!(!set(query::GPU_MMU_CAPS, 2, 48), "the widths do not add up");
    assert!(set(query::GPU_MMU_CAPS, 1, 1) && !set(query::GPU_MMU_CAPS, 1, 3), "tables through addresses of the card");
    assert!(!set(query::PAGE_TABLE_LEVEL, 1, 7) && !set(query::PAGE_TABLE_LEVEL, 1, 0), "no such segment");
    // Tables of programs where the processor sees nothing, and those of the system elsewhere
    let apart = |mode: u32, other: u32, seen: u32| {
        let card = setup::discover(|q| good(q, &|k, out: &mut [u32]| match k {
            query::SEGMENTS => {
                let s = unsafe { &mut *(out.as_mut_ptr() as *mut Segments) };
                s.count = 2;
                if s.list != 0 {
                    let list = s.list as *mut memory::abi::Segment;
                    unsafe { ((*list).size, (*list.add(1)).size, (*list.add(1)).flags, (*list.add(1)).cpu) = (1 << 20, 1 << 20, seen, 1 << 30) };
                }
            }
            query::GPU_MMU_CAPS => out[1] = mode,
            query::PAGE_TABLE_LEVEL => out[2] = other,
            _ => {}
        }));
        card.and_then(|c| c.tables_apart())
    };
    assert_eq!((apart(1, 2, 4), apart(2, 2, 4)), (Ok(Some(1)), Ok(Some(1))));
    let bad = Err(memory::Error::Invalid);
    assert_eq!((apart(0, 2, 4), apart(1, 2, 0), apart(1, 1, 4), apart(1, 0, 4), apart(1, 9, 4)), (bad, bad, bad, bad, bad));
    let aperture = |mode: u32, bytes: u32| {
        with(&move |k, out: &mut [u32]| match k {
            query::SEGMENTS if out[2] != 0 || out[3] != 0 => unsafe {
                (*((*(out.as_ptr() as *const Segments)).list as *mut memory::abi::Segment)).flags = 1
            },
            query::GPU_MMU_CAPS => out[1] = mode,
            query::PAGE_TABLE_LEVEL => out[3] = bytes,
            _ => {}
        })
    };
    assert!(aperture(0, 4096), "tables in memory of the computer");
    assert!(!aperture(2, 4096) && !aperture(1, 4096) && !aperture(0, 8192), "which only the processor writes, page by page");
    assert!(!set(query::PAGE_TABLE_LEVEL, 3, 100) && !set(query::PAGE_TABLE_LEVEL, 4, 3));
    assert!(!set(query::SEGMENTS, 0, 0) && !set(query::SEGMENTS, 0, u32::MAX), "segments");
    assert!(!set(query::SEGMENTS, 4, 9), "paging buffers in a segment that is not there");
    assert!(!set(query::SEGMENTS, 8, 1 << 20), "a stride beyond the list");
    assert!(!set(query::PHYSICAL_ADAPTER, 0, 0) && !set(query::PHYSICAL_ADAPTER, 0, 2 | 2 << 16), "nodes");
    assert!(setup::discover(|_| 0xc000_00bb).is_err());
}
