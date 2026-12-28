//! Single-owner polled DesignWare I2C transfers. The native worker owns
//! the controller. No interrupts are disabled during bus transactions.
//! Use only a disabled, idle controller with validated SCL timing.
/// Only I2C functions. Adjacent LPSS IDs can be SPI or UART.
pub fn intel_i2c(vendor: u16, device: u16) -> bool {
    vendor == 0x8086
        && clock(device).is_some()
}

/// Input clock in MHz and hold time of the data line in nanoseconds. Numbers
/// and values as in FreeBSD ig4_pci.c and ig4_iic.c.
fn clock(device: u16) -> Option<(u32, u32)> {
    Some(match device {
        // Only even numbers there
        0x5aac..=0x5aba if device & 1 == 0 => (133, 207), // Apollo Lake
        0x31ac..=0x31ba if device & 1 == 0 => (133, 313), // Gemini Lake
        0x9d60..=0x9d65 | 0xa160..=0xa161 => (120, 230), // Skylake, Kaby Lake
        0x9dc5..=0x9dc6 | 0x9de8..=0x9deb | 0xa368..=0xa36b // Cannon and Coffee Lake
        | 0x02c5..=0x02c6 | 0x02e8..=0x02eb | 0x06e8..=0x06eb | 0xa3e0..=0xa3e3 => (216, 230), // Comet Lake
        0x34c5..=0x34c6 | 0x34e8..=0x34eb // Ice Lake
        | 0x4dc5..=0x4dc6 | 0x4de8..=0x4deb // Jasper Lake
        | 0xa0c5..=0xa0c6 | 0xa0d8..=0xa0d9 | 0xa0e8..=0xa0eb // Tiger Lake
        | 0x43ad..=0x43ae | 0x43d8 | 0x43e8..=0x43eb
        | 0x51c5..=0x51c6 | 0x51d8..=0x51d9 | 0x51e8..=0x51eb // Alder and Raptor Lake
        | 0x54c5..=0x54c6 | 0x54e8..=0x54eb
        | 0x7a4c..=0x7a4f | 0x7a7c..=0x7a7d | 0x7acc..=0x7acf | 0x7afc..=0x7afd
        | 0x7e50..=0x7e51 | 0x7e78..=0x7e7b // Meteor Lake
        | 0x7750..=0x7751 | 0x7778..=0x777b // Arrow Lake
        | 0xa850..=0xa851 | 0xa878..=0xa87b => (133, 42), // Lunar Lake
        _ => return None,
    })
}

/// Counts for the high and low phase at 100 and 400 kHz and for the data hold
/// time. The core adds 3 and 1 cycles. The high phase gets its minimum plus
/// the fall time of the data line, the low phase the rest of the period.
fn timing((mhz, hold): (u32, u32)) -> [u32; TIMING.len()] {
    let cycles = |ns: u32| (mhz * ns).div_ceil(1000);
    let phase = |period: u32, high: u32| {
        let high = cycles(high) - 3;
        (high, cycles(period) - high - 4)
    };
    let (slow, fast) = (phase(10_000, 4_300), phase(2_500, 771));
    // The upper half delays incoming data by one cycle. As in Linux, against
    // devices that pull the data line down too early.
    [slow.0, slow.1, fast.0, fast.1, 1 << 16 | cycles(hold)]
}
const TIMING: [u32; 5] = [0x14, 0x18, FS_HIGH, FS_LOW, 0x7c];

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

pub(super) struct LpssState {
    original_reset: u32,
    // Saved after releasing reset; None until the core responds.
    timing: Option<[u32; TIMING.len()]>,
}

impl LpssState {
    pub(super) fn restore(&self, r: &mut impl Registers) {
        if let Some(old) = self.timing {
            // Avoid modifying timing on a controller that is still busy
            // after an aborted transfer. Reset below stops our own core.
            if r.read(TYPE) == 0x44570140
                && r.read(ENABLE) == 0
                && r.read(ENABLE_STATUS) & 1 == 0
                && r.read(STATUS) & 0x6d == 4
            {
                for (reg, value) in TIMING.iter().zip(old) {
                    r.write(*reg, value);
                }
            }
        }
        r.write(LPSS_RESET, self.original_reset);
        r.read(LPSS_RESET);
    }
}

/// Scoped recovery for the restored, exclusively owned Intel 51e8 BAR.
/// The PCI caller must validate identity, resource and power/decoding.
pub(super) fn start_lpss(r: &mut impl Registers, device: u16) -> Result<LpssState, &'static str> {
    let counts = timing(clock(device).ok_or("unknown controller clock")?);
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
    state.timing = Some(TIMING.map(|reg| r.read(reg)));
    for (reg, value) in TIMING.iter().zip(counts) {
        r.write(*reg, value);
    }
    // Old cores know no delay for incoming data.
    if TIMING.map(|reg| r.read(reg) as u16) != counts.map(|count| count as u16) {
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
        // Up to 14 bytes for a single HID SET_REPORT with extended ID.
        || tx.len() > 14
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
        assert!(!transfer(&mut f, 0x2c, 400000, &[1; 15], &mut []));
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
        counts: [u32; TIMING.len()],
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
                _ => TIMING.iter().position(|t| *t == reg).map_or(0, |i| self.counts[i]),
            }
        }
        fn write(&mut self, reg: u32, value: u32) {
            self.writes.push((reg, value));
            match reg {
                LPSS_RESET => self.reset = value,
                FS_LOW if self.reject_timing => {}
                _ => {
                    if let Some(i) = TIMING.iter().position(|t| *t == reg) {
                        self.counts[i] = value;
                    }
                }
            }
        }
        fn millis(&self) -> u64 {
            0
        }
    }

    const OLD: [u32; TIMING.len()] = [30, 50, 6, 8, 1];

    #[test]
    fn bus_never_runs_faster_than_allowed() {
        for (device, mhz) in [(0x9d60, 120), (0x9de8, 216), (0xa368, 216), (0x02e8, 216), (0x51e8, 133), (0x7e78, 133), (0x5ab4, 133), (0x31b0, 133)] {
            assert_eq!(clock(device).unwrap().0, mhz);
            let t = timing(clock(device).unwrap());
            for (high, low, khz, min_high, min_low) in [(t[0], t[1], 100, 4000, 4700), (t[2], t[3], 400, 600, 1300)] {
                assert!(high >= 6 && low >= 8);
                assert!((high + 3 + low + 1) * khz >= mhz * 1000);
                assert!((high + 3) * 1000 >= mhz * min_high);
                assert!((low + 1) * 1000 >= mhz * min_low);
            }
        }
        assert_eq!(clock(0x1234), None);
    }

    #[test]
    fn reset_release_programs_and_restores_timing_without_dma() {
        let mut f = Fake {
            counts: OLD,
            ..Default::default()
        };
        let state = start_lpss(&mut f, 0x51e8).unwrap();
        assert_eq!(f.reset, 3);
        let new = timing((133, 42));
        assert_eq!(f.counts, new);
        state.restore(&mut f);
        assert_eq!((f.reset, f.counts), (0, OLD));
        let mut expected = vec![(LPSS_RESET, 3)];
        expected.extend(TIMING.into_iter().zip(new));
        expected.extend(TIMING.into_iter().zip(OLD));
        expected.push((LPSS_RESET, 0));
        assert_eq!(f.writes, expected);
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
            assert!(start_lpss(&mut f, 0x51e8).is_err());
            assert_eq!(f.writes, [(LPSS_RESET, 3), (LPSS_RESET, 0)]);
        }
    }

    #[test]
    fn timing_write_failure_restores_reset_and_existing_counts() {
        let mut f = Fake {
            reject_timing: true,
            counts: OLD,
            ..Default::default()
        };
        assert!(start_lpss(&mut f, 0x51e8).is_err());
        assert_eq!((f.reset, f.counts), (0, OLD));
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
            assert!(start_lpss(&mut f, 0x51e8).is_err());
            assert!(f.writes.is_empty());
        }
    }
}
