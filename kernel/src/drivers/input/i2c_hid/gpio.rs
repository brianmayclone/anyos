//! GPIO interrupt source for firmware-described HID-over-I2C devices.
//! Supported Intel LP layouts are selected by the GPIO controller HID.

mod pins;
use crate::arch::x86::ioapic;
use crate::arch::x86::pad_host::DeviceMapping;
use crate::drivers::pci_msi;
use crate::sync::spinlock::Spinlock;
use pins::Registers;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Target {
    pub controller: [u8; 8],
    /// GPIO controller's memory resources in ACPI declaration order.
    pub regions: [(u64, u64); 4],
    /// Parent GPIO controller interrupt, distinct from the GPIO pin.
    pub gsi: u32,
    pub shared_parent: bool,
    pub active_high: bool,
    /// Exclusive level-triggered GPIO connection.
    pub pin: u16,
}

struct Mmio(DeviceMapping);
impl Registers for Mmio {
    fn read(&mut self, reg: u32) -> u32 {
        unsafe { core::ptr::read_volatile((self.0.base() + u64::from(reg)) as *const u32) }
    }
    fn write(&mut self, reg: u32, value: u32) {
        unsafe { core::ptr::write_volatile((self.0.base() + u64::from(reg)) as *mut u32, value) }
    }
}

struct State {
    regs: Mmio,
    pin: pins::Claim,
    parent: u32,
    vector: u8,
    armed: bool,
    pending: bool,
}

static STATE: Spinlock<Option<State>> = Spinlock::new(None);

fn irq(vector: u8) {
    let mut state = STATE.lock();
    if let Some(state) = state.as_mut().filter(|state| state.vector == vector) {
        ioapic::mask(state.parent);
        if state.armed && state.pin.pending(&mut state.regs) {
            state.pin.mask(&mut state.regs);
            state.armed = false;
            state.pending = true;
        }
        // A queued IRQ from the previous arm can arrive late. Keep the pin
        // armed in that case so take() can still observe its own status.
    }
}

/// Single GPIO interrupt line owned by the touchpad worker.
pub(super) struct ClaimedLine {
    // Owned solely by the worker. A shared parent never installs an ISR.
    polled: Option<pins::SampledLine<Mmio>>,
}

impl ClaimedLine {
    pub(super) fn claim(target: Target) -> Option<Self> {
        if target.active_high {
            return None;
        }
        let (pin, windows) = match &target.controller {
            b"INTC1055" | b"INT34C5\0" => (pins::locate(target.pin)?, 4),
            b"INTC1057" => (pins::locate_adln(target.pin)?, 4),
            b"INT34BB\0" if target.regions[3] == (0, 0) => (pins::locate_cnl(target.pin)?, 3),
            _ => return None,
        };
        for (i, &(base, len)) in target.regions[..windows].iter().enumerate() {
            let end = base.checked_add(len)?;
            if !(0xf000_0000..0x1_0000_0000).contains(&base)
                || end > 0x1_0000_0000
                || base & 4095 != 0
                || !(4096..=65536).contains(&len)
                || len & 4095 != 0
                || target.regions[..i]
                    .iter()
                    .any(|&(other, size)| base < other + size && end > other)
            {
                return None;
            }
        }

        if STATE.lock().is_some() {
            return None;
        }

        // The touchpad owns its individual GpioInt pin, not the community
        // interrupt. On shared parents sample the existing input only.
        // On INT34BB and INTC1057 always sample an existing input. Do not program its
        // pin configuration or interrupt registers even on exclusive parents.
        if target.shared_parent || windows == 3 || &target.controller == b"INTC1057" {
            let (base, len) = target.regions[pin.community];
            let mut regs = Mmio(DeviceMapping::new(base, len as usize)?);
            if pin.sample_low(&mut regs, len).is_none() {
                if let Some([pad, owner, acpi]) = pin.state(&mut regs, len) {
                    crate::serial_println!("I2C-HID: GPIO pin {} cannot be read: pad={:08x} owner={:x} acpi={}",
                        target.pin, pad, owner, acpi);
                }
            }
            return Some(Self {
                polled: Some(pins::SampledLine::new(regs, pin, len)?),
            });
        }

        // The kernel currently has only exclusive IOAPIC claims. Reject
        // any GPIO parent with another enabled pin, including other
        // communities, before adjusting the selected pad.
        let mut selected = None;
        for (i, &(base, len)) in target.regions.iter().enumerate() {
            let mut regs = Mmio(DeviceMapping::new(base, len as usize)?);
            if !pins::idle_community(&mut regs, i) {
                return None;
            }
            if i == pin.community {
                selected = Some(regs);
            }
        }
        let mut regs = selected?;
        // Mapping teardown includes a cross-CPU TLB shootdown. Keep it
        // outside the IRQ lock even on failed claims and late interrupts.
        let mut state = STATE.lock();
        if state.is_some() {
            return None;
        }
        let claim = pin.claim(&mut regs, target.regions[pin.community].1)?;
        let Some(vector) = pci_msi::alloc_vector() else {
            claim.release(&mut regs);
            return None;
        };
        if !ioapic::claim_level_low(target.gsi, vector) {
            pci_msi::free_vector(vector);
            claim.release(&mut regs);
            return None;
        }
        *state = Some(State {
            regs,
            pin: claim,
            parent: target.gsi,
            vector,
            armed: false,
            pending: false,
        });
        pci_msi::register_msi_handler(vector, irq);
        Some(Self { polled: None })
    }

    pub(super) fn arm(&mut self) {
        if let Some(line) = self.polled.as_mut() {
            line.armed = true;
            return;
        }
        let mut state = STATE.lock();
        if let Some(state) = state.as_mut() {
            state.pending = false;
            state.armed = true;
            state.pin.arm(&mut state.regs);
            ioapic::unmask(state.parent);
        }
    }

    pub(super) fn take(&mut self) -> Option<bool> {
        if let Some(line) = self.polled.as_mut() {
            return line.take();
        }
        let mut state = STATE.lock();
        let state = state.as_mut()?;
        if state.armed && state.pin.pending(&mut state.regs) {
            ioapic::mask(state.parent);
            state.pin.mask(&mut state.regs);
            state.armed = false;
            state.pending = true;
        }
        Some(core::mem::take(&mut state.pending))
    }

    pub(super) fn mask(&mut self) {
        if let Some(line) = self.polled.as_mut() {
            line.armed = false;
            return;
        }
        if let Some(state) = STATE.lock().as_mut() {
            ioapic::mask(state.parent);
            state.pin.mask(&mut state.regs);
            state.armed = false;
            state.pending = false;
        }
    }
}

impl Drop for ClaimedLine {
    fn drop(&mut self) {
        if self.polled.is_some() {
            return;
        }
        let retired = {
            let mut guard = STATE.lock();
            let mut retired = guard.take();
            if let Some(state) = retired.as_mut() {
                ioapic::mask(state.parent);
                state.pin.release(&mut state.regs);
                // IOAPIC claims are currently permanent until reboot. Keep its
                // masked vector reserved so a delayed interrupt cannot be
                // delivered to an unrelated future PCI device.
            }
            retired
        };
        drop(retired);
    }
}
