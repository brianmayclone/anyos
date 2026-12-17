//! HID-over-I2C framing and touchpad input. A board must provide the ACPI
//! bus, address, descriptor register, reset completion and interrupt source.
//! SMBus-only hosts cannot execute these combined transactions.
use super::pointer::{Kind, Pointer};
use crate::sync::spinlock::Spinlock;
use alloc::vec;
use alloc::vec::Vec;

// ── I2C-HID Protocol Constants ──────────────────────────────────────────────

/// I2C-HID register addresses (from HID descriptor)
const I2C_HID_DESC_REGISTER: u16 = 0x0001; // Default, overridden by ACPI
const I2C_HID_REPORT_DESC_REG: u16 = 0x0002;
const I2C_HID_INPUT_REG: u16 = 0x0003;
const I2C_HID_OUTPUT_REG: u16 = 0x0004;
const I2C_HID_COMMAND_REG: u16 = 0x0005;
const I2C_HID_DATA_REG: u16 = 0x0006;

/// I2C-HID commands (written to command register)
const CMD_RESET: u8 = 0x01;
const CMD_GET_REPORT: u8 = 0x02;
const CMD_SET_REPORT: u8 = 0x03;
const CMD_SET_POWER: u8 = 0x08;

/// Power states
const POWER_ON: u8 = 0x00;
const POWER_SLEEP: u8 = 0x01;

// ── I2C-HID Descriptor (returned by device at desc register) ────────────────

/// The HID descriptor returned by the I2C device.
/// 30 bytes, defines register addresses and report sizes.
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, Default)]
pub struct I2cHidDescriptor {
    pub desc_length: u16,        // Total descriptor length (should be 30)
    pub bcd_version: u16,        // I2C-HID version (0x0100 = 1.0)
    pub report_desc_length: u16, // Length of HID report descriptor
    pub report_desc_register: u16,
    pub input_register: u16,
    pub max_input_length: u16,
    pub output_register: u16,
    pub max_output_length: u16,
    pub command_register: u16,
    pub data_register: u16,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version_id: u16,
    pub reserved: u32,
}

struct I2cHidDevice {
    i2c_addr: u8,
    irq: u8,
    hid_desc: I2cHidDescriptor,
    pointer: Pointer,
    buttons: u8,
}

static DEVICES: Spinlock<Vec<I2cHidDevice>> = Spinlock::new(Vec::new());

// ── I2C Transport ───────────────────────────────────────────────────────────

/// Read bytes from an I2C-HID device register.
/// Uses the kernel's SMBus/I2C driver for the actual bus transaction.
fn i2c_read_register(i2c_addr: u8, register: u16, buf: &mut [u8]) -> bool {
    // Write the 2-byte register address, then read the response
    let reg_bytes = register.to_le_bytes();
    crate::drivers::i2c::write_then_read(i2c_addr, &reg_bytes, buf)
}

/// Write bytes to an I2C-HID device.
fn i2c_write(i2c_addr: u8, data: &[u8]) -> bool {
    crate::drivers::i2c::write(i2c_addr, data)
}

/// For SET_POWER and RESET the argument precedes the opcode.
fn send_command(addr: u8, reg: u16, opcode: u8, argument: u8) -> bool {
    let [lo, hi] = reg.to_le_bytes();
    i2c_write(addr, &[lo, hi, argument, opcode])
}

// ── Device Initialization ───────────────────────────────────────────────────

/// Initialize an I2C-HID device at the given address.
/// Requires a controller with repeated-start support.
pub fn probe_device(i2c_addr: u8, desc_register: u16, irq: u8) -> bool {
    crate::serial_println!(
        "  I2C-HID: probing addr={:#04x} desc_reg={:#06x} irq={}",
        i2c_addr,
        desc_register,
        irq
    );

    // Read HID descriptor
    let mut desc_buf = [0u8; 30];
    if !i2c_read_register(i2c_addr, desc_register, &mut desc_buf) {
        crate::serial_println!("  I2C-HID: failed to read descriptor");
        return false;
    }

    let hid_desc: I2cHidDescriptor =
        unsafe { core::ptr::read_unaligned(desc_buf.as_ptr() as *const _) };

    // Copy fields out of packed struct to avoid unaligned references
    let desc_len = { hid_desc.desc_length };
    let bcd_ver = { hid_desc.bcd_version };
    let vid = { hid_desc.vendor_id };
    let pid = { hid_desc.product_id };
    let ver = { hid_desc.version_id };
    let rd_length = { hid_desc.report_desc_length };

    if desc_len != 30 || bcd_ver != 0x100 || hid_desc.max_input_length < 3 {
        crate::serial_println!(
            "  I2C-HID: invalid descriptor (len={}, ver={:#06x})",
            desc_len,
            bcd_ver
        );
        return false;
    }

    crate::serial_println!(
        "  I2C-HID: VID={:#06x} PID={:#06x} ver={:#06x} report_desc_len={}",
        vid,
        pid,
        ver,
        rd_length
    );

    if !send_command(i2c_addr, hid_desc.command_register, CMD_SET_POWER, POWER_ON)
        || !send_command(i2c_addr, hid_desc.command_register, CMD_RESET, 0)
    {
        return false;
    }
    // Reset completes with a zero-length input report.
    let mut reset = [0xffu8; 2];
    let mut complete = false;
    for _ in 0..50 {
        crate::arch::x86::pit::delay_ms(2);
        if i2c_read_register(i2c_addr, hid_desc.input_register, &mut reset) && reset == [0, 0] {
            complete = true;
            break;
        }
    }
    if !complete {
        return false;
    }
    // Read HID report descriptor
    let rd_len = rd_length as usize;
    if rd_len == 0 || rd_len > 4096 {
        crate::serial_println!("  I2C-HID: invalid report desc length {}", rd_len);
        return false;
    }

    let mut report_desc = vec![0u8; rd_len];
    let rd_register = { hid_desc.report_desc_register };
    if !i2c_read_register(i2c_addr, rd_register, &mut report_desc) {
        crate::serial_println!("  I2C-HID: failed to read report descriptor");
        return false;
    }

    let Some(pointer) = Pointer::parse(&report_desc) else {
        return false;
    };
    if pointer.kind != Kind::Touchpad
        || pointer.bytes() + 2 > usize::from(hid_desc.max_input_length)
    {
        return false;
    }
    DEVICES.lock().push(I2cHidDevice {
        i2c_addr,
        irq,
        hid_desc,
        pointer,
        buttons: 0,
    });
    true
}

pub fn handle_input_report(i2c_addr: u8, report: &[u8]) {
    let mut devs = DEVICES.lock();
    let dev = match devs.iter_mut().find(|d| d.i2c_addr == i2c_addr) {
        Some(d) => d,
        None => return,
    };

    if report.len() < 2 {
        return;
    }

    // First 2 bytes = report length (I2C-HID framing)
    let report_len = u16::from_le_bytes([report[0], report[1]]) as usize;
    if report_len < 3 || report_len > report.len() {
        return;
    }
    let data = &report[2..report_len]; // Skip length prefix

    if report_len > usize::from(dev.hid_desc.max_input_length) {
        return;
    }
    let screen = super::vmmouse::get_screen_size_pub();
    if let Some((dx, dy, dz, buttons)) = dev.pointer.decode(data, screen) {
        super::mouse::inject_relative(dx, dy, dz, buttons, &mut dev.buttons);
    }
}

pub fn is_available() -> bool {
    !DEVICES.lock().is_empty()
}

/// Get the number of registered I2C-HID devices.
pub fn device_count() -> usize {
    DEVICES.lock().len()
}
