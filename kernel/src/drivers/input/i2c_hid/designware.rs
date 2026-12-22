//! Single-owner polled DesignWare I2C transfers. The native worker owns
//! the controller. No interrupts are disabled during bus transactions.
//! Use only a disabled, idle controller with validated SCL timing.
/// Only I2C functions. Adjacent LPSS IDs can be SPI or UART.
pub fn intel_i2c(vendor: u16, device: u16) -> bool {
    vendor == 0x8086
        && matches!(device,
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

// Intel LPSS private registers at BAR0 + 0x200. Bits 0:1 release the
// functional block; bit 2 releases IDMA and is deliberately left clear.
const LPSS_RESET: u32 = 0x204;
const LPSS_CAPS: u32 = 0x2fc;
const FS_HIGH: u32 = 0x1c;
const FS_LOW: u32 = 0x20;
const DMA_CONTROL: u32 = 0x88;

// 8086:51e8 uses bxt_i2c_info (133 MHz, 171 ns SDA fall and 208 ns
// SCL fall) in Linux intel-lpss-pci.c. The DW timing formulas require
// HCNT+3 and LCNT+1 cycles for the respective intervals. Round high
// up from the 0.6 us minimum plus fall time. Lengthen low beyond the
// 1.3 us minimum plus fall time to allow at least 333 cycles per bit
// (400 kHz maximum at 133 MHz), even without additional core delays.
const LOQ_FAST_HIGH: u32 = 100;
const LOQ_FAST_LOW: u32 = 229;

pub(super) struct LpssState {
    original_reset: u32,
    // Saved after releasing reset; None until the core responds.
    timing: Option<(u32, u32)>,
}

impl LpssState {
    pub(super) fn restore(&self, r: &mut impl Registers) {
        if let Some((high, low)) = self.timing {
            // Avoid modifying timing on a controller that is still busy
            // after an aborted transfer. Reset below stops our own core.
            if r.read(TYPE) == 0x44570140
                && r.read(ENABLE) == 0
                && r.read(ENABLE_STATUS) & 1 == 0
                && r.read(STATUS) & 0x6d == 4
            {
                r.write(FS_HIGH, high);
                r.write(FS_LOW, low);
            }
        }
        r.write(LPSS_RESET, self.original_reset);
        r.read(LPSS_RESET);
    }
}

/// Scoped recovery for the restored, exclusively owned Intel 51e8 BAR.
/// The PCI caller must validate identity, resource and power/decoding.
pub(super) fn start_lpss(r: &mut impl Registers) -> Result<LpssState, &'static str> {
    let caps = r.read(LPSS_CAPS);
    let original_reset = r.read(LPSS_RESET);
    if caps == u32::MAX || caps & 0xf0 != 0 || original_reset != 0 {
        return Err("unexpected LPSS capability/reset");
    }
    let mut state = LpssState {
        original_reset,
        timing: None,
    };
    r.write(LPSS_RESET, 3);
    let ready = (0..10_000).any(|_| {
        if r.read(LPSS_RESET) == 3 && r.read(TYPE) == 0x44570140 {
            return true;
        }
        core::hint::spin_loop();
        false
    });
    if !ready {
        state.restore(r);
        return Err("LPSS reset release failed");
    }
    if r.read(ENABLE) != 0
        || r.read(ENABLE_STATUS) & 1 != 0
        || r.read(STATUS) & 0x6d != 4
        || r.read(DMA_CONTROL) != 0
    {
        state.restore(r);
        return Err("LPSS core not idle");
    }
    state.timing = Some((r.read(FS_HIGH), r.read(FS_LOW)));
    r.write(FS_HIGH, LOQ_FAST_HIGH);
    r.write(FS_LOW, LOQ_FAST_LOW);
    if r.read(FS_HIGH) != LOQ_FAST_HIGH || r.read(FS_LOW) != LOQ_FAST_LOW {
        state.restore(r);
        return Err("LPSS SCL timing readback failed");
    }
    Ok(state)
}

/// Settings of the firmware that a sleep without power erases
#[derive(Clone, Copy)]
pub(super) struct Snapshot {
    private: Option<[u32; 9]>,
    core: [u32; CORE.len()],
}
// SCL counts, SDA hold and setup time, spike filters
const CORE: [u32; 8] = [0x14, 0x18, 0x1c, 0x20, 0x7c, 0x94, 0xa0, 0xa4];
fn idle(r: &mut impl Registers) -> bool {
    r.read(TYPE) == 0x44570140 && r.read(ENABLE) == 0 && r.read(ENABLE_STATUS) & 1 == 0
}
/// None while the controller does not look usable.
pub(super) fn remember(r: &mut impl Registers, lpss: bool) -> Option<Snapshot> {
    if !idle(r) || lpss && r.read(LPSS_RESET) & 3 != 3 {
        return None;
    }
    let private = lpss.then(|| core::array::from_fn(|i| r.read(0x200 + 4 * i as u32)));
    Some(Snapshot { private, core: CORE.map(|reg| r.read(reg)) })
}
/// Put them back. Values that are still there are left alone.
pub(super) fn revive(r: &mut impl Registers, s: &Snapshot) -> bool {
    if let Some(private) = &s.private {
        if r.read(LPSS_RESET) & 3 != 3 {
            r.write(LPSS_RESET, private[1]);
            for (i, value) in private.iter().enumerate() {
                r.write(0x200 + 4 * i as u32, *value);
            }
        }
        if !(0..10_000).any(|_| r.read(TYPE) == 0x44570140) {
            return false;
        }
    }
    if !idle(r) {
        return false;
    }
    for (reg, value) in CORE.iter().zip(s.core) {
        if r.read(*reg) != value {
            r.write(*reg, value);
        }
    }
    true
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
    // Wall clock time: other threads may run in between, and a device may
    // hold the clock. Only a controller that stays silent has failed.
    let budget = 500 + (n as u64).div_ceil(8);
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
        let mut f = Fake {
            timeout: true,
            ..Default::default()
        };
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

#[cfg(test)]
mod lpss_tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        reset: u32,
        high: u32,
        low: u32,
        writes: Vec<(u32, u32)>,
        missing: bool,
        busy: bool,
        reject_timing: bool,
        caps: u32,
    }
    impl Registers for Fake {
        fn read(&mut self, reg: u32) -> u32 {
            match reg {
                LPSS_RESET => self.reset,
                LPSS_CAPS => self.caps,
                TYPE if self.reset == 3 && !self.missing => 0x44570140,
                STATUS if self.reset == 3 => {
                    if self.busy {
                        5
                    } else {
                        6
                    }
                }
                FS_HIGH => self.high,
                FS_LOW => self.low,
                _ => 0,
            }
        }
        fn write(&mut self, reg: u32, value: u32) {
            self.writes.push((reg, value));
            match reg {
                LPSS_RESET => self.reset = value,
                FS_HIGH => self.high = value,
                FS_LOW if !self.reject_timing => self.low = value,
                _ => {}
            }
        }
        fn millis(&self) -> u64 {
            0
        }
    }

    #[test]
    fn reset_release_programs_and_restores_timing_without_dma() {
        let mut f = Fake {
            high: 6,
            low: 8,
            ..Default::default()
        };
        let state = start_lpss(&mut f).unwrap();
        assert_eq!(f.reset, 3);
        assert_eq!((f.high, f.low), (100, 229));
        state.restore(&mut f);
        assert_eq!((f.reset, f.high, f.low), (0, 6, 8));
        assert_eq!(
            f.writes,
            [
                (LPSS_RESET, 3),
                (FS_HIGH, 100),
                (FS_LOW, 229),
                (FS_HIGH, 6),
                (FS_LOW, 8),
                (LPSS_RESET, 0)
            ]
        );
    }

    #[test]
    fn missing_or_busy_core_rolls_back_reset() {
        for mut f in [
            Fake {
                missing: true,
                ..Default::default()
            },
            Fake {
                busy: true,
                ..Default::default()
            },
        ] {
            assert!(start_lpss(&mut f).is_err());
            assert_eq!(f.writes, [(LPSS_RESET, 3), (LPSS_RESET, 0)]);
        }
    }

    #[test]
    fn timing_write_failure_restores_reset_and_existing_counts() {
        let mut f = Fake {
            reject_timing: true,
            high: 30,
            low: 50,
            ..Default::default()
        };
        assert!(start_lpss(&mut f).is_err());
        assert_eq!((f.reset, f.high, f.low), (0, 30, 50));
    }

    #[test]
    fn rejects_other_function_or_active_reset_without_writes() {
        for mut f in [
            Fake {
                caps: 0x10,
                ..Default::default()
            },
            Fake {
                caps: u32::MAX,
                ..Default::default()
            },
            Fake {
                reset: 7,
                ..Default::default()
            },
        ] {
            assert!(start_lpss(&mut f).is_err());
            assert!(f.writes.is_empty());
        }
    }
}
