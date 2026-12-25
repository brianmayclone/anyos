use super::{exit_reason, layout::Layout, power::{self, Power}, VmExitInfo};
use anyos_std::timezone::{self, DateTime, Zone};

pub(super) const IO_PORT_POST_DELAY: u16 = 0x80;
pub(super) const IO_PORT_PIC1_CMD: u16 = 0x20;
pub(super) const IO_PORT_PIC1_DATA: u16 = 0x21;
pub(super) const IO_PORT_PIC2_CMD: u16 = 0xa0;
pub(super) const IO_PORT_PIC2_DATA: u16 = 0xa1;
const IO_PORT_PIT_CH0: u16 = 0x40;
const IO_PORT_PIT_CH1: u16 = 0x41;
const IO_PORT_PIT_CH2: u16 = 0x42;
const IO_PORT_PIT_CMD: u16 = 0x43;
pub(super) const IO_PORT_CMOS_INDEX: u16 = 0x70;
pub(super) const IO_PORT_CMOS_DATA: u16 = 0x71;
const IO_PORT_KBD_DATA: u16 = 0x60;
pub(super) const IO_PORT_KBD_STATUS: u16 = 0x64;
const PIT_INPUT_HZ: u64 = 1_193_182;
const PIT_DEFAULT_PERIOD_MS: u32 = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PlatformIoState {
    pub(super) ps2: super::ps2::Controller,
    pic1: PicChip,
    pic2: PicChip,
    pit: PitState,
    cmos_index: u8,
    rtc_deadline: u32,
    rtc_pending: bool,
    cmos: [u8; 128],
    /// Zone of the clock, none for UTC.
    pub(super) zone: Option<Zone>,
    /// Seconds by which the guest set the clock ahead of this computer.
    clock_shift: i64,
    /// When the guest last wrote a register of the running clock. Windows sets
    /// the time without holding the clock.
    clock_written: Option<i64>,
    speaker: u8,
    pub(super) power: Power,
    pub(super) reset: bool,
    channel2_low: Option<u8>,
    channel2_reload: u16,
    channel2_start: u32,
    channel2_high: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PicChip {
    command: u8,
    mask: u8,
    vector_offset: u8,
    init_step: u8,
    expect_icw4: bool,
}

impl PicChip {
    const fn new(vector_offset: u8) -> Self {
        Self {
            command: 0,
            mask: 0xff,
            vector_offset,
            init_step: 0,
            expect_icw4: false,
        }
    }

    fn command_write(&mut self, value: u8) {
        self.command = value;
        if value & 0x10 != 0 {
            self.init_step = 1;
            self.expect_icw4 = value & 0x01 != 0;
        }
    }

    fn data_write(&mut self, value: u8) {
        match self.init_step {
            1 => {
                self.vector_offset = value & 0xf8;
                self.init_step = 2;
            }
            2 => {
                self.init_step = if self.expect_icw4 { 3 } else { 0 };
            }
            3 => {
                self.init_step = 0;
            }
            _ => self.mask = value,
        }
    }

    fn data_read(&self) -> u8 {
        self.mask
    }
}

impl Default for PlatformIoState {
    fn default() -> Self {
        Self {
            ps2: Default::default(),
            pic1: PicChip::new(0x08),
            pic2: PicChip::new(0x70),
            pit: PitState::default(),
            cmos_index: 0,
            rtc_deadline: 0,
            rtc_pending: false,
            cmos: [0; 128],
            zone: None,
            clock_shift: 0,
            clock_written: None,
            speaker: 0,
            power: Power::default(),
            reset: false,
            channel2_low: None,
            channel2_reload: 0,
            channel2_start: 0,
            channel2_high: false,
        }
    }
}

impl PlatformIoState {
    pub(super) fn setup(&mut self, layout: Layout, cpus: u32, boot_iso: bool) {
        let ram_mb = layout.low_mib;
        self.cmos[0x0a] = 0x26;
        self.cmos[0x0b] = 2;
        self.cmos[7] = 1;
        self.cmos[8] = 1;
        self.cmos[9] = 0x26;
        self.cmos[0x32] = 0x20;
        self.cmos[0x14] = 0x06;
        self.cmos[0x15..0x17].copy_from_slice(&640u16.to_le_bytes());
        let ext = (ram_mb.saturating_sub(1) * 1024).min(65535) as u16;
        self.cmos[0x17..0x19].copy_from_slice(&ext.to_le_bytes());
        self.cmos[0x30..0x32].copy_from_slice(&ext.to_le_bytes());
        let ext64k = (ram_mb.saturating_sub(16) * 16).min(65535) as u16;
        self.cmos[0x34..0x36].copy_from_slice(&ext64k.to_le_bytes());
        // Memory above 4 GiB in units of 64 KiB
        self.cmos[0x5b..0x5e].copy_from_slice(&(layout.high_mib * 16).to_le_bytes()[..3]);
        self.cmos[0x38] = 1;
        self.cmos[0x3d] = if boot_iso { 0x23 } else { 0x32 };
        self.cmos[0x5f] = cpus.saturating_sub(1) as u8;
    }

    fn count2(&self) -> u16 {
        let ticks = anyos_std::sys::uptime_ms().wrapping_sub(self.channel2_start) as u64
            * PIT_INPUT_HZ
            / 1000;
        let reload = if self.channel2_reload == 0 {
            65536u64
        } else {
            self.channel2_reload as u64
        };
        reload.saturating_sub(ticks) as u16
    }

    pub(super) fn irq_vector(&self, irq: u8) -> Option<u8> {
        match irq {
            0..=7 => {
                if self.pic1.mask & (1 << irq) == 0 {
                    Some(self.pic1.vector_offset.wrapping_add(irq))
                } else {
                    None
                }
            }
            8..=15 => {
                let slave_irq = irq - 8;
                let cascade_unmasked = self.pic1.mask & (1 << 2) == 0;
                let slave_unmasked = self.pic2.mask & (1 << slave_irq) == 0;
                if cascade_unmasked && slave_unmasked {
                    Some(self.pic2.vector_offset.wrapping_add(slave_irq))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn rtc_period(&self) -> u32 {
        let rate = match self.cmos[10] & 15 {
            0 => return 0,
            1 => 8,
            2 => 9,
            v => v,
        };
        (((1u32 << (rate - 1)) * 1000 + 16384) / 32768).max(1)
    }
    fn rtc_tick(&mut self, now: u32) {
        let ms = self.rtc_period();
        if self.cmos[11] & 0x40 != 0 && ms != 0 && time_due(now, self.rtc_deadline) {
            self.rtc_deadline = now.wrapping_add(ms);
            if self.cmos[12] & 0x80 == 0 {
                self.cmos[12] |= 0xc0;
                self.rtc_pending = true;
            }
        }
    }
    // Sample all sources at the same instant. A masked IRQ must stay pending
    // without preventing delivery of other lines on the two controllers.
    pub(super) fn pending_irqs(&mut self, now: u32) -> [Option<u8>; 4] {
        self.pit.refresh(now);
        self.rtc_tick(now);
        [
            self.pit.pending_irq(),
            self.ps2.pending(),
            self.rtc_pending.then_some(8),
            self.power.irq().then_some(power::IRQ),
        ]
    }

    pub(super) fn ack_irq(&mut self, irq: u8) {
        if irq == 8 {
            self.rtc_pending = false;
        }
        if irq == 1 || irq == 12 {
            self.ps2.ack();
        }
        if irq == 0 {
            self.pit.ack_irq();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PlatformIoAction {
    pub read_value: Option<u32>,
}

pub(super) fn platform_io_action(
    state: &mut PlatformIoState,
    exit: &VmExitInfo,
) -> Option<PlatformIoAction> {
    if exit.reason != exit_reason::IO_INSTRUCTION || !is_platform_io_port(exit.io_port) {
        return None;
    }

    if exit.is_read != 0 {
        return Some(PlatformIoAction {
            read_value: Some(platform_io_read(state, exit.io_port)),
        });
    }

    if let Some(port) = power::register(exit.io_port) {
        state.power.write(port, exit.access_size as u32, exit.io_data as u32);
        return Some(PlatformIoAction { read_value: None });
    }
    let value = (exit.io_data & 0xff) as u8;
    match exit.io_port {
        0xb2 => state.power.command(value),
        IO_PORT_PIC1_CMD => state.pic1.command_write(value),
        IO_PORT_PIC1_DATA => state.pic1.data_write(value),
        IO_PORT_PIC2_CMD => state.pic2.command_write(value),
        IO_PORT_PIC2_DATA => state.pic2.data_write(value),
        IO_PORT_PIT_CH0 => state.pit.write_channel0(value, anyos_std::sys::uptime_ms()),
        IO_PORT_PIT_CH1 => state.pit.write_unused_channel(1, value),
        IO_PORT_PIT_CH2 => {
            if let Some(low) = state.channel2_low.take() {
                state.channel2_reload = u16::from_le_bytes([low, value]);
                state.channel2_start = anyos_std::sys::uptime_ms();
            } else {
                state.channel2_low = Some(value);
            }
        }
        0x61 => {
            if state.speaker & 1 == 0 && value & 1 != 0 {
                state.channel2_start = anyos_std::sys::uptime_ms();
            }
            state.speaker = value & 3;
        }
        IO_PORT_CMOS_DATA => {
            let index = state.cmos_index as usize;
            // While the guest holds the clock it can set the time.
            let held = state.cmos[11] & 0x80 != 0;
            if index == 11 && !held && value & 0x80 != 0 {
                state.set_clock();
                state.hold_clock();
            }
            if !held && CLOCK_REGISTERS.contains(&(index as u8)) {
                if state.clock_written.is_none() {
                    state.hold_clock();
                }
                state.clock_written = Some(state.computer_time());
            }
            if !matches!(index, 12 | 13) {
                state.cmos[index] = value;
            }
            if index == 11 && held && value & 0x80 == 0 {
                state.clock_written = Some(state.computer_time());
                state.set_clock();
            }
            if matches!(index, 10 | 11) {
                state.rtc_deadline = anyos_std::sys::uptime_ms().wrapping_add(state.rtc_period());
                if state.cmos[11] & 0x40 == 0 {
                    state.rtc_pending = false;
                }
            }
        }
        IO_PORT_PIT_CMD => state.pit.write_command(value, anyos_std::sys::uptime_ms()),
        IO_PORT_CMOS_INDEX => state.cmos_index = value & 0x7f,
        IO_PORT_KBD_DATA => state.ps2.data(value),
        // CPU reset through the i8042, Fast A20 System Control Port A
        // or the chipset reset control register.
        IO_PORT_KBD_STATUS if value == 0xfe => state.reset = true,
        0x92 if value & 1 != 0 => state.reset = true,
        0xcf9 if value & 4 != 0 => state.reset = true,
        IO_PORT_KBD_STATUS => state.ps2.command(value),
        IO_PORT_POST_DELAY => {}
        _ => {}
    }
    Some(PlatformIoAction { read_value: None })
}

fn platform_io_read(state: &mut PlatformIoState, port: u16) -> u32 {
    if let Some(port) = power::register(port) {
        return state.power.read(port);
    }
    match port {
        IO_PORT_PIC1_CMD => state.pic1.command as u32,
        IO_PORT_PIC1_DATA => state.pic1.data_read() as u32,
        IO_PORT_PIC2_CMD => state.pic2.command as u32,
        IO_PORT_PIC2_DATA => state.pic2.data_read() as u32,
        IO_PORT_PIT_CH0 => state.pit.read_channel(0) as u32,
        IO_PORT_PIT_CH1 => state.pit.read_channel(1) as u32,
        IO_PORT_PIT_CH2 => {
            let count = state.count2();
            state.channel2_high = !state.channel2_high;
            if state.channel2_high {
                count as u8 as u32
            } else {
                (count >> 8) as u32
            }
        }
        0x61 => {
            state.speaker ^= 0x10;
            state.speaker as u32 | if state.count2() == 0 { 0x20 } else { 0 }
        }
        IO_PORT_PIT_CMD => state.pit.command as u32,
        IO_PORT_CMOS_INDEX => state.cmos_index as u32,
        IO_PORT_CMOS_DATA => cmos_read(state, state.cmos_index),
        IO_PORT_KBD_DATA => state.ps2.read() as u32,
        IO_PORT_KBD_STATUS => state.ps2.status() as u32,
        0x92 => 2,
        IO_PORT_POST_DELAY => 0,
        _ => 0,
    }
}

fn cmos_read(state: &mut PlatformIoState, index: u8) -> u32 {
    match index {
        0 | 2 | 4 | 6..=9 | 0x32 if state.cmos[0x0b] & 0x80 == 0 => {
            let shift = state.set_clock();
            state.clock_register(index, state.computer_time() + shift) as u32
        }
        0x0a => state.cmos[0x0a] as u32 & 0x7f,
        0x0c => {
            state.rtc_pending = false;
            core::mem::take(&mut state.cmos[12]) as u32
        }
        0x0d => 0x80,
        _ => state.cmos[index as usize] as u32,
    }
}

impl PlatformIoState {
    /// What the clock of the machine shows unless the guest sets it.
    fn computer_time(&self) -> i64 {
        let utc = timezone::now_utc();
        self.zone.map_or(utc, |zone| zone.to_local(utc))
    }

    fn clock_register(&self, index: u8, seconds: i64) -> u8 {
        let value = clock(index, seconds);
        if self.cmos[11] & 4 == 0 { value / 10 << 4 | value % 10 } else { value }
    }

    fn hold_clock(&mut self) {
        let now = self.computer_time() + self.clock_shift;
        for index in CLOCK_REGISTERS {
            self.cmos[index as usize] = self.clock_register(index, now);
        }
    }

    /// Goes on from the time in the registers if the guest wrote them. Returns
    /// the seconds by which the clock is ahead of this computer.
    pub(super) fn set_clock(&mut self) -> i64 {
        let Some(written) = self.clock_written.take() else { return self.clock_shift };
        let [second, minute, hour, day, month, year, century] = CLOCK_REGISTERS.map(|index| {
            let value = self.cmos[index as usize] as u32;
            if self.cmos[11] & 4 == 0 { (value >> 4) * 10 + (value & 15) } else { value }
        });
        let valid = second < 60 && minute < 60 && hour < 24 && year < 100 && century < 100
            && (1..=12).contains(&month) && (1..=31).contains(&day);
        if valid {
            let year = (century * 100 + year) as i32;
            let set = DateTime { year, month, day, hour, minute, second }.seconds();
            self.clock_shift = set - written;
        }
        self.clock_shift
    }

    /// Continues with the clock of an earlier start.
    pub(super) fn keep_clock(&mut self, shift: i64) {
        self.clock_shift = shift;
    }
}

const CLOCK_REGISTERS: [u8; 7] = [0, 2, 4, 7, 8, 9, 0x32];

/// The register of the clock at this time in seconds since 1970.
fn clock(index: u8, seconds: i64) -> u8 {
    let time = DateTime::from_seconds(seconds);
    let value = match index {
        0 => time.second,
        2 => time.minute,
        4 => time.hour,
        // 1970 began on a Thursday, the week of the clock on Sunday.
        6 => (seconds.div_euclid(86400) + 4).rem_euclid(7) as u32 + 1,
        7 => time.day,
        8 => time.month,
        9 => time.year as u32 % 100,
        _ => time.year as u32 / 100,
    };
    value as u8
}

fn is_platform_io_port(port: u16) -> bool {
    // SeaBIOS describes PCIU / PCID and B0EJ in the PIIX4 DSDT. An
    // unclaimed port floats high, which makes _E01 report removal of
    // every slot, including the IDE controller hosting the boot DVD.
    // AVM has a fixed PCI topology. No PCI or GPE event is pending.
    if power::register(port).is_some() || matches!(port, 0xae00..=0xae0b | 0xafe0..=0xafe3) {
        return true;
    }
    matches!(
        port,
        IO_PORT_POST_DELAY | 0x61 | 0x92 | 0xcf9 | 0xb2 | 0xb3
                | IO_PORT_PIC1_CMD
                | IO_PORT_PIC1_DATA
                | IO_PORT_PIC2_CMD
                | IO_PORT_PIC2_DATA
                | IO_PORT_PIT_CH0
                | IO_PORT_PIT_CH1
                | IO_PORT_PIT_CH2
                | IO_PORT_PIT_CMD
                | IO_PORT_CMOS_INDEX
                | IO_PORT_CMOS_DATA
                | IO_PORT_KBD_DATA
                | IO_PORT_KBD_STATUS
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PitState {
    command: u8,
    channel_data: [u8; 3],
    access_mode: u8,
    mode: u8,
    low_latch: u8,
    expecting_high: bool,
    reload: u16,
    period_ms: u32,
    next_irq_ms: u32,
    enabled: bool,
    pending_irq0: bool,
}

impl Default for PitState {
    fn default() -> Self {
        Self {
            command: 0,
            channel_data: [0; 3],
            access_mode: 3,
            mode: 3,
            low_latch: 0,
            expecting_high: false,
            reload: 0,
            period_ms: PIT_DEFAULT_PERIOD_MS,
            next_irq_ms: 0,
            enabled: false,
            pending_irq0: false,
        }
    }
}

impl PitState {
    fn write_command(&mut self, value: u8, now_ms: u32) {
        self.command = value;
        let channel = value >> 6;
        let access = (value >> 4) & 0x3;
        if channel != 0 || access == 0 {
            return;
        }
        self.access_mode = access;
        self.mode = (value >> 1) & 0x7;
        if self.mode >= 6 {
            self.mode &= 0x3;
        }
        self.expecting_high = false;
        if self.reload != 0 {
            self.arm(now_ms);
        }
    }

    fn write_channel0(&mut self, value: u8, now_ms: u32) {
        self.channel_data[0] = value;
        match self.access_mode {
            1 => self.program_reload((self.reload & 0xff00) | value as u16, now_ms),
            2 => self.program_reload((value as u16) << 8, now_ms),
            3 => {
                if self.expecting_high {
                    let reload = ((value as u16) << 8) | self.low_latch as u16;
                    self.expecting_high = false;
                    self.program_reload(reload, now_ms);
                } else {
                    self.low_latch = value;
                    self.expecting_high = true;
                }
            }
            _ => {}
        }
    }

    fn write_unused_channel(&mut self, channel: usize, value: u8) {
        if let Some(slot) = self.channel_data.get_mut(channel) {
            *slot = value;
        }
    }

    fn read_channel(&self, channel: usize) -> u8 {
        self.channel_data.get(channel).copied().unwrap_or(0)
    }

    fn pending_irq(&self) -> Option<u8> {
        if self.pending_irq0 {
            Some(0)
        } else {
            None
        }
    }

    fn ack_irq(&mut self) {
        self.pending_irq0 = false;
    }

    fn program_reload(&mut self, reload: u16, now_ms: u32) {
        self.reload = reload;
        self.period_ms = pit_period_ms(reload);
        self.arm(now_ms);
    }

    fn arm(&mut self, now_ms: u32) {
        self.enabled = true;
        self.pending_irq0 = false;
        self.next_irq_ms = now_ms.wrapping_add(self.period_ms);
    }

    fn refresh(&mut self, now_ms: u32) {
        if !self.enabled || self.pending_irq0 || !time_due(now_ms, self.next_irq_ms) {
            return;
        }

        self.pending_irq0 = true;
        let period = self.period_ms.max(1);
        self.next_irq_ms = self.next_irq_ms.wrapping_add(period);
        for _ in 0..16 {
            if !time_due(now_ms, self.next_irq_ms) {
                break;
            }
            self.next_irq_ms = self.next_irq_ms.wrapping_add(period);
        }
    }
}

fn pit_period_ms(reload: u16) -> u32 {
    let count = if reload == 0 { 65_536 } else { reload as u64 };
    let ms = (count * 1000 + PIT_INPUT_HZ - 1) / PIT_INPUT_HZ;
    (ms as u32).max(1)
}

fn time_due(now: u32, deadline: u32) -> bool {
    now.wrapping_sub(deadline) <= 0x7fff_ffff
}

#[cfg(test)]
mod tests {
    use super::{
        pit_period_ms, platform_io_action, PlatformIoState, VmExitInfo, IO_PORT_PIC1_DATA,
    };
    use crate::vm::exit_reason;

    #[test]
    fn guest_sets_the_clock() {
        let mut state = PlatformIoState::default();
        let write = |state: &mut PlatformIoState, index: u32, value: u32| {
            write_port(state, 0x70, index as _);
            write_port(state, 0x71, value as _);
        };
        write(&mut state, 11, 0x82);
        for (index, value) in [(0, 0x30), (2, 0x59), (4, 0x23), (7, 0x31), (8, 0x12), (9, 0x99)] {
            write(&mut state, index, value);
        }
        write(&mut state, 0x32, 0x20);
        write(&mut state, 11, 2);
        assert_eq!(super::cmos_read(&mut state, 4), 0x23);
        assert_eq!(super::cmos_read(&mut state, 9), 0x99);
        // Nonsense leaves the clock alone.
        let shift = state.clock_shift;
        write(&mut state, 11, 0x82);
        write(&mut state, 8, 0x77);
        write(&mut state, 11, 2);
        assert_eq!(state.set_clock(), shift);
        // Without holding the clock the registers count together. The 31st
        // stays the 31st although the month follows later.
        write(&mut state, 8, 0x11);
        write(&mut state, 7, 0x31);
        write(&mut state, 8, 0x10);
        write(&mut state, 9, 0x26);
        assert_eq!([7, 8, 9].map(|index| super::cmos_read(&mut state, index)), [0x31, 0x10, 0x26]);
    }

    #[test]
    fn pit_reload_uses_legacy_18hz_period_for_zero_count() {
        assert_eq!(pit_period_ms(0), 55);
    }

    #[test]
    fn pit_channel0_raises_pending_irq_when_due() {
        let mut state = PlatformIoState::default();
        state.pit.write_command(0x36, 1000);
        state.pit.write_channel0(0, 1000);
        state.pit.write_channel0(0, 1000);

        assert_eq!(state.pit.pending_irq(), None);
        state.pit.refresh(1055);
        assert_eq!(state.pit.pending_irq(), Some(0));
        state.ack_irq(0);
        assert_eq!(state.pit.pending_irq(), None);
    }

    #[test]
    fn masked_rtc_does_not_hide_timer_and_keeps_its_pending_edge() {
        let mut state = PlatformIoState::default();
        state.pic1.mask = 0xfe;
        state.rtc_pending = true;
        state.pit.program_reload(1193, 10);
        assert_eq!(state.pending_irqs(10), [None, None, Some(8), None]);
        assert_eq!(state.pending_irqs(11), [Some(0), None, Some(8), None]);
        assert!(state.irq_vector(8).is_none());
        assert_eq!(state.irq_vector(0), Some(8));
        state.ack_irq(0);
        assert_eq!(state.pending_irqs(11), [None, None, Some(8), None]);
        state.ack_irq(8);
        assert_eq!(state.pending_irqs(12), [Some(0), None, None, None]);
    }

    #[test]
    fn pic_remap_exposes_irq0_vector() {
        let mut state = PlatformIoState::default();
        write_port(&mut state, 0x20, 0x11);
        write_port(&mut state, 0x21, 0x20);
        write_port(&mut state, 0x21, 0x04);
        write_port(&mut state, 0x21, 0x01);
        write_port(&mut state, IO_PORT_PIC1_DATA, 0xfe);
        assert_eq!(state.irq_vector(0), Some(0x20));
    }

    #[test]
    fn the_clock_knows_the_day_of_the_week() {
        // Friday, 25 December 2026, 14:07:09
        let seconds = 1_798_207_629;
        let registers = [0, 2, 4, 6, 7, 8, 9, 0x32].map(|i| super::clock(i, seconds));
        assert_eq!(registers, [9, 7, 14, 6, 25, 12, 26, 20]);
        let sunday = [6, 7].map(|i| super::clock(i, seconds + 2 * 86400));
        assert_eq!(sunday, [1, 27]);
    }

    #[test]
    fn fixed_piix_slots_do_not_raise_acpi_eject_events() {
        let mut state = PlatformIoState::default();
        for (port, width) in [
            (0xae00, 4),
            (0xae04, 4),
            (0xae08, 4),
            (0xafe0, 1),
            (0xafe1, 1),
        ] {
            let read = VmExitInfo {
                reason: exit_reason::IO_INSTRUCTION,
                io_port: port,
                access_size: width,
                is_read: 1,
                ..Default::default()
            };
            write_port(&mut state, port, 0xff);
            assert_eq!(
                platform_io_action(&mut state, &read).unwrap().read_value,
                Some(0)
            );
        }
    }

    #[test]
    fn guest_reset_and_power_are_distinct() {
        for (port, preparation, reset) in [(0xcf9, 2, 6), (0x92, 2, 3), (0x64, 0x20, 0xfe)] {
            let mut s = PlatformIoState::default();
            write_port(&mut s, port, preparation);
            assert!(!s.reset);
            write_port(&mut s, port, reset);
            assert!(s.reset);
            assert!(!s.power.off);
        }
    }

    fn write_port(state: &mut PlatformIoState, port: u16, value: u8) {
        let _ = platform_io_action(
            state,
            &VmExitInfo {
                reason: exit_reason::IO_INSTRUCTION,
                io_port: port,
                access_size: 1,
                is_read: 0,
                io_data: value as u64,
                ..Default::default()
            },
        );
    }
}
