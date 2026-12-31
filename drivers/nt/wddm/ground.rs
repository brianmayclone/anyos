// SPDX-License-Identifier: MIT
//! What the system gives to the engine of a card with 3D.
use super::super::{
    context,
    memory::{physical, Run},
    objects, system,
    wdf::call,
};
use super::{
    abi_full::Place,
    adapter::Adapter,
    engine::{Engine, Ground, Outcome, Pages},
    port::Table,
    memory::abi::{query, Query, Segments},
    schedule::abi::Notice,
    setup, trial,
};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::{
    cell::{RefCell, RefMut},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering},
};

/// How much memory moves in one piece
const COPY: u64 = 4 << 20;
/// More reports than this never wait: every one ends work that was handed over.
const WAITING: usize = 256;
const UNSUPPORTED: u32 = 0xc000_00bb;

/// Reports of the driver, from its interrupt to the control thread
pub(super) struct Reports {
    all: Spinlock<VecDeque<Notice>>,
    /// Somebody takes them.
    wanted: AtomicBool,
    lost: AtomicU32,
}
impl Reports {
    pub(super) fn new() -> Self {
        let all = Spinlock::new(VecDeque::with_capacity(WAITING));
        Self { all, wanted: AtomicBool::new(false), lost: AtomicU32::new(0) }
    }
    /// Takes no memory, because it runs at the level of interrupts.
    pub(super) unsafe fn add(&self, data: *const u8) {
        if !self.wanted.load(Ordering::Acquire) {
            return;
        }
        let mut raw = [0; Notice::BYTES];
        raw.as_mut_ptr().copy_from_nonoverlapping(data, Notice::BYTES);
        let Some(notice) = Notice::read(&raw) else { return };
        let mut all = self.all.lock();
        if all.len() < WAITING {
            all.push_back(notice);
        } else {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn take(&self) -> Option<Notice> {
        let lost = self.lost.swap(0, Ordering::Relaxed);
        if lost != 0 {
            // The card seems to hang now, and will be reset.
            crate::serial_println!("NT display: {} reports of the driver were lost", lost);
        }
        self.all.lock().pop_front()
    }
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

impl Ground for Kernel {
    type Pages = Run;
    fn call(&self, function: Place, handle: u64, argument: u64) -> u32 {
        let Table::Full(all) = &self.0.table else { return UNSUPPORTED };
        // The table was checked when the driver registered.
        all.get(function).map_or(UNSUPPORTED, |run| unsafe { call!(run, handle, argument) as u32 })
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
        self.0.reports.take()
    }
    fn lend(&self, engine: *mut ()) -> *mut () {
        self.0.engine.lent.swap(engine, Ordering::AcqRel)
    }
    fn rest(&self) {
        context::outside(|| context::pause(1));
    }
    fn now(&self) -> u64 {
        pit::elapsed_100ns() / 10_000
    }
}

/// Ask the driver about its card and write down the answers as they come.
fn look(adapter: &'static Adapter, device: u64) {
    fn dump(what: &str, at: u64, bytes: usize) {
        let raw = unsafe { core::slice::from_raw_parts(at as *const u8, bytes.min(4096)) };
        for (i, line) in raw.chunks(32).enumerate() {
            let mut text = String::new();
            line.iter().for_each(|b| text += &alloc::format!("{:02x}", b));
            crate::serial_println!("NT display: {} +{:03x} {}", what, i * 32, text);
        }
    }
    let kernel = Kernel(adapter);
    let card = setup::discover(|q: &Query| {
        let status = kernel.call(Place::QueryAdapterInfo, device, q as *const Query as u64);
        crate::serial_println!("NT display: question {} answered with {:#x}", q.kind, status);
        if status == 0 {
            dump("answer", q.output, q.output_bytes as usize);
            if q.kind == query::SEGMENTS {
                let s = unsafe { &*(q.output as *const Segments) };
                if s.list != 0 {
                    dump("segments", s.list, (u64::from(s.count) * s.stride) as usize);
                }
            }
        }
        status
    });
    match card {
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
        adapter.reports.wanted.store(true, Ordering::Release);
        match Engine::start(Kernel(adapter), device, COPY) {
            Ok(engine) => {
                let card = engine.card();
                crate::serial_println!(
                    "NT display: engine started, {} segments, {} nodes, {} bits",
                    card.segments.len(), card.nodes, card.mmu.address_bits
                );
                if let Some(mut own) = self.enter() {
                    *own = Some(engine);
                }
            }
            // It may still show pictures.
            Err(why) => {
                adapter.reports.wanted.store(false, Ordering::Release);
                crate::serial_println!("NT display: no 3D with this card, {:?}", why);
            }
        }
    }
    pub(super) fn stop(&self, adapter: &Adapter) {
        let engine = self.enter().and_then(|mut own| own.take());
        if let Some(engine) = engine {
            engine.stop();
            // Nobody reads them any more.
            adapter.reports.wanted.store(false, Ordering::Release);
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
