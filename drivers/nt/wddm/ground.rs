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
    schedule::abi::Notice,
};
use crate::{arch::x86::pit, sync::spinlock::Spinlock};
use alloc::{collections::VecDeque, vec::Vec};
use core::{
    cell::{RefCell, RefMut},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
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
        let end = address.checked_add(bytes).filter(|_| bytes != 0)?;
        if self.0.bars.iter().any(|b| !b.io && address >= b.base && end <= b.base + b.bytes as u64) {
            return Some(objects::map_io(address, bytes as usize, 0)).filter(|a| *a != 0);
        }
        // Of the computer's memory only what drivers got from the system. Memory
        // that the firmware keeps for a card is not handled yet.
        system::given(address, bytes)
    }
    fn unmap(&self, address: u64, bytes: u64) {
        // Does nothing for memory of the computer.
        objects::unmap_io(address, bytes as usize);
    }
    fn notice(&self) -> Option<Notice> {
        self.0.reports.take()
    }
    fn rest(&self) {
        context::outside(|| context::pause(1));
    }
    fn now(&self) -> u64 {
        pit::elapsed_100ns() / 10_000
    }
}

/// The engine of a card. Only its control thread comes here.
pub(super) struct Own(RefCell<Option<Engine<Kernel>>>);
unsafe impl Sync for Own {}
unsafe impl Send for Own {}
impl Own {
    pub(super) const fn new() -> Self {
        Self(RefCell::new(None))
    }
    /// Nobody may come here while the engine waits for the card.
    fn enter(&self) -> Option<RefMut<'_, Option<Engine<Kernel>>>> {
        let own = self.0.try_borrow_mut().ok();
        if own.is_none() {
            crate::serial_println!("NT display: the engine was entered twice");
        }
        own
    }
    pub(super) fn start(&self, adapter: &'static Adapter, device: u64) {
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
    pub(super) fn stop(&self) {
        let engine = self.enter().and_then(|mut own| own.take());
        if let Some(engine) = engine {
            engine.stop();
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
