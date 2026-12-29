//! Read-only screening for an idle secondary adapter. Passing these checks
//! never grants ownership or authorizes a power transition.
type Bdf = (u8, u8, u8);

pub(super) struct Candidate {
    pub at: Bdf,
    pub owner: Option<Bdf>,
    pub id: u32,
    pub bound: bool,
    pub shared: bool,
}

impl Candidate {
    fn ownership_exclusion(&self) -> Option<&'static str> {
        let Some(owner) = self.owner else {
            return Some("unknown owner");
        };
        if self.at == owner || self.at.0 == 0 {
            return Some("primary or integrated");
        }
        if self.bound {
            return Some("in use or touched");
        }
        None
    }

    pub fn exclusion(&self) -> Option<&'static str> {
        if let Some(reason) = self.ownership_exclusion() {
            return Some(reason);
        }
        if self.shared || self.at.2 != 0 {
            return Some("shared device");
        }
        None
    }

    /// A shared slot or bus mastering forbids inferring idleness from PMCSR.
    /// Read only function zero and require two matching snapshots.
    pub fn sample(&self, mut read: impl FnMut(u8) -> Option<u32>) -> Option<&'static str> {
        if self.ownership_exclusion().is_some()
            || self.at.2 != 0
            || matches!(self.id as u16, 0 | 0xffff)
        {
            return None;
        }
        let mut snapshot = || {
            if read(0)? != self.id {
                return None;
            }
            let class = read(8)?;
            let header = read(12)?;
            if !matches!(class >> 16, 0x0300 | 0x0302) || header & 0x007f_0000 != 0 {
                return None;
            }
            let cmd = read(4).filter(|v| *v != u32::MAX)?;
            let caps = power_headers(cmd, &mut read).ok()?;
            let (cap, _) = caps.pm;
            let state = read(cap + 4)? as u16;
            if state == 0xffff || read(0)? != self.id {
                return None;
            }
            Some((state, caps, cmd, class, header))
        };
        let first = snapshot()?;
        if snapshot()? != first {
            return None;
        }
        Some(["D0", "D1", "D2", "D3hot"][(first.0 & 3) as usize])
    }

    pub fn inspect(&self, mut read: impl FnMut(u8) -> Option<u32>) -> &'static str {
        if let Some(reason) = self.exclusion() {
            return reason;
        }
        // Only the M2200 register model has a D3 test. This is not a
        // hardware allowlist, even for the same PCI ID.
        if self.id != 0x1436_10de {
            return "outside model coverage";
        }
        if read(0) != Some(self.id)
            || !matches!(read(8).map(|v| v >> 16), Some(0x0300 | 0x0302))
            || read(12).map(|v| (v >> 16) as u8) != Some(0)
        {
            return "identity changed";
        }
        let Some(cmd) = read(4).filter(|v| *v != u32::MAX) else {
            return "no command";
        };
        if cmd & 4 != 0 {
            return "bus master";
        }
        let (cap, express) = match power(cmd, &mut read) {
            Ok(result) => result,
            Err(reason) => return reason,
        };
        let Some(state) = read(cap + 4).filter(|v| *v as u16 != 0xffff) else {
            return "no power state";
        };
        if read(0) != Some(self.id) || read(4) != Some(cmd) {
            return "configuration changed";
        }
        match state & 3 {
            3 => "already D3hot",
            0 if state & 0x8100 != 0 => "wake enabled or pending",
            0 if express.is_none() => "no PCIe status",
            0 => "D0 idle sample only",
            _ => "intermediate state",
        }
    }
}

#[derive(PartialEq)]
struct PowerHeaders {
    pm: (u8, u32),
    express: Option<(u8, u32)>,
}

pub(super) fn power(
    cmd: u32,
    read: impl FnMut(u8) -> Option<u32>,
) -> Result<(u8, Option<(u8, u32)>), &'static str> {
    let caps = power_headers(cmd, read)?;
    Ok((caps.pm.0, caps.express))
}

/// Check the entire list before using the PMCSR offset. Preserve the headers
/// from this walk so a second sample can detect changes without extra reads.
fn power_headers(
    cmd: u32,
    mut read: impl FnMut(u8) -> Option<u32>,
) -> Result<PowerHeaders, &'static str> {
    if cmd & (1 << 20) == 0 {
        return Err("no capabilities");
    }
    let Some(mut at) = read(0x34).map(|v| v as u8) else {
        return Err("no list");
    };
    let mut used = 0u64;
    let mut pm = None;
    let mut express = None;
    while at != 0 {
        let bit = 1u64 << (at / 4);
        if at < 0x40 || at & 3 != 0 {
            return Err("bad list");
        }

        if used & bit != 0 {
            return Err("overlap");
        }
        let Some(cap) = read(at).filter(|v| *v != u32::MAX) else {
            return Err("bad capability");
        };
        // Reserve whole records, including MSI payload and mask words.
        // Unknown layouts cannot prove that the headers are disjoint.
        let words = match cap as u8 {
            1 => 2,
            5 => 3 + u32::from(cap & (1 << 23) != 0) + 2 * u32::from(cap & (1 << 24) != 0),
            0x11 => 3,
            0x10 => {
                if (cap >> 16) & 15 == 1 {
                    5
                } else {
                    13
                }
            }
            _ => return Err("unknown layout"),
        };
        let Some(mask) = ((1u64 << words) - 1).checked_mul(bit) else {
            return Err("truncated record");
        };
        if used & mask != 0 {
            return Err("overlap");
        }
        used |= mask;
        match cap as u8 {
            1 => {
                if pm.is_some() || !(1..=3).contains(&((cap >> 16) & 7)) {
                    return Err("invalid power capability");
                }

                pm = Some((at, cap));
            }
            5 if cap & (1 << 16) != 0 => return Err("MSI active"),
            0x11 if cap & (1 << 31) != 0 => return Err("MSI-X active"),
            0x10 => {
                if express.is_some() || !matches!((cap >> 16) & 0xff, 1 | 2) {
                    return Err("invalid PCIe endpoint");
                }

                express = Some((at, cap));
                if !matches!(read(at + 8), Some(v) if v & (1 << 21) == 0) {
                    return Err("transactions pending or unknown");
                }
            }
            _ => {}
        }
        at = (cap >> 8) as u8;
    }
    Ok(PowerHeaders {
        pm: pm.ok_or("no power capability")?,
        express,
    })
}
