//! Input interrupts and polling.
use super::{amd_platform, event, gpio};
use crate::arch::x86::{ioapic, pad_aml, pit};
use crate::drivers::pci_msi;
use core::sync::atomic::{AtomicU32, Ordering};

static GSI: AtomicU32 = AtomicU32::new(u32::MAX);
static LINE: event::Line = event::Line::new();

fn irq(_: u8) {
    ioapic::mask(GSI.load(Ordering::Acquire));
    LINE.notify();
}

pub(super) enum InputLine {
    Direct(u32),
    Amd(amd_platform::Pin),
    Gpio(gpio::ClaimedLine),
    Poll(event::Interval),
}

impl InputLine {
    pub(super) fn claim(interrupt: &pad_aml::Interrupt) -> Option<Self> {
        match interrupt {
            pad_aml::Interrupt::Poll => Some(Self::Poll(event::Interval::new())),
            // Still reserved from an earlier attempt
            pad_aml::Interrupt::Direct(gsi) if GSI.load(Ordering::Acquire) == *gsi => {
                Some(Self::Direct(*gsi))
            }
            pad_aml::Interrupt::Direct(gsi) => {
                let vector = pci_msi::alloc_vector()?;
                if !ioapic::claim_level_low(*gsi, vector) {
                    pci_msi::free_vector(vector);
                    return None;
                }
                GSI.store(*gsi, Ordering::Release);
                pci_msi::register_msi_handler(vector, irq);
                Some(Self::Direct(*gsi))
            }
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
            Self::Direct(gsi) => {
                LINE.arm();
                ioapic::unmask(*gsi);
            }
            Self::Amd(pin) => pin.armed = true,
            Self::Gpio(line) => line.arm(),
            Self::Poll(_) => {}
        }
    }
    pub(super) fn take(&mut self) -> Option<bool> {
        match self {
            Self::Direct(_) => Some(LINE.take()),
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
            Self::Direct(gsi) => ioapic::mask(*gsi),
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
