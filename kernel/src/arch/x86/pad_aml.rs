//! One shared AML namespace load for HID-over-I2C, USB4 and battery discovery.
use crate::drivers::input::i2c_hid::gpio;
use alloc::vec::Vec;

#[derive(Clone)]
pub(crate) enum Interrupt {
    Direct(u32),
    /// No interrupt that this kernel can use
    Poll,
    Gpio(gpio::Target),
}

#[derive(Clone)]
pub(crate) struct Device {
    pub arbitrated: bool,
    pub amd_base: Option<u32>,
    pub slot: u8,
    pub function: u8,
    pub address: u8,
    pub descriptor: u16,
    pub hz: u32,
    /// Speaks the protocol of ELAN and has no HID descriptor
    pub elan: bool,
    pub interrupt: Interrupt,
}

#[repr(C)]
#[derive(Clone, Default)]
struct PadInfo {
    regions: [[u64; 2]; 5],
    hz: u32,
    gsi: u32,
    descriptor: u16,
    pin: u16,
    slot: u8,
    function: u8,
    address: u8,
    gpio: u8,
    controller: [u8; 8],
    shared_parent: u8,
    amd_base: u32,
    arbitrated: u8,
    active_high: u8,
    poll: u8,
    elan: u8,
}

extern "C" {
    fn anyos_request_power();
    fn anyos_keyboard_result() -> u8;
    fn anyos_firmware_discover(out: *mut PadInfo, capacity: u32, found: *mut u32, usb4: *mut u8) -> u32;
}

#[no_mangle]
extern "C" fn uacpi_kernel_get_rsdp(out: *mut u64) -> u32 {
    if let Some(address) = super::acpi_pm::rsdp_phys() {
        unsafe { out.write(address) };
        0
    } else {
        6 // UACPI_STATUS_NOT_FOUND
    }
}

pub(crate) fn has_usb4() -> bool {
    crate::drivers::pci::devices().iter().any(|d|
        (d.class_code, d.subclass, d.prog_if) == (12, 3, 0x40))
}

// Boot selects exactly one worker. uACPI state is global.
pub(crate) extern "C" fn firmware_worker() {
    if let Err(status) = scan(false) {
        crate::serial_println!("[ACPI] AML unavailable ({})", status);
    }
    crate::task::scheduler::exit_current(0);
}

/// All input devices at I2C controllers
pub(crate) fn discover() -> Result<Vec<Device>, u32> {
    scan(true)
}

/// As in discover.c
const MAX_DEVICES: usize = 8;

fn scan(pad: bool) -> Result<Vec<Device>, u32> {
    if super::acpi_pm::rsdp_phys().is_none() {
        return Err(u32::MAX);
    }
    let mut info = alloc::vec![PadInfo::default(); MAX_DEVICES];
    let mut found = 0u32;
    let mut offer = 0xff;
    let power = super::acpi_pm::has_power_methods() || super::acpi_pm::events::wanted();
    let status = unsafe {
        if power {
            anyos_request_power();
        }
        anyos_firmware_discover(
            if pad { info.as_mut_ptr() } else { core::ptr::null_mut() },
            if pad { MAX_DEVICES as u32 } else { 0 },
            &mut found,
            if has_usb4() { &mut offer } else { core::ptr::null_mut() },
        )
    };
    // AML runs after scheduler startup. A validated keyboard can recover
    // a skipped probe, but must never reinitialize an active controller.
    let keyboard = unsafe { anyos_keyboard_result() };
    crate::serial_verbose_println!("PS/2 ACPI: {}", match keyboard {
        1 => "enabled, ports 60/64 IRQ1",
        2 => "disabled or _STA unavailable",
        3 => "unsupported resources or enumeration failure",
        4 => "multiple active devices",
        _ => "no confirmed keyboard",
    });
    if keyboard == 1 {
        crate::boot::retry_acpi_keyboard();
    }
    if power {
        crate::task::scheduler::spawn(super::acpi_pm::power_worker, 20, "acpi_power");
    }
    if offer != 0xff {
        crate::serial_println!("[USB4] _OSC query: {}, ownership unchanged", match offer {
            2 => "DP tunneling offered",
            1 => "native support, no DP offer",
            _ => "no confirmed native support",
        });
    }
    if status != 0 {
        return Err(status);
    }
    info.truncate(found as usize);
    Ok(info.into_iter().map(device).collect())
}

fn device(info: PadInfo) -> Device {
    let interrupt = if info.poll != 0 {
        Interrupt::Poll
    } else if info.gpio != 0 {
        Interrupt::Gpio(gpio::Target {
            controller: info.controller,
            regions: core::array::from_fn(|i| (info.regions[i][0], info.regions[i][1])),
            gsi: info.gsi,
            pin: info.pin,
            shared_parent: info.shared_parent != 0,
            active_high: info.active_high != 0,
        })
    } else {
        Interrupt::Direct(info.gsi)
    };
    Device {
        arbitrated: info.arbitrated != 0,
        amd_base: (info.amd_base != 0).then_some(info.amd_base),
        slot: info.slot,
        function: info.function,
        address: info.address,
        descriptor: info.descriptor,
        hz: info.hz,
        elan: info.elan != 0,
        interrupt,
    }
}
