// SPDX-License-Identifier: MIT
//! What the system gives to the engine of a card with 3D.
use super::super::{
    context,
    memory::{physical, Run},
    objects, system, trace,
    wdf::call,
};
use super::{
    abi_full::Place,
    adapter::Adapter,
    engine::{Engine, Ground, Outcome, Pages},
    port::Table,
    memory::abi::Query,
    schedule::abi::{Notice, SubmitVirtual},
    report, reports::Waiting, setup, survey, tablelog, trial,
};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::vec::Vec;
use core::{
    cell::{RefCell, RefMut},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64, Ordering},
};

/// How much memory moves in one piece. What a driver asks for itself and fills at
/// once may be twice as long.
const COPY: u64 = 16 << 20;
/// More reports than this never wait: every one ends work that was handed over.
const WAITING: usize = 256;
const UNSUPPORTED: u32 = 0xc000_00bb;
/// STATUS_GRAPHICS_INSUFFICIENT_DMA_BUFFER and STATUS_GRAPHICS_ALLOCATION_BUSY: the
/// engine goes on after these.
const USUAL: [u32; 2] = [0xc01e_0001, 0xc01e_0102];
/// So many refusals of drivers are written down. Programs can cause them, too.
const TOLD: u32 = 64;
static REFUSED: AtomicU32 = AtomicU32::new(0);

/// Reports of the driver, from its interrupt to the control thread
pub(super) struct Reports(Spinlock<Waiting<Notice>>, pub(super) Clock);

/// The clock of the monitor: how often a picture began, and the number of the last one
#[derive(Default)]
pub(super) struct Clock {
    beats: AtomicU32,
    shown: AtomicU64,
}
impl Clock {
    pub(super) fn beats(&self) -> u32 {
        self.beats.load(Ordering::Acquire)
    }
    pub(super) fn shown(&self) -> u64 {
        self.shown.load(Ordering::Acquire)
    }
    /// `data` as in DXGKARGCB_NOTIFY_INTERRUPT_DATA. Runs at the level of interrupts.
    unsafe fn beat(&self, data: *const u8) {
        let word = |at: usize| data.add(at).cast::<u32>().read_unaligned();
        // DXGK_INTERRUPT_CRTC_VSYNC, and the three with planes
        if !matches!(word(0), 3 | 7 | 10 | 18) {
            return;
        }
        // Only the second kind with planes has numbers: a list of DXGK_MULTIPLANE_OVERLAY_VSYNC_INFO2
        let list = data.add(24).cast::<u64>().read_unaligned();
        let count = if word(0) == 10 && list >> 47 == 0x1ffff { word(16).min(8) as usize } else { 0 };
        for i in 0..count {
            let plane = (list as *const u8).add(i * 24);
            if plane.cast::<u32>().read_unaligned() == 0 {
                self.shown.store(plane.add(8).cast::<u64>().read_unaligned(), Ordering::Release);
            }
        }
        self.beats.fetch_add(1, Ordering::AcqRel);
    }
}

impl Reports {
    pub(super) fn new() -> Self {
        Self(Spinlock::new(Waiting::new(WAITING)), Clock::default())
    }
    /// Takes no memory, because it runs at the level of interrupts.
    pub(super) unsafe fn add(&self, data: *const u8) {
        tell(data);
        self.1.beat(data);
        let mut raw = [0; Notice::BYTES];
        raw.as_mut_ptr().copy_from_nonoverlapping(data, Notice::BYTES);
        if let Some(notice) = Notice::read(&raw) {
            self.0.lock().add(notice);
        }
    }
    fn want(&self, on: bool) {
        self.0.lock().want(on);
    }
    /// Something waits to be taken.
    pub(super) fn any(&self) -> bool {
        self.0.lock().any()
    }
    fn take(&self) -> Option<Notice> {
        let (notice, lost) = self.0.lock().take();
        if lost != 0 {
            // The card seems to hang now, and will be reset.
            crate::serial_println!("NT display: {} reports of the driver were lost", lost);
        }
        notice
    }
}

/// Writes down what the driver reports. Finished work and shown pictures come all the
/// time, so they do it only in a trace, the first of them all and later once a second.
unsafe fn tell(data: *const u8) {
    static FAULTS: AtomicU32 = AtomicU32::new(0);
    static SECOND: AtomicU32 = AtomicU32::new(0);
    static FIRST: AtomicU32 = AtomicU32::new(0);
    let kind = data.cast::<u32>().read_unaligned();
    let second = (pit::elapsed_100ns() / 10_000_000) as u32 + 1;
    // 2 is an answer to the engine, 4, 9, 12 and 16 are faults.
    let told = match kind {
        4 | 9 | 12 | 16 => FAULTS.fetch_add(1, Ordering::Relaxed) < TOLD,
        _ => {
            let new = SECOND.swap(second, Ordering::Relaxed) != second;
            trace::on() && (new || FIRST.fetch_add(1, Ordering::Relaxed) < 60)
        }
    };
    if told {
        // Up to the process of a page fault, the longest part that says something here
        let word = |i: usize| data.cast::<u32>().add(i).read_unaligned();
        let words: [u32; 16] = core::array::from_fn(|i| word(i + 2));
        crate::serial_println!("NT display: card reports {}, {:x?}", kind, words);
    }
}

/// The first words that the driver has left for itself with a piece of work
fn told_private(submit: &SubmitVirtual) {
    const MOST: usize = 24;
    let count = if submit.private == 0 { 0 } else { submit.private_bytes as usize / 8 };
    let used = (0..count)
        .map(|i| (i * 8, unsafe { (submit.private as *const u64).add(i).read_unaligned() }))
        .filter(|(_, word)| *word != 0);
    let words: alloc::vec::Vec<_> = used.clone().take(MOST).collect();
    crate::serial_println!("NT display: private data has {} words: {:x?}", used.count(), words);
}

#[derive(Clone, Copy)]
pub(super) struct Kernel(&'static Adapter);

impl Pages for Run {
    fn address(&self) -> u64 {
        self.ptr as u64
    }
    fn physical(&self) -> u64 {
        Run::physical(self)
    }
}

/// The call that the driver is in, as its place in the table and one, and its argument
static NOW: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// For the log when the driver ends with an exception
pub(in super::super) fn tell_call() {
    let (call, at) = (NOW[0].load(Ordering::Relaxed), NOW[1].load(Ordering::Relaxed));
    if call == 0 {
        return;
    }
    crate::serial_println!("NT display: the engine was in call {} of the driver", call - 1);
    if call - 1 == Place::SubmitCommandVirtual as u64 && super::super::memory::look(at).is_some() {
        // SAFETY: the thread is still in this call, so its argument is there.
        crate::serial_println!("NT display: {:x?}", unsafe { &*(at as *const SubmitVirtual) });
    }
}

/// How often the control thread waited for its card, for how many microseconds, how often
/// for half a tick or more, and how many of the microseconds it stood at the gate after that
#[cfg(feature = "display-real-card-test")]
static RESTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

impl Ground for Kernel {
    type Pages = Run;
    fn virtual_lists(&self) -> bool {
        self.0.vendor() == super::adapter::AMD
    }
    /// AMD's driver copies pictures with the part for copies as well. That needs no
    /// program on the card, and the model of the card can do it. NVIDIA's draws right as it is.
    fn picture_node(&self, adapter: u64, nodes: u32) -> u32 {
        const COPIES: u32 = 6; // DXGK_ENGINE_TYPE_COPY
        let Table::Full(all) = &self.0.table else { return 0 };
        let Some(ask) = all.get(Place::GetNodeMetadata).filter(|_| self.virtual_lists()) else { return 0 };
        context::share();
        let copies = |node: &u32| {
            let mut told = [0u64; 32]; // DXGKARG_GETNODEMETADATA and room for more
            unsafe { call!(ask, adapter, *node, told.as_mut_ptr() as u64) as u32 == 0 && told[0] as u32 == COPIES }
        };
        (0..nodes.min(64)).find(copies).unwrap_or(0)
    }
    fn call(&self, function: Place, handle: u64, argument: u64) -> u32 {
        let Table::Full(all) = &self.0.table else { return UNSUPPORTED };
        // Setting up a card takes seconds of our own work, and interrupts of it come in
        // between. The engine belongs to this thread and waits for the card like this too.
        context::share();
        // The table was checked when the driver registered.
        // Tables of a program take thousands of these calls.
        static PAGING: AtomicU32 = AtomicU32::new(0);
        let shown = !matches!(function, Place::BuildPagingBuffer) || PAGING.fetch_add(1, Ordering::Relaxed) < 160;
        // As Windows does it, right before the card is reset.
        if trace::on() && matches!(function, Place::ResetFromTimeout) {
            report::write(self, handle);
        }
        if shown {
            trace::entering(&function, handle, argument);
            if trace::on() && matches!(function, Place::SubmitCommandVirtual) {
                let submit = unsafe { &*(argument as *const SubmitVirtual) };
                crate::serial_println!("NT display: {:x?}", submit);
                told_private(submit);
            }
        }
        if trace::on() {
            unsafe { tablelog::memory(&function, argument, "before") };
        }
        let table = if trace::on() { unsafe { tablelog::before(&function, argument) } } else { None };
        let reset = matches!(function, Place::ResetFromTimeout | Place::RestartFromTimeout);
        if reset {
            self.0.reset_since.store(crate::arch::x86::pit::get_ticks().max(1), Ordering::Relaxed);
        }
        unsafe { super::timeline::called(&function, argument) };
        NOW[1].store(argument, Ordering::Relaxed);
        NOW[0].store(function as u64 + 1, Ordering::Relaxed);
        let status = all.get(function).map_or(UNSUPPORTED, |run| unsafe { call!(run, handle, argument) as u32 });
        NOW[0].store(0, Ordering::Relaxed);
        if reset {
            self.0.reset_since.store(0, Ordering::Relaxed);
        }
        if trace::on() {
            unsafe { tablelog::after(&function, argument, table) };
            unsafe { tablelog::memory(&function, argument, "after") };
        }
        if shown {
            trace::left(&function, status);
        }
        if trace::on() && status == 0 && matches!(function, Place::QueryAdapterInfo) {
            let q = unsafe { &*(argument as *const super::memory::abi::Query) };
            let words = (q.output_bytes as usize / 4).min(128);
            let said = unsafe { core::slice::from_raw_parts(q.output as *const u32, if q.output == 0 { 0 } else { words }) };
            crate::serial_println!("NT display: answer {} of the driver: {:x?}", q.kind, said);
            if q.kind == super::memory::abi::query::SEGMENTS {
                let s = unsafe { &*(q.output as *const super::memory::abi::Segments) };
                for i in 0..if s.list == 0 { 0 } else { u64::from(s.count.min(32)) } {
                    let one = unsafe { &*((s.list + i * s.stride) as *const super::memory::abi::Segment) };
                    crate::serial_println!("NT display: {:x?}", one);
                }
            }
        }
        // This one returns nothing, so whatever is there means nothing.
        let says = !matches!(function, Place::SetRootPageTable);
        if says && status as i32 != 0 && !USUAL.contains(&status) && REFUSED.fetch_add(1, Ordering::Relaxed) < TOLD {
            crate::serial_println!("NT display: {:?} was refused with {:#x}", function, status);
        }
        status
    }
    fn pages(&self, bytes: u64) -> Option<Run> {
        Run::new(bytes as usize)
    }
    fn map(&self, address: u64, bytes: u64) -> Option<u64> {
        if self.0.has(address, bytes) {
            return Some(objects::map_io(address, bytes as usize, 0)).filter(|a| *a != 0);
        }
        // Of the computer's memory only what drivers got from the system. Memory
        // that the firmware keeps for a card is not handled yet.
        system::given(address, bytes)
    }
    fn unmap(&self, address: u64, bytes: u64) {
        if !system::given_back(address) {
            objects::unmap_io(address, bytes as usize);
        }
    }
    fn hold(&self, physical: u64, bytes: u64) -> bool {
        self.0.has(physical, bytes) || system::given(physical, bytes).is_some()
    }
    fn let_go(&self, physical: u64, bytes: u64) {
        if !self.0.has(physical, bytes) {
            system::given_back_at(physical);
        }
    }
    fn notice(&self) -> Option<Notice> {
        self.0.reports.take().inspect(super::timeline::told)
    }
    fn lend(&self, engine: *mut ()) -> *mut () {
        self.0.engine.lent.swap(engine, Ordering::AcqRel)
    }
    fn rest(&self) {
        // The next report of the card ends it. Each small piece of work for the tables would
        // otherwise cost a whole tick.
        #[cfg(feature = "display-real-card-test")]
        let begun = pit::elapsed_100ns();
        let _woken = context::outside(|| {
            self.0.idle.sleep(|| self.0.reports.any());
            pit::elapsed_100ns()
        });
        #[cfg(feature = "display-real-card-test")]
        {
            let now = pit::elapsed_100ns();
            let (us, gate) = (now.saturating_sub(begun) / 10, now.saturating_sub(_woken) / 10);
            RESTS.iter().zip([1, us, u64::from(us >= 500), gate]).for_each(|(sum, n)| drop(sum.fetch_add(n, Ordering::Relaxed)));
        }
    }
    fn now(&self) -> u64 {
        pit::elapsed_100ns() / 10_000
    }
    fn reached(&self, fence: u32, value: u64) {
        super::rendering::waiting::reached(fence, value);
    }
}

/// Asks the driver about its card, writes down the answers and gives it no work.
fn look(adapter: &'static Adapter, device: u64) {
    let kernel = Kernel(adapter);
    survey::write(&kernel, device);
    let ask = |q: &Query| kernel.call(Place::QueryAdapterInfo, device, q as *const Query as u64);
    match setup::discover(ask) {
        Ok(card) => crate::serial_println!(
            "NT display: looked only, card fits, {} segments, {} nodes", card.segments.len(), card.nodes
        ),
        Err(why) => crate::serial_println!("NT display: looked only, card is not handled yet, {:?}", why),
    }
}

/// The engine of a card. Only its control thread comes here.
pub(super) struct Own {
    engine: RefCell<Option<Engine<Kernel>>>,
    /// The engine during a call from which the driver may ask it for something
    lent: AtomicPtr<()>,
    control: AtomicU32,
}
unsafe impl Sync for Own {}
unsafe impl Send for Own {}
impl Own {
    pub(super) const fn new() -> Self {
        Self {
            engine: RefCell::new(None),
            lent: AtomicPtr::new(core::ptr::null_mut()),
            control: AtomicU32::new(0),
        }
    }
    /// For questions of the driver. Threads of its own get no answer, because the
    /// engine may be in the middle of something.
    pub(super) fn inside<T>(&self, work: impl FnOnce(&mut Engine<Kernel>) -> T) -> Option<T> {
        if self.control.load(Ordering::Acquire) != scheduler::current_tid() {
            crate::serial_println!("NT display: a thread of the driver asked the engine");
            return None;
        }
        let lent = self.lent.load(Ordering::Acquire).cast::<Engine<Kernel>>();
        if lent.is_null() {
            return self.with(work);
        }
        // Whoever lent it waits for the driver and does not touch it meanwhile. A
        // question within a question finds nobody at home.
        self.lent.store(core::ptr::null_mut(), Ordering::Release);
        let result = work(unsafe { &mut *lent });
        self.lent.store(lent.cast(), Ordering::Release);
        Some(result)
    }
    /// Nobody may come here while the engine waits for the card.
    fn enter(&self) -> Option<RefMut<'_, Option<Engine<Kernel>>>> {
        let own = self.engine.try_borrow_mut().ok();
        if own.is_none() {
            crate::serial_println!("NT display: the engine was entered twice");
        }
        own
    }
    pub(super) fn start(&self, adapter: &'static Adapter, device: u64) {
        self.control.store(scheduler::current_tid(), Ordering::Release);
        if trial::looks() {
            look(adapter, device);
            return;
        }
        adapter.reports.want(true);
        match Engine::start(Kernel(adapter), device, COPY) {
            Ok(engine) => {
                let card = engine.card();
                crate::serial_println!(
                    "NT display: engine started, {} segments, {} nodes, {} bits",
                    card.segments.len(), card.nodes, card.mmu.address_bits
                );
                // Only with the consent of the driver may Windows switch parts of the card. What
                // it says here tells whether it waits for that.
                let (input, mut parts) = (0u32, 0u32);
                let question = Query {
                    kind: super::memory::abi::query::POWER_COMPONENTS,
                    input: &raw const input as u64, input_bytes: 4,
                    output: &raw mut parts as u64, output_bytes: 4, ..Default::default()
                };
                let status = Kernel(adapter).call(Place::QueryAdapterInfo, device, &raw const question as u64);
                crate::serial_println!("NT display: {} parts of the card with power of their own, status {:#x}", parts, status);
                // With these a fault of the card can be placed.
                let (start, end, buffer, root, tables, window) = engine.layout();
                crate::serial_println!(
                    "NT display: system windows {:#x} to {:#x}, buffer {:#x}, root {:#x}, tables {:#x}, seen at {:#x}",
                    start, end, buffer, root, tables, window
                );
                if trace::on() {
                    // Neighbours that are equal or count up page by page need one line only.
                    let (mut last, mut lines) = ((0, 0), 0);
                    for (at, value) in engine.tables_seen(256 << 10) {
                        let follows = at == last.0 + 8 && matches!(value.wrapping_sub(last.1), 0 | 0x1000);
                        last = (at, value);
                        if !follows && lines < 150 {
                            lines += 1;
                            crate::serial_println!("NT display: table entry at {:#x}: {:#018x}", at, value);
                        }
                    }
                    crate::serial_println!("NT display: last table entry at {:#x}: {:#018x}", last.0, last.1);
                }
                if let Some(mut own) = self.enter() {
                    *own = Some(engine);
                }
            }
            // Without it the proof fails next, and the start with it.
            Err(why) => {
                adapter.reports.want(false);
                crate::serial_println!("NT display: no 3D with this card, {:?}", why);
            }
        }
    }
    /// Where the memory of each program is, for tests of the speed of a card
    #[cfg(feature = "display-real-card-test")]
    pub(super) fn tell_memory(&self) {
        static LAST: crate::sync::spinlock::Spinlock<Vec<(u32, [u64; 4])>> = crate::sync::spinlock::Spinlock::new(Vec::new());
        let now = self.with(|e| e.memory_of_programs()).unwrap_or_default();
        let before = core::mem::replace(&mut *LAST.lock(), now.clone());
        let now_held = now.clone();
        for (program, mib) in now.into_iter().filter(|n| !before.contains(n)) {
            crate::serial_println!("NT display: program {} has {} MiB in segment 1, {} in 2, {} elsewhere, {} not on the card", program, mib[0], mib[1], mib[2], mib[3]);
        }
        static STOOD: crate::sync::spinlock::Spinlock<Vec<(alloc::string::String, u32)>> = crate::sync::spinlock::Spinlock::new(Vec::new());
        let before = core::mem::take(&mut *STOOD.lock());
        let mut stands = Vec::new();
        for line in self.with(|e| e.stands()).unwrap_or_default() {
            let looks = before.iter().find(|b| b.0 == line).map_or(0, |b| b.1.saturating_add(1));
            // Once, if it has not moved for a while
            if looks == 3 {
                crate::serial_println!("NT display: STUCK {}", line);
            }
            stands.push((line, looks));
        }
        *STOOD.lock() = stands;
        // Where the memory of the computer is, whenever 64 MiB have moved
        static FREE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
        let free = crate::memory::physical::free_frame_count() / 256;
        if free.abs_diff(FREE.load(core::sync::atomic::Ordering::Relaxed)) >= 64 {
            FREE.store(free, core::sync::atomic::Ordering::Relaxed);
            let (images, unused) = crate::task::loader::windows::shared::kept();
            let card: u64 = now_held.iter().map(|(_, mib)| mib.iter().sum::<u64>()).sum();
            crate::serial_println!("MEMORY MiB: {} free, {} files, {} images of Windows ({} unused), {} of programs of the card, {} kernel heap",
                free, crate::fs::blockcache::buffer_frames() / 256, images / 256, unused / 256, card, crate::memory::heap::heap_stats().0 >> 20);
        }
        let [count, us, long, gate] = RESTS.each_ref().map(|n| n.swap(0, Ordering::Relaxed));
        if count >= 100 {
            crate::serial_println!("NT display: {} times the card was waited for, {} us each, {} us of them at the gate, {} times 500 us or more", count, us / count, gate / count, long);
        }
        let missed = super::super::context::MISSED.swap(0, core::sync::atomic::Ordering::Relaxed);
        if missed != 0 {
            crate::serial_println!("NT display: {} times nobody could wake the thread", missed);
        }
    }
    pub(super) fn stop(&self, adapter: &Adapter) {
        let engine = self.enter().and_then(|mut own| own.take());
        if let Some(engine) = engine {
            let (names, pages) = engine.stop();
            crate::serial_println!("NT display: the driver never let go of {} allocations with {} pages", names, pages);
            // Nobody reads them any more.
            adapter.reports.want(false);
        }
    }
    /// None if the card has no 3D
    pub(super) fn with<T>(&self, work: impl FnOnce(&mut Engine<Kernel>) -> T) -> Option<T> {
        self.enter()?.as_mut().map(work)
    }
    pub(super) fn poll(&self) -> Vec<(u64, Outcome)> {
        self.with(|e| e.poll()).unwrap_or_default()
    }
}
