//! Existing opt-in PCI D3hot transition. The caller must own an unused function.
//! If contact is lost, never restore bus mastering on an unverified device.
const MASTER: u32 = 4;
const PME_STATUS: u32 = 1 << 15;
const LOST: &str = "configuration unavailable";

pub(super) fn sleep(
    id: u32,
    capability: u8,
    express: Option<(u8, u32)>,
    mut access: impl FnMut(u8, u8, Option<u32>) -> Option<u32>,
    wait: impl FnOnce(),
) -> Result<(), &'static str> {
    if !(0x40..=0xf8).contains(&capability)
        || capability & 3 != 0
        || matches!(id as u16, 0 | 0xffff)
        || access(0, 4, None) != Some(id)
    {
        return Err(LOST);
    }
    let header = access(capability, 4, None).ok_or(LOST)?;
    if header as u8 != 1 || !(1..=3).contains(&((header >> 16) & 7)) {
        return Err("invalid power capability");
    }
    let power = capability + 4;
    let valid = |v: &u32| *v < 0xffff;
    let now = access(power, 2, None).filter(valid).ok_or(LOST)?;
    match now & 3 {
        0 => {}
        3 => return Err("sleeps already"),
        _ => return Err("intermediate power state"),
    }
    let command = access(4, 2, None).filter(valid).ok_or(LOST)?;
    let quiet = command & !MASTER;
    if quiet != command {
        access(4, 2, Some(quiet)).ok_or("cannot disable bus mastering")?;
    }
    if access(4, 2, None) != Some(quiet) {
        return Err("bus mastering not confirmed off");
    }
    if access(0, 4, None) != Some(id) || access(capability, 4, None) != Some(header) {
        return Err("configuration changed");
    }
    // Never acknowledge a pending wake event. An intervening event also
    // cancels the request. The same D0 checks govern both recovery paths.
    let before = access(power, 2, None).filter(valid).ok_or(LOST)?;
    // A non-posted request could have started since the initial PCIe
    // inspection. Check again only after confirming bus mastering is off.
    let pending = if let Some((at, expected)) = express {
        if access(at, 4, None) != Some(expected) {
            return Err("PCIe capability changed");
        }
        let status = access(at.checked_add(8).ok_or(LOST)?, 4, None)
            .filter(|v| v >> 16 != 0xffff)
            .ok_or(LOST)?;
        status & (1 << 21) != 0
    } else {
        false
    };
    let written = if before == now && !pending {
        let written = access(power, 2, Some((now & !PME_STATUS) | 3)).is_some();
        wait();
        written
    } else {
        false
    };
    if access(0, 4, None) != Some(id)
        || access(capability, 4, None) != Some(header)
        || access(4, 2, None) != Some(quiet)
    {
        return Err(LOST);
    }
    let after = access(power, 2, None).filter(valid).ok_or(LOST)?;
    match after & 3 {
        3 if written => Ok(()),
        0 => {
            if quiet != command {
                access(4, 2, Some(command)).ok_or("command restore failed")?;
                if access(4, 2, None) != Some(command) {
                    return Err("command restore failed");
                }
            }
            Err(if pending {
                "transactions pending"
            } else {
                "does not fall asleep"
            })
        }
        _ => Err("power transition uncertain"),
    }
}
