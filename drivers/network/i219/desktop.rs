//! The port of the Intel 82578, which other chips of the family do not share
use super::pch::*;

fn start_anew(bus: &mut impl Bus) -> Result<()> {
    let control = mdio(bus, 2, 0, None)?;
    mdio(bus, 2, 0, Some(control & !(1 << 11 | 1 << 10) | 1 << 15))?;
    for _ in 0..100 {
        bus.wait_us(1000);
        if mdio(bus, 2, 0, None)? & 1 << 15 == 0 {
            return Ok(());
        }
    }
    Err("PHY reset did not finish")
}

/// For a port without a link. The PHY must be ours, on page 0.
pub fn set_up(bus: &mut impl Bus, revision: u32) -> Result<()> {
    if revision < 2 {
        // The first ones wake up with wrong settings.
        start_anew(bus)?;
        mdio(bus, 2, 0, Some(0x3140))?;
    }
    // Carrier while sending, crossed cables of any kind, polarity corrected
    let mode = mdio(bus, 2, 16, None)?;
    if mode == u16::MAX {
        return Err("invalid PHY configuration");
    }
    mdio(bus, 2, 16, Some(mode & !2 | 0x0860))?;
    // Only a reset applies this.
    start_anew(bus)?;
    // A lower speed after one try without success
    let tries = mdio(bus, 2, 20, None)?;
    mdio(bus, 2, 20, Some(tries & !0x1c | 0x20))?;
    Ok(())
}

/// The partner may send before this port knows of the link. Such frames stay
/// in the receiver and block it, so throw them away. Returns false while the
/// firmware uses the PHY.
pub fn empty_receiver(bus: &mut impl Bus) -> Result<bool> {
    with_port(bus, |bus| {
        if mdio(bus, 2, 2, None)? != 0x004d {
            return Ok(());
        }
        paged(bus, 776, 16, |_| 0x0404)?;
        paged(bus, 776, 16, |_| 0x0400)
    })
}
