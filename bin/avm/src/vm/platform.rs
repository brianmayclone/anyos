use super::{exit_reason, VmExitInfo};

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
    speaker: u8,
    power_control: u16,
    pm_enable: u16,
    pub(super) powered_off: bool,
    pub(super) reset: bool,
    channel2_low: Option<u8>,
    channel2_reload: u16,
    channel2_start: u32,
    channel2_high: bool,
    pm_clock: PmTimer,
}

// ACPI PM_TMR is a free-running 24-bit, 3.579545 MHz counter. The
// usual millisecond timer is too coarse for guest hardware calibration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct PmTimer {
    ticks_per_ms: u64,
    epoch: u64,
}
impl PmTimer {
    const HZ: u64 = 3_579_545;

    fn ticks(elapsed: u64, ticks_per_ms: u64) -> u32 {
        if ticks_per_ms == 0 {
            return 0;
        }
        let value = (elapsed as u128 * Self::HZ as u128) / (ticks_per_ms as u128 * 1000);
        value as u32 & 0xff_ffff
    }

    fn read(&mut self) -> u32 {
        #[cfg(all(target_arch = "x86_64", not(target_os = "linux")))]
        {
            if self.ticks_per_ms == 0 {
                let start = anyos_std::sys::uptime_ms();
                self.epoch = unsafe { core::arch::x86_64::_rdtsc() };
                anyos_std::process::sleep(24);
                let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(start);
                self.ticks_per_ms = (unsafe { core::arch::x86_64::_rdtsc() }
                    .wrapping_sub(self.epoch)
                    / elapsed.max(1) as u64)
                    .max(1);
            }
            return Self::ticks(
                unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(self.epoch),
                self.ticks_per_ms,
            );
        }
        #[cfg(any(not(target_arch = "x86_64"), target_os = "linux"))]
        Self::ticks(anyos_std::sys::uptime_ms() as u64, 1)
    }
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
            speaker: 0,
            power_control: 1,
            pm_enable: 0,
            powered_off: false,
            reset: false,
            channel2_low: None,
            channel2_reload: 0,
            channel2_start: 0,
            channel2_high: false,
            pm_clock: PmTimer::default(),
        }
    }
}

impl PlatformIoState {
    pub(super) fn setup(&mut self, ram_mb: u32, cpus: u32, boot_iso: bool) {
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
    pub(super) fn pending_irqs(&mut self, now: u32) -> [Option<u8>; 3] {
        self.pit.refresh(now);
        self.rtc_tick(now);
        [
            self.pit.pending_irq(),
            self.ps2.pending(),
            self.rtc_pending.then_some(8),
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

    let value = (exit.io_data & 0xff) as u8;
    match exit.io_port {
        0xb2 => match value {
            0xf1 => state.power_control |= 1,
            0xf0 => state.power_control &= !1,
            _ => {}
        },
        0xb002 => state.pm_enable = exit.io_data as u16,
        0xb004 => {
            state.power_control = exit.io_data as u16;
            if state.power_control & 0x3c00 == 0x2000 {
                state.powered_off = true;
            }
        }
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
            if !matches!(index, 12 | 13) {
                state.cmos[index] = value;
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
    match port {
        0xb002 => state.pm_enable as u32,
        0xb004 => state.power_control as u32,
        0xb008 => state.pm_clock.read(),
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
            let mut t = [0; 8];
            anyos_std::sys::time(&mut t);
            let year = u16::from_le_bytes([t[0], t[1]]);
            let value = match index {
                0 => t[6],
                2 => t[5],
                4 => t[4],
                6 => 1,
                7 => t[3],
                8 => t[2],
                9 => (year % 100) as u8,
                _ => (year / 100) as u8,
            };
            if state.cmos[0xb] & 4 == 0 {
                (((value / 10) << 4) | (value % 10)) as u32
            } else {
                value as u32
            }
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

fn is_platform_io_port(port: u16) -> bool {
    // SeaBIOS describes PCIU / PCID and B0EJ in the PIIX4 DSDT. An
    // unclaimed port floats high, which makes _E01 report removal of
    // every slot, including the IDE controller hosting the boot DVD.
    // AVM has a fixed PCI topology. No PCI or GPE event is pending.
    if matches!(port, 0xae00..=0xae0b | 0xafe0..=0xafe3) {
        return true;
    }
    matches!(
        port,
        IO_PORT_POST_DELAY | 0x61 | 0x92 | 0xcf9 | 0xb2 | 0xb3 | 0xb000
            ..=0xb03f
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
        assert_eq!(state.pending_irqs(10), [None, None, Some(8)]);
        assert_eq!(state.pending_irqs(11), [Some(0), None, Some(8)]);
        assert!(state.irq_vector(8).is_none());
        assert_eq!(state.irq_vector(0), Some(8));
        state.ack_irq(0);
        assert_eq!(state.pending_irqs(11), [None, None, Some(8)]);
        state.ack_irq(8);
        assert_eq!(state.pending_irqs(12), [Some(0), None, None]);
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
    fn pm_counter_has_fractional_millisecond_precision_and_wraps() {
        use super::PmTimer;
        assert_eq!(PmTimer::ticks(300_000, 3_000_000), 357);
        assert_eq!(PmTimer::ticks(3_000_000_000, 3_000_000), 3_579_545);
        assert_eq!(
            PmTimer::ticks(15_000_000_000, 3_000_000),
            5 * 3_579_545 - 0x1000000
        );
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
            assert!(!s.powered_off);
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
