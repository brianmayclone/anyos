//! AML-evaluated HID-over-I2C discovery. Called once by the input worker.
use crate::drivers::input::i2c_hid::gpio;

pub(crate) enum Interrupt {
    Direct(u32),
    Gpio(gpio::Target),
}

pub(crate) struct Device {
    pub slot: u8,
    pub function: u8,
    pub address: u8,
    pub descriptor: u16,
    pub hz: u32,
    pub interrupt: Interrupt,
}

#[repr(C)]
#[derive(Default)]
struct PadInfo {
    regions: [[u64; 2]; 4],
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
}

extern "C" {
    fn anyos_pad_discover(out: *mut PadInfo, found: *mut u8) -> u32;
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

pub(crate) fn discover() -> Result<Option<Device>, u32> {
    if super::acpi_pm::rsdp_phys().is_none() {
        return Err(u32::MAX);
    }
    let mut info = PadInfo::default();
    let mut found = 0;
    let status = unsafe { anyos_pad_discover(&mut info, &mut found) };
    if status != 0 {
        return Err(status);
    }
    if found == 0 {
        return Ok(None);
    }
    let interrupt = if info.gpio != 0 {
        Interrupt::Gpio(gpio::Target {
            controller: info.controller,
            regions: info.regions.map(|[base, length]| (base, length)),
            gsi: info.gsi,
            pin: info.pin,
            shared_parent: info.shared_parent != 0,
        })
    } else {
        Interrupt::Direct(info.gsi)
    };
    Ok(Some(Device {
        slot: info.slot,
        function: info.function,
        address: info.address,
        descriptor: info.descriptor,
        hz: info.hz,
        interrupt,
    }))
}
