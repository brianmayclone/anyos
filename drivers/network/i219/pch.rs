//! Comet Lake PCH-LAN. Register definitions cross-checked against the Intel
//! e1000e CNP board in Linux v6.8 (ich8lan.c, phy.c, regs.h and defines.h).
//! Only take over D0, firmware-initialized copper devices. A global reset
//! would also affect the shared PHY and require the PCH descriptor flush.
pub const PCI_ID: u32 = 0x0d4f_8086;
pub const CTRL: u32 = 0;
pub const STATUS: u32 = 8;
pub const EXT: u32 = 0x18;
pub const MDIC: u32 = 0x20;
pub const EXTCNF: u32 = 0xf00;
pub const RCTL: u32 = 0x100;
pub const TCTL: u32 = 0x400;
pub const RX: u32 = 0x2800;
pub const TX: u32 = 0x3800;
pub const TAIL: u32 = 0x18;
pub const DRV_LOAD: u32 = 1 << 28;
pub const ENABLE: u32 = 2;
const SWFLAG: u32 = 1 << 5;

pub fn pci_base(read: impl Fn(u8) -> u32) -> Option<u64> {
    if read(0) != PCI_ID || read(8) >> 8 != 0x020000 || read(12) & 0x007f0000 != 0 {
        return None;
    }
    let bar = read(0x10);
    // BAR0 is a non-prefetchable 128 KiB register aperture.
    let high = match bar & 15 {
        0 => 0,
        4 => read(0x14) as u64,
        _ => return None,
    };
    let base = (high << 32) | u64::from(bar & !15);
    if base == 0 || base & 0x1ffff != 0 || base >= 1 << 52 || read(4) & (1 << 20) == 0 {
        return None;
    }
    let mut at = read(0x34) as u8;
    let mut pm = false;
    for _ in 0..48 {
        if at == 0 {
            return pm.then_some(base);
        }
        if at < 64 || at & 3 != 0 {
            return None;
        }
        let cap = read(at);
        match cap as u8 {
            1 => {
                if at > 0xf8 || read(at + 4) & 3 != 0 {
                    return None;
                }
                pm = true;
            }
            5 if cap & (1 << 16) != 0 => return None,
            0x11 if cap & (1 << 31) != 0 => return None,
            _ => {}
        }
        at = (cap >> 8) as u8;
    }
    None
}

pub trait Bus {
    fn read(&self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, value: u32);
    fn wait_us(&self, us: u64);
    fn update(&mut self, reg: u32, clear: u32, set: u32) {
        self.write(reg, (self.read(reg) & !clear) | set)
    }
}
pub type Result<T> = core::result::Result<T, &'static str>;

fn mdio(bus: &mut impl Bus, addr: u32, reg: u32, value: Option<u16>) -> Result<u16> {
    let target = (addr << 21) | (reg << 16);
    let operation = match value {
        Some(v) => 1 << 26 | u32::from(v),
        None => 2 << 26,
    };
    bus.write(MDIC, target | operation);
    for _ in 0..1920 {
        bus.wait_us(50);
        let result = bus.read(MDIC);
        if result & (1 << 28) != 0 {
            if result & (1 << 30) != 0 || result & 0x1f0000 != reg << 16 {
                return Err("MDIC completion error");
            }
            return Ok(result as u16);
        }
    }
    Err("MDIC timeout")
}

fn copper(bus: &mut impl Bus) -> Result<()> {
    // HV page 0 is addressed via PHY 2. Only the page selector uses PHY 1.
    let phy = u32::from(mdio(bus, 2, 2, None)?) << 16 | u32::from(mdio(bus, 2, 3, None)?);
    if phy & !15 != 0x0154_00a0 {
        return Err("unexpected PCH PHY");
    }
    let control = mdio(bus, 2, 0, None)?;
    if control & 0xc000 != 0 {
        return Err("PHY reset or loopback active");
    }
    if control & 0x1c00 == 0x1000 && bus.read(STATUS) & 2 != 0 {
        return Ok(());
    }
    mdio(bus, 1, 31, Some(0))?;
    // CRS on half-duplex TX, copper downshift, auto MDI/MDIX.
    let cfg = mdio(bus, 2, 22, None)?;
    let mdi = mdio(bus, 2, 18, None)?;
    let anar = mdio(bus, 2, 4, None)?;
    let gigabit = mdio(bus, 2, 9, None)?;
    if [cfg, mdi, anar, gigabit].contains(&0xffff) {
        return Err("invalid PHY configuration");
    }
    mdio(bus, 2, 22, Some(cfg | 0x8c00))?;
    mdio(bus, 2, 18, Some((mdi & !0x600) | 0x400))?;
    // Advertise 10/100 half and full, 1000 full. No pause frames.
    mdio(bus, 2, 4, Some((anar & !0xfff) | 0x1e1))?;
    mdio(bus, 2, 9, Some((gigabit & !0x300) | 0x200))?;
    mdio(bus, 2, 0, Some((control & !0x0c00) | 0x1200))?;
    Ok(())
}

pub fn prepare(bus: &mut impl Bus) -> Result<[u8; 6]> {
    let ext = bus.read(EXT);
    if ext & (DRV_LOAD | 0x800) != 0
        || bus.read(CTRL) & 0x84000000 != 0
        || bus.read(STATUS) == u32::MAX
        || (bus.read(RCTL) | bus.read(TCTL)) & ENABLE != 0
    {
        return Err("PCH busy, resetting or in forced SMBus mode");
    }
    // RCTL/TCTL enable both queues. Never expose an old second ring.
    if bus.read(RX + 0x108) != 0 || bus.read(TX + 0x108) != 0 {
        return Err("secondary firmware ring configured");
    }
    for q in [TX, TX + 0x100] {
        if bus.read(q + 0x10) != bus.read(q + TAIL) {
            return Err("pending firmware TX descriptors");
        }
    }
    let low = bus.read(0x5400).to_le_bytes();
    let high = bus.read(0x5404).to_le_bytes();
    let mac = [low[0], low[1], low[2], low[3], high[0], high[1]];
    if high[3] & 0x80 == 0 || mac[0] & 1 != 0 || mac == [0; 6] {
        return Err("invalid RAR0");
    }
    for _ in 0..100 {
        let ownership = bus.read(EXTCNF);
        if ownership & SWFLAG == 0 {
            bus.write(EXTCNF, ownership | SWFLAG);
            let held = bus.read(EXTCNF);
            if held == u32::MAX || held & SWFLAG == 0 {
                return Err("PHY arbitration lost");
            }
            let result = copper(bus);
            if bus.read(EXTCNF) != u32::MAX {
                bus.update(EXTCNF, SWFLAG, 0)
            }
            return result.map(|_| mac);
        }
        bus.wait_us(1000);
    }
    Err("firmware owns PHY")
}

fn queue(bus: &mut impl Bus, reg: u32, base: u64, len: u32) -> Result<()> {
    for (offset, value) in [
        (0, base as u32),
        (4, (base >> 32) as u32),
        (8, len),
        (0x10, 0),
        (TAIL, 0),
    ] {
        bus.write(reg + offset, value);
        if bus.read(reg + offset) != value {
            return Err("PCH ring readback failed");
        }
    }
    Ok(())
}

pub fn configure(bus: &mut impl Bus, rx: u64, tx: u64, len: u32) -> Result<()> {
    bus.write(0xd8, u32::MAX); // Poll mode: mask all causes before enabling DMA.
    let _ = bus.read(0xc0);
    queue(bus, RX, rx, len)?;
    queue(bus, TX, tx, len)?;
    bus.update(0x5008, 1 << 15, 0); // legacy RX writeback, no packet split
    if bus.read(0x5008) & (1 << 15) != 0 {
        return Err("extended RX mode still active");
    }

    // CNP arbitration and descriptor-count quirks, including the idle sibling.
    for q in [TX, TX + 0x100] {
        bus.update(q + 0x28, 0x003f003f, 0x0141001f);
    }
    bus.update(TX + 0x40, 0, 0x0d800000);
    let mulr = bus.read(TCTL) & (1 << 28);
    bus.update(TX + 0x140, 1 << 28, 0x45000000 | ((1 << 28) ^ mulr));
    bus.write(0x410, 8 | (8 << 10) | (6 << 20));
    bus.write(TCTL, mulr | 1 << 24 | 63 << 12 | 15 << 4 | 8);
    // Strip CRC, accept broadcast, 2048-byte buffers.
    let rx_mode = (1 << 26) | (1 << 15);
    bus.write(RCTL, rx_mode);
    // Allow master requests, unforced copper speed/duplex and in-band link.
    bus.update(CTRL, (1 << 30) | (3 << 27) | 0x1804, 1 << 6);
    if bus.read(RCTL) != rx_mode
        || bus.read(CTRL) & 0x1844 != 1 << 6
        || bus.read(TCTL) & (ENABLE | 8) != 8
    {
        return Err("MAC mode readback failed");
    }
    bus.update(EXT, 0, DRV_LOAD | 1 << 22 | 1 << 20);
    let ext = bus.read(EXT);
    if ext == u32::MAX || ext & DRV_LOAD == 0 {
        return Err("firmware driver handoff failed");
    }
    Ok(())
}
