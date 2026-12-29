//! How a device tells that it has a report: its own interrupt, a pin, or not
//! at all, and then it is asked at intervals.
use super::{amd_platform, event, gpio};
use crate::arch::x86::{ioapic, pad_aml, pit};
use crate::drivers::pci_msi;
use crate::sync::mutex::Mutex;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

/// An interrupt of the IOAPIC. It stays reserved until the next start, because
/// a late one can still be on its way.
struct Slot {
    gsi: AtomicU32,
    vector: AtomicU8,
    used: AtomicBool,
    line: event::Line,
}
static SLOTS: [Slot; 8] = [const {
    Slot {
        gsi: AtomicU32::new(u32::MAX),
        vector: AtomicU8::new(0),
        used: AtomicBool::new(false),
        line: event::Line::new(),
    }
}; 8];
static CLAIM: Mutex<()> = Mutex::new(());

fn irq(vector: u8) {
    if let Some(slot) = SLOTS.iter().find(|s| s.vector.load(Ordering::Acquire) == vector) {
        ioapic::mask(slot.gsi.load(Ordering::Acquire));
        slot.line.notify();
    }
}

pub(super) struct Direct(usize);
impl Direct {
    /// None if another device has it
    fn claim(gsi: u32) -> Option<Self> {
        let _one = CLAIM.lock();
        let own = |s: &Slot| s.gsi.load(Ordering::Acquire);
        if let Some(i) = SLOTS.iter().position(|s| own(s) == gsi) {
            return (!SLOTS[i].used.swap(true, Ordering::AcqRel)).then_some(Self(i));
        }
        let i = SLOTS.iter().position(|s| own(s) == u32::MAX)?;
        let vector = pci_msi::alloc_vector()?;
        if !ioapic::claim_level_low(gsi, vector) {
            pci_msi::free_vector(vector);
            return None;
        }
        SLOTS[i].gsi.store(gsi, Ordering::Release);
        SLOTS[i].vector.store(vector, Ordering::Release);
        SLOTS[i].used.store(true, Ordering::Release);
        pci_msi::register_msi_handler(vector, irq);
        Some(Self(i))
    }
    fn slot(&self) -> &'static Slot {
        &SLOTS[self.0]
    }
    fn arm(&self) {
        self.slot().line.arm();
        ioapic::unmask(self.slot().gsi.load(Ordering::Acquire));
    }
    fn mask(&self) {
        ioapic::mask(self.slot().gsi.load(Ordering::Acquire));
    }
}
impl Drop for Direct {
    fn drop(&mut self) {
        self.mask();
        self.slot().used.store(false, Ordering::Release);
    }
}

pub(super) enum InputLine {
    Direct(Direct),
    Amd(amd_platform::Pin),
    Gpio(gpio::ClaimedLine),
    Poll(event::Interval),
}

impl InputLine {
    pub(super) fn claim(interrupt: &pad_aml::Interrupt) -> Option<Self> {
        match interrupt {
            pad_aml::Interrupt::Poll => Some(Self::Poll(event::Interval::new())),
            pad_aml::Interrupt::Direct(gsi) => Some(Self::Direct(Direct::claim(*gsi)?)),
            pad_aml::Interrupt::Gpio(target) if matches!(&target.controller, b"AMDI0030" | b"AMDI0031" | b"AMD0030\0") => {
                Some(Self::Amd(amd_platform::Pin::claim(target)?))
            }
            pad_aml::Interrupt::Gpio(target) => {
                Some(Self::Gpio(gpio::ClaimedLine::claim(*target)?))
            }
        }
    }
    pub(super) fn arm(&mut self) {
        match self {
            Self::Direct(line) => line.arm(),
            Self::Amd(pin) => pin.armed = true,
            Self::Gpio(line) => line.arm(),
            Self::Poll(_) => {}
        }
    }
    pub(super) fn take(&mut self) -> Option<bool> {
        match self {
            Self::Direct(line) => Some(line.slot().line.take()),
            Self::Amd(pin) => pin.take(),
            Self::Gpio(line) => line.take(),
            Self::Poll(interval) => Some(interval.due(pit::real_ms_since_boot())),
        }
    }
    /// Take the answer to a read. While polling, most of them are empty.
    /// None if the touchpad has been silent for too long.
    pub(super) fn polled(&mut self, input: Option<&[u8]>) -> Option<bool> {
        match self {
            Self::Poll(interval) => interval.answer(pit::real_ms_since_boot(), input),
            _ => input.map(|_| true),
        }
    }
    pub(super) fn mask(&mut self) {
        match self {
            Self::Direct(line) => line.mask(),
            Self::Amd(pin) => pin.armed = false,
            Self::Gpio(line) => line.mask(),
            Self::Poll(_) => {}
        }
    }
}

impl Drop for InputLine {
    fn drop(&mut self) {
        // The IOAPIC currently has no synchronized release of a vector.
        // Keep direct claims masked and reserved until reboot, including
        // when reset fails and a late interrupt is still queued.
        self.mask();
    }
}
