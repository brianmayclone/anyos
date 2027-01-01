//! Network controllers inside Intel chipsets, from ICH8 (82566) to today
//! (I219). Register definitions cross-checked against Intel's e1000e in Linux
//! v6.8 and its BSD licensed counterpart in FreeBSD (e1000_ich8lan.c).
//! Only take over D0, firmware-initialized copper devices. What a start over
//! the network left running is stopped, and the MAC reset without its PHY.

use super::older;

/// Generations that need different settings, oldest first.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Family {
    /// ICH8 of 2006: 82566, 82562 and one 82567
    Ich8,
    /// ICH9
    Ich9,
    /// ICH10
    Ich10,
    /// 5 Series: 82577 in notebooks, 82578 in desktop computers
    Ibex,
    /// 6 and 7 Series: 82579
    Cougar,
    /// 8 and 9 Series: I217 and I218
    Lynx,
    /// 100 and 200 Series, and some 400 Series boards
    Sunrise,
    /// 300 to 700 Series
    Cannon,
    /// Core Ultra
    Meteor,
}

pub fn family(id: u16) -> Option<Family> {
    Some(match id {
        0x1049..=0x104d | 0x10c4 | 0x10c5 | 0x1501 => Family::Ich8,
        0x10bd | 0x10bf | 0x10c0 | 0x10c2 | 0x10c3 | 0x10cb | 0x10e5 | 0x10f5 | 0x294c => Family::Ich9,
        0x10cc..=0x10ce | 0x10de | 0x10df | 0x1525 => Family::Ich10,
        0x10ea | 0x10eb | 0x10ef | 0x10f0 => Family::Ibex,
        0x1502 | 0x1503 => Family::Cougar,
        0x153a | 0x153b | 0x155a | 0x1559 | 0x15a0..=0x15a3 => Family::Lynx,
        0x156f | 0x1570 | 0x15b7..=0x15b9 | 0x15d6..=0x15d8 | 0x15e3 | 0x0d53 | 0x0d55 => {
            Family::Sunrise
        }
        0x15bb..=0x15be | 0x15df..=0x15e2 | 0x0d4c..=0x0d4f => Family::Cannon,
        0x15f4 | 0x15f5 | 0x15f9..=0x15fc => Family::Cannon,
        0x1a1c..=0x1a1f | 0x550c | 0x550d | 0x0dc5..=0x0dc8 => Family::Cannon,
        0x550a | 0x550b | 0x550e..=0x5511 | 0x57a0 | 0x57a1 | 0x57b3..=0x57ba => Family::Meteor,
        _ => return None,
    })
}

/// Every name `name` can give. Sleep looks adapters up by them.
pub const NAMES: [&str; 9] = [
    "Intel 82562 Fast Ethernet",
    "Intel 82566 Gigabit Ethernet",
    "Intel 82567 Gigabit Ethernet",
    "Intel 82577 Gigabit Ethernet",
    "Intel 82578 Gigabit Ethernet",
    "Intel 82579 Gigabit Ethernet",
    "Intel Ethernet Connection I217",
    "Intel Ethernet Connection I218",
    "Intel Ethernet Connection I219",
];

pub fn name(id: u16) -> Option<&'static str> {
    family(id)?;
    Some(NAMES[match id {
        0x104c | 0x10c0 | 0x10c2..=0x10c5 => 0,
        0x1049..=0x104d | 0x10bd | 0x294c => 1,
        _ if family(id)? < Family::Ibex => 2,
        0x10ea | 0x10eb => 3,
        0x10ef | 0x10f0 => 4,
        0x1502 | 0x1503 => 5,
        0x153a | 0x153b => 6,
        0x155a | 0x1559 | 0x15a0..=0x15a3 => 7,
        _ => 8,
    }])
}

const MANC: u32 = 0x5820;
pub(super) const FWSM: u32 = 0x5b54;

/// The firmware of the 82579 transfers something right now. Remote management
/// itself is no obstacle on any chip: it has its own filters and buffers, and
/// shares the PHY through the flag in EXTCNF.
fn firmware_transfers(bus: &impl Bus) -> bool {
    bus.family() == Family::Cougar && bus.read(FWSM) & 1 << 24 != 0
}

/// How the firmware left the adapter, for the log
pub fn found(bus: &impl Bus) -> [(&'static str, u32); 8] {
    [
        ("ctrl", CTRL), ("status", STATUS), ("ext", EXT), ("rctl", RCTL),
        ("tctl", TCTL), ("fwsm", FWSM), ("manc", MANC), ("extcnf", EXTCNF),
    ]
    .map(|(name, reg)| (name, bus.read(reg)))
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
pub const ICR: u32 = 0xc0;
const IMC: u32 = 0xd8;
const IMS: u32 = 0xd0;
const ITR: u32 = 0xc4;
/// Frames arrived, few or no descriptors are left
const RECEIVED: u32 = 1 << 7 | 1 << 6 | 1 << 4;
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
    fn family(&self) -> Family;
    fn read(&self, reg: u32) -> u32;
    fn write(&mut self, reg: u32, value: u32);
    fn set_bus_master(&mut self, enable: bool) -> bool;
    fn wait_us(&self, us: u64);
    fn update(&mut self, reg: u32, clear: u32, set: u32) {
        self.write(reg, (self.read(reg) & !clear) | set)
    }
}
pub type Result<T> = core::result::Result<T, &'static str>;

pub(super) fn require_phy(bus: &impl Bus) -> Result<u32> {
    let held = bus.read(EXTCNF);
    if held == u32::MAX || held & SWFLAG == 0 || firmware_transfers(bus) {
        return Err("PHY arbitration lost");
    }
    Ok(held)
}

pub(super) fn mdio(bus: &mut impl Bus, addr: u32, reg: u32, value: Option<u16>) -> Result<u16> {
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
            if bus.family() <= Family::Cougar {
                // Without a pause the next access returns the same data.
                bus.wait_us(100);
            }
            if result & (1 << 30) != 0 || result & 0x1f0000 != reg << 16 {
                return Err("MDIC completion error");
            }
            require_phy(bus)?;
            return Ok(result as u16);
        }
    }
    Err("MDIC timeout")
}

/// Upper half of the identity of the port in the 82578, which comes from
/// another maker
const DESKTOP: u16 = 0x004d;

fn copper(bus: &mut impl Bus) -> Result<()> {
    if bus.family() < Family::Ibex {
        return older::copper(bus);
    }
    // HV page 0 is addressed via PHY 2. Only the page selector uses PHY 1.
    let phy = u32::from(mdio(bus, 2, 2, None)?) << 16 | u32::from(mdio(bus, 2, 3, None)?);
    let family = bus.family();
    let expected = match family {
        Family::Ibex => 0x0154_0050,
        Family::Cougar => 0x0154_0090,
        _ => 0x0154_00a0,
    };
    let desktop = family == Family::Ibex && phy & !15 == u32::from(DESKTOP) << 16 | 0xd040;
    if phy & !15 != expected && !desktop {
        return Err("unexpected PCH PHY");
    }
    let mut stalls = false;
    if family == Family::Ibex {
        stalls = first_port(bus, phy & 15, desktop)?;
    }
    if family == Family::Cougar {
        paged(bus, 769, 16, |v| v | 0x400)?; // Slow access
        // A noisy link stays up, until the noise was too high five times.
        extended(bus, 0x084f, 0x34)?;
        extended(bus, 0x2411, 5)?;
    }
    let control = mdio(bus, 2, 0, None)?;
    if control & 0xc000 != 0 {
        return Err("PHY reset or loopback active");
    }
    if control & 0x1c00 == 0x1000 && bus.read(STATUS) & 2 != 0 && !stalls {
        return Ok(());
    }
    mdio(bus, 1, 31, Some(0))?;
    // CRS on half-duplex TX, copper downshift, auto MDI/MDIX.
    let (mut cfg, mut mdi) = (0, 0);
    if desktop {
        super::desktop::set_up(bus, phy & 15)?;
    } else {
        cfg = mdio(bus, 2, 22, None)?;
        mdi = mdio(bus, 2, 18, None)?;
    }
    let anar = mdio(bus, 2, 4, None)?;
    let gigabit = mdio(bus, 2, 9, None)?;
    if [cfg, mdi, anar, gigabit].contains(&0xffff) {
        return Err("invalid PHY configuration");
    }
    if !desktop {
        mdio(bus, 2, 22, Some(cfg | 0x8c00))?;
        mdio(bus, 2, 18, Some((mdi & !0x600) | 0x400))?;
    }
    // Advertise 10/100 half and full, 1000 full. No pause frames.
    mdio(bus, 2, 4, Some((anar & !0xfff) | 0x1e1))?;
    mdio(bus, 2, 9, Some((gigabit & !0x300) | 0x200))?;
    mdio(bus, 2, 0, Some((control & !0x0c00) | 0x1200))?;
    Ok(())
}

const PHY_CTRL: u32 = 0xf10;
pub(super) const FEXTNVM: u32 = 0x28;
pub(super) const KMRN: u32 = 0x34;
const CRC_OFFSET: u32 = 0x5f50;

/// Corrections the PHY of the 5 Series needs after each reset. True if its
/// receiver may hang until it is started anew.
fn first_port(bus: &mut impl Bus, revision: u32, desktop: bool) -> Result<bool> {
    if !desktop {
        paged(bus, 769, 16, |v| v | 0x400)?; // Slow access
    }
    if revision == 1 || revision == 2 && !desktop {
        paged(bus, 769, 25, |_| 0x4431)?; // No early preamble
        paged(bus, 770, 16, |_| 0xa204)?;
    }
    // Half duplex on a busy hub loses the link otherwise.
    // Waking through the network blocks reception on the 82578.
    let wakes = core::cell::Cell::new(false);
    paged(bus, 769, 17, |v| {
        wakes.set(desktop && v & 1 << 4 != 0);
        v & if desktop { 0xef } else { 0xff }
    })?;
    if !desktop {
        // A noisy link stays up.
        extended(bus, 0x0887, 0x34)?;
    }
    // The board says whether gigabit is off or the slowest speed preferred.
    // Set both here if the chip leaves this to the driver.
    if bus.read(EXTCNF) & 1 << 3 == 0 && bus.read(FEXTNVM) & 1 << 27 != 0 {
        let board = bus.read(PHY_CTRL);
        let wanted = (board & 1 << 6 | (board & 1 << 1) << 1) as u16;
        paged(bus, 768, 25, |v| match v & !0x44 | wanted {
            same if same == v => v,
            new => new | 0x400, // Negotiate again
        })?;
    }
    stay_awake(bus)?;
    Ok(wakes.get())
}

/// The sender hangs if the link between MAC and PHY may sleep at gigabit
/// speed. It stays awake at every speed, which costs a little power.
fn stay_awake(bus: &mut impl Bus) -> Result<()> {
    require_phy(bus)?;
    bus.write(KMRN, 7 << 16 | 1 << 21);
    bus.wait_us(2);
    let old = bus.read(KMRN) & 0xffff;
    if old & 2 == 0 {
        return Ok(());
    }
    bus.write(KMRN, 7 << 16 | old & !2);
    bus.wait_us(20);
    // The MAC notices when its speed is forced for a moment.
    let (ctrl, ext) = (bus.read(CTRL), bus.read(EXT));
    if ctrl == u32::MAX || ext == u32::MAX {
        return Err("PCH inaccessible");
    }
    bus.write(CTRL, ctrl & !0x300 | 1 << 11);
    bus.write(EXT, ext | 1 << 15);
    let _ = bus.read(STATUS);
    bus.wait_us(20);
    bus.write(CTRL, ctrl);
    bus.write(EXT, ext);
    let _ = bus.read(STATUS);
    bus.wait_us(20);
    Ok(())
}

const RST: u32 = 1 << 26;
pub(super) const PHY_RST: u32 = 1 << 31;
const KABGTXD: u32 = 0x3004;

/// No other driver is in charge, and no engine or old ring is left. RCTL and
/// TCTL enable both queues, so the second one counts as well.
fn idle(bus: &impl Bus) -> bool {
    bus.read(EXT) & DRV_LOAD == 0
        && (bus.read(RCTL) | bus.read(TCTL)) & ENABLE == 0
        && bus.read(RX + 0x108) == 0
        && bus.read(TX + 0x108) == 0
        && [TX, TX + 0x100].iter().all(|q| bus.read(q + 0x10) == bus.read(q + TAIL))
}

/// Stop what a start over the network left running, and reset the MAC. From the
/// 5 Series on the PHY keeps its connection, which the firmware may be using.
fn stop(bus: &mut impl Bus) -> Result<()> {
    let address = [bus.read(0x5400), bus.read(0x5404)];
    bus.write(IMC, u32::MAX);
    bus.write(RCTL, 0);
    bus.write(TCTL, 8);
    let _ = bus.read(STATUS);
    bus.wait_us(10_000);
    quiesce(bus)?;
    for attempt in 0.. {
        let held = bus.read(EXTCNF);
        if held & SWFLAG == 0 {
            bus.write(EXTCNF, held | SWFLAG);
            if bus.read(EXTCNF) & SWFLAG != 0 {
                break;
            }
        }
        if attempt == 100 {
            return Err("firmware owns PHY");
        }
        bus.wait_us(1000);
    }
    let older = bus.family() < Family::Ibex;
    let mut reset = RST;
    if older {
        older::divide_buffer(bus);
        // MAC and port lose each other here if only one of them is reset.
        if older::port_may_reset(bus) {
            reset |= PHY_RST;
        }
    }
    let ctrl = bus.read(CTRL);
    bus.write(CTRL, ctrl | reset);
    // Reading anything too early hangs the adapter.
    bus.wait_us(20_000);
    let ctrl = bus.read(CTRL);
    if ctrl == u32::MAX {
        return Err("PCH reset did not finish");
    }
    // The firmware needs the PHY, also if the reset failed.
    let held = bus.read(EXTCNF);
    if held != u32::MAX && held & SWFLAG != 0 {
        bus.write(EXTCNF, held & !SWFLAG);
    }
    if ctrl & RST != 0 {
        return Err("PCH reset did not finish");
    }
    if reset & PHY_RST != 0 {
        let _ = older::port_settles(bus); // Late settings are no failure.
    }
    bus.write(IMC, u32::MAX);
    let _ = bus.read(ICR);
    bus.update(KABGTXD, 0, 0x0005_0000);
    if bus.read(0x5404) & 1 << 31 == 0 {
        bus.write(0x5400, address[0]);
        bus.write(0x5404, address[1]);
    }
    Ok(())
}

pub fn prepare(bus: &mut impl Bus) -> Result<[u8; 6]> {
    if bus.read(STATUS) == u32::MAX {
        return Err("PCH inaccessible");
    }
    if firmware_transfers(bus) {
        return Err("firmware uses the adapter");
    }
    let older = bus.family() < Family::Ibex;
    if !older && bus.read(EXT) & FORCE_SMBUS != 0 {
        return Err("PHY in forced SMBus mode");
    }
    if bus.read(CTRL) & (RST | PHY_RST) != 0 {
        return Err("PCH resetting");
    }
    if !idle(bus) || older && older::wants_reset(bus) {
        stop(bus)?;
        if !idle(bus) {
            return Err("firmware queues survived the reset");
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
            let result = copper(bus).and_then(|_| power_states(bus));
            release(bus)?;
            return result.map(|_| mac);
        }
        bus.wait_us(1000);
    }
    Err("firmware owns PHY")
}

fn release(bus: &mut impl Bus) -> Result<()> {
    let held = bus.read(EXTCNF);
    if held == u32::MAX || held & SWFLAG == 0 {
        return Err("PHY arbitration lost");
    }
    bus.write(EXTCNF, held & !SWFLAG);
    if bus.read(EXTCNF) & SWFLAG != 0 {
        return Err("PHY release failed");
    }
    Ok(())
}

/// Registers above 15 are paged. The upper pages belong to PHY 1.
pub(super) fn paged(bus: &mut impl Bus, page: u32, reg: u32, change: impl Fn(u16) -> u16) -> Result<()> {
    let addr = if page >= 768 { 1 } else { 2 };
    mdio(bus, 1, 31, Some((page << 5) as u16))?;
    let old = mdio(bus, addr, reg, None)?;
    if old == u16::MAX {
        return Err("invalid PHY register");
    }
    let new = change(old);
    if new != old {
        mdio(bus, addr, reg, Some(new))?;
    }
    Ok(())
}

/// Registers behind an address and data pair on page 0
fn extended(bus: &mut impl Bus, reg: u16, value: u16) -> Result<()> {
    mdio(bus, 1, 31, Some(0))?;
    mdio(bus, 2, 16, Some(reg))?;
    mdio(bus, 2, 17, Some(value))?;
    Ok(())
}

const FEXTNVM12: u32 = 0x5bc0;

/// The clocks of MAC and PHY lose each other on Core Ultra unless the PHY
/// sleeps less deeply and gets more time to wake.
fn power_states(bus: &mut impl Bus) -> Result<()> {
    if bus.family() < Family::Meteor {
        return Ok(());
    }
    bus.update(FEXTNVM12, 0x00c0_0000, 0x0080_0000);
    bus.wait_us(1000);
    paged(bus, 770, 21, |v| v & !0x0fc0 | 0x0f00)
}

pub const TIPG: u32 = 0x410;
/// Link up, full duplex and speed
pub const LINK: u32 = 0xc3;

/// Timing that depends on the negotiated speed. Without it frames get lost.
/// Returns false while the firmware uses the PHY.
pub fn tune(bus: &mut impl Bus, link: u32) -> Result<bool> {
    with_port(bus, |bus| tune_owned(bus, link))
}

/// Returns false while the firmware uses the PHY.
pub(super) fn with_port<B: Bus>(bus: &mut B, work: impl FnOnce(&mut B) -> Result<()>) -> Result<bool> {
    let held = bus.read(EXTCNF);
    if firmware_transfers(bus) || held & SWFLAG != 0 {
        return Ok(false);
    }
    bus.write(EXTCNF, held | SWFLAG);
    if bus.read(EXTCNF) & SWFLAG == 0 {
        return Ok(false);
    }
    let result = work(bus);
    release(bus)?;
    result.map(|_| true)
}

fn tune_owned(bus: &mut impl Bus, link: u32) -> Result<()> {
    let family = bus.family();
    if family < Family::Ibex {
        return older::follow_link(bus, link);
    }
    let full = link & 1 != 0;
    let gigabit = link & 0x80 != 0;
    let slowest = link & 0xc0 == 0;
    if family == Family::Ibex {
        // Reception hangs without this after the cable was plugged in or out.
        let up = link & 2 != 0;
        paged(bus, 770, 19, |_| if up { 0x0100 } else { 0x4100 })?;
        if !up {
            return Ok(());
        }
        stay_awake(bus)?;
        return paged(bus, 770, 16, |v| v & !0x7000 | u16::from(!full) << 12);
    }
    let (gap, latency) = match (full, gigabit) {
        (false, false) if slowest => (0xff, 0),
        (true, false) if family >= Family::Sunrise => (0xc, 1),
        _ => (8, 1),
    };
    bus.update(TIPG, 0x3ff, gap);
    // Receive latency
    if family == Family::Cougar {
        extended(bus, 0x3412, latency)?;
        if slowest {
            bus.update(FEXTNVM4, 7, 3); // Beacon duration of 16 us
        } else {
            // Packets get lost if the link between MAC and PHY sleeps.
            paged(bus, 770, 17, |v| v & !0x4000)?;
        }
        // Half duplex: one preamble less, or the MAC mistakes the packet.
        return paged(bus, 770, 16, |v| v & !0x7000 | u16::from(!full) << 12);
    }
    extended(bus, 0xb20c, latency)?;
    let clock = match (gigabit, family) {
        (false, _) => 0x3e8,
        (true, Family::Meteor) => 0x1d5,
        (true, _) => 0xfa,
    };
    paged(bus, 772, 28, |v| v & !0x7ff | clock)?;
    if gigabit {
        paged(bus, 770, 17, |v| v | 0x200)?;
    }
    if family >= Family::Sunrise {
        paged(bus, 776, 20, |v| match gigabit {
            true if v >> 2 & 0x3ff < 0x18 => v & !0xffc | 0x18 << 2,
            true => v,
            false => 0xc023,
        })?;
    }
    bus.update(FEXTNVM4, 0, 7); // Beacon duration of 8 us
    Ok(())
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
const FEXTNVM4: u32 = 0x24;
const LANPHYPC_OVERRIDE: u32 = 1 << 16;
const LANPHYPC_VALUE: u32 = 1 << 17;
const FORCE_SMBUS: u32 = 1 << 11;

fn answers(bus: &mut impl Bus) -> Result<bool> {
    let held = bus.read(EXTCNF);
    if firmware_transfers(bus) || held & SWFLAG != 0 {
        return Ok(true); // In use, so it has power
    }
    bus.write(EXTCNF, held | SWFLAG);
    if bus.read(EXTCNF) & SWFLAG == 0 {
        return Ok(true);
    }
    let id = mdio(bus, 2, 2, None);
    release(bus)?;
    Ok(id == Ok(0x0154) || bus.family() == Family::Ibex && id == Ok(DESKTOP))
}

/// After a sleep the PHY may still be on the slow management bus. Switch its
/// power off and on, as the e1000e driver does, unless the firmware uses it.
pub fn connect(bus: &mut impl Bus) -> Result<()> {
    if bus.family() < Family::Ibex {
        return Ok(()); // The port has no power switch.
    }
    let early = bus.family() <= Family::Cougar;
    if early {
        // These chips do not tell.
        if answers(bus)? {
            return Ok(());
        }
    } else if bus.read(EXT) & FORCE_SMBUS == 0 {
        return Ok(());
    }
    // Nothing else here takes the power of the PHY from the firmware.
    let fwsm = bus.read(FWSM);
    let in_charge = bus.family() == Family::Ibex && fwsm & 1 << 15 != 0;
    if fwsm & (1 << 24 | 1 << 6) != 1 << 6 || in_charge {
        return Err("firmware holds the PHY");
    }
    // The PHY gets 50 ms to load its settings.
    bus.update(FEXTNVM3, 0x0c00_0000, 0x0800_0000);
    bus.update(CTRL, LANPHYPC_VALUE, LANPHYPC_OVERRIDE);
    let _ = bus.read(STATUS);
    bus.wait_us(1000);
    bus.update(CTRL, LANPHYPC_OVERRIDE, 0);
    if early {
        bus.wait_us(50_000);
        return Ok(());
    }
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
    if firmware_transfers(bus) {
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
    // On the older chips this bit is a pin of the board.
    let slow_bus = if bus.family() < Family::Ibex { 0 } else { FORCE_SMBUS };
    !firmware_transfers(bus)
        && ext != u32::MAX
        && ext & (DRV_LOAD | slow_bus) == DRV_LOAD
        && bus.read(CTRL) & (0x84000000 | GIO_MASTER_DISABLE) == 0
        && bus.read(STATUS) != u32::MAX
        && [(RX, rx), (TX, tx)].iter().all(|&(q, base)| {
            bus.read(q) == base as u32
                && bus.read(q + 4) == (base >> 32) as u32
                && bus.read(q + 8) == len
                && bus.read(q + 0x108) == 0
        })
}

/// Let the adapter announce frames, at most 20000 times a second.
pub fn announce(bus: &mut impl Bus) {
    bus.write(ITR, 195);
    bus.write(IMS, RECEIVED);
}

/// For the interrupt handler. Reading the causes also allows the next one.
pub fn received(causes: u32) -> bool {
    causes != u32::MAX && causes & RECEIVED != 0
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
    bus.write(IMC, u32::MAX); // Poll mode: mask all causes before enabling DMA.
    let _ = bus.read(ICR);
    queue(bus, RX, rx, len)?;
    queue(bus, TX, tx, len)?;
    // Disable NFS filtering to avoid the PCH UDP descriptor corruption
    // erratum. Use legacy RX writeback without packet splitting.
    bus.update(RFCTL, 1 << 15, NFS_DISABLE);
    if bus.read(RFCTL) & ((1 << 15) | NFS_DISABLE) != NFS_DISABLE {
        return Err("PCH receive filtering mode not latched");
    }

    // Arbitration and descriptor-count quirks, including the idle sibling.
    for q in [TX, TX + 0x100] {
        bus.update(q + 0x28, 0x003f003f, 0x0141001f);
    }
    bus.update(TX + 0x40, 0, 0x0d800000);
    if bus.family() == Family::Ibex {
        // A damaged start of a frame counts as a wrong checksum.
        bus.write(CRC_OFFSET, 0x6565_6565);
    }
    if bus.family() == Family::Sunrise {
        // These chips corrupt or hang the sender with three open requests.
        bus.update(0xf28, 0, 1 << 16);
        bus.update(TX + 0x40, 3 << 28, 2 << 28);
    }
    if bus.family() < Family::Ibex {
        older::configure(bus);
    }
    let mulr = bus.read(TCTL) & (1 << 28);
    bus.update(TX + 0x140, 1 << 28, 0x45000000 | ((1 << 28) ^ mulr));
    bus.write(TIPG, 8 | (8 << 10) | (6 << 20));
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
    // The port saves power while the computer sleeps, where it can.
    let saves = u32::from(bus.family() >= Family::Ibex) << 20;
    bus.update(EXT, 0, DRV_LOAD | 1 << 22 | saves);
    let ext = bus.read(EXT);
    if ext == u32::MAX || ext & DRV_LOAD == 0 {
        return Err("firmware driver handoff failed");
    }
    Ok(())
}
