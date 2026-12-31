//! RTL8125, RTL8126 and RTL8127. Order of steps after OpenBSD's if_rge.c.
//! The maker's extra firmware is not loaded, the chips work with their own.
use super::{registers::*, tables::*};

const INT_CONFIG0: u32 = 0x34;
const MASK: u32 = 0x38;
const STATUS: u32 = 0x3c;
const CONFIG1: u32 = 0x52;
const CONFIG2: u32 = 0x53;
const CONFIG5: u32 = 0x56;
const TX_FETCH: u32 = 0x57;
const TIMERS: [u32; 4] = [0x58, 0x5c, 0x8c, 0xf4];
const CSI_DATA: u32 = 0x64;
const CSI: u32 = 0x68;
const INT_CONFIG1: u32 = 0x7a;
const LANES: u32 = 0x80;
const TX_START: u32 = 0x90;
const MAC_CPU: u32 = 0xb0;
const PORT: u32 = 0xb8;
const POWER: u32 = 0xd0;
const TWI: u32 = 0xd2;
const FIFO: u32 = 0xd3;
const RX_FORMAT: u32 = 0xd8;
const QUEUES_IDLE: u32 = 0xe2;
const GATE: u32 = 0xf2;
const SPREADING: u32 = 0x4500;
const RX_QUEUES: u32 = 0x4800;
const STORED_MAC: u32 = 0x19e0;
const EVENTS: u32 = 0x8000 | 0x20 | 0x02 | 0x01;
const BUSY: u32 = 1 << 31;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    R25,
    R25B,
    R25Bp,
    R25D1,
    R25D2,
    R26A,
    R26B,
    R27,
}
use Kind::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: Kind,
}

impl Chip {
    pub fn identify(tx_config: u32) -> Option<Self> {
        let kind = match tx_config & 0x7cf0_0000 {
            0x6090_0000 => R25,
            0x6410_0000 => R25B,
            0x6810_0000 => R25Bp,
            0x6880_0000 => R25D1,
            0x6890_0000 => R25D2,
            0x6490_0000 => R26A,
            0x64a0_0000 => R26B,
            0x6c90_0000 => R27,
            _ => return None,
        };
        Some(Self { kind })
    }
    pub fn name(&self) -> &'static str {
        match self.kind {
            R25 | R25B | R25Bp | R25D1 | R25D2 => "Realtek 2.5 Gigabit Ethernet",
            R26A | R26B => "Realtek 5 Gigabit Ethernet",
            R27 => "Realtek 10 Gigabit Ethernet",
        }
    }
    fn is_d(&self) -> bool {
        matches!(self.kind, R25D1 | R25D2)
    }
    fn is_26(&self) -> bool {
        matches!(self.kind, R26A | R26B)
    }
    fn is_27(&self) -> bool {
        self.kind == R27
    }
    pub fn short_rx(&self) -> bool {
        !matches!(self.kind, R25 | R25B)
    }
    pub fn short_tx(&self) -> bool {
        self.is_26() || self.is_27()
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
    fn port_read<B: Bus>(bus: &mut B, reg: u16) -> u16 {
        bus.write32(PORT, u32::from(reg >> 1) << 16);
        bus.until(20_000, 1, |b| b.read32(PORT) & BUSY != 0);
        bus.read32(PORT) as u16
    }
    fn port_write<B: Bus>(bus: &mut B, reg: u16, value: u16) {
        bus.write32(PORT, BUSY | u32::from(reg >> 1) << 16 | u32::from(value));
        bus.until(20_000, 1, |b| b.read32(PORT) & BUSY == 0);
    }
    fn port<B: Bus>(bus: &mut B, reg: u16, clear: u16, set: u16) {
        let value = Self::port_read(bus, reg) & !clear | set;
        Self::port_write(bus, reg, value);
    }
    /// The registers every network port has, by their usual number.
    fn common(reg: u16) -> u16 {
        0xa400 + reg * 2
    }
    fn lanes_read<B: Bus>(bus: &mut B, reg: u16) -> u16 {
        bus.write32(LANES, u32::from(reg & 0x7f) << 16);
        bus.until(20_000, 1, |b| b.read32(LANES) & BUSY != 0);
        let value = bus.read32(LANES) as u16;
        bus.wait_us(20);
        value
    }
    fn lanes_write<B: Bus>(bus: &mut B, reg: u16, value: u16) {
        bus.write32(LANES, BUSY | u32::from(reg & 0x7f) << 16 | u32::from(value));
        bus.until(20_000, 1, |b| b.read32(LANES) & BUSY == 0);
        bus.wait_us(20);
    }
    /// Its own PCI registers, also those beyond the first 256 bytes.
    fn pci<B: Bus>(bus: &mut B, reg: u32, clear: u32, set: u32) {
        bus.write32(CSI, reg & 0xfff | 0xf000);
        if !bus.until(20_000, 1, |b| b.read32(CSI) & BUSY != 0) {
            return;
        }
        let value = bus.read32(CSI_DATA) & !clear | set;
        bus.wait_us(20);
        bus.write32(CSI_DATA, value);
        bus.write32(CSI, reg & 0xfff | 0xf000 | BUSY);
        bus.until(20_000, 1, |b| b.read32(CSI) & BUSY == 0);
        bus.wait_us(20);
    }

    fn port_control<B: Bus>(bus: &mut B, take: bool) {
        Self::port(bus, 0xb820, 0x10, if take { 0x10 } else { 0 });
        for _ in 0..1000 {
            if (Self::port_read(bus, 0xb800) & 0x40 != 0) == take {
                break;
            }
            bus.wait_us(100);
        }
    }

    fn follow<B: Bus>(bus: &mut B, steps: &[Step]) {
        for &(reg, keep, set) in steps {
            match (reg, keep) {
                (0, _) => Self::port_control(bus, set != 0),
                (_, 0) => Self::port_write(bus, reg, set),
                (_, 0xffff) if set == 0 => drop(Self::port_read(bus, reg)),
                _ => Self::port(bus, reg, !keep, set),
            }
        }
    }

    fn follow_lanes<B: Bus>(bus: &mut B, steps: &[Step]) {
        for &(reg, keep, set) in steps {
            let old = if keep == 0 { 0 } else { Self::lanes_read(bus, reg) & keep };
            Self::lanes_write(bus, reg, old | set);
        }
    }

    fn no_link_sleep<B: Bus>(&self, bus: &mut B) {
        if self.is_26() || self.is_27() {
            bus.change8(INT_CONFIG0, 0x08, 0);
        } else {
            bus.change8(CONFIG2, 0x80, 0);
        }
        bus.change8(CONFIG5, 0x01, 0);
    }

    /// End all memory accesses.
    pub fn stop<B: Bus>(&self, bus: &mut B) -> Result<()> {
        bus.write32(MASK, 0);
        let pending = bus.read32(STATUS);
        bus.write32(STATUS, pending);
        for timer in TIMERS {
            bus.write32(timer, 0);
        }
        bus.change32(RX_CONFIG, ACCEPT_MASK, 0);
        bus.change8(GATE, 0, 0x08);
        bus.change8(COMMAND, 0, STOP);
        bus.wait_us(200);
        bus.until(3000, 50, |b| b.read8(FIFO) & 0x30 == 0x30);
        if self.kind != R25 {
            bus.until(3000, 50, |b| b.read16(QUEUES_IDLE) & 0x0103 == 0x0103);
        }
        bus.change8(COMMAND, !(TX_ON | RX_ON), 0);
        bus.write8(COMMAND, RESET);
        if !bus.until(100, 100, |b| b.read8(COMMAND) & RESET == 0) {
            return Err("the reset does not end");
        }
        Ok(())
    }

    /// Take the chip back from the firmware, which may keep it for waking up
    /// or managing the computer.
    fn take_over<B: Bus>(&self, bus: &mut B) -> Result<()> {
        Self::mac_write(bus, 0xc0bc, 0x00ff);
        self.stop(bus)?;
        bus.change8(FIFO, 0x80, 0);
        Self::mac(bus, 0xe8de, 0x4000, 0);
        bus.until(10, 100, |b| b.read16(TWI) & 0x0200 != 0);
        let (empty, full) = match self.kind {
            R26A | R26B => (0x107c, ((14447 + 1500) >> 4) as u16),
            R27 => (0x07d0, 0x01b5),
            _ => (0x06be, ((14125 + 1500) >> 4) as u16),
        };
        Self::mac_write(bus, 0xc0aa, empty);
        Self::mac_write(bus, 0xc0a6, full);
        Self::mac_write(bus, 0xc01e, 0x5555);
        bus.until(10, 100, |b| b.read16(TWI) & 0x0200 != 0);
        if Self::mac_read(bus, 0xd42c) & 0x0100 != 0 {
            for _ in 0..100 {
                if Self::port_read(bus, 0xa420) & 7 == 2 {
                    break;
                }
                bus.wait_us(1000);
            }
            Self::mac(bus, 0xd42c, 0x0100, 0);
            if self.kind != R25 {
                Self::port(bus, 0xa466, 0x0001, 0);
            }
            Self::port(bus, 0xa468, 0x000a, 0);
        }
        Ok(())
    }

    fn prepare<B: Bus>(&self, bus: &mut B) {
        bus.change8(PORT_POWER, 0, 0xc0);
        Self::port_write(bus, Self::common(0), 0x1000);
        for _ in 0..100 {
            if Self::port_read(bus, 0xa420) & 7 == 3 {
                break;
            }
            bus.wait_us(1000);
        }
        bus.change8(LOCK, 0, UNLOCKED);
        self.no_link_sleep(bus);
        bus.change8(0xf1, 0x80, 0);
        if self.is_d() {
            Self::mac(bus, 0xd434, 0, 0x0002);
        }
        Self::mac(bus, 0xd40a, 0x0010, 0);
        // Switch off changes a previous system has loaded into the chip.
        Self::mac_write(bus, 0xfc48, 0);
        for reg in (0xfc28..0xfc48).step_by(2) {
            Self::mac_write(bus, reg, 0);
        }
        bus.wait_us(3000);
        Self::mac_write(bus, 0xfc26, 0);
        if self.kind == R25 && Self::port_read(bus, 0xc416) != 0x0500 {
            Self::port_control(bus, true);
            Self::port_write(bus, 0xc416, 0);
            Self::port_write(bus, 0xc416, 0x0500);
            Self::port_control(bus, false);
        }
        Self::pci(bus, 0x108, 0, 0x0010_0000);
        bus.change8(LOCK, UNLOCKED, 0);
    }

    fn speeds(&self) -> u16 {
        0x0080 | if self.short_tx() { 0x0100 } else { 0 } | if self.is_27() { 0x1000 } else { 0 }
    }

    fn set_up_port<B: Bus>(&self, bus: &mut B) -> Result<()> {
        match self.kind {
            R25 => Self::follow_lanes(bus, &EPHY_R25),
            R25B => Self::follow_lanes(bus, &EPHY_R25B),
            R27 => Self::follow_lanes(bus, &EPHY_R27),
            _ => {}
        }
        Self::port(bus, Self::common(4), 0x01e0, 0);
        Self::port(bus, Self::common(9), 0x0300, 0);
        Self::port(bus, 0xa5d4, self.speeds(), 0);
        Self::port_write(bus, Self::common(0), 0x9200);
        let mut tries = 2500;
        while Self::port_read(bus, Self::common(0)) & 0x8000 != 0 {
            tries -= 1;
            if tries == 0 {
                return Err("the network port does not answer");
            }
            bus.wait_us(1000);
        }
        Self::follow(
            bus,
            match self.kind {
                R25 => &PHY_R25,
                R25B => &PHY_R25B,
                R25Bp => &PHY_R25BP,
                R25D1 => &PHY_R25D_1,
                R25D2 => &PHY_R25D_2,
                R26A => &PHY_R26_1,
                R26B => &PHY_R26_2,
                R27 => &PHY_R27,
            },
        );
        Self::port(bus, 0xa5b4, 0x8000, 0);
        // No energy saving on the line: it costs time and breaks some switches.
        Self::mac(bus, 0xe040, 0x0003, 0);
        match self.kind {
            R25 => {
                Self::mac(bus, 0xeb62, 0x0006, 0);
                Self::port(bus, 0xa432, 0x0010, 0);
            }
            R26A | R26B | R27 => {}
            _ => Self::port(bus, 0xa432, 0, 0x0010),
        }
        Self::port(bus, 0xa5d0, if self.is_27() { 0x000e } else { 0x0006 }, 0);
        Self::port(bus, 0xa6d4, if self.short_tx() { 0x0003 } else { 0x0001 }, 0);
        Self::port(bus, 0xa6d8, 0x0010, 0);
        Self::port(bus, 0xa428, 0x0080, 0);
        Self::port(bus, 0xa4a2, 0x0200, 0);
        Self::mac(bus, 0xe052, 0x0001, 0);
        Self::port(bus, 0xa442, 0x3000, 0);
        Self::port(bus, 0xa430, 0x8000, 0);
        Ok(())
    }

    fn connect<B: Bus>(&self, bus: &mut B) {
        Self::port(bus, 0xa428, 0x0200, 0);
        Self::port(bus, 0xa5ea, if self.short_tx() { 0x0007 } else { 0x0001 }, 0);
        // 10 and 100 Mbit/s with flow control, 1 Gbit/s, then everything above.
        Self::port_write(bus, Self::common(4), 0x01e0 | 0x0c00);
        Self::port_write(bus, Self::common(9), 0x0300);
        Self::port(bus, 0xa5d4, 0, self.speeds());
        Self::port_write(bus, Self::common(0), 0x9200);
    }

    pub fn start<B: Bus>(&self, bus: &mut B, rx: u64, tx: u64, longest: u16) -> Result<[u8; 6]> {
        let mac = [read_mac(bus, STORED_MAC), read_mac(bus, MAC)]
            .into_iter()
            .find(|m| usable(*m))
            .ok_or("no network address")?;
        self.take_over(bus)?;
        self.prepare(bus);
        self.stop(bus)?;
        write_mac(bus, mac);
        self.set_up_port(bus)?;

        bus.change8(LOCK, 0, UNLOCKED);
        bus.change8(0xf1, 0x80, 0);
        self.no_link_sleep(bus);
        bus.write16(0x6048, 16408);
        set_rings(bus, rx, tx);
        let receive = match self.kind {
            R25 => 0x4100_0400,
            R25B => 0x4100_0c00,
            R25Bp | R25D1 | R25D2 => 0x4020_0c00,
            R26A | R26B | R27 => 0x4020_0d00,
        };
        bus.write32(RX_CONFIG, receive);
        bus.write32(TX_CONFIG, 0x0300_0700);
        Self::pci(bus, 0x70c, 0x3f00_0000, 0x2700_0000);
        if self.short_tx() {
            Self::pci(bus, 0x890, 1, 0);
        } else if matches!(self.kind, R25 | R25B) {
            bus.write16(0x0382, 0x221b);
        }
        // One queue in each direction.
        bus.write32(SPREADING, 0);
        let queues = bus.read16(RX_QUEUES) & !0x001c;
        bus.write16(RX_QUEUES, queues);
        bus.change8(CONFIG1, 0x10, 0);
        Self::mac_write(bus, 0xc140, 0xffff);
        Self::mac_write(bus, 0xc142, 0xffff);
        if self.short_tx() {
            Self::mac(bus, 0xeb58, 0x0003, 0x0002);
        } else {
            Self::mac(bus, 0xeb58, 0, 0x0001);
        }
        if self.short_rx() {
            bus.change8(RX_FORMAT, 0, 0x02);
        }
        if self.is_27() {
            Self::mac(bus, 0xe00c, 0x1000, 0);
            Self::mac(bus, 0xc0c2, 0x0040, 0);
        }
        if self.kind == R25Bp || self.is_d() || self.is_26() {
            bus.change8(RX_FORMAT, 0x01, 0);
        }
        match self.kind {
            R25B => Self::mac(bus, 0xe614, 0x0700, 0x0200),
            R27 => Self::mac(bus, 0xe614, 0x0f00, 0x0f00),
            _ => Self::mac(bus, 0xe614, 0x0700, 0x0300),
        }
        Self::mac(bus, 0xe63e, 0x0c00, 0);
        Self::mac(bus, 0xe63e, 0x0030, 0x0020);
        Self::mac(bus, 0xc0b4, 0x0001, 0);
        Self::mac(bus, 0xc0b4, 0, 0x0001);
        Self::mac(bus, 0xc0b4, 0, 0x000c);
        Self::mac(bus, 0xeb6a, 0x00ff, 0x0033);
        Self::mac(bus, 0xeb50, 0x03e0, 0x0040);
        Self::mac(bus, 0xe056, 0x00f0, 0);
        bus.write8(TX_FETCH, 0x10);
        Self::mac(bus, 0xe040, 0x1000, 0);
        Self::mac(bus, 0xea1c, 0x0003, 0x0001);
        Self::mac_write(
            bus,
            0xe0c0,
            match self.kind {
                R25 | R25B | R25Bp => 0x4400,
                R25D1 | R25D2 => 0x4403,
                _ => 0x4000,
            },
        );
        Self::mac(bus, 0xe052, 0, 0x0060);
        Self::mac(bus, 0xe052, 0x0088, 0);
        Self::mac(bus, 0xd430, 0x0fff, 0x045f);
        bus.change8(POWER, 0, 0xc0);
        bus.change8(GATE, 0, 0x40);
        if self.kind == R25 {
            bus.change8(FIFO, 0, 0x01);
        }
        Self::mac(bus, 0xe080, 0x0002, 0);
        Self::mac(bus, 0xea1c, if self.short_tx() { 0x0304 } else { 0x0004 }, 0);
        Self::mac(bus, 0xeb54, 0, 0x0001);
        bus.wait_us(1);
        Self::mac(bus, 0xeb54, 0x0001, 0);
        let value = bus.read16(0x1880) & !0x0030;
        bus.write16(0x1880, value);
        if self.is_27() {
            Self::mac(bus, 0xd40c, 0xe038, 0x8020);
        }
        // One plain interrupt without delays.
        if self.kind != R25 {
            let mut off = 0x01;
            if self.kind == R25Bp || self.is_d() || self.is_27() {
                off |= 0x20;
            }
            if self.is_27() {
                off |= 0x40;
            }
            bus.change8(INT_CONFIG0, off, 0);
        }
        for timer in TIMERS {
            bus.write32(timer, 0);
        }
        let delays = if self.kind == R25B || self.is_26() { 32 } else { 64 };
        for i in 0..delays {
            bus.write32(0x0a00 + i * 4, 0);
        }
        if self.kind == R25B || self.is_26() {
            bus.change8(INT_CONFIG0, if self.is_26() { 0x16 } else { 0x06 }, 0);
            bus.write16(INT_CONFIG1, 0);
        }
        Self::mac(bus, 0xc0ac, 0, 0x1f80);
        Self::mac_write(bus, 0xe098, 0xc302);
        Self::mac(bus, 0xe032, 0x0003, 0);
        Self::pci(bus, 0x98, 0x0000_ff00, 0);
        Self::mac(bus, 0xe092, 0x00ff, 0);
        if self.is_d() {
            Self::mac(bus, 0xd3f0, 0x0001, 0);
            Self::mac(bus, 0xd3f2, 0x0001, 0);
            Self::mac(bus, 0xe85a, 0x0040, 0);
        }
        let extended = !matches!(self.kind, R25 | R25B);
        let offload = bus.read16(CPLUS) | 0x20;
        bus.write16(CPLUS, offload);
        bus.write16(RX_MAX, longest | if extended { 0x8000 } else { 0 });
        bus.change8(GATE, 0x08, 0);
        bus.write32(MULTICAST, u32::MAX);
        bus.write32(MULTICAST + 4, u32::MAX);
        bus.write32(RX_CONFIG, receive | ACCEPT);
        if self.is_27() {
            bus.change8(0x0402, 0x01, 0);
        }
        self.no_link_sleep(bus);
        bus.change8(LOCK, UNLOCKED, 0);
        bus.wait_us(10);

        self.connect(bus);
        bus.write8(COMMAND, TX_ON | RX_ON);
        bus.write32(STATUS, u32::MAX);
        Ok(mac)
    }

    /// Announce events, also one that came up since the start.
    pub fn listen<B: Bus>(bus: &mut B) {
        bus.write32(MASK, EVENTS);
    }

    pub fn send<B: Bus>(bus: &mut B) {
        bus.write16(TX_START, 1);
    }

    /// Events that came up, and those that are announced
    pub fn state<B: Bus>(bus: &B) -> (u32, u32) {
        (bus.read32(STATUS), bus.read32(MASK))
    }

    /// Acknowledge what happened. True if frames may be waiting.
    pub fn events<B: Bus>(bus: &mut B) -> Option<bool> {
        let status = bus.read32(STATUS);
        if status == 0 || status == u32::MAX {
            return None;
        }
        bus.write32(STATUS, status);
        Some(status & 0x53 != 0)
    }
}
