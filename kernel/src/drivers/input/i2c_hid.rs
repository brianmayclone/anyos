//! Single-controller native HID-over-I2C. Boot discovery is read-only.
//! One worker exclusively owns the mapped controller and HID decoder.
//! The interrupt only masks the active-low line and publishes work.
mod acpi;
mod designware;
mod event;
use super::pointer::{precision, Kind, Pointer};
use crate::arch::x86::{ioapic, pit};
use crate::drivers::{pci, pci_msi};
use crate::memory::{address::PhysAddr, virtual_mem};
use crate::sync::spinlock::Spinlock;
use acpi::Target;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static CANDIDATE: Spinlock<Option<Target>> = Spinlock::new(None);
static AMBIGUOUS: AtomicBool = AtomicBool::new(false);
static GSI: AtomicU32 = AtomicU32::new(u32::MAX);
static LINE: event::Line = event::Line::new();
static ONLINE: AtomicBool = AtomicBool::new(false);

pub(crate) fn discover(table: &[u8]) {
    let candidate = acpi::discover_table(table);
    if candidate == Ok(None) {
        crate::serial_verbose_println!("I2C-HID: no unambiguous static ACPI interrupt and bus");
    }
    let mut selected = CANDIDATE.lock();
    match candidate {
        Ok(Some(target)) if selected.is_none() && !AMBIGUOUS.load(Ordering::Relaxed) => {
            *selected = Some(target);
        }
        Ok(Some(_)) | Err(_) => {
            *selected = None;
            AMBIGUOUS.store(true, Ordering::Relaxed);
        }
        Ok(None) => {}
    }
}
pub(crate) fn has_candidate() -> bool {
    !AMBIGUOUS.load(Ordering::Relaxed) && CANDIDATE.lock().is_some()
}
pub fn is_available() -> bool {
    ONLINE.load(Ordering::Acquire)
}
pub fn device_count() -> usize {
    usize::from(is_available())
}

struct Controller(u64);
impl designware::Registers for Controller {
    fn read(&mut self, reg: u32) -> u32 {
        unsafe { core::ptr::read_volatile((self.0 + u64::from(reg)) as *const u32) }
    }
    fn write(&mut self, reg: u32, value: u32) {
        unsafe { core::ptr::write_volatile((self.0 + u64::from(reg)) as *mut u32, value) }
    }
    fn millis(&self) -> u64 {
        pit::real_ms_since_boot()
    }
}

fn controller(target: Target) -> Option<Controller> {
    let devices = pci::devices();
    let p = devices
        .iter()
        .find(|p| p.bus == 0 && p.device == target.slot && p.function == target.function)?;
    // Intel LPSS I2C, already powered and memory decoding enabled.
    // No PCI writes, no reset of a shared LPSS block and no bus mastering.
    if !designware::intel_i2c(p.vendor_id, p.device_id)
        || pci::pci_config_read16(0, p.device, p.function, 4) & 2 == 0
    {
        return None;
    }
    let high = match p.bars[0] & 15 {
        0 => 0,
        4 => u64::from(p.bars[1]) << 32,
        _ => return None,
    };
    let address = high | u64::from(p.bars[0] & !15);
    if address < 0x100000 || address & 4095 != 0 || address >= 1 << 52 {
        return None;
    }
    let va = virtual_mem::map_mmio(PhysAddr::new(address), 1)?;
    Some(Controller(va.as_u64()))
}

fn irq(_: u8) {
    ioapic::mask(GSI.load(Ordering::Acquire));
    LINE.notify();
}

fn arm(gsi: u32) {
    LINE.arm();
    ioapic::unmask(gsi);
}

fn bind(gsi: u32) -> Option<()> {
    // Share the kernel's vector allocator with PCI, not its device setup.
    let vector = pci_msi::alloc_vector()?;
    if !ioapic::claim_level_low(gsi, vector) {
        pci_msi::free_vector(vector);
        return None;
    }
    GSI.store(gsi, Ordering::Release);
    pci_msi::register_msi_handler(vector, irq);
    Some(())
}

fn sleep(ms: u32) {
    let ticks = (pit::TICK_HZ * ms).div_ceil(1000).max(1);
    crate::task::scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}

fn run(t: Target) -> Option<()> {
    crate::serial_verbose_println!("I2C-HID: PCI 00:{:02x}.{} GSI {}", t.slot, t.function, t.gsi);
    let mut bus = controller(t)?;
    let mut transfer = |tx: &[u8], rx: &mut [u8]| {
        designware::transfer(&mut bus, t.address, t.hz, tx, rx).then_some(())
    };
    let mut hid = [0u8; 30];
    transfer(&t.descriptor.to_le_bytes(), &mut hid)?;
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
    bind(t.gsi)?;
    let [lo, hi] = command.to_le_bytes();
    transfer(&[lo, hi, 0, 8], &mut [])?; // SET_POWER
    sleep(20);
    transfer(&[lo, hi, 0, 1], &mut [])?; // RESET
    arm(t.gsi);
    let mut input = alloc::vec![0u8;input_len];
    let mut reset = false;
    for _ in 0..250 {
        if LINE.take() {
            // An interrupt-driven input read has no register-write prefix.
            transfer(&[], &mut input)?;
            if event::input(&input)? == event::Input::Reset {
                reset = true;
                break;
            }
            arm(t.gsi);
        }
        sleep(2);
    }
    if !reset {
        return None;
    }
    let mut report = alloc::vec![0u8;rd_len];
    transfer(&word(6).to_le_bytes(), &mut report)?;
    let mut pointer = Pointer::parse(&report)?;
    if pointer.kind != Kind::Touchpad || pointer.bytes() + 2 > input_len {
        return None;
    }
    let mut command_buf = [0u8; 11];
    let feature = if let Some(id) = pointer.mode_id {
        let command = precision::set_mode(command, word(18), id, &mut command_buf)?;
        transfer(command, &mut [])?;
        Some(command)
    } else {
        None
    };
    ONLINE.store(true, Ordering::Release);
    crate::serial_println!("[OK] I2C-HID touchpad initialized");
    let mut buttons = 0;
    let mut errors = 0;
    let mut burst = 0;
    arm(t.gsi);
    loop {
        if !LINE.take() {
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
        if transfer(&[], &mut input).is_none() {
            break;
        }
        match event::input(&input) {
            Some(event::Input::Report(data)) => {
                errors = 0;
                let screen = super::vmmouse::get_screen_size_pub();
                if let Some((dx, dy, dz, b)) = pointer.decode(data, screen) {
                    super::mouse::inject_relative(dx, dy, dz, b, &mut buttons);
                }
            }
            event => {
                // Spurious IRQs and device resets must not leave the click
                // latched. Bound consecutive bad frames on a stuck IRQ.
                pointer.reset_motion();
                super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
                errors += 1;
                if errors >= 4 {
                    break;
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
        arm(t.gsi);
    }
    super::mouse::inject_relative(0, 0, 0, 0, &mut buttons);
    None
}

pub extern "C" fn worker() {
    let target = CANDIDATE.lock().take();
    if let Some(t) = target {
        let _ = run(t);
        if GSI.load(Ordering::Acquire) == t.gsi {
            ioapic::mask(t.gsi);
        }
        ONLINE.store(false, Ordering::Release);
        crate::serial_verbose_println!("I2C-HID: input path inactive");
    }
    crate::task::scheduler::exit_current(0);
}
