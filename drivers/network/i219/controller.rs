use super::{desktop, pch::*, watch::{Sign, Watch}, Ring};
use alloc::vec::Vec;
use core::{
    mem::ManuallyDrop,
    sync::atomic::{fence, Ordering},
};

pub const N: usize = 64;
/// Each attempt at a dead PHY takes up to 96 ms.
const TUNE_TRIES: u8 = 3;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Descriptor {
    pub addr: u64,
    pub lower: u32,
    pub upper: u32,
}
const _: () = assert!(core::mem::size_of::<Descriptor>() == 16);
pub type Queue = Ring<Descriptor, N>;
pub type Stats = (u64, u64, u64, u64, u64, u64);

pub struct Controller<B: Bus> {
    pub bus: B,
    pub mac: [u8; 6],
    pub stats: Stats,
    pub enabled: bool,
    pub rx: ManuallyDrop<Queue>,
    pub tx: ManuallyDrop<Queue>,
    received: usize,
    sent: usize,
    completed: usize,
    fragment: bool,
    /// Frames are announced by an interrupt.
    pub announces: bool,
    /// Link the timing was set for, and failed attempts
    tuned: (u32, u8),
    /// Looks until the receiver is emptied, 0 if that is not needed
    settles: u8,
    pub(super) watch: Watch,
}

/// Fresh rings on a quiet adapter. The engines stay off.
fn arm<B: Bus>(bus: &mut B, rx: &Queue, tx: &Queue) -> Result<()> {
    for index in 0..N {
        unsafe {
            rx.descriptor(index).write_volatile(Descriptor {
                addr: rx.buffer_address(index),
                ..Default::default()
            });
            tx.descriptor(index).write_volatile(Descriptor::default());
        }
    }
    configure(bus, rx.dma_base(), tx.dma_base(), (N * 16) as u32)?;
    bus.set_bus_master(true).then_some(()).ok_or("PCI master enable failed")
}

impl<B: Bus> Controller<B> {
    pub fn new(mut bus: B, rx: Queue, tx: Queue) -> Result<Self> {
        connect(&mut bus)?;
        let mac = prepare(&mut bus)?;
        quiesce(&mut bus)?;
        if let Err(error) = arm(&mut bus, &rx, &tx) {
            // Neither engine was started. Clear the lengths before returning
            // unused pages to the allocator.
            bus.write(RX + 8, 0);
            bus.write(TX + 8, 0);
            bus.update(EXT, DRV_LOAD, 0);
            let _ = bus.read(STATUS);
            return Err(error);
        }
        // Once the engines have run, a plain disable is not sufficient to
        // reclaim DMA pages on I219. Pin these fixed rings for the boot.
        Ok(Self {
            bus,
            mac,
            stats: Default::default(),
            enabled: false,
            rx: ManuallyDrop::new(rx),
            tx: ManuallyDrop::new(tx),
            received: 0,
            sent: 0,
            completed: 0,
            fragment: false,
            announces: false,
            tuned: (0, 0),
            settles: 0,
            watch: Watch::default(),
        })
    }

    pub fn start(&mut self) -> Result<()> {
        self.enable(true);
        if !self.enabled {
            return Err("PCH engines not enabled");
        }
        fence(Ordering::Release);
        self.bus.write(RX + TAIL, (N - 1) as u32);
        if self.bus.read(RX + TAIL) != (N - 1) as u32 {
            self.enable(false);
            return Err("PCH RX doorbell readback failed");
        }
        if self.announces {
            announce(&mut self.bus);
        }
        Ok(())
    }
    /// Stop all memory accesses before the adapter loses its power.
    pub fn pause(&mut self) -> Result<()> {
        self.enable(false);
        quiesce(&mut self.bus)
    }
    /// The same rings and address again, whether or not the registers were
    /// lost in the meantime.
    pub fn resume(&mut self) -> Result<()> {
        surrender(&mut self.bus, self.rx.dma_base(), self.tx.dma_base(), self.mac);
        connect(&mut self.bus)?;
        if prepare(&mut self.bus)? != self.mac {
            return Err("another address after waking");
        }
        quiesce(&mut self.bus)?;
        arm(&mut self.bus, &self.rx, &self.tx)?;
        (self.received, self.sent, self.completed, self.fragment) = (0, 0, 0, false);
        self.tuned = (0, 0);
        self.settles = 0;
        self.start()
    }
    /// After a failure the watch sees a chip that is off and tries again.
    pub fn start_anew(&mut self) -> Result<()> {
        let result = self.pause().and_then(|()| self.resume());
        // Without this the next look would take it for switched off on purpose.
        self.enabled |= result.is_err();
        result
    }
    pub fn enable(&mut self, on: bool) {
        if on == self.enabled {
            return;
        }
        if on
            && !owns_queues(
                &self.bus,
                self.rx.dma_base(),
                self.tx.dma_base(),
                (N * 16) as u32,
            )
        {
            return;
        }
        let bit = if on { ENABLE } else { 0 };
        self.bus.update(TCTL, ENABLE, bit);
        self.bus.update(RCTL, ENABLE, bit);
        let r = self.bus.read(RCTL);
        let t = self.bus.read(TCTL);
        self.enabled = on && r != u32::MAX && t != u32::MAX && r & t & ENABLE != 0;
        if on && !self.enabled {
            // A partial resume must not leave the other engine running.
            if t != u32::MAX && t & ENABLE != 0 {
                self.bus.write(TCTL, t & !ENABLE);
            }
            if r != u32::MAX && r & ENABLE != 0 {
                self.bus.write(RCTL, r & !ENABLE);
            }
            let _ = self.bus.read(STATUS);
        }
    }
    pub fn link(&self) -> bool {
        let s = self.bus.read(STATUS);
        // One that failed to start may still have a cable. It must not take
        // the place of an adapter that works.
        self.enabled && s != u32::MAX && s & 2 != 0 && self.bus.read(RCTL) & ENABLE != 0
    }

    /// What can be seen of the chip from outside
    pub(super) fn sign(&mut self) -> Sign {
        let working = self.bus.read(RCTL) & self.bus.read(TCTL);
        if !self.enabled || working == u32::MAX {
            return Sign::Idle;
        }
        if working & ENABLE == 0 {
            return Sign::Off;
        }
        self.reap();
        if self.completed == self.sent || !self.link() {
            return Sign::Idle;
        }
        Sign::Sending(self.completed)
    }

    fn reap(&mut self) {
        while self.completed != self.sent {
            let slot = self.tx.descriptor(self.completed);
            let status = unsafe { core::ptr::addr_of!((*slot).upper).read_volatile() };
            if status & 1 == 0 {
                break;
            }
            fence(Ordering::Acquire);
            if status & 0xe != 0 {
                self.stats.5 += 1
            } else {
                self.stats.1 += 1;
                self.stats.3 += u64::from(
                    unsafe { core::ptr::addr_of!((*slot).lower).read_volatile() } & 0xffff,
                );
            }
            self.completed = (self.completed + 1) % N;
        }
    }

    pub fn send(&mut self, data: &[u8]) -> bool {
        if !self.link() || !(14..=1518).contains(&data.len()) {
            return false;
        }
        self.reap();
        let next = (self.sent + 1) % N;
        if next == self.completed {
            return false;
        }
        let desc = Descriptor {
            addr: self.tx.buffer_address(self.sent),
            lower: 0x0b000000 | data.len() as u32,
            upper: 0,
        }; // EOP, IFCS, RS
        unsafe {
            self.tx.transmit(self.sent, data);
            self.tx.descriptor(self.sent).write_volatile(desc);
        }
        self.sent = next;
        fence(Ordering::Release);
        self.bus.write(TX + TAIL, next as u32);
        true
    }

    /// About ten times a second. The 82578 needs more than 200 ms between a
    /// new link and this step.
    pub fn settle(&mut self) {
        self.settles = match self.settles {
            0 => 0,
            1 if desktop::empty_receiver(&mut self.bus) == Ok(false) => 1,
            left => left - 1,
        };
    }

    fn follow_link(&mut self) {
        let status = self.bus.read(STATUS);
        let (link, failed) = self.tuned;
        if status == u32::MAX || status & 2 == 0 {
            let told = link == 0
                || status == u32::MAX
                || self.bus.family() != Family::Ibex
                || tune(&mut self.bus, 0) != Ok(false);
            self.settles = 0;
            if told {
                self.tuned = (0, 0);
            }
            return;
        }
        if link == status & LINK || failed == TUNE_TRIES {
            return;
        }
        self.tuned = match tune(&mut self.bus, status) {
            Ok(true) => (status & LINK, 0),
            // Remote management uses the PHY right now, which is no failure.
            Ok(false) => (link, failed),
            Err(_) => (link, failed + 1),
        };
        if self.bus.family() == Family::Ibex && self.tuned.0 & 0x82 == 0x82 {
            self.settles = 4;
        }
    }

    pub fn poll(&mut self, out: &mut Vec<Vec<u8>>) {
        if !self.enabled {
            return;
        }
        self.follow_link();
        self.reap();
        let mut tail = None;
        for _ in 0..N {
            let i = self.received;
            let slot = self.rx.descriptor(i);
            let status = unsafe { core::ptr::addr_of!((*slot).upper).read_volatile() };
            if status & 1 == 0 {
                break;
            }
            fence(Ordering::Acquire);
            let length =
                unsafe { core::ptr::addr_of!((*slot).lower).read_volatile() } as u16 as usize;
            let end = status & 2 != 0;
            if end {
                let before = out.len();
                if !self.fragment && status & 0x9700 == 0 && (14..=1518).contains(&length) {
                    unsafe { self.rx.receive(i, length, out) }
                }
                if out.len() > before {
                    self.stats.0 += 1;
                    self.stats.2 += length as u64;
                } else {
                    self.stats.4 += 1
                }
            }
            self.fragment = !end;
            unsafe {
                slot.write_volatile(Descriptor {
                    addr: self.rx.buffer_address(i),
                    ..Default::default()
                })
            }
            tail = Some(i);
            self.received = (i + 1) % N;
        }
        if let Some(i) = tail {
            fence(Ordering::Release);
            self.bus.write(RX + TAIL, i as u32);
        }
    }
}

impl<B: Bus> Drop for Controller<B> {
    fn drop(&mut self) {
        self.bus.update(RCTL, ENABLE, 0);
        self.bus.update(TCTL, ENABLE, 0);
        self.bus.update(EXT, DRV_LOAD, 0);
        let _ = self.bus.read(STATUS);
    }
}
