//! What sets the chips of 2006 to 2009 apart: 82566, 82567 and the slower
//! 82562 in ICH8, ICH9 and ICH10. Three different ports were used with them.
use super::pch::*;

const EECD: u32 = 0x10;
const PBA: u32 = 0x1000;
const PBS: u32 = 0x1008;
const GCR: u32 = 0x5b00;
const NO_SNOOP: u32 = 0x3f;
const PHY_CTRL: u32 = 0xf10;
const SLOW: u32 = 1 << 1;
const NO_GIGABIT: u32 = 1 << 6 | 1 << 3;
const LOCK_LOST: u16 = 2;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// 82566
    Igp,
    /// 82567
    Bm,
    /// 82562, up to 100 Mbit/s
    Fast,
}
#[derive(Clone, Copy)]
struct Port {
    kind: Kind,
    addr: u32,
}

impl Port {
    fn find(bus: &mut impl Bus) -> Result<Self> {
        for addr in [1, 2, 0, 3, 4, 5, 6, 7] {
            require_phy(bus)?;
            let (Ok(high), Ok(low)) = (mdio(bus, addr, 2, None), mdio(bus, addr, 3, None)) else {
                continue;
            };
            let kind = match (high, low & !15) {
                (0x02a8, 0x0390) => Kind::Igp,
                (0x02a8, 0x0310 | 0x0320 | 0x0330) => Kind::Fast,
                (0x0141, 0x0cb0) => Kind::Bm,
                _ => continue,
            };
            // The lower pages of this one are always at address 2.
            return Ok(Self { kind, addr: if kind == Kind::Bm { 2 } else { addr } });
        }
        Err("unexpected ICH PHY")
    }
    fn page(self, bus: &mut impl Bus, page: u32) -> Result<()> {
        let (reg, value) = if self.kind == Kind::Bm { (22, page) } else { (31, page << 5) };
        mdio(bus, self.addr, reg, Some(value as u16)).map(|_| ())
    }
    fn change(self, bus: &mut impl Bus, reg: u32, change: impl Fn(u16) -> u16) -> Result<()> {
        let old = mdio(bus, self.addr, reg, None)?;
        if old == u16::MAX {
            return Err("invalid PHY configuration");
        }
        mdio(bus, self.addr, reg, Some(change(old))).map(|_| ())
    }
    /// Settings, then a new negotiation
    fn set_up(self, bus: &mut impl Bus) -> Result<()> {
        self.page(bus, 0)?;
        // Crossed cables of any kind
        match self.kind {
            Kind::Igp => self.change(bus, 18, |v| v | 1 << 12)?,
            Kind::Fast => self.change(bus, 28, |v| v | 1 << 7)?,
            Kind::Bm => {
                // Also polarity, and a lower speed if the best one fails
                self.change(bus, 16, |v| v & !2 | 0x0860)?;
                // Only a reset applies this.
                self.change(bus, 0, |v| v & !(1 << 11 | 1 << 10) | 1 << 15)?;
                self.wait_for_reset(bus)?;
            }
        }
        // 10/100 half and full, 1000 full. No pause frames.
        self.change(bus, 4, |v| v & !0xfff | 0x1e1)?;
        if self.kind != Kind::Fast {
            self.change(bus, 9, |v| v & !0x300 | 0x200)?;
        }
        self.change(bus, 0, |v| v & !(1 << 11 | 1 << 10) | 0x1200)
    }
    fn wait_for_reset(self, bus: &mut impl Bus) -> Result<()> {
        for _ in 0..100 {
            bus.wait_us(1000);
            if mdio(bus, self.addr, 0, None)? & 1 << 15 == 0 {
                return Ok(());
            }
        }
        Err("PHY reset did not finish")
    }
}

fn kumeran(bus: &mut impl Bus, reg: u32, change: impl Fn(u16) -> u16) -> Result<()> {
    require_phy(bus)?;
    bus.write(KMRN, reg << 16 | 1 << 21);
    bus.wait_us(2);
    let old = bus.read(KMRN) as u16;
    bus.write(KMRN, reg << 16 | u32::from(change(old)));
    bus.wait_us(2);
    Ok(())
}

/// The port must be ours. A connection the firmware made stays.
pub fn copper(bus: &mut impl Bus) -> Result<()> {
    let port = Port::find(bus)?;
    // The MAC waits as long as it can, or 10 Mbit/s fails now and then.
    kumeran(bus, 4, |_| 0xffff)?;
    kumeran(bus, 9, |v| v | 0x3f)?;
    let mut slow = false;
    if port.kind != Kind::Fast {
        slow = bus.read(PHY_CTRL) & SLOW != 0;
        if slow {
            bus.update(PHY_CTRL, SLOW, 0);
        }
    }
    let control = mdio(bus, port.addr, 0, None)?;
    if control & 0xc000 != 0 {
        return Err("PHY reset or loopback active");
    }
    if control & 0x1c00 == 0x1000 && bus.read(STATUS) & 2 != 0 && !slow {
        return Ok(());
    }
    port.set_up(bus)
}

/// Kilobytes for reception, and for both directions if that is ours to say
fn buffers(family: Family) -> (u32, Option<u32>) {
    match family {
        // More than that damages packets.
        Family::Ich8 => (8, Some(16)),
        _ => (18, None),
    }
}
/// The packet buffer is divided wrongly. Only a reset applies a change.
pub fn wants_reset(bus: &impl Bus) -> bool {
    let (receive, all) = buffers(bus.family());
    bus.read(PBA) & 0xffff != receive || all.is_some_and(|all| bus.read(PBS) & 0xffff != all)
}
pub fn divide_buffer(bus: &mut impl Bus) {
    let (receive, all) = buffers(bus.family());
    bus.write(PBA, receive);
    if let Some(all) = all {
        bus.write(PBS, all);
    }
}

/// Whether the port may be reset. The firmware can forbid it, and some boards
/// expect the driver to load the settings of the port again, which this one
/// cannot do.
pub fn port_may_reset(bus: &impl Bus) -> bool {
    let family = bus.family();
    let settings_return = match family {
        Family::Ich8 => bus.read(FEXTNVM) & (1 << 27 | 1) == 0,
        _ => true,
    };
    let memory = family == Family::Ich10 || bus.read(EECD) & 1 << 8 != 0;
    bus.read(FWSM) & 1 << 6 != 0 && settings_return && memory
}
/// The port loads its settings after a reset. False if it does not say so.
pub fn port_settles(bus: &mut impl Bus) -> bool {
    let (reg, done) = if bus.family() == Family::Ich10 { (STATUS, 1 << 9) } else { (EECD, 1 << 9) };
    let mut settled = bus.read(reg) & done != 0;
    for _ in 0..150 {
        if settled {
            break;
        }
        bus.wait_us(1000);
        settled = bus.read(reg) & done != 0;
    }
    // Finished and reset, both noted
    bus.update(STATUS, 1 << 9 | 1 << 10, 0);
    settled
}

/// Before the engines start
pub fn configure(bus: &mut impl Bus) {
    let first = bus.family() == Family::Ich8;
    // Memory accesses must respect the caches. The first one has it reversed.
    bus.update(GCR, NO_SNOOP, if first { NO_SNOOP } else { 0 });
    if first {
        bus.update(TX + 0x40, 0, 3 << 28);
        bus.update(STATUS, 1 << 31, 0);
        // Broken IPv6 headers block reception.
        bus.update(RFCTL, 0, 3 << 16);
    }
    bus.update(EXT, 0, 1 << 17); // Keep the order of accesses
}

/// At gigabit speed the 82566 of ICH8 may lose step with the MAC. Resets of
/// the port help, or else a lower speed.
pub fn follow_link(bus: &mut impl Bus, link: u32) -> Result<()> {
    if bus.family() != Family::Ich8 || link & 0x82 != 0x82 {
        return Ok(());
    }
    let port = Port::find(bus)?;
    if port.kind != Kind::Igp {
        return Ok(());
    }
    let tries = if port_may_reset(bus) { 10 } else { 0 };
    for attempt in 0..=tries {
        port.page(bus, 770)?;
        // The first answer is about the past.
        mdio(bus, port.addr, 19, None)?;
        if mdio(bus, port.addr, 19, None)? & LOCK_LOST == 0 {
            port.page(bus, 0)?;
            return if attempt == 0 { Ok(()) } else { port.set_up(bus) };
        }
        if attempt < tries {
            let ctrl = bus.read(CTRL);
            bus.write(CTRL, ctrl | PHY_RST);
            let _ = bus.read(STATUS);
            bus.wait_us(100);
            bus.write(CTRL, ctrl);
            let _ = bus.read(STATUS);
            bus.wait_us(10_000);
            let settled = port_settles(bus);
            bus.wait_us(5000);
            if !settled {
                break; // More attempts would hold up the network for long.
            }
        }
    }
    bus.update(PHY_CTRL, 0, NO_GIGABIT);
    // The MAC notices only after a moment in loopback.
    kumeran(bus, 3, |v| v | 1 << 12)?;
    kumeran(bus, 3, |v| v & !(1 << 12))?;
    port.set_up(bus)
}
