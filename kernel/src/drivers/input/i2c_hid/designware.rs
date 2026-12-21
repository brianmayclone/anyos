//! Single-owner polled DesignWare I2C transfers. The native worker owns
//! the controller. No interrupts are disabled during bus transactions.
//! Use only a disabled, idle controller with firmware-configured SCL timing.
/// Only I2C functions. Adjacent LPSS IDs can be SPI or UART.
pub fn intel_i2c(vendor: u16, device: u16) -> bool {
    vendor == 0x8086 && matches!(device,
        0x02c5..=0x02c6 | 0x02e8..=0x02eb // Comet Lake LP
        | 0x9d60..=0x9d65
        | 0xa0c5..=0xa0c6 | 0xa0d8..=0xa0d9 | 0xa0e8..=0xa0eb
        | 0x43ad..=0x43ae | 0x43d8 | 0x43e8..=0x43eb
        | 0x51c5..=0x51c6 | 0x51d8..=0x51d9 | 0x51e8..=0x51eb
        | 0x7a4c..=0x7a4f | 0x7a7c..=0x7a7d | 0x7acc..=0x7acf | 0x7afc..=0x7afd)
}

const CON: u32 = 0;
const TAR: u32 = 0x04;
const DATA: u32 = 0x10;
const MASK: u32 = 0x30;
const RAW: u32 = 0x34;
const CLEAR: u32 = 0x40;
const ENABLE: u32 = 0x6c;
const STATUS: u32 = 0x70;
const ENABLE_STATUS: u32 = 0x9c;
const TYPE: u32 = 0xfc;
const STOP: u32 = 1 << 9;
const RESTART: u32 = 1 << 10;
const READ: u32 = 1 << 8;
const ERRORS: u32 = (1 << 6) | (1 << 3) | (1 << 1) | 1;

pub(super) trait Registers {
    fn read(&mut self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, v: u32);
    fn millis(&self) -> u64;
}

fn enable(r: &mut impl Registers, on: bool) -> bool {
    r.write(ENABLE, on as u32);
    for _ in 0..10_000 {
        if r.read(ENABLE_STATUS) & 1 == on as u32 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn exchange(r: &mut impl Registers, tx: &[u8], rx: &mut [u8]) -> bool {
    let start = r.millis();
    let mut sent = 0;
    let mut got = 0;
    let n = tx.len() + rx.len();
    let mut idle = 0;
    let budget = 25 + (n as u64).div_ceil(8);
    // Keep at most one read outstanding: no assumption about FIFO depth.
    for _ in 0..(200_000 + 16_000 * n) {
        // Bound each stall even if the clock has stopped and the HID
        // descriptor advertised the maximum report length.
        if idle >= 200_000 {
            return false;
        }
        idle += 1;
        let interrupt = r.read(RAW);
        if interrupt & ERRORS != 0 || r.millis().wrapping_sub(start) > budget {
            return false;
        }
        let status = r.read(STATUS);
        if status & 8 != 0 {
            if got >= rx.len() || sent <= tx.len() + got {
                return false;
            }
            rx[got] = r.read(DATA) as u8;
            got += 1;
            idle = 0;
        }
        if interrupt & STOP != 0 {
            return sent == n && got == rx.len();
        }
        if sent < n && sent <= tx.len() + got && status & 2 != 0 {
            let mut command = if sent < tx.len() {
                u32::from(tx[sent])
            } else {
                READ
            };
            if sent > 0 && sent == tx.len() {
                command |= RESTART;
            }
            if sent + 1 == n {
                command |= STOP;
            }
            r.write(DATA, command);
            sent += 1;
            idle = 0;
        }
        core::hint::spin_loop();
    }
    false
}

pub(super) fn transfer(
    r: &mut impl Registers,
    address: u8,
    hz: u32,
    tx: &[u8],
    rx: &mut [u8],
) -> bool {
    let (speed, counts) = match hz {
        100_000 => (2, 0x14),
        400_000 => (4, 0x1c),
        _ => return false,
    };
    if !(8..=0x77).contains(&address)
        || (tx.is_empty() && rx.is_empty())
        // Up to 11 bytes for a single HID SET_REPORT with extended ID.
        || tx.len() > 11
        || rx.len() > 4096
        || r.read(TYPE) != 0x44570140
        || r.read(ENABLE) != 0
        || r.read(ENABLE_STATUS) & 1 != 0
        || r.read(STATUS) & 0x6d != 4
        || r.read(0x88) != 0
        || !(6..=0xffff).contains(&r.read(counts))
        || !(8..=0xffff).contains(&r.read(counts + 4))
    {
        return false;
    }
    let old = (r.read(CON), r.read(TAR), r.read(MASK));
    r.write(MASK, 0);
    r.write(CON, 0x61 | speed); // master, restart enabled, slave disabled
    r.write(TAR, address.into());
    r.read(CLEAR);
    let ok = enable(r, true) && exchange(r, tx, rx);
    if !ok && r.read(ENABLE_STATUS) & 1 != 0 {
        r.write(ENABLE, 3); // abort while enabled
        for _ in 0..10_000 {
            if r.read(ENABLE) & 2 == 0 {
                break;
            }
        }
    }
    if !enable(r, false) {
        return false;
    }
    r.read(CLEAR);
    r.write(TAR, old.1);
    r.write(CON, old.0);
    r.write(MASK, old.2);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake {
        enabled: u32,
        rx: bool,
        irq: u32,
        commands: Vec<u32>,
        writes: usize,
        reads: usize,
        absent: bool,
        busy: bool,
        nack: bool,
        timeout: bool,
    }
    impl Registers for Fake {
        fn millis(&self) -> u64 {
            0
        }
        fn read(&mut self, reg: u32) -> u32 {
            self.reads += 1;
            match reg {
                TYPE if !self.absent => 0x44570140,
                ENABLE_STATUS | ENABLE => self.enabled,
                STATUS => 6 | ((self.rx as u32) << 3) | self.busy as u32,
                RAW => self.irq,
                CLEAR => {
                    self.irq = 0;
                    0
                }
                DATA => {
                    self.rx = false;
                    42
                }
                0x1c | 0x20 => 100,
                _ => 0,
            }
        }
        fn write(&mut self, reg: u32, v: u32) {
            self.writes += 1;
            match reg {
                ENABLE => self.enabled = v & 1,
                DATA => {
                    self.commands.push(v);
                    if !self.timeout {
                        self.rx = v & READ != 0;
                        self.irq = if self.nack { 64 } else { v & STOP };
                    }
                }
                _ => {}
            }
        }
    }

    #[test]
    fn register_read_uses_both_address_bytes_then_single_restart() {
        let mut f = Fake::default();
        let mut b = [0; 3];
        assert!(transfer(&mut f, 0x2c, 400000, &[0x34, 0x12], &mut b));
        assert_eq!(b, [42; 3]);
        assert_eq!(f.commands, [0x34, 0x12, READ | RESTART, READ, READ | STOP]);
        assert_eq!(f.enabled, 0);
        f.commands.clear();
        assert!(transfer(&mut f, 0x2c, 400000, &[], &mut b));
        assert_eq!(f.commands, [READ, READ, READ | STOP]);
        f.commands.clear();
        assert!(transfer(&mut f, 0x2c, 400000, &[5, 0, 0, 8], &mut []));
        assert_eq!(f.commands, [5, 0, 0, 8 | STOP]);
    }

    #[test]
    fn extended_feature_report_is_one_transfer() {
        let mut f = Fake::default();
        let data = [5, 0, 0x3f, 3, 21, 6, 0, 4, 0, 21, 3];
        assert!(transfer(&mut f, 0x2c, 400000, &data, &mut []));
        assert_eq!(f.commands, [5, 0, 0x3f, 3, 21, 6, 0, 4, 0, 21, 3 | STOP]);
        assert!(!transfer(&mut f, 0x2c, 400000, &[1; 12], &mut []));
    }

    #[test]
    fn stalled_full_descriptor_with_frozen_clock_aborts() {
        let mut f = Fake { timeout: true, ..Default::default() };
        assert!(!transfer(&mut f, 0x2c, 400000, &[1, 0], &mut [0; 4096]));
        assert!(f.reads < 410_000);
        assert_eq!(f.enabled, 0);
    }

    #[test]
    fn no_writes_when_unavailable_and_bounded_abort() {
        for mut f in [
            Fake {
                absent: true,
                ..Default::default()
            },
            Fake {
                busy: true,
                ..Default::default()
            },
        ] {
            assert!(!transfer(&mut f, 0x2c, 400000, &[1], &mut []));
            assert_eq!(f.writes, 0);
        }
        for mut f in [
            Fake {
                nack: true,
                ..Default::default()
            },
            Fake {
                timeout: true,
                ..Default::default()
            },
        ] {
            assert!(!transfer(&mut f, 0x2c, 400000, &[1], &mut [0]));
            assert_eq!(f.enabled, 0);
            assert!(f.writes < 20);
        }
    }
}
