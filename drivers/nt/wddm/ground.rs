// SPDX-License-Identifier: MIT
//! What the system gives to the engine of a card with 3D.
use super::super::{
    context,
    memory::{physical, Run},
    objects,
    wdf::call,
};
use super::{
    abi_full::Place,
    adapter::Adapter,
    engine::{Engine, Ground, Outcome, Pages},
    port::Table,
    schedule::abi::Notice,
};
use crate::{
    arch::x86::pit,
    memory::{address::PhysAddr, physmap},
    sync::spinlock::Spinlock,
};
use alloc::{collections::VecDeque, vec::Vec};
use core::cell::RefCell;

/// How much memory moves in one piece
const COPY: u64 = 4 << 20;
/// More reports than this never wait: every one ends work that was handed over.
const WAITING: usize = 256;
const UNSUPPORTED: u32 = 0xc000_00bb;

/// Reports of the driver, from its interrupt to the control thread
pub(super) struct Reports(Spinlock<VecDeque<Notice>>);
impl Reports {
    pub(super) fn new() -> Self {
        Self(Spinlock::new(VecDeque::with_capacity(WAITING)))
    }
    /// Takes no memory, because it runs at the level of interrupts.
    pub(super) unsafe fn add(&self, data: *const u8) {
        let mut raw = [0; Notice::BYTES];
        raw.as_mut_ptr().copy_from_nonoverlapping(data, Notice::BYTES);
        let Some(notice) = Notice::read(&raw) else { return };
        let mut all = self.0.lock();
        if all.len() < WAITING {
            all.push_back(notice);
        }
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
        let end = address.checked_add(bytes)?;
        if self.0.bars.iter().any(|b| !b.io && address >= b.base && end <= b.base + b.bytes as u64) {
            return Some(objects::map_io(address, bytes as usize, 0)).filter(|a| *a != 0);
        }
        // A card without memory of its own has a part of the computer's.
        physmap::phys_to_virt(PhysAddr::new(end - 1))?;
        physmap::phys_to_virt(PhysAddr::new(address)).map(|p| p as u64)
    }
    fn notice(&self) -> Option<Notice> {
        self.0.reports.0.lock().pop_front()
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
    pub(super) fn start(&self, adapter: &'static Adapter, device: u64) {
        match Engine::start(Kernel(adapter), device, COPY) {
            Ok(engine) => {
                let card = engine.card();
                crate::serial_println!(
                    "NT display: engine started, {} segments, {} nodes, {} bits",
                    card.segments.len(), card.nodes, card.mmu.address_bits
                );
                *self.0.borrow_mut() = Some(engine);
            }
            // It may still show pictures.
            Err(why) => crate::serial_println!("NT display: no 3D with this card, {:?}", why),
        }
    }
    pub(super) fn stop(&self) {
        let engine = self.0.borrow_mut().take();
        if let Some(engine) = engine {
            engine.stop();
        }
    }
    /// None if the card has no 3D
    #[allow(dead_code)] // for programs, #3105
    pub(super) fn with<T>(&self, work: impl FnOnce(&mut Engine<Kernel>) -> T) -> Option<T> {
        self.0.borrow_mut().as_mut().map(work)
    }
    pub(super) fn poll(&self) -> Vec<(u64, Outcome)> {
        self.0.borrow_mut().as_mut().map_or(Vec::new(), |e| e.poll())
    }
}
