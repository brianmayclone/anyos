//! Single-controller native HID-over-I2C. Firmware discovery runs in the worker.
//! One worker exclusively owns the mapped controller and HID decoder.
//! The interrupt only masks the active-low line and publishes work.
#[path = "../../../../drivers/input/amd_pad.rs"]
mod amd_pad;
#[path = "../../../../drivers/input/amd_platform.rs"]
mod amd_platform;
mod designware;
mod event;
mod lpss;
pub(crate) mod window;
pub(crate) mod gpio;
use super::pointer::{precision, Kind, Pointer};
use crate::arch::x86::{ioapic, pad_aml, pit};
use crate::drivers::{hal, nt::spb, pci, pci_msi};
use crate::sync::spinlock::Spinlock;
use crate::arch::x86::pad_host::DeviceMapping;
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// Diagnostic only. The boot hint never authorizes mapping or PCI writes.
static FIRMWARE_BAR: AtomicU32 = AtomicU32::new(0);
pub(crate) fn note_firmware_bar(nonzero: bool) {
    FIRMWARE_BAR.store(if nonzero { 2 } else { 1 }, Ordering::Relaxed);
}

static GSI: AtomicU32 = AtomicU32::new(u32::MAX);
static LINE: event::Line = event::Line::new();
static ONLINE: AtomicBool = AtomicBool::new(false);

pub fn is_available() -> bool {
    ONLINE.load(Ordering::Acquire)
}
pub fn device_count() -> usize {
    usize::from(is_available())
}

/// Touchpad that the firmware describes, and whether a worker serves it
static FOUND: Spinlock<Option<pad_aml::Device>> = Spinlock::new(None);
static WORKING: AtomicBool = AtomicBool::new(false);
/// The touchpad has worked since its worker started
static SERVED: AtomicBool = AtomicBool::new(false);
/// Fresh starts in a row for a touchpad that fails right away again
const RESTARTS: u32 = 5;
const STABLE_S: u32 = 10;

/// A driver from Windows now serves an I2C controller. Look for the touchpad
/// there if the built-in driver could not reach it.
pub(crate) fn bus_ready() {
    if FOUND.lock().is_some() && !WORKING.swap(true, Ordering::AcqRel) {
        crate::task::scheduler::spawn(again, 50, "i2c_hid");
    }
}
extern "C" fn again() {
    let target = FOUND.lock().clone();
    if let Some(t) = target {
        serve(t);
    }
    WORKING.store(false, Ordering::Release);
    crate::task::scheduler::exit_current(0);
}
/// The computer is about to sleep without power for its devices. The worker
/// leaves the touchpad alone and starts it again afterwards.
static HOLD: AtomicBool = AtomicBool::new(false);
static RESTING: AtomicBool = AtomicBool::new(false);
static REMEMBERED: Spinlock<Option<designware::Snapshot>> = Spinlock::new(None);
/// Has the touchpad itself moved the pointer or clicked?
static MOVED: AtomicBool = AtomicBool::new(false);
pub(crate) fn moved() -> bool {
    MOVED.load(Ordering::Relaxed)
}
pub(crate) fn found() -> bool {
    FOUND.lock().is_some()
}
pub(crate) fn working() -> bool {
    WORKING.load(Ordering::Acquire)
}
pub(crate) fn rest() {
    HOLD.store(true, Ordering::Release);
    for _ in 0..200 {
        if rested() {
            break;
        }
        sleep(10);
    }
}
pub(crate) fn rested() -> bool {
    !working() || RESTING.load(Ordering::Acquire)
}
pub(crate) fn wake() {
    HOLD.store(false, Ordering::Release);
}

fn serve(t: pad_aml::Device) {
    let mut short = 0;
    SERVED.store(false, Ordering::Release);
    loop {
        let start = pit::get_ticks();
        let _ = run(t.clone());
        ONLINE.store(false, Ordering::Release);
        if HOLD.load(Ordering::Acquire) {
            while HOLD.load(Ordering::Acquire) {
                RESTING.store(true, Ordering::Release);
                sleep(5);
            }
            RESTING.store(false, Ordering::Release);
            continue;
        }
        // One failed transfer must not cost the touchpad. If it has worked,
        // start it again, also when a new start does not succeed at once.
        if !SERVED.load(Ordering::Acquire) {
            break;
        }
        let stable = pit::TICK_HZ * STABLE_S;
        short = if pit::get_ticks().wrapping_sub(start) >= stable { 0 } else { short + 1 };
        if short > RESTARTS {
            crate::serial_println!("I2C-HID: touchpad keeps failing, giving up");
            break;
        }
        crate::serial_println!("I2C-HID: touchpad stopped, starting it again");
        sleep(100 << short);
    }
    crate::serial_verbose_println!("I2C-HID: input path inactive");
}
/// The controller belongs to a driver from Windows, which may still start.
fn windows(slot: u8, function: u8) -> bool {
    pci::devices().iter().any(|p| {
        (p.bus, p.device, p.function) == (0, slot, function)
            && hal::pci_driver_name(p).is_some_and(|n| n.starts_with("Windows:"))
    })
}

pub(crate) fn has_controller() -> bool {
    anyos_pad_amd_platform() || pci::devices().iter().any(|p| {
        p.bus == 0 && designware::intel_i2c(p.vendor_id, p.device_id)
    })
}

#[no_mangle]
extern "C" fn anyos_pad_amd_platform() -> bool {
    crate::arch::x86::cpuid::vendor().starts_with(b"AuthenticAMD")
}

/// Touchpads hang on these. The driver registers one only once it works.
pub(crate) fn owns(p: &pci::PciDevice) -> bool {
    p.bus == 0 && designware::intel_i2c(p.vendor_id, p.device_id)
}

fn unclaimed_controller(slot: u8, function: u8) -> Option<pci::PciDevice> {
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

/// Called by the AML candidate scan before invoking device power methods.
#[no_mangle]
extern "C" fn anyos_pad_bus_supported(slot: u8, function: u8) -> u8 {
    if cfg!(feature = "acpi-pad-guest-test") {
        return 1;
    }
    u8::from(unclaimed_controller(slot, function).is_some() || windows(slot, function))
}

#[derive(Clone, Copy)]
struct PciConfig { slot: u8, function: u8 }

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

struct Controller(DeviceMapping, #[allow(dead_code)] Option<lpss::Lease<PciConfig>>,
    Option<designware::LpssState>);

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

fn controller(p: &pci::PciDevice) -> Option<Controller> {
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
struct HidBusDriver;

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

fn irq(_: u8) {
    ioapic::mask(GSI.load(Ordering::Acquire));
    LINE.notify();
}

enum InputLine {
    Direct(u32),
    Amd(amd_platform::Pin),
    Gpio(gpio::ClaimedLine),
    Poll(event::Interval),
}

impl InputLine {
    fn claim(interrupt: &pad_aml::Interrupt) -> Option<Self> {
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
    fn arm(&mut self) {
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
    fn take(&mut self) -> Option<bool> {
        match self {
            Self::Direct(_) => Some(LINE.take()),
            Self::Amd(pin) => pin.take(),
            Self::Gpio(line) => line.take(),
            Self::Poll(interval) => Some(interval.due(pit::real_ms_since_boot())),
        }
    }
    /// Take the answer to a read. While polling, most of them are empty.
    /// None if the touchpad has been silent for too long.
    fn polled(&mut self, input: Option<&[u8]>) -> Option<bool> {
        match self {
            Self::Poll(interval) => interval.answer(pit::real_ms_since_boot(), input),
            _ => input.map(|_| true),
        }
    }
    fn mask(&mut self) {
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

fn sleep(ms: u32) {
    let ticks = (pit::TICK_HZ * ms).div_ceil(1000).max(1);
    crate::task::scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}

fn run(t: pad_aml::Device) -> Option<()> {
    if let Some(base) = t.amd_base {
        crate::serial_verbose_println!("I2C-HID: AMD FCH at {:#x} address={:#04x} descriptor={:#06x} hz={}",
            base, t.address, t.descriptor, t.hz);
    } else {
        crate::serial_verbose_println!(
            "I2C-HID: PCI 00:{:02x}.{} address={:#04x} descriptor={:#06x} hz={}",
            t.slot, t.function, t.address, t.descriptor, t.hz
        );
    }
    match &t.interrupt {
        pad_aml::Interrupt::Direct(gsi) => {
            crate::serial_verbose_println!("I2C-HID: interrupt GSI {}", gsi);
        }
        pad_aml::Interrupt::Poll => {
            crate::serial_verbose_println!("I2C-HID: interrupt pin not supported, polling");
        }
        pad_aml::Interrupt::Gpio(target) if t.amd_base.is_some() => {
            crate::serial_verbose_println!(
                "I2C-HID: AMD GPIO pin {} sampled active-{}",
                target.pin, if target.active_high { "high" } else { "low" }
            );
        }
        pad_aml::Interrupt::Gpio(target) => {
            crate::serial_verbose_println!(
                "I2C-HID: GPIO pin {} parent GSI {} shared={}", target.pin, target.gsi, target.shared_parent
            );
        }
    }
    if cfg!(feature = "acpi-pad-guest-test") {
        // The synthetic firmware supplies resources with no backing device.
        // Never attempt to claim them or access their advertised addresses.
        crate::serial_println!("I2C-HID: synthetic AML discovery complete");
        return None;
    }
    crate::serial_verbose_println!("I2C-HID: checking controller access");
    let place = (0, t.slot, t.function);
    let foreign = t.amd_base.is_none() && windows(t.slot, t.function);
    let (pci_device, mut bus) = if foreign {
        // Drivers start one after another, so this may take a while.
        for _ in 0..300 {
            if spb::ready(place) || HOLD.load(Ordering::Acquire) {
                break;
            }
            sleep(100);
        }
        if !spb::ready(place) {
            crate::serial_println!("I2C-HID: the Windows driver of the controller offers no bus");
            return None;
        }
        crate::serial_println!("I2C-HID: using the bus of the Windows driver");
        (None, None)
    } else if let Some(base) = t.amd_base {
        if !anyos_pad_amd_platform() {
            return None;
        }
        (None, Some(Controller(DeviceMapping::new(u64::from(base), 4096)?, None, None)))
    } else {
        let Some(pci) = unclaimed_controller(t.slot, t.function) else {
            crate::serial_verbose_println!("I2C-HID: LPSS controller no longer unclaimed");
            return None;
        };
        let bus = controller(&pci)?;
        (Some(pci), Some(bus))
    };
    if let Some(bus) = bus.as_mut() {
        let mut known = REMEMBERED.lock();
        match known.as_ref() {
            Some(snapshot) => {
                if !designware::revive(bus, snapshot) {
                    crate::serial_println!("I2C-HID: controller settings are not back yet");
                }
            }
            None => *known = designware::remember(bus, t.amd_base.is_none()),
        }
    }
    let mut arbiter = if t.arbitrated {
        t.amd_base?;
        Some(amd_platform::Port::open()?)
    } else {
        None
    };
    let mut transfer = |tx: &[u8], rx: &mut [u8]| {
        let Some(bus) = bus.as_mut() else {
            return spb::transfer(place, t.address, t.hz, tx, rx).then_some(());
        };
        let mut op = || designware::transfer(bus, t.address, t.hz, tx, rx);
        match arbiter.as_mut() {
            Some(port) => port.transfer(op),
            None => op(),
        }.then_some(())
    };
    crate::serial_verbose_println!("I2C-HID: reading HID descriptor");
    let mut hid = [0u8; 30];
    event::waking(|| transfer(&t.descriptor.to_le_bytes(), &mut hid), || sleep(1))?;
    let word = |i: usize| u16::from_le_bytes([hid[i], hid[i + 1]]);
    let rd_len = usize::from(word(4));
    let input_len = usize::from(word(10));
    let command = word(16);
    if word(0) != 30
        || word(2) != 0x100
        || !(1..=4096).contains(&rd_len)
        || !(3..=1026).contains(&input_len)
        || command == 0
        || word(6) == 0
    {
        return None;
    }
    crate::serial_verbose_println!("I2C-HID: claiming input line");
    let mut line = InputLine::claim(&t.interrupt).unwrap_or_else(|| {
        crate::serial_println!("I2C-HID: the interrupt cannot be used, polling the touchpad");
        InputLine::Poll(event::Interval::new())
    });
    let result = run_device(&mut line, &hid, &mut transfer, pci_device.as_ref());
    line.mask();
    if ONLINE.swap(false, Ordering::AcqRel) {
        if let Some(pci) = &pci_device {
            hal::unregister_pci_binding(pci);
        }
    }
    let [lo, hi] = command.to_le_bytes();
    // Return to HID sleep state if initialization or event handling failed.
    let _ = transfer(&[lo, hi, 1, 8], &mut []);
    result
}

const ELAN: u16 = 0x04f3;
/// Unusable answers in a row before the interrupt counts as broken
const BAD: u32 = 16;
/// Longest pause between two reports of a finger that stays down
const PAUSE_MS: u64 = 100;

fn run_device(
    line: &mut InputLine,
    hid: &[u8; 30],
    transfer: &mut impl FnMut(&[u8], &mut [u8]) -> Option<()>,
    pci_device: Option<&pci::PciDevice>,
) -> Option<()> {
    let word = |i: usize| u16::from_le_bytes([hid[i], hid[i + 1]]);
    let rd_len = usize::from(word(4));
    let input_len = usize::from(word(10));
    let command = word(16);
    let [lo, hi] = command.to_le_bytes();
    crate::serial_verbose_println!("I2C-HID: powering on and resetting");
    // Like Linux i2c-hid: up to four tries, 60 ms after power on. Several
    // devices ignore a reset that comes earlier.
    let mut accepted = false;
    for _ in 0..4 {
        if event::waking(|| transfer(&[lo, hi, 0, 8], &mut []), || sleep(1)).is_some() {
            sleep(60);
            if transfer(&[lo, hi, 0, 1], &mut []).is_some() {
                accepted = true;
                break;
            }
        }
        sleep(20);
    }
    if !accepted {
        crate::serial_println!("I2C-HID: the touchpad refuses power on or reset");
        return None;
    }
    if matches!(line, InputLine::Poll(_)) {
        sleep(100);
    }
    line.arm();
    let mut input = alloc::vec![0u8;input_len];
    let mut reset = false;
    // At least a second, as Linux waits
    for _ in 0..500 {
        if line.take()? {
            // An interrupt-driven input read has no register-write prefix.
            let answer = transfer(&[], &mut input);
            if matches!(line, InputLine::Poll(_)) {
                // Without the line only the first answer tells that it is up.
                line.polled(answer.map(|_| &input[..]))?;
                if answer.is_some() {
                    reset = true;
                    break;
                }
                continue;
            }
            // A failed read or an old report does not end the wait.
            if answer.is_some() && event::input(&input) == Some(event::Input::Reset) {
                reset = true;
                break;
            }
            line.arm();
        }
        sleep(2);
    }
    if !reset && !matches!(line, InputLine::Poll(_)) {
        // The touchpad may be ready and only its line silent. It then answers
        // a read, and works without the line.
        line.mask();
        if transfer(&[], &mut input).is_some()
            && matches!(event::input(&input), Some(event::Input::Reset | event::Input::Nothing))
        {
            reset = true;
        }
        crate::serial_println!("I2C-HID: the interrupt stays silent, polling the touchpad");
        *line = InputLine::Poll(event::Interval::new());
    }
    if !reset {
        // Linux goes on as well. The next transfer shows whether it is there.
        crate::serial_println!("I2C-HID: the touchpad does not confirm its reset");
    }
    // Some fall asleep after a reset. Those of ELAN must not be told again.
    if word(20) != ELAN {
        let _ = transfer(&[lo, hi, 0, 8], &mut []);
    }
    crate::serial_verbose_println!("I2C-HID: checking touchpad report descriptor");
    let mut report = alloc::vec![0u8;rd_len];
    // A touchpad that is still busy with its reset may refuse this once.
    if event::waking(|| transfer(&word(6).to_le_bytes(), &mut report), || sleep(100)).is_none() {
        crate::serial_println!("I2C-HID: report descriptor of {} bytes cannot be read", rd_len);
        return None;
    }
    let known = Pointer::parse(&report)
        .filter(|p| p.kind == Kind::Touchpad && p.bytes() + 2 <= input_len);
    let Some(mut pointer) = known else {
        crate::serial_println!("I2C-HID: {:04x}:{:04x} sends reports of an unknown kind ({} bytes)",
            word(20), word(22), rd_len);
        // It describes the model, nothing about its owner.
        for (i, line) in report.chunks(32).enumerate() {
            let mut hex = alloc::string::String::new();
            for byte in line {
                let _ = core::fmt::Write::write_fmt(&mut hex, format_args!("{:02x}", byte));
            }
            crate::serial_println!("HID descriptor {:03x}: {}", 32 * i, hex);
        }
        return None;
    };
    let mut command_buf = [0u8; 14];
    let feature = if let Some(mode) = pointer.mode {
        let command = precision::set_mode(command, word(18), mode, &mut command_buf)?;
        if transfer(command, &mut []).is_none() {
            // Linux goes on as well: it may have switched all the same.
            crate::serial_println!("I2C-HID: the touchpad refuses its mode");
        }
        Some(command)
    } else {
        None
    };
    // Fingers and buttons are on after a reset, so a refusal does no harm.
    for (id, value, len) in pointer.switches.iter().filter_map(|s| s.data()) {
        let mut buf = [0u8; 14];
        if let Some(command) = precision::set_mode(command, word(18), (id, &value[..len]), &mut buf) {
            let _ = transfer(command, &mut []);
        }
    }
    ONLINE.store(true, Ordering::Release);
    SERVED.store(true, Ordering::Release);
    if let Some(pci) = pci_device {
        hal::register_pci_binding(Box::new(HidBusDriver), pci.clone());
    }
    crate::serial_println!("[OK] I2C-HID touchpad initialized");
    let mut buttons = 0;
    let mut errors = 0;
    let mut burst = 0;
    let mut last = 0;
    line.arm();
    loop {
        if HOLD.load(Ordering::Acquire) {
            break;
        }
        let Some(ready) = line.take() else { break };
        if !ready {
            burst = 0;
            sleep(4);
            continue;
        }
        // A stuck line can continuously deliver even syntactically valid
        // packets. Yield with the IRQ masked before starting another batch.
        if burst == 4 {
            sleep(2);
            burst = 0;
        }
        burst += 1;
        let answer = transfer(&[], &mut input);
        match line.polled(answer.map(|_| &input[..])) {
            Some(true) => {}
            Some(false) => {
                burst = 0;
                continue;
            }
            None => break,
        }
        match event::input(&input) {
            Some(event::Input::Report(data)) => {
                errors = 0;
                // The touchpad reports a finger all the time. After a pause it
                // was lifted, even if that report is missing.
                let now = pit::real_ms_since_boot();
                if now.wrapping_sub(last) > PAUSE_MS {
                    pointer.reset_motion();
                }
                last = now;
                let screen = super::vmmouse::get_screen_size_pub();
                if let Some((dx, dy, dz, b)) = pointer.decode(data, screen) {
                    MOVED.store(true, Ordering::Relaxed);
                    super::mouse::inject_relative(dx, dy, dz, b, &mut buttons);
                }
            }
            Some(event::Input::Nothing) => {}
            event => {
                // Spurious IRQs and device resets must not leave the click
                // latched. Bound consecutive bad frames on a stuck IRQ.
                pointer.reset_motion();
                super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
                errors += 1;
                if errors >= BAD {
                    if matches!(line, InputLine::Poll(_)) {
                        break;
                    }
                    // Asking regularly works without a usable interrupt.
                    crate::serial_println!("I2C-HID: the interrupt is unreliable, polling the touchpad");
                    line.mask();
                    *line = InputLine::Poll(event::Interval::new());
                    errors = 0;
                    continue;
                }
                if event == Some(event::Input::Reset) {
                    if let Some(command) = feature {
                        if transfer(command, &mut []).is_none() {
                            break;
                        }
                    }
                }
            }
        }
        line.arm();
    }
    super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
    None
}

pub extern "C" fn worker() {
    let target = match pad_aml::discover() {
        Ok(None) => {
            crate::serial_verbose_println!("I2C-HID: no supported ACPI touchpad resources");
            None
        }
        Ok(target) => target,
        Err(status) => {
            if status == 0x0eff_0004 {
                crate::serial_verbose_println!("I2C-HID: AML discovery failed (0x0EFF0004, incompatible object type)");
            } else {
                crate::serial_verbose_println!("I2C-HID: AML discovery failed ({:#010x})", status);
            }
            None
        }
    };
    if let Some(t) = target {
        WORKING.store(true, Ordering::Release);
        *FOUND.lock() = Some(t.clone());
        serve(t.clone());
        WORKING.store(false, Ordering::Release);
        // A driver that started in the meantime found this worker busy.
        if t.amd_base.is_none() && spb::ready((0, t.slot, t.function)) {
            bus_ready();
        }
    }
    crate::task::scheduler::exit_current(0);
}
