//! USB HID boot and report keyboards, mice and descriptor-based pointers.
//! Interrupt IN supplies reports. Only transfer sizes may be logged.
use super::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

// ── HID Device Registry ─────────────────────────

/// HID device type — determines report format.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HidType {
    Keyboard, // boot protocol=1, 8-byte reports
    ReportKeyboard(keyboard::Report),
    Mouse,    // boot protocol=2, 3-4 byte relative reports
    Pointer,  // report protocol mouse, tablet or touchpad
    Consumer, // only the volume keys of a keyboard
}

use crate::drivers::input::pointer::{Kind, Pointer};

fn report_descriptor(dev: &UsbDevice, iface: &UsbInterface) -> Option<Vec<u8>> {
    let mut raw = dev.config_raw.as_slice();
    let mut selected = false;
    while !raw.is_empty() {
        let n = usize::from(raw[0]);
        if n < 2 {
            return None;
        }
        let d = raw.get(..n)?;
        if d[1] == 4 {
            selected = n >= 9 && d[2] == iface.number && d[3] == 0;
        }
        if selected && d[1] == 0x21 && n >= 9 && d[5] > 0 && d[6] == 0x22 {
            let len = u16::from_le_bytes([d[7], d[8]]);
            if !(1..=4096).contains(&len) {
                return None;
            }
            let setup = SetupPacket {
                bm_request_type: 0x81,
                b_request: 6,
                w_value: 0x2200,
                w_index: iface.number.into(),
                w_length: len,
            };
            let desc = super::hid_control_transfer(
                dev.address,
                dev.controller,
                dev.speed,
                dev.max_packet_size,
                &setup,
                true,
                len,
            )
            .ok()?;
            if desc.len() != len as usize {
                return None;
            }
            return Some(desc);
        }
        raw = &raw[n..];
    }
    None
}

fn report_pointer(dev: &UsbDevice, iface: &UsbInterface, max: usize, desc: &[u8]) -> Option<Pointer> {
    let layout = Pointer::parse(desc)?;
    if layout.bytes() > max {
        return Pointer::mouse(desc).filter(|m| m.bytes() <= max);
    }
    if let Some(id) = layout.mode_id {
        let set_mode = SetupPacket {
            bm_request_type: 0x21,
            b_request: 9,
            w_value: 0x0300 | id as u16,
            w_index: iface.number as u16,
            w_length: 2,
        };
        let result = match dev.controller {
            ControllerType::Xhci => super::xhci::class_control_out(dev.address, &set_mode, &[id, 3]),
            #[cfg(target_arch = "x86_64")]
            ControllerType::Ohci => super::ohci::class_control_out(
                dev.address, dev.speed, dev.max_packet_size, &set_mode, &[id, 3],
            ),
            _ => Err("class control OUT unavailable"),
        };
        if result.is_err() {
            return Pointer::mouse(desc).filter(|m| m.bytes() <= max);
        }
    }
    Some(layout)
}

mod consumer;
mod keyboard;
mod held;
pub(crate) use held::Keyboard as ExternalKeyboard;

/// Share key ownership with other transports. Pass an all-zero report on detach.
pub(crate) fn external_keyboard(state: &mut ExternalKeyboard, keys: &[u8]) {
    HELD.lock().update(state, keys, emit_key);
}

static HELD: Spinlock<held::Held> = Spinlock::new(held::Held([0; 256]));

struct HidDevice {
    touchpad_bit: u32,
    pointer: Option<Pointer>,
    buttons: u8,
    address: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    hid_type: HidType,
    int_endpoint: u8,    // interrupt IN endpoint address (e.g. 0x81)
    int_max_packet: u16, // max packet size for interrupt endpoint
    data_toggle: u8,     // DATA0/DATA1 toggle for interrupt transfers
    keyboard: held::Keyboard,
    /// Lights as last sent, bit 0 Num Lock, bit 1 Caps Lock. None: not sent
    /// yet. Only the boot protocol states the format in advance.
    lights: Option<u8>,
    interface: u8,
    control_max: u16,
    /// Volume keys, beside whatever else the interface reports
    consumer: Option<consumer::Report>,
}

static HID_DEVICES: Spinlock<Vec<HidDevice>> = Spinlock::new(Vec::new());

// Read-mostly snapshot for desktop device notifications. Serialize updates
// with HID_DEVICES and keep the assigned slot stable until disconnect.
static TOUCHPADS: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

pub(crate) fn touchpad_mask() -> u32 {
    TOUCHPADS.load(core::sync::atomic::Ordering::Acquire)
}

/// Called when a HID interface is detected during USB enumeration.
/// Accepts boot protocol keyboards/mice (subclass=1) and tablets (subclass=0).
pub fn probe(dev: &UsbDevice, iface: &UsbInterface) -> bool {
    // Find interrupt IN endpoint — required for all HID devices
    let int_ep = match iface
        .endpoints
        .iter()
        .find(|ep| (ep.attributes & 0x03) == 3 && (ep.address & 0x80) != 0)
    {
        Some(ep) => ep,
        None => {
            crate::serial_verbose_println!("  USB HID: no interrupt IN endpoint, skipping");
            return false;
        }
    };

    if iface.alternate != 0 || !matches!(int_ep.max_packet_size, 1..=1024) {
        return false;
    }
    let mut pointer = None;
    let mut volume = None;
    // Determine device type
    let hid_type = match (iface.subclass, iface.protocol) {
        (1, 1) if int_ep.max_packet_size >= 8 => HidType::Keyboard,
        (1, 2) if int_ep.max_packet_size >= 3 => {
            // A precision touchpad can advertise a boot mouse for firmware.
            // Retain boot protocol for conventional mice and failed upgrades.
            pointer = report_descriptor(dev, iface)
                .and_then(|desc| report_pointer(dev, iface, int_ep.max_packet_size as usize, &desc))
                .filter(|p| p.kind == Kind::Touchpad);
            if pointer.is_some() {
                HidType::Pointer
            } else {
                HidType::Mouse
            }
        }
        (0, 0) => {
            let Some(desc) = report_descriptor(dev, iface) else { return false };
            let max = usize::from(int_ep.max_packet_size);
            volume = consumer::Report::parse(&desc);
            if let Some(keys) = keyboard::Report::parse(&desc, max) {
                HidType::ReportKeyboard(keys)
            } else if let Some(layout) = report_pointer(dev, iface, max, &desc) {
                pointer = Some(layout);
                HidType::Pointer
            } else if volume.is_some() {
                HidType::Consumer
            } else {
                #[cfg(target_arch = "aarch64")]
                return false;
                #[cfg(target_arch = "x86_64")]
                return super::gamepad::probe(dev, iface, desc);
            }
        }
        _ => {
            crate::serial_verbose_println!(
                "  USB HID: unknown sub={} proto={}, skipping",
                iface.subclass,
                iface.protocol
            );
            return false;
        }
    };

    let type_name = match hid_type {
        HidType::Keyboard | HidType::ReportKeyboard(_) => "Keyboard",
        HidType::Mouse => "Mouse",
        HidType::Consumer => "Volume keys",
        HidType::Pointer if pointer.as_ref().is_some_and(|p| p.kind == Kind::Touchpad) => {
            "Touchpad"
        }
        HidType::Pointer => "Pointer",
    };

    // Set boot protocol for boot-interface devices (keyboard/mouse)
    if matches!(hid_type, HidType::Keyboard | HidType::Mouse) {
        let set_protocol = SetupPacket {
            bm_request_type: 0x21,
            b_request: 0x0B, // SET_PROTOCOL
            w_value: 0,      // 0 = Boot Protocol
            w_index: iface.number as u16,
            w_length: 0,
        };
        let _ = super::hid_control_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.max_packet_size,
            &set_protocol,
            false,
            0,
        );
    }

    // Set idle rate to 0 (report only on change) — reduces USB traffic
    let set_idle = SetupPacket {
        bm_request_type: 0x21,
        b_request: 0x0A, // SET_IDLE
        w_value: 0,      // duration=0 (indefinite), report_id=0
        w_index: iface.number as u16,
        w_length: 0,
    };
    let _ = super::hid_control_transfer(
        dev.address,
        dev.controller,
        dev.speed,
        dev.max_packet_size,
        &set_idle,
        false,
        0,
    );

    let mut hid_dev = HidDevice {
        touchpad_bit: 0,
        pointer,
        buttons: 0,
        address: dev.address,
        controller: dev.controller,
        speed: dev.speed,
        hid_type,
        int_endpoint: int_ep.address,
        int_max_packet: int_ep.max_packet_size,
        data_toggle: 0,
        keyboard: held::Keyboard::default(),
        lights: None,
        interface: iface.number,
        control_max: dev.max_packet_size,
        consumer: volume,
    };

    {
        let mut devices = HID_DEVICES.lock();
        if hid_dev
            .pointer
            .as_ref()
            .is_some_and(|p| p.kind == Kind::Touchpad)
        {
            let free = !touchpad_mask();
            hid_dev.touchpad_bit = free & free.wrapping_neg();
            TOUCHPADS.fetch_or(hid_dev.touchpad_bit, core::sync::atomic::Ordering::Release);
        }
        devices.push(hid_dev);
    }
    crate::serial_println!(
        "[USB-HID] registered {} (addr={}, ep={:#04x}, {:?})",
        type_name,
        dev.address,
        int_ep.address,
        dev.controller,
    );
    true
}

/// Whether it is the only thing that moves the pointer. Without one nobody gets
/// out of the window of a machine that has taken it.
#[cfg(target_arch = "x86_64")]
pub(super) fn last_pointer(dev: &UsbDevice) -> bool {
    use crate::drivers::input::{i2c_hid, mouse};
    let own = |d: &HidDevice| d.controller == dev.controller && d.address == dev.address;
    let moves = |d: &&HidDevice| matches!(d.hid_type, HidType::Mouse | HidType::Pointer);
    let devices = HID_DEVICES.lock();
    devices.iter().filter(moves).any(own)
        && devices.iter().filter(moves).all(own)
        && !i2c_hid::is_available()
        && !mouse::ps2_in_use()
}

/// Bit 0 for a keyboard, bit 1 for something that moves the pointer
pub(crate) fn connected() -> u32 {
    HID_DEVICES.lock().iter().fold(0, |found, d| {
        found | match d.hid_type {
            HidType::Keyboard | HidType::ReportKeyboard(_) => 1,
            HidType::Mouse | HidType::Pointer => 2,
            HidType::Consumer => 0,
        }
    })
}

/// Whether it has keys that the system uses
pub(super) fn has_keyboard(dev: &UsbDevice) -> bool {
    HID_DEVICES.lock().iter().any(|d| {
        d.controller == dev.controller
            && d.address == dev.address
            && matches!(d.hid_type, HidType::Keyboard | HidType::ReportKeyboard(_) | HidType::Consumer)
    })
}

pub(super) fn disconnect(dev: &UsbDevice) {
    let mut devices = HID_DEVICES.lock();
    let keep = |d: &HidDevice| d.controller != dev.controller || d.address != dev.address;
    let mut previous = devices.iter().fold(0, |mask, d| mask | d.buttons);
    devices.retain_mut(|d| {
        if keep(d) {
            return true;
        }
        if matches!(d.hid_type, HidType::Keyboard | HidType::ReportKeyboard(_)) {
            HELD.lock().update(&mut d.keyboard, &[0; 8], emit_key);
        }
        if let Some(keys) = d.consumer.as_mut() {
            keys.release(emit_extended);
        }
        false
    });
    let buttons = devices.iter().fold(0, |mask, d| mask | d.buttons);
    if previous != buttons {
        crate::drivers::input::mouse::inject_relative(0, 0, 0, buttons, &mut previous);
    }
    let mask = devices.iter().fold(0, |mask, d| mask | d.touchpad_bit);
    TOUCHPADS.store(mask, core::sync::atomic::Ordering::Release);
}

/// Per-device debug counters (first N events logged).
struct PollDebug {
    ok_count: u32,
    nak_count: u32,
    err_count: u32,
    logged: bool,
}

static POLL_DEBUG: Spinlock<[PollDebug; 4]> = Spinlock::new([
    PollDebug {
        ok_count: 0,
        nak_count: 0,
        err_count: 0,
        logged: false,
    },
    PollDebug {
        ok_count: 0,
        nak_count: 0,
        err_count: 0,
        logged: false,
    },
    PollDebug {
        ok_count: 0,
        nak_count: 0,
        err_count: 0,
        logged: false,
    },
    PollDebug {
        ok_count: 0,
        nak_count: 0,
        err_count: 0,
        logged: false,
    },
]);

/// Bring the lights of the keyboards in line, one keyboard per call.
fn update_lights() {
    let state = crate::drivers::input::keyboard::modifiers();
    let lights = state.num_lock as u8 | (state.caps_lock as u8) << 1;
    let mut devices = HID_DEVICES.lock();
    let Some(d) = devices.iter_mut().find(|d| {
        matches!(d.hid_type, HidType::Keyboard)
            && matches!(d.controller, ControllerType::Xhci | ControllerType::Ohci)
            && d.lights != Some(lights)
    }) else {
        return;
    };
    // Also when it fails: a keyboard that refuses is not asked again until
    // the next change.
    d.lights = Some(lights);
    let (address, controller, speed, max) = (d.address, d.controller, d.speed, d.control_max);
    let setup = SetupPacket {
        bm_request_type: 0x21,
        b_request: 9,    // SET_REPORT
        w_value: 0x0200, // output report without a number
        w_index: d.interface as u16,
        w_length: 1,
    };
    drop(devices);
    let _ = match controller {
        ControllerType::Xhci => super::xhci::class_control_out(address, &setup, &[lights]),
        #[cfg(target_arch = "aarch64")]
        _ => Err("class control OUT unavailable"),
        #[cfg(target_arch = "x86_64")]
        _ => super::ohci::class_control_out(address, speed, max, &setup, &[lights]),
    };
}

/// Poll all registered HID devices via interrupt IN transfers.
/// Called from the USB poll thread at ~10ms intervals.
pub fn poll_all() {
    update_lights();
    let mut devs = HID_DEVICES.lock();
    for idx in 0..devs.len() {
        let dev = &mut devs[idx];
        let mut buf = [0u8; 1024];
        let max = (dev.int_max_packet as usize).min(buf.len());

        match super::interrupt_in_transfer(
            dev.address,
            dev.controller,
            dev.speed,
            dev.int_endpoint,
            dev.int_max_packet,
            &mut dev.data_toggle,
            &mut buf[..max],
        ) {
            Ok(n) if n > 0 && n <= max => {
                // Debug: log first successful data for each device
                if idx < 4 {
                    let mut dbg = POLL_DEBUG.lock();
                    dbg[idx].ok_count += 1;
                    if dbg[idx].ok_count <= 2 {
                        crate::serial_println!(
                            "[USB-HID] dev {} ({:?}) data: n={}",
                            dev.address,
                            dev.hid_type,
                            n,
                        );
                    }
                }
                let others = devs
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != idx)
                    .fold(0, |mask, (_, d)| mask | d.buttons);
                let dev = &mut devs[idx];
                let mut previous = others | dev.buttons;
                if let Some(keys) = dev.consumer.as_mut() {
                    keys.input(&buf[..n], emit_extended);
                }
                match dev.hid_type {
                    HidType::Keyboard if n >= 8 => {
                        HELD.lock().update(&mut dev.keyboard, &buf[..n], emit_key);
                    }
                    HidType::ReportKeyboard(layout) => {
                        if let Some(keys) = layout.input(&buf[..n]) {
                            if layout.is_bitmap() {
                                HELD.lock().update_bitmap(&mut dev.keyboard, keys, emit_key);
                            } else {
                                HELD.lock().update(&mut dev.keyboard, keys, emit_key);
                            }
                        }
                    }
                    HidType::Mouse => {
                        if n >= 3 {
                            let dz = if n >= 4 { -(buf[3] as i8 as i32) } else { 0 };
                            dev.buttons = buf[0] & 7;
                            crate::drivers::input::mouse::inject_relative(
                                buf[1] as i8 as i32,
                                buf[2] as i8 as i32,
                                dz,
                                others | dev.buttons,
                                &mut previous,
                            );
                        }
                    }
                    HidType::Pointer => {
                        let Some(p) = dev.pointer.as_mut() else {
                            continue;
                        };
                        #[cfg(target_arch = "aarch64")]
                        let screen = crate::drivers::framebuffer::info()
                            .map(|fb| (fb.width, fb.height)).unwrap_or_default();
                        #[cfg(target_arch = "x86_64")]
                        let screen = crate::drivers::input::vmmouse::get_screen_size_pub();
                        let Some((x, y, dz, buttons)) = p.decode(&buf[..n], screen) else {
                            continue;
                        };
                        use crate::drivers::input::mouse;
                        dev.buttons = buttons & 7;
                        let buttons = others | dev.buttons;
                        if p.kind == Kind::Tablet {
                            #[cfg(target_arch = "aarch64")]
                            {
                                mouse::inject_absolute(x, y, buttons);
                                mouse::inject_relative(0, 0, dz, buttons, &mut previous);
                                continue;
                            }
                            #[cfg(target_arch = "x86_64")]
                            mouse::inject_absolute(
                                x,
                                y,
                                mouse::MouseButtons {
                                    left: buttons & 1 != 0,
                                    right: buttons & 2 != 0,
                                    middle: buttons & 4 != 0,
                                },
                            );
                            #[cfg(target_arch = "x86_64")]
                            { previous = buttons; }
                            #[cfg(target_arch = "x86_64")]
                            if dz != 0 {
                                mouse::inject_relative(0, 0, dz, buttons, &mut previous);
                            }
                        } else {
                            mouse::inject_relative(x, y, dz, buttons, &mut previous);
                        }
                    }
                    _ => {}
                }
            }
            Ok(_) => {
                // NAK or short — log summary after 500 polls (~5s)
                if idx < 4 {
                    let mut dbg = POLL_DEBUG.lock();
                    dbg[idx].nak_count += 1;
                    if dbg[idx].nak_count == 500 && !dbg[idx].logged {
                        dbg[idx].logged = true;
                        crate::serial_println!(
                            "[USB-HID] dev {} ({:?}) 500 NAKs, {} ok, {} err",
                            dev.address,
                            dev.hid_type,
                            dbg[idx].ok_count,
                            dbg[idx].err_count
                        );
                    }
                }
            }
            Err(_e) => {
                if let Some(pointer) = dev.pointer.as_mut() {
                    pointer.reset_motion();
                }
                if idx < 4 {
                    let mut dbg = POLL_DEBUG.lock();
                    dbg[idx].err_count += 1;
                    if dbg[idx].err_count <= 3 {
                        crate::serial_println!(
                            "[USB-HID] dev {} ({:?}) int xfer err: {}",
                            dev.address,
                            dev.hid_type,
                            _e
                        );
                    }
                }
            }
        }
    }
}

// ── Boot Protocol Report Parsing ───────────────

/// HID modifier key bits (byte 0 of boot keyboard report).
const MOD_LEFT_CTRL: u8 = 1 << 0;
const MOD_LEFT_SHIFT: u8 = 1 << 1;
const MOD_LEFT_ALT: u8 = 1 << 2;
#[allow(dead_code)]
const MOD_LEFT_GUI: u8 = 1 << 3;
const MOD_RIGHT_CTRL: u8 = 1 << 4;
const MOD_RIGHT_SHIFT: u8 = 1 << 5;
const MOD_RIGHT_ALT: u8 = 1 << 6;
#[allow(dead_code)]
const MOD_RIGHT_GUI: u8 = 1 << 7;

/// Modifier bit → PS/2 scancode mapping (make code; release = | 0x80).
/// Third element: if true, send 0xE0 prefix before the scancode so the keyboard
/// driver distinguishes Right Alt (AltGr) / Right Ctrl from their left counterparts.
const MOD_SCANCODES: [(u8, u8, bool); 6] = [
    (MOD_LEFT_CTRL, 0x1D, false),
    (MOD_LEFT_SHIFT, 0x2A, false),
    (MOD_LEFT_ALT, 0x38, false),
    (MOD_RIGHT_CTRL, 0x1D, true), // E0 prefix — Right Ctrl
    (MOD_RIGHT_SHIFT, 0x36, false),
    (MOD_RIGHT_ALT, 0x38, true), // E0 prefix — Right Alt (AltGr)
];

/// Convert a USB HID usage code to a PS/2 scancode.
/// Returns `(scancode, needs_e0)`. `needs_e0 = true` means the caller must
/// send 0xE0 prefix before the scancode (navigation cluster, keypad specials).
fn hid_usage_to_scancode(usage: u8) -> Option<(u8, bool)> {
    // USB HID Usage Table → PS/2 Scancode Set 1
    // (scancode, needs_e0_prefix)
    match usage {
        0x00 | 0x01 => None, // No key / Error rollover

        // ── Letters (A-Z) ────────────────────────────
        0x04 => Some((0x1E, false)), // A
        0x05 => Some((0x30, false)), // B
        0x06 => Some((0x2E, false)), // C
        0x07 => Some((0x20, false)), // D
        0x08 => Some((0x12, false)), // E
        0x09 => Some((0x21, false)), // F
        0x0A => Some((0x22, false)), // G
        0x0B => Some((0x23, false)), // H
        0x0C => Some((0x17, false)), // I
        0x0D => Some((0x24, false)), // J
        0x0E => Some((0x25, false)), // K
        0x0F => Some((0x26, false)), // L
        0x10 => Some((0x32, false)), // M
        0x11 => Some((0x31, false)), // N
        0x12 => Some((0x18, false)), // O
        0x13 => Some((0x19, false)), // P
        0x14 => Some((0x10, false)), // Q
        0x15 => Some((0x13, false)), // R
        0x16 => Some((0x1F, false)), // S
        0x17 => Some((0x14, false)), // T
        0x18 => Some((0x16, false)), // U
        0x19 => Some((0x2F, false)), // V
        0x1A => Some((0x11, false)), // W
        0x1B => Some((0x2D, false)), // X
        0x1C => Some((0x15, false)), // Y
        0x1D => Some((0x2C, false)), // Z

        // ── Numbers (1-0) ────────────────────────────
        0x1E => Some((0x02, false)), // 1
        0x1F => Some((0x03, false)), // 2
        0x20 => Some((0x04, false)), // 3
        0x21 => Some((0x05, false)), // 4
        0x22 => Some((0x06, false)), // 5
        0x23 => Some((0x07, false)), // 6
        0x24 => Some((0x08, false)), // 7
        0x25 => Some((0x09, false)), // 8
        0x26 => Some((0x0A, false)), // 9
        0x27 => Some((0x0B, false)), // 0

        // ── Control keys ─────────────────────────────
        0x28 => Some((0x1C, false)), // Enter
        0x29 => Some((0x01, false)), // Escape
        0x2A => Some((0x0E, false)), // Backspace
        0x2B => Some((0x0F, false)), // Tab
        0x2C => Some((0x39, false)), // Space

        // ── Symbols ──────────────────────────────────
        0x2D => Some((0x0C, false)), // - _
        0x2E => Some((0x0D, false)), // = +
        0x2F => Some((0x1A, false)), // [ {
        0x30 => Some((0x1B, false)), // ] }
        0x31 => Some((0x2B, false)), // \ |
        0x32 => Some((0x2B, false)), // Non-US # ~ (ISO, same PS/2 scancode as \)
        0x33 => Some((0x27, false)), // ; :
        0x34 => Some((0x28, false)), // ' "
        0x35 => Some((0x29, false)), // ` ~
        0x36 => Some((0x33, false)), // , <
        0x37 => Some((0x34, false)), // . >
        0x38 => Some((0x35, false)), // / ?

        // ── Lock keys ────────────────────────────────
        0x39 => Some((0x3A, false)), // Caps Lock
        0x47 => Some((0x46, false)), // Scroll Lock
        0x53 => Some((0x45, false)), // Num Lock

        // ── Function keys (F1-F12) ───────────────────
        0x3A => Some((0x3B, false)), // F1
        0x3B => Some((0x3C, false)), // F2
        0x3C => Some((0x3D, false)), // F3
        0x3D => Some((0x3E, false)), // F4
        0x3E => Some((0x3F, false)), // F5
        0x3F => Some((0x40, false)), // F6
        0x40 => Some((0x41, false)), // F7
        0x41 => Some((0x42, false)), // F8
        0x42 => Some((0x43, false)), // F9
        0x43 => Some((0x44, false)), // F10
        0x44 => Some((0x57, false)), // F11
        0x45 => Some((0x58, false)), // F12

        // ── Print Screen / Pause ─────────────────────
        0x46 => Some((0x37, true)), // Print Screen (E0 37)
        0x48 => Some((0x45, true)), // Pause/Break  (simplified as E0 45)

        // ── Navigation cluster (E0-prefixed) ─────────
        0x49 => Some((0x52, true)), // Insert    (E0 52)
        0x4A => Some((0x47, true)), // Home      (E0 47)
        0x4B => Some((0x49, true)), // Page Up   (E0 49)
        0x4C => Some((0x53, true)), // Delete    (E0 53)
        0x4D => Some((0x4F, true)), // End       (E0 4F)
        0x4E => Some((0x51, true)), // Page Down (E0 51)

        // ── Arrow keys (E0-prefixed) ─────────────────
        0x4F => Some((0x4D, true)), // Right Arrow (E0 4D)
        0x50 => Some((0x4B, true)), // Left Arrow  (E0 4B)
        0x51 => Some((0x50, true)), // Down Arrow  (E0 50)
        0x52 => Some((0x48, true)), // Up Arrow    (E0 48)

        // ── Keypad ───────────────────────────────────
        0x54 => Some((0x35, true)),  // Keypad /     (E0 35)
        0x55 => Some((0x37, false)), // Keypad *     (37, no E0)
        0x56 => Some((0x4A, false)), // Keypad -
        0x57 => Some((0x4E, false)), // Keypad +
        0x58 => Some((0x1C, true)),  // Keypad Enter (E0 1C)
        0x59 => Some((0x4F, false)), // Keypad 1 / End
        0x5A => Some((0x50, false)), // Keypad 2 / Down
        0x5B => Some((0x51, false)), // Keypad 3 / PgDn
        0x5C => Some((0x4B, false)), // Keypad 4 / Left
        0x5D => Some((0x4C, false)), // Keypad 5
        0x5E => Some((0x4D, false)), // Keypad 6 / Right
        0x5F => Some((0x47, false)), // Keypad 7 / Home
        0x60 => Some((0x48, false)), // Keypad 8 / Up
        0x61 => Some((0x49, false)), // Keypad 9 / PgUp
        0x62 => Some((0x52, false)), // Keypad 0 / Ins
        0x63 => Some((0x53, false)), // Keypad . / Del

        // ── ISO / International ──────────────────────
        0x64 => Some((0x56, false)), // Non-US \ | (ISO key, between LShift and Z)
        0x65 => Some((0x5D, true)),  // Application / Menu (E0 5D)

        _ => None,
    }
}

fn emit_extended(scancode: u8) {
    use crate::drivers::input::keyboard::handle_scancode;
    handle_scancode(0xE0);
    handle_scancode(scancode);
}
fn emit_key(usage: u8, down: bool) {
    let code = if (224..=231).contains(&usage) {
        let bit = 1 << (usage - 224);
        MOD_SCANCODES
            .iter()
            .find(|m| m.0 == bit)
            .map(|m| (m.1, m.2))
    } else {
        hid_usage_to_scancode(usage)
    };
    if let Some((scancode, extended)) = code {
        use crate::drivers::input::keyboard::handle_scancode;
        if extended {
            handle_scancode(0xE0);
        }
        handle_scancode(if down { scancode } else { scancode | 0x80 });
    }
}
