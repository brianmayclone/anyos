//! ACPI power management of the PIIX4: the power button, the interrupt that
//! reports it, the switch that turns the machine off, and the PM timer.
//!
//! The firmware chooses the address of the registers. AVM answers at the two
//! that are in use and calls both [`BASE`].
pub(super) const BASE: u16 = 0xb000;
/// SeaBIOS takes this one when the machine brings its own ACPI tables.
pub(super) const BIOS_BASE: u16 = 0x600;
const LENGTH: u16 = 0x40;

/// The port relative to [`BASE`] if it belongs to the power management.
pub(super) fn register(port: u16) -> Option<u16> {
    [BASE, BIOS_BASE]
        .iter()
        .find(|&&base| (base..base + LENGTH).contains(&port))
        .map(|base| port - base + BASE)
}
/// The interrupt that the tables name, level triggered.
pub(super) const IRQ: u8 = 9;
const TIMER: u16 = 8;

const POWER_BUTTON: u16 = 1 << 8;
/// The guest handles power events itself. Firmware sets it for the guest.
const ACPI_ENABLED: u16 = 1;
const SLEEP_ENABLE: u16 = 1 << 13;
const SLEEP_TYPE: u16 = 7 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Power {
    status: u16,
    enable: u16,
    control: u16,
    /// The guest has turned the machine off.
    pub(super) off: bool,
    clock: PmTimer,
}

impl Default for Power {
    fn default() -> Self {
        Self { status: 0, enable: 0, control: ACPI_ENABLED, off: false, clock: PmTimer::default() }
    }
}

impl Power {
    /// Somebody pressed the button. The guest decides what happens.
    pub(super) fn press(&mut self) {
        self.status |= POWER_BUTTON;
    }

    pub(super) fn irq(&self) -> bool {
        self.control & ACPI_ENABLED != 0 && self.status & self.enable & POWER_BUTTON != 0
    }

    /// Requests of the firmware through port 0xb2.
    pub(super) fn command(&mut self, value: u8) {
        match value {
            0xf1 => self.control |= ACPI_ENABLED,
            0xf0 => self.control &= !ACPI_ENABLED,
            _ => {}
        }
    }

    pub(super) fn read(&mut self, port: u16) -> u32 {
        let offset = port.wrapping_sub(BASE);
        if offset == TIMER {
            return self.clock.read();
        }
        // The registers lie next to each other and may be read together.
        let all = self.status as u64 | (self.enable as u64) << 16 | (self.control as u64) << 32;
        if offset < TIMER { (all >> (offset * 8)) as u32 } else { 0 }
    }

    pub(super) fn write(&mut self, port: u16, size: u32, value: u32) {
        for i in 0..size.min(4) as u16 {
            self.write_byte(port.wrapping_sub(BASE).wrapping_add(i), (value >> (i * 8)) as u8);
        }
        if self.control & (SLEEP_ENABLE | SLEEP_TYPE) == SLEEP_ENABLE {
            self.off = true;
        }
        // Reads as zero, the guest only triggers the change with it.
        self.control &= !SLEEP_ENABLE;
    }

    fn write_byte(&mut self, offset: u16, value: u8) {
        let shift = (offset & 1) * 8;
        let (mask, bits) = (0xff << shift, (value as u16) << shift);
        match offset / 2 {
            // Writing a one acknowledges the event.
            0 => self.status &= !bits,
            1 => self.enable = self.enable & !mask | bits,
            2 => self.control = self.control & !mask | bits,
            _ => {}
        }
    }
}

// ACPI PM_TMR is a free-running 24-bit, 3.579545 MHz counter. The
// usual millisecond timer is too coarse for guest hardware calibration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PmTimer {
    ticks_per_ms: u64,
    epoch: u64,
}
impl PmTimer {
    const HZ: u64 = 3_579_545;

    fn ticks(elapsed: u64, ticks_per_ms: u64) -> u32 {
        if ticks_per_ms == 0 {
            return 0;
        }
        let value = (elapsed as u128 * Self::HZ as u128) / (ticks_per_ms as u128 * 1000);
        value as u32 & 0xff_ffff
    }

    fn read(&mut self) -> u32 {
        #[cfg(all(target_arch = "x86_64", not(target_os = "linux")))]
        {
            if self.ticks_per_ms == 0 {
                let start = anyos_std::sys::uptime_ms();
                self.epoch = unsafe { core::arch::x86_64::_rdtsc() };
                anyos_std::process::sleep(24);
                let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(start);
                self.ticks_per_ms = (unsafe { core::arch::x86_64::_rdtsc() }
                    .wrapping_sub(self.epoch)
                    / elapsed.max(1) as u64)
                    .max(1);
            }
            return Self::ticks(
                unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(self.epoch),
                self.ticks_per_ms,
            );
        }
        #[cfg(any(not(target_arch = "x86_64"), target_os = "linux"))]
        Self::ticks(anyos_std::sys::uptime_ms() as u64, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pm_counter_has_fractional_millisecond_precision_and_wraps() {
        assert_eq!(PmTimer::ticks(300_000, 3_000_000), 357);
        assert_eq!(PmTimer::ticks(3_000_000_000, 3_000_000), 3_579_545);
        assert_eq!(
            PmTimer::ticks(15_000_000_000, 3_000_000),
            5 * 3_579_545 - 0x1000000
        );
    }

    #[test]
    fn the_button_interrupts_until_the_guest_has_seen_it() {
        let mut power = Power::default();
        power.press();
        // A guest that does not ask for the event is left alone.
        assert!(!power.irq());
        power.write(BASE + 2, 2, 0x100);
        assert!(power.irq());
        assert_eq!(power.read(BASE), 0x0100_0100);
        assert_eq!(power.read(BASE + 1) & 0xff, 1);
        power.write(BASE, 2, 1);
        assert!(power.irq());
        power.write(BASE, 2, 0x100);
        assert!(!power.irq());
        assert_eq!(power.read(BASE + 2) & 0xffff, 0x100);
        assert!(!power.off);
    }

    #[test]
    fn both_addresses_reach_the_same_registers() {
        assert_eq!(register(0x608), Some(BASE + 8));
        assert_eq!(register(BASE + 0x3f), Some(BASE + 0x3f));
        assert_eq!([0x5ff, 0x640, 0xafff, 0xb040].map(register), [None; 4]);
    }

    #[test]
    fn only_soft_off_turns_the_machine_off() {
        let mut power = Power::default();
        power.write(BASE + 4, 2, 0x2401);
        assert!(!power.off);
        assert_eq!(power.read(BASE + 4), 0x401);
        power.write(BASE + 5, 1, 0x20);
        assert!(power.off);
    }

    #[test]
    fn firmware_can_take_the_events_back() {
        let mut power = Power::default();
        power.write(BASE + 2, 2, 0x100);
        power.press();
        power.command(0xf0);
        assert!(!power.irq());
        power.command(0xf1);
        assert!(power.irq());
    }

    #[test]
    fn accesses_beside_the_registers_do_nothing() {
        let mut power = Power::default();
        for port in [BASE + 6, BASE + 8, BASE + 0x3f, 0, 0xffff] {
            power.write(port, 4, 0xffff_ffff);
            power.read(port);
        }
        assert!(!power.off && !power.irq());
        assert_eq!(power.read(BASE + 0x3f), 0);
    }
}
