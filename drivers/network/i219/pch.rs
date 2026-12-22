//! Cannon, Ice and Comet Lake PCH-LAN. Register definitions cross-checked against the Intel
//! e1000e CNP board in Linux v6.8 (ich8lan.c, phy.c, regs.h and defines.h).
//! Only take over D0, firmware-initialized copper devices. A global reset
//! would also affect the shared PHY and require the PCH descriptor flush.
/// PCI IDs selected by e1000e's board_pch_cnp (v6.8 netdev.c, hw.h).
/// The adjacent Comet Lake (12) IDs use board_pch_spt, a different path.
pub fn name(id: u16) -> Option<&'static str> {
    Some(match id {
        0x15bd => "Intel Ethernet Connection (6) I219-LM",
        0x15be => "Intel Ethernet Connection (6) I219-V",
        0x15bb => "Intel Ethernet Connection (7) I219-LM",
        0x15bc => "Intel Ethernet Connection (7) I219-V",
        0x15df => "Intel Ethernet Connection (8) I219-LM",
        0x15e0 => "Intel Ethernet Connection (8) I219-V",
        0x15e1 => "Intel Ethernet Connection (9) I219-LM",
        0x15e2 => "Intel Ethernet Connection (9) I219-V",
        0x0d4e => "Intel Ethernet Connection (10) I219-LM",
        0x0d4f => "Intel Ethernet Connection (10) I219-V",
        0x0d4c => "Intel Ethernet Connection (11) I219-LM",
        0x0d4d => "Intel Ethernet Connection (11) I219-V",
        _ => return None,
    })
}

const MANC: u32 = 0x5820;
const FWSM: u32 = 0x5b54;

// The polled data path cannot service firmware management traffic.
// Leave active SMBus, ASF, TCO, AMT and ME PCI transfers to firmware.
fn management_busy(bus: &impl Bus) -> bool {
    let fw = bus.read(FWSM);
    fw & (1 << 24) != 0
        || (fw & (1 << 15) != 0 && fw & (2 << 1) != 0)
        || bus.read(MANC) & (3 | 1 << 17 | 1 << 21) != 0
}

pub const CTRL: u32 = 0;
pub const GIO_MASTER_DISABLE: u32 = 1 << 2;
pub const GIO_MASTER_ENABLE: u32 = 1 << 19;
pub const RFCTL: u32 = 0x5008;
pub const NFS_DISABLE: u32 = (1 << 6) | (1 << 7);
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
    let id = read(0);
    name((id >> 16) as u16)?;
    if id as u16 != 0x8086
        || read(4) as u16 == u16::MAX
        || read(8) >> 8 != 0x020000
        || read(12) & 0x007f0000 != 0
    {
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
                if pm || at > 0xf8 || read(at + 4) & 3 != 0 {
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
    fn set_bus_master(&mut self, enable: bool) -> bool;
    fn wait_us(&self, us: u64);
    fn update(&mut self, reg: u32, clear: u32, set: u32) {
        self.write(reg, (self.read(reg) & !clear) | set)
    }
}
pub type Result<T> = core::result::Result<T, &'static str>;

fn require_phy(bus: &impl Bus) -> Result<u32> {
    let held = bus.read(EXTCNF);
    if held == u32::MAX || held & SWFLAG == 0 || management_busy(bus) {
        return Err("PHY arbitration lost");
    }
    Ok(held)
}

fn mdio(bus: &mut impl Bus, addr: u32, reg: u32, value: Option<u16>) -> Result<u16> {
    require_phy(bus)?;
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
            require_phy(bus)?;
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
    if management_busy(bus)
        || ext & (DRV_LOAD | 0x800) != 0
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
            let result = copper(bus);
            let held = bus.read(EXTCNF);
            if held == u32::MAX || held & SWFLAG == 0 {
                return Err("PHY arbitration lost");
            }
            bus.write(EXTCNF, held & !SWFLAG);
            if bus.read(EXTCNF) & SWFLAG != 0 {
                return Err("PHY release failed");
            }
            return result.map(|_| mac);
        }
        bus.wait_us(1000);
    }
    Err("firmware owns PHY")
}

/// Give up rings of ours that a sleep left in place, and give an adapter that
/// lost its registers its address back.
pub fn surrender(bus: &mut impl Bus, rx: u64, tx: u64, mac: [u8; 6]) {
    let ours = [(RX, rx), (TX, tx)]
        .iter()
        .all(|&(q, base)| bus.read(q) == base as u32 && bus.read(q + 4) == (base >> 32) as u32);
    if ours {
        bus.update(RCTL, ENABLE, 0);
        bus.update(TCTL, ENABLE, 0);
        bus.write(TX + 0x10, 0);
        bus.write(TX + TAIL, 0);
        bus.update(EXT, DRV_LOAD, 0);
    }
    if bus.read(0x5404) & 1 << 31 == 0 {
        let [a, b, c, d, e, f] = mac;
        bus.write(0x5400, u32::from_le_bytes([a, b, c, d]));
        bus.write(0x5404, u32::from_le_bytes([e, f, 0, 0x80]));
    }
}

const FEXTNVM3: u32 = 0x3c;
const LANPHYPC_OVERRIDE: u32 = 1 << 16;
const LANPHYPC_VALUE: u32 = 1 << 17;
const FORCE_SMBUS: u32 = 1 << 11;

/// After a sleep the PHY may still be on the slow management bus. Switch its
/// power off and on, as the e1000e driver does, unless the firmware uses it.
pub fn connect(bus: &mut impl Bus) -> Result<()> {
    if bus.read(EXT) & FORCE_SMBUS == 0 {
        return Ok(());
    }
    if management_busy(bus) || bus.read(FWSM) & 1 << 6 == 0 {
        return Err("firmware holds the PHY");
    }
    // The PHY gets 50 ms to load its settings.
    bus.update(FEXTNVM3, 0x0c00_0000, 0x0800_0000);
    bus.update(CTRL, LANPHYPC_VALUE, LANPHYPC_OVERRIDE);
    let _ = bus.read(STATUS);
    bus.wait_us(1000);
    bus.update(CTRL, LANPHYPC_OVERRIDE, 0);
    for _ in 0..20 {
        bus.wait_us(5000);
        if bus.read(EXT) & 4 != 0 {
            break;
        }
    }
    bus.wait_us(30_000);
    bus.update(EXT, FORCE_SMBUS, 0);
    Ok(())
}

/// Engines being idle does not imply all earlier PCIe requests completed.
/// Stop new transactions first, drain existing requests, then disable PCI
/// bus mastering before touching either firmware ring.
pub fn quiesce(bus: &mut impl Bus) -> Result<()> {
    if management_busy(bus) {
        return Err("firmware reclaimed controller");
    }
    let ctrl = bus.read(CTRL);
    if ctrl == u32::MAX {
        return Err("PCH inaccessible");
    }
    bus.write(CTRL, ctrl | GIO_MASTER_DISABLE);
    let latched = bus.read(CTRL);
    if latched == u32::MAX || latched & GIO_MASTER_DISABLE == 0 {
        return Err("PCH master disable not latched");
    }
    for _ in 0..800 {
        let status = bus.read(STATUS);
        if status == u32::MAX {
            return Err("PCH disappeared while draining");
        }
        if status & GIO_MASTER_ENABLE == 0 {
            if bus.set_bus_master(false) {
                return Ok(());
            }
            bus.write(CTRL, ctrl);
            return Err("PCI master disable failed");
        }
        bus.wait_us(100);
    }
    bus.write(CTRL, ctrl);
    Err("PCH master requests still pending")
}

/// The disabled adapter may have lost its queue programming across a
/// platform reset. Never restart DMA against changed or firmware-owned rings.
pub fn owns_queues(bus: &impl Bus, rx: u64, tx: u64, len: u32) -> bool {
    let ext = bus.read(EXT);
    !management_busy(bus)
        && ext != u32::MAX
        && ext & (DRV_LOAD | 0x800) == DRV_LOAD
        && bus.read(CTRL) & (0x84000000 | GIO_MASTER_DISABLE) == 0
        && bus.read(STATUS) != u32::MAX
        && [(RX, rx), (TX, tx)].iter().all(|&(q, base)| {
            bus.read(q) == base as u32
                && bus.read(q + 4) == (base >> 32) as u32
                && bus.read(q + 8) == len
                && bus.read(q + 0x108) == 0
        })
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
    // Disable NFS filtering to avoid the PCH UDP descriptor corruption
    // erratum. Use legacy RX writeback without packet splitting.
    bus.update(RFCTL, 1 << 15, NFS_DISABLE);
    if bus.read(RFCTL) & ((1 << 15) | NFS_DISABLE) != NFS_DISABLE {
        return Err("PCH receive filtering mode not latched");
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
