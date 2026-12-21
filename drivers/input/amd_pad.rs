//! AMD FCH GPIO input sampling and PSP doorbell arbitration.
//! Single HID worker, no IRQ or scheduler lock held during a request.

/// The supported AMD FCH register file starts at FED81500. Pin 63 is the
/// interrupt master register, and the final words contain bank status.
pub fn pin_offset(pin: u16, length: u64) -> Option<u32> {
    let offset = u32::from(pin) * 4;
    (pin != 63 && offset < 0x2f8 && u64::from(offset) + 4 <= length).then_some(0x500 + offset)
}

/// Never drive the line or acknowledge another device's interrupt.
/// The firmware specifies which level signals a report.
pub fn asserted(value: u32, active_high: bool) -> Option<bool> {
    if value & ((1 << 23) | (1 << 25)) != 0 {
        return None;
    }
    Some((value & (1 << 16) != 0) == active_high)
}

pub trait Doorbell {
    fn status(&mut self) -> u32;
    fn issue(&mut self, release: bool);
    fn pause(&mut self);
}

fn ready(port: &mut impl Doorbell) -> Option<u8> {
    for _ in 0..500 {
        let v = port.status();
        if v & (1 << 30) != 0 {
            return None;
        }
        if v & (1 << 31) != 0 {
            return Some(v as u8);
        }
        port.pause();
    }
    None
}

fn request(port: &mut impl Doorbell, release: bool) -> bool {
    for _ in 0..4 {
        if ready(port).is_none() {
            return false;
        }
        port.issue(release);
        match ready(port) {
            Some(0) => return true,
            Some(1) => port.pause(),
            _ => return false,
        }
    }
    false
}

pub struct Arbiter<P> {
    port: P,
    failed: bool,
}

impl<P: Doorbell> Arbiter<P> {
    pub fn new(port: P) -> Self {
        Self {
            port,
            failed: false,
        }
    }

    /// The caller always attempts a sleep command during error cleanup.
    /// Suppress further transfers if arbitration has become uncertain.
    pub fn transfer(&mut self, operation: impl FnOnce() -> bool) -> bool {
        if self.failed || !request(&mut self.port, false) {
            self.failed = true;
            return false;
        }
        let ok = operation();
        self.failed = !request(&mut self.port, true);
        ok && !self.failed
    }
}

pub fn platform_page(low: u32, high: u32) -> Option<u64> {
    let upper = match low & 15 {
        0 => 0,
        4 => u64::from(high) << 32,
        _ => return None,
    };
    let base = upper | u64::from(low & !15);
    (base >= 0x100000 && base & 0x1ffff == 0 && base < 1 << 52).then_some(base + 0x10000)
}

pub fn mailbox_reply(expected: u64, actual: u64, result: u32, payload: u32) -> u32 {
    if actual != expected || result & (1 << 30) != 0 {
        return u32::MAX;
    }
    let code = if result & 0xffff != 0 {
        result & 0xffff
    } else {
        payload
    };
    if code > 255 {
        return u32::MAX;
    }
    (1 << 31) | code
}
