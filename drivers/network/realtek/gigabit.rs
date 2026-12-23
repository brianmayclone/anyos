//! RTL8168, RTL8111 and RTL810x. Order of steps after OpenBSD's re.c.
use super::registers::*;

const TX_POLL: u32 = 0x38;
const MASK: u32 = 0x3c;
const STATUS: u32 = 0x3e;
const PORT: u32 = 0x60;
const MISC: u32 = 0xf0;
const SAVING: u32 = 0x82;
const EARLY_TX: u32 = 0xec;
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
    port_power: bool,
    port_sleeps: bool,
    statistics_off: bool,
    early_off: u32,
    /// 8169 and 8110 on the older PCI bus.
    first: bool,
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

    pub fn start<B: Bus>(&self, bus: &mut B, rx: u64, tx: u64, longest: u16) -> Result<[u8; 6]> {
        let mac = read_mac(bus, MAC);
        if !usable(mac) {
            return Err("no network address");
        }
        self.stop(bus)?;
        if self.port_power {
            bus.change8(PORT_POWER, 0, 0x80);
        }
        if self.port_sleeps {
            Self::port_write(bus, 0x1f, 0);
            Self::port_write(bus, 0x0e, 0);
        }
        // This register comes before all others.
        bus.write16(CPLUS, 0x0001 | 0x0008 | if self.statistics_off { 0x0080 } else { 0x0002 });
        write_mac(bus, mac);
        set_rings(bus, rx, tx);
        if self.gate {
            bus.change32(MISC, RX_GATE, 0);
        }
        bus.write32(TX_CONFIG, 0x0300_0700);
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
            Some(control) if control & 0x0800 != 0 || control & 0x1000 == 0 => {
                Self::port_write(bus, 0, 0x1200)
            }
            _ => {}
        }
        bus.write16(STATUS, u16::MAX);
        bus.write16(MASK, EVENTS);
        Ok(mac)
    }

    pub fn send<B: Bus>(bus: &mut B) {
        bus.write8(TX_POLL, 0x40);
    }

    /// Acknowledge what happened. True if frames may be waiting.
    pub fn events<B: Bus>(bus: &mut B) -> Option<bool> {
        let status = bus.read16(STATUS);
        if status == 0 || status == u16::MAX {
            return None;
        }
        bus.write16(STATUS, status);
        Some(status & 0x53 != 0)
    }
}
