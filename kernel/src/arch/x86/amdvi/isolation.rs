//! PCIe configuration checks shared by GPU admission and the final handoff.
//! The first supported topology is an endpoint immediately below a root port.
//! Conventional PCI, switches, active VFs and translated requests are excluded.
use super::ivrs::Result;

pub fn ecam(base: u64, end: u8, id: u16) -> Result<u64> {
    if base == 0 || base & 0xfffff != 0 || (id >> 8) as u8 > end {
        return Err("unavailable ECAM function");
    }
    base.checked_add(u64::from(id) << 12)
        .filter(|a| *a < 1 << 52)
        .ok_or("ECAM overflow")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    pub root: bool,
    pub acs: bool,
    pub busy: bool,
    pub translations: bool,
}

pub fn inspect(read: impl Fn(u16) -> u32) -> Result<Link> {
    let cmd = read(4);
    if cmd == u32::MAX || cmd & (1 << 20) == 0 {
        return Err("missing capability list");
    }
    let mut at = (read(0x34) & 255) as u16;
    let mut seen = 0u64;
    let mut pcie = None;
    while at != 0 {
        if !(0x40..=0xfc).contains(&at) || at & 3 != 0 || seen & (1 << (at / 4)) != 0 {
            return Err("invalid PCI capability chain");
        }
        seen |= 1 << (at / 4);
        let h = read(at);
        if h as u8 == 0x10 {
            if at > 0xf4 || pcie.is_some() || h & (15 << 16) == 0 {
                return Err("invalid PCIe capability");
            }
            let root = match h >> 20 & 15 {
                0 | 1 => false,
                4 => true,
                _ => return Err("unsupported PCIe port"),
            };
            let pending = read(at + 8) & (1 << 21) != 0;
            pcie = Some((root, pending));
        }
        at = (h >> 8 & 255) as u16;
    }
    let (root, pending) = pcie.ok_or("not PCI Express")?;
    let mut acs = None;
    let mut translations = false;
    at = 0x100;
    let mut visited = [0u64; 16];
    while at != 0 {
        if !(0x100..=0xffc).contains(&at) || at & 3 != 0 {
            return Err("invalid PCIe capability offset");
        }
        let word = &mut visited[(at / 256) as usize];
        let bit = 1 << ((at % 256) / 4);
        if *word & bit != 0 {
            return Err("loop in PCIe capability chain");
        }
        *word |= bit;
        let h = read(at);
        if h == 0 && at == 0x100 {
            break;
        }
        if h == u32::MAX || h & (15 << 16) == 0 {
            return Err("unreadable PCIe capability");
        }
        let body = |offset: u16| {
            if at + offset > 0xffc {
                return Err("truncated PCIe capability");
            }
            let value = read(at + offset);
            if value == u32::MAX {
                return Err("inaccessible PCIe capability");
            }
            Ok(value)
        };
        match h as u16 {
            0xd => {
                if acs.is_some() {
                    return Err("duplicate ACS");
                }
                let v = body(4)?;
                // Source validation, request/completion redirection and
                // upstream forwarding. On a multifunction endpoint, absent
                // optional controls in an existing ACS capability are fixed.
                let required = if root { 0x1d } else { v & 0x1d };
                let ctrl = v >> 16;
                acs = Some(
                    v & required == required && ctrl & required == required && ctrl & 0x40 == 0,
                );
            }
            0xf => translations |= body(4)? & (1 << 31) != 0, // ATS
            0x10 => translations |= body(8)? & 1 != 0,        // SR-IOV VF Enable
            0x13 => translations |= body(4)? & 1 != 0,        // PRI
            0x1b => translations |= body(4)? & (1 << 16) != 0, // PASID
            _ => (),
        }
        at = (h >> 20) as u16;
    }
    Ok(Link {
        root,
        acs: acs.unwrap_or(false),
        busy: pending || (!root && cmd & 4 != 0),
        translations,
    })
}

pub fn blocked(root: Link, endpoint: Link, siblings: u8) -> Result<u8> {
    if !root.root || !root.acs || endpoint.root || siblings & 1 != 0 {
        return Err("unisolated PCIe path");
    }
    if root.busy || endpoint.busy || root.translations || endpoint.translations {
        return Err("GPU path still active");
    }
    Ok(if endpoint.acs { 0 } else { siblings })
}
