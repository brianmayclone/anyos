//! PCI controller access and address assignment.
use super::{designware, is_available, lpss, sleep, window, FIRMWARE_BAR};
use crate::arch::x86::{pad_host::DeviceMapping, pit};
use crate::drivers::{hal, pci};
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

/// The controller belongs to a driver from Windows, which may still start.
pub(super) fn windows(slot: u8, function: u8) -> bool {
    pci::devices().iter().any(|p| {
        (p.bus, p.device, p.function) == (0, slot, function)
            && hal::pci_driver_name(p).is_some_and(|n| n.starts_with("Windows:"))
    })
}

pub(super) fn unclaimed_controller(slot: u8, function: u8) -> Option<pci::PciDevice> {
    let device = pci::devices().into_iter().find(|p| {
        p.bus == 0 && p.device == slot && p.function == function
            && designware::intel_i2c(p.vendor_id, p.device_id)
    })?;
    // Optional PCI drivers are loaded before the deferred AML worker starts.
    // Never access a controller already owned by another driver.
    if hal::bound_pci_devices().iter().any(|p| {
        (p.bus, p.device, p.function) == (device.bus, device.device, device.function)
    }) {
        return None;
    }
    Some(device)
}

#[derive(Clone, Copy)]
pub(super) struct PciConfig { slot: u8, function: u8 }

impl lpss::Config for PciConfig {
    fn read(&self, offset: u8) -> u32 {
        pci::pci_config_read32(0, self.slot, self.function, offset)
    }
    fn write32(&self, offset: u8, value: u32) -> bool {
        matches!(offset, 0x10 | 0x14)
            && pci::config_access(0, self.slot, self.function, offset, 4, Some(value)).is_some()
    }
    fn write16(&self, offset: u8, value: u16) -> bool {
        pci::config_access(0, self.slot, self.function, offset, 2, Some(value.into())).is_some()
    }
    fn wait_ms(&self, ms: u32) { sleep(ms); }
}

pub(super) struct Controller(pub(super) DeviceMapping, #[allow(dead_code)] pub(super) Option<lpss::Lease<PciConfig>>,
    pub(super) Option<designware::LpssState>);

impl Drop for Controller {
    fn drop(&mut self) {
        // Release our core before unmapping or disabling PCI decoding.
        if let Some(state) = self.2.take() {
            state.restore(self);
        }
    }
}
impl designware::Registers for Controller {
    fn read(&mut self, reg: u32) -> u32 {
        unsafe { core::ptr::read_volatile((self.0.base() + u64::from(reg)) as *const u32) }
    }
    fn write(&mut self, reg: u32, value: u32) {
        unsafe { core::ptr::write_volatile((self.0.base() + u64::from(reg)) as *mut u32, value) }
    }
    fn millis(&self) -> u64 {
        pit::real_ms_since_boot()
    }
}

/// Start addresses of all memory registers and bridge windows, and the last
/// page of each window
pub(crate) fn used_addresses() -> Vec<u64> {
    let mut used = Vec::new();
    for d in pci::devices() {
        let read = |off| pci::pci_config_read32(d.bus, d.device, d.function, off);
        let count = match d.header_type & 127 {
            0 => 6,
            1 => {
                for off in [0x20, 0x24] {
                    let window = read(off);
                    let wide = off == 0x24 && window & 1 != 0;
                    let base = u64::from(window & 0xfff0) << 16
                        | if wide { u64::from(read(0x28)) << 32 } else { 0 };
                    let end = u64::from(window | 0xfffff)
                        | if wide { u64::from(read(0x2c)) << 32 } else { 0 };
                    if base != 0 && base < end { used.extend([base, end & !4095]); }
                }
                2
            }
            _ => continue,
        };
        let mut i = 0;
        while i < count {
            let low = read(0x10 + 4 * i);
            i += 1;
            if low & 1 != 0 { continue; }
            let mut base = u64::from(low & !15);
            if low & 6 == 4 && i < count {
                base |= u64::from(read(0x10 + 4 * i)) << 32;
                i += 1;
            }
            if base != 0 { used.push(base); }
        }
    }
    used
}

/// Firmware may leave the controller without an address and expect the
/// system to choose one. Try places that nothing else can occupy.
fn assign(cfg: PciConfig, id: u32) -> Option<Controller> {
    let mut used = used_addresses();
    used.extend(crate::arch::x86::pad_host::ecam_base());
    // Intel host bridge: end of memory below (TOLUD) and above 4 GiB (TOUUD)
    let host = |off| pci::pci_config_read32(0, 0, 0, off);
    if host(0) as u16 != 0x8086 {
        return None;
    }
    let high = u64::from(host(0xac)) << 32 | u64::from(host(0xa8));
    match FIRMWARE_BAR.load(Ordering::Relaxed) {
        0 => {}
        state => crate::serial_verbose_println!("LPSS BAR0 before UEFI exit={}",
            if state == 1 { "unassigned" } else { "nonzero" }),
    }
    // What the firmware had used itself comes first, if it was recorded.
    let earlier = crate::boot_info::lpss_bar()
        .filter(|a| id == 0x51e8_8086 && cfg.slot == 0x15 && !used.iter().any(|u| u & !4095 == *a));
    let free = window::candidates(used.iter().copied(), host(0xbc), high);
    for address in earlier.into_iter().chain(free.into_iter().flatten()) {
        let Some(mapping) = DeviceMapping::new(address, 4096) else {
            crate::serial_verbose_println!("I2C-HID: {:#x} is not free", address);
            continue;
        };
        // Nothing may answer there yet.
        let now = unsafe { core::ptr::read_volatile((mapping.base() + 0xfc) as *const u32) };
        if !matches!(now, 0 | u32::MAX) {
            crate::serial_verbose_println!("I2C-HID: {:#x} is in use", address);
            continue;
        }
        let lease = match lpss::Lease::restore(cfg, id, address) {
            Ok(lease) => lease,
            Err(error) => {
                crate::serial_verbose_println!("I2C-HID: address {:#x} refused {:?}", address, error);
                continue;
            }
        };
        let mut controller = Controller(mapping, Some(lease), None);
        match wake_core(&mut controller, id) {
            Ok(()) => {
                crate::serial_verbose_println!("I2C-HID: assigned address {:#x}", address);
                return Some(controller);
            }
            Err(reason) => {
                crate::serial_verbose_println!("I2C-HID: no answer at {:#x}: {}", address, reason);
            }
        }
    }
    None
}

/// Release a core that is still in reset, and see whether it answers.
fn wake_core(controller: &mut Controller, id: u32) -> Result<(), &'static str> {
    use designware::Registers;
    if controller.read(0x204) == 0 {
        controller.2 = Some(designware::start_lpss(controller, (id >> 16) as u16)?);
    }
    if controller.read(0xfc) == 0x4457_0140 { Ok(()) } else { Err("wrong device type") }
}

pub(super) fn controller(p: &pci::PciDevice) -> Option<Controller> {
    if !designware::intel_i2c(p.vendor_id, p.device_id) {
        return None;
    }
    let cfg = PciConfig { slot: p.device, function: p.function };
    crate::serial_verbose_println!("I2C-HID: LPSS {:04x} command={:04x} BAR={:08x}/{:08x}",
        p.device_id, pci::pci_config_read16(0, p.device, p.function, 4), p.bars[0], p.bars[1]);
    let id = u32::from(p.vendor_id) | (u32::from(p.device_id) << 16);
    let mut controller = if p.bars[..2] == [4, 0] {
        assign(cfg, id)?
    } else {
        let address = match lpss::checked_bar(&cfg, id, &p.bars) {
            Ok(address) => address,
            Err(error) => {
                crate::serial_verbose_println!("I2C-HID: LPSS PCI validation {:?} BAR0={:#x}/{:#x}",
                    error, p.bars[0], p.bars[1]);
                return None;
            }
        };
        let Some(mapping) = DeviceMapping::new(address, 4096) else {
            crate::serial_verbose_println!("I2C-HID: LPSS BAR mapping denied {:#x}", address);
            return None;
        };
        let lease = match lpss::Lease::acquire(cfg, id, &p.bars) {
            Ok(lease) => lease,
            Err(error) => {
                crate::serial_verbose_println!("I2C-HID: LPSS PCI access failed {:?}", error);
                return None;
            }
        };
        crate::serial_verbose_println!("I2C-HID: LPSS PCI access enabled {:#x}", address);
        Controller(mapping, Some(lease), None)
    };
    let dw = &mut controller;
    use designware::Registers;
    let (ty, en, status, dma, high, low, reset) = (dw.read(0xfc), dw.read(0x6c),
        dw.read(0x70), dw.read(0x88), dw.read(0x1c), dw.read(0x20), dw.read(0x204));
    crate::serial_verbose_println!(
        "I2C-HID: DW type={:08x} en={:x} sts={:x} dma={:x} scl={:x}/{:x} rst={:x}",
        ty, en, status, dma, high, low, reset);
    Some(controller)
}

/// The worker owns the controller exclusively. Input arrives via the existing
/// pointer event path; exposing unrestricted bus transactions here would
/// interfere with HID command and report handling.
pub(super) struct HidBusDriver;

impl hal::Driver for HidBusDriver {
    fn name(&self) -> &str {
        "Intel LPSS I2C HID"
    }
    fn driver_type(&self) -> hal::DriverType {
        hal::DriverType::Bus
    }
    fn init(&mut self) -> Result<(), hal::DriverError> {
        if is_available() {
            Ok(())
        } else {
            Err(hal::DriverError::NotInitialized)
        }
    }
    fn read(&self, _offset: usize, _buf: &mut [u8]) -> Result<usize, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
    fn write(&self, _offset: usize, _buf: &[u8]) -> Result<usize, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
    fn ioctl(&mut self, _cmd: u32, _arg: u32) -> Result<u32, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
}
