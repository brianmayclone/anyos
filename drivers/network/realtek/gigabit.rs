//! RTL8168, RTL8111 and RTL810x. Order of steps after OpenBSD's re.c, how the
//! 8168G and later ones are taken from the firmware after Realtek's driver for
//! FreeBSD. What the 8168H may not switch off to save power was taken from
//! the behaviour of Linux, without its code.
use super::registers::*;

const TX_POLL: u32 = 0x38;
const MASK: u32 = 0x3c;
const STATUS: u32 = 0x3e;
const PORT: u32 = 0x60;
const MISC: u32 = 0xf0;
const SAVING: u32 = 0x82;
const EARLY_TX: u32 = 0xec;
const TX_FETCH: u32 = 0x57;
/// Window to the registers of the network side.
const ERI_DATA: u32 = 0x70;
const ERI: u32 = 0x74;
/// Window to the registers of the controller inside.
const MAC_CPU: u32 = 0xb0;
/// Window to all registers of the port, of the lanes to the computer
const DEEP: u32 = 0xb8;
const LANES: u32 = 0x80;
const POWER: u32 = 0xd0;
const POWER_OFF_STATE: u32 = 0xf2;
const LISTS: u32 = 0xd2;
const FIFO: u32 = 0xd3;
const CONFIG2: u32 = 0x53;
const CONFIG3: u32 = 0x54;
const CONFIG5: u32 = 0x56;
const LEDS: u32 = 0x1b;
const BUSY: u32 = 1 << 31;
/// The firmware holds the chip to manage or wake the computer.
const FIRMWARE: u8 = 0x80;
const LISTS_READY: u16 = 0x0200;
const TX_AUTO: u32 = 1 << 7;
/// Received, receive error, link change, bus error.
const EVENTS: u16 = 0x8000 | 0x20 | 0x02 | 0x01;
const TX_IDLE: u32 = 1 << 11;
/// Closed after power on from the 8168G on: nothing is received behind it.
const RX_GATE: u32 = 1 << 19;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chip {
    /// Understands the stop request before a reset.
    stop: bool,
    /// Reports when everything has been sent.
    reports_idle: bool,
    gate: bool,
    /// 8168EP and 8168FP, with a manager of their own.
    managed: bool,
    /// 8168H
    h: bool,
    port_power: bool,
    port_sleeps: bool,
    statistics_off: bool,
    early_off: u32,
    /// 8169 and 8110 on the older PCI bus.
    first: bool,
    /// Announces events with messages (MSI), which Linux leaves off on others.
    pub messages: bool,
}

/// Steps of the start that did not end in time. The start goes on all the same,
/// as it does on Linux, but the log has to tell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Late {
    /// The chip did not report its buffer lists as ready, out of two times.
    pub lists: u8,
    /// Registers of the network side that could not be set.
    pub settings: u8,
}

impl Chip {
    pub fn identify(tx_config: u32) -> Self {
        let mut c = Self::default();
        match tx_config & 0x7c80_0000 {
            // 8168E-VL, 8168F, 8411
            0x2c80_0000 | 0x4800_0000 | 0x4880_0000 => {
                (c.stop, c.reports_idle, c.port_sleeps, c.statistics_off) = (true, true, true, true);
                c.early_off = 0x3800;
            }
            // 8168G, 8168EP, 8168GU, 8168H, 8168FP, 8411B
            0x4c00_0000 | 0x5000_0000 | 0x5080_0000 | 0x5400_0000 | 0x5480_0000 | 0x5c80_0000 => {
                (c.stop, c.reports_idle, c.port_sleeps, c.statistics_off) = (true, true, true, true);
                c.gate = true;
                c.managed = matches!(tx_config & 0x7c80_0000, 0x5000_0000 | 0x5480_0000);
                c.h = tx_config & 0x7c80_0000 == 0x5400_0000;
                c.early_off = 0x0800;
            }
            // 8105E, 8402, 8106E
            0x4080_0000 | 0x4400_0000 | 0x4480_0000 => {
                (c.stop, c.port_sleeps, c.statistics_off, c.port_power) = (true, true, true, true);
                c.reports_idle = tx_config & 0x7c80_0000 != 0x4080_0000;
            }
            // 8168D, 8168E, 8401E
            0x2800_0000 | 0x2c00_0000 | 0x2400_0000 => {
                (c.stop, c.port_sleeps, c.statistics_off, c.port_power) = (true, true, true, true);
            }
            // 8168C, 8168CP, 8102E, 8102EL
            0x3c00_0000 | 0x3c80_0000 | 0x3480_0000 | 0x2480_0000 => {
                (c.stop, c.port_sleeps, c.statistics_off) = (true, true, true);
            }
            // 8168DP and the first 8168B, 8100E, 8101E and 8169
            0x2880_0000 => (c.port_sleeps, c.statistics_off) = (true, true),
            0 | 0x0080_0000 | 0x0400_0000 | 0x1000_0000 | 0x1800_0000 | 0x7c80_0000 => c.first = true,
            _ => {}
        }
        c.messages = matches!(
            tx_config & 0x7c80_0000,
            0x2800_0000..=0x2c80_0000 | 0x3c00_0000 | 0x3c80_0000 | 0x4080_0000..=0x5c80_0000
        );
        c
    }

    fn port_write<B: Bus>(bus: &mut B, reg: u32, value: u16) {
        bus.write32(PORT, 1 << 31 | reg << 16 | u32::from(value));
        bus.until(80, 25, |b| b.read32(PORT) >> 31 == 0);
        bus.wait_us(20);
    }

    fn port_read<B: Bus>(bus: &mut B, reg: u32) -> Option<u16> {
        bus.write32(PORT, reg << 16);
        let ready = bus.until(80, 25, |b| b.read32(PORT) >> 31 == 1);
        let value = bus.read32(PORT) as u16;
        bus.wait_us(20);
        ready.then_some(value)
    }

    fn mac_read<B: Bus>(bus: &mut B, reg: u16) -> u16 {
        bus.write32(MAC_CPU, u32::from(reg >> 1) << 16);
        bus.read32(MAC_CPU) as u16
    }
    fn mac_write<B: Bus>(bus: &mut B, reg: u16, value: u16) {
        bus.write32(MAC_CPU, BUSY | u32::from(reg >> 1) << 16 | u32::from(value));
    }
    fn mac<B: Bus>(bus: &mut B, reg: u16, clear: u16, set: u16) {
        let value = Self::mac_read(bus, reg) & !clear | set;
        Self::mac_write(bus, reg, value);
    }

    fn eri<B: Bus>(bus: &mut B, late: &mut Late, reg: u32, clear: u32, set: u32) {
        const ALL: u32 = 0xf << 12;
        bus.write32(ERI, ALL | reg);
        if !bus.until(100, 100, |b| b.read32(ERI) & BUSY != 0) {
            late.settings += 1;
            return;
        }
        let value = bus.read32(ERI_DATA) & !clear | set;
        bus.write32(ERI_DATA, value);
        bus.write32(ERI, BUSY | ALL | reg);
        if !bus.until(100, 100, |b| b.read32(ERI) & BUSY == 0) {
            late.settings += 1;
        }
    }

    fn window_read<B: Bus>(bus: &mut B, window: u32, at: u32) -> Option<u16> {
        bus.write32(window, at << 16);
        bus.until(200, 10, |b| b.read32(window) & BUSY != 0).then(|| bus.read32(window) as u16)
    }
    /// True if that changed something
    fn window<B: Bus>(bus: &mut B, late: &mut Late, window: u32, at: u32, clear: u16, set: u16) -> bool {
        let Some(old) = Self::window_read(bus, window, at) else {
            late.settings += 1;
            return false;
        };
        let new = old & !clear | set;
        if new != old {
            bus.write32(window, BUSY | at << 16 | u32::from(new));
            late.settings += u8::from(!bus.until(200, 10, |b| b.read32(window) & BUSY == 0));
            bus.wait_us(10);
        }
        new != old
    }
    fn deep<B: Bus>(bus: &mut B, late: &mut Late, reg: u32, clear: u16, set: u16) -> bool {
        Self::window(bus, late, DEEP, reg >> 1, clear, set)
    }

    /// The port must not save energy either. If only the network side stops
    /// it, the partner still falls silent between frames and nobody here
    /// expects that. True if the partner has to be told.
    fn keep_port_awake<B: Bus>(&self, bus: &mut B, late: &mut Late) -> bool {
        Self::deep(bus, late, 0xa432, 1 << 4, 0);
        // Not without a cable, the 8168H also not at 10 Mbit/s or when idle.
        Self::deep(bus, late, 0xa430, if self.h { 1 << 2 | 1 } else { 1 << 2 }, 0);
        if self.h {
            Self::deep(bus, late, 0xa442, 1 << 7, 0);
        }
        Self::deep(bus, late, 0xa5d0, 0x0006, 0)
    }

    /// Take the chip from the firmware, which may keep it for waking up or
    /// managing the computer. Until then it answers only for a while or not
    /// at all.
    fn take_over<B: Bus>(bus: &mut B, late: &mut Late) {
        let mut lists_ready = |bus: &mut B| {
            late.lists += u8::from(!bus.until(42, 100, |b| b.read16(LISTS) & LISTS_READY != 0));
        };
        bus.change32(MISC, 0, RX_GATE);
        bus.change8(COMMAND, TX_ON | RX_ON, 0);
        bus.wait_us(1000);
        bus.change8(FIFO, FIRMWARE, 0);
        Self::mac(bus, 0xe8de, 0x4000, 0);
        lists_ready(bus);
        Self::mac(bus, 0xe8de, 0, 0x8000);
        lists_ready(bus);
    }

    /// Buffers, flow control and filters, which a reset does not set.
    fn prepare<B: Bus>(&self, bus: &mut B, late: &mut Late) {
        // Switch off changes a previous system has loaded into the chip.
        Self::mac_write(bus, 0xfc38, 0);
        for reg in (0xfc28..0xfc38).step_by(2) {
            Self::mac_write(bus, reg, 0);
        }
        bus.wait_us(3000);
        Self::mac_write(bus, 0xfc26, 0);

        if self.h {
            // Levels and timing of the lanes to the computer
            for (at, clear, set) in [
                (0x1e, 0x0800, 0x0001),
                (0x1d, 0, 0x0800),
                (0x05, u16::MAX, 0x2089),
                (0x06, u16::MAX, 0x5881),
                (0x04, u16::MAX, 0x854a),
                (0x01, u16::MAX, 0x068b),
            ] {
                Self::window(bus, late, LANES, at, clear, set);
            }
            // The port has measured the clock. The network side needs it for
            // its millisecond.
            let ticks = Self::window_read(bus, DEEP, 0xc426 >> 1).unwrap_or(0) & 0x3fff;
            if ticks != 0 {
                Self::mac(bus, 0xd412, 0x0fff, (16_000_000 / u32::from(ticks)) as u16 & 0x0fff);
            }
            // No deeper sleep of the link either
            Self::mac(bus, 0xe092, 0x00ff, 0);
            Self::mac(bus, 0xd400, 0x0001, 0);
            Self::mac(bus, 0xe63e, 0x000e, 0);
            Self::mac(bus, 0xe63e, 0, 0x0001);
            Self::mac(bus, 0xe63e, 0x0001, 0);
            Self::mac_write(bus, 0xc094, 0);
            Self::mac_write(bus, 0xc09e, 0);
            Self::mac_write(bus, 0xe098, 0x0aa2);
        }
        // How full the receive buffer may get before the partner has to pause
        // and when it may go on.
        let (go_on, pause) = if self.managed { (0x2f, 0x5f) } else { (0x38, 0x48) };
        Self::eri(bus, late, 0xd4, 0, 0x1f80);
        Self::eri(bus, late, 0xc8, u32::MAX, 0x0008_0002);
        Self::eri(bus, late, 0xcc, 0xffff, go_on);
        Self::eri(bus, late, 0xd0, 0xffff, pause);
        Self::eri(bus, late, 0xe8, u32::MAX, 0x0010_0006);
        // Start the filter for received frames anew.
        Self::eri(bus, late, 0xdc, 0x01, 0);
        Self::eri(bus, late, 0xdc, 0, if self.h { 0x1d } else { 0x01 });
        if self.h {
            Self::mac_write(bus, 0xe054, 0);
            Self::eri(bus, late, 0x5f0, 0x0f0f, 0);
        } else {
            Self::eri(bus, late, 0x5f0, 0xffff, 0x4f87);
        }
        Self::eri(bus, late, 0x2fc, 0x07, if self.managed { 0x03 } else { 0x01 });
        // No energy saving on the line: it costs time and breaks some switches.
        Self::eri(bus, late, 0x1b0, 0x1003, 0);
        if self.h {
            Self::mac(bus, 0xe056, 0x00f0, 0);
            Self::mac(bus, 0xe052, 0xe008, 0x8000);
            Self::mac(bus, 0xd420, 0x0fff, 0x045f);
            Self::mac(bus, 0xe0d6, 0x01ff, 0x017f);
            Self::mac_write(bus, 0xc142, 0xffff);
        }
        bus.change8(LEDS, 0x07, 0);
        bus.change8(LOCK, 0, UNLOCKED);
        // Do not sleep deeply while no cable is connected, nor get ready to
        // lose the link to the computer.
        bus.change8(CONFIG3, 0x03, 0);
        // Nor on the PCI Express link, as the multi-gigabit chips.
        bus.change8(CONFIG2, 0x80, 0);
        bus.change8(CONFIG5, 0x01, 0);
        if !self.managed {
            bus.change8(CONFIG2, 0, 0x20);
        }
        bus.change8(LOCK, UNLOCKED, 0);
        if !self.managed {
            bus.write8(TX_FETCH, 4);
            Self::mac_write(bus, 0xc140, 0xffff);
        }
        if self.h || self.managed {
            // Parts of the chip would go to sleep when little is received.
            bus.change8(POWER, 0xc0, 0);
            bus.change8(POWER_OFF_STATE, 0x40, 0);
        }
    }

    pub fn silence<B: Bus>(bus: &mut B) {
        bus.write16(MASK, 0);
    }

    /// End all memory accesses.
    pub fn stop<B: Bus>(&self, bus: &mut B) -> Result<()> {
        bus.write16(MASK, 0);
        bus.change32(RX_CONFIG, ACCEPT_MASK, 0);
        if self.stop {
            bus.write8(COMMAND, STOP | TX_ON | RX_ON);
            if self.reports_idle {
                bus.until(100, 100, |b| b.read32(TX_CONFIG) & TX_IDLE != 0);
            }
        } else {
            bus.write8(COMMAND, 0);
        }
        bus.wait_us(1000);
        bus.write8(COMMAND, RESET);
        if !bus.until(1000, 10, |b| b.read8(COMMAND) & RESET == 0) {
            return Err("the reset does not end");
        }
        if self.first {
            bus.write8(SAVING, 1);
        }
        bus.write16(STATUS, u16::MAX);
        Ok(())
    }

    pub fn start<B: Bus>(&self, bus: &mut B, rx: u64, tx: u64, longest: u16) -> Result<([u8; 6], Late)> {
        let mut late = Late::default();
        let mac = read_mac(bus, MAC);
        if !usable(mac) {
            return Err("no network address");
        }
        if self.gate {
            Self::take_over(bus, &mut late);
        }
        self.stop(bus)?;
        if self.gate {
            self.prepare(bus, &mut late);
        }
        if self.port_power {
            bus.change8(PORT_POWER, 0, 0x80);
        }
        if self.port_sleeps {
            Self::port_write(bus, 0x1f, 0);
            Self::port_write(bus, 0x0e, 0);
        }
        let tell = self.gate && self.keep_port_awake(bus, &mut late);
        // This register comes before all others.
        bus.write16(CPLUS, 0x0001 | 0x0008 | if self.statistics_off { 0x0080 } else { 0x0002 });
        write_mac(bus, mac);
        set_rings(bus, rx, tx);
        if self.gate {
            bus.change32(MISC, RX_GATE, 0);
        }
        bus.write32(TX_CONFIG, 0x0300_0700 | if self.gate { TX_AUTO } else { 0 });
        bus.write8(EARLY_TX, 16);
        let receive = 0xe700 | self.early_off;
        bus.write32(RX_CONFIG, receive);
        bus.write16(RX_MAX, longest);
        bus.write8(COMMAND, TX_ON | RX_ON);
        bus.write32(MULTICAST, u32::MAX);
        bus.write32(MULTICAST + 4, u32::MAX);
        bus.write32(RX_CONFIG, receive | ACCEPT);
        // Firmware or a previous system may have left the port asleep.
        match Self::port_read(bus, 0) {
            Some(control) if tell || control & 0x0800 != 0 || control & 0x1000 == 0 => {
                Self::port_write(bus, 0, 0x1200)
            }
            _ => {}
        }
        bus.write16(STATUS, u16::MAX);
        Ok((mac, late))
    }

    /// Announce events, also one that came up since the start.
    pub fn listen<B: Bus>(bus: &mut B) {
        bus.write16(MASK, EVENTS);
    }

    pub fn send<B: Bus>(bus: &mut B) {
        bus.write8(TX_POLL, 0x40);
    }

    /// Events that came up, and those that are announced
    pub fn state<B: Bus>(bus: &B) -> (u32, u32) {
        (bus.read16(STATUS).into(), bus.read16(MASK).into())
    }

    /// Acknowledge what happened. True if frames may be waiting.
    pub fn events<B: Bus>(bus: &mut B) -> Option<bool> {
        let status = bus.read16(STATUS);
        if status == 0 || status == u16::MAX {
            return None;
        }
        // A message is sent when the first event comes up. Allowing them anew
        // also announces one that arrived since the status was read.
        bus.write16(MASK, 0);
        bus.write16(STATUS, status);
        bus.write16(MASK, EVENTS);
        Some(status & 0x53 != 0)
    }
}
