//! Single-controller native HID-over-I2C. Firmware discovery runs in the worker.
//! One worker exclusively owns the mapped controller and HID decoder.
//! The interrupt only masks the active-low line and publishes work.
#[path = "../../../../drivers/input/amd_pad.rs"]
mod amd_pad;
#[path = "../../../../drivers/input/amd_platform.rs"]
mod amd_platform;
mod bus;
mod line;
pub(crate) use bus::used_addresses;
use bus::{controller, unclaimed_controller, windows, Controller, HidBusDriver};
use line::InputLine;
mod designware;
mod event;
mod lpss;
pub(crate) mod window;
pub(crate) mod gpio;
use super::pointer::{precision, Kind, Pointer};
use crate::arch::x86::{pad_aml, pit};
use crate::drivers::{hal, nt::spb, pci};
use crate::sync::spinlock::Spinlock;
use crate::arch::x86::pad_host::DeviceMapping;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

// Diagnostic only. The boot hint never authorizes mapping or PCI writes.
static FIRMWARE_BAR: AtomicU32 = AtomicU32::new(0);
pub(crate) fn note_firmware_bar(nonzero: bool) {
    FIRMWARE_BAR.store(if nonzero { 2 } else { 1 }, Ordering::Relaxed);
}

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

/// Called by the AML candidate scan before invoking device power methods.
#[no_mangle]
extern "C" fn anyos_pad_bus_supported(slot: u8, function: u8) -> u8 {
    if cfg!(feature = "acpi-pad-guest-test") {
        return 1;
    }
    u8::from(unclaimed_controller(slot, function).is_some() || windows(slot, function))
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
