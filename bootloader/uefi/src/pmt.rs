//! Raptor Lake PMT discovery, restricted to PCI 8086:a77d by the caller.
//! No telemetry sample or data-window access is needed for inventory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Endpoint {
    pub guid: u32,
    pub revision: u8,
    pub bar: u8,
    pub offset: u64,
    pub size: u32,
}

pub fn discover(
    mut config: impl FnMut(u16) -> Option<u32>,
    mut length: impl FnMut(u8) -> Option<u64>,
    mut read: impl FnMut(u8, u64) -> Option<u32>,
    mut emit: impl FnMut(Endpoint),
) -> Result<(), &'static str> {
    let mut pos = 0x100u16;
    let mut visited = [0u64; 16];
    let mut budget = 256usize;
    let mut found = false;
    while pos != 0 {
        if pos < 0x100 || pos & 3 != 0 {
            return Err("invalid capability link");
        }
        let word = &mut visited[usize::from(pos >> 8)];
        let bit = 1u64 << ((pos >> 2) & 63);
        if *word & bit != 0 {
            return Err("capability loop");
        }
        *word |= bit;
        let at = pos;
        let mut get = |delta| {
            config(at + delta)
                .filter(|v| *v != u32::MAX)
                .ok_or("PCI read failed")
        };
        let cap = get(0)?;
        pos = (cap >> 20) as u16;
        let kind = cap as u16;
        if !matches!(kind, 0x0b | 0x23) {
            continue;
        }
        if at > 0xff8 {
            return Err("short capability");
        }
        let header = get(4)?;
        let dvsec = kind == 0x23;
        if header as u16 != if dvsec { 0x8086 } else { 2 } {
            continue;
        }
        let len = (header >> 20) as u16;
        if len < 12 || at + len > 4096 || (pos > at && pos < at + len) {
            return Err("invalid capability length");
        }
        let desc = get(8)?;
        if dvsec && desc as u16 != 2 {
            continue;
        }
        if len < 16 {
            return Err("missing telemetry locator");
        }
        let revision = ((header >> 16) & 15) as u8;
        if revision != 1 {
            return Err("unsupported telemetry revision");
        }
        let count = ((desc >> 16) & 255) as usize;
        let stride = u64::from(desc >> 24) * 4;
        let locator = get(12)?;
        let bar = (locator & 7) as u8;
        // Raptor Lake uses the early client encoding, shifted by three.
        let start = u64::from(locator >> 3);
        if count == 0 || count > budget || stride < 12 || bar >= 6 || start & 3 != 0 {
            return Err("invalid discovery geometry");
        }
        budget -= count;
        let limit = start + stride * count as u64;
        if limit > length(bar).ok_or("missing discovery BAR")? {
            return Err("discovery table outside BAR");
        }
        found = true;
        for i in 0..count {
            let at = start + stride * i as u64;
            let mut field = |delta| {
                read(bar, at + delta)
                    .filter(|v| *v != u32::MAX)
                    .ok_or("unreadable discovery entry")
            };
            let info = field(0)?;
            let access = info & 15;
            let size = ((info >> 12) & 0xffff) * 4;
            if size == 0 || access == 15 || (info >> 4) & 15 == 2 {
                continue;
            }
            let guid = field(4)?;
            // Fixed P-unit windows alias another entry on early clients.
            if guid == 0x1000_0000 {
                continue;
            }
            if guid == 0 {
                return Err("invalid endpoint GUID");
            }
            let base = field(8)?;
            let bir = (base & 7) as u8;
            let target = match access {
                2 if bir < 6 => bir,
                3 if bir == 0 => bar,
                _ => return Err("invalid telemetry access"),
            };
            // Local offsets are relative to the discovery BAR, not the table end.
            let offset = u64::from(base & !7);
            let end = offset + u64::from(size);
            if end > length(target).ok_or("missing endpoint BAR")?
                || (target == bar && offset < limit && start < end)
            {
                return Err("invalid endpoint window");
            }
            emit(Endpoint {
                guid,
                revision,
                bar: target,
                offset,
                size,
            });
        }
    }
    if found {
        Ok(())
    } else {
        Err("no telemetry capability")
    }
}

/// Only unambiguous identity-translated ACPI QWORD memory resources.
pub fn resource(bars: &[u32; 6], index: u8, desc: &[u8]) -> Option<u64> {
    if desc.len() != 48 || desc[..4] != [0x8a, 0x2b, 0, 0] || desc[46] != 0x79 {
        return None;
    }
    let mut slot = 0;
    while slot < usize::from(index) {
        slot += if bars.get(slot)? & 7 == 4 { 2 } else { 1 };
    }
    if slot != usize::from(index) {
        return None;
    }
    let low = *bars.get(slot)?;
    let high = match low & 7 {
        0 => 0,
        4 => *bars.get(slot + 1)?,
        _ => return None,
    };
    let address = u64::from(high) << 32 | u64::from(low & !15);
    let get = |n: usize| u64::from_le_bytes(desc[n..n + 8].try_into().unwrap());
    let length = get(38);
    if address < 0x100000
        || address != get(14)
        || get(30) != 0
        || !length.is_power_of_two()
        || length < 16
        || address % length != 0
        || address.checked_add(length)? > (1 << 52)
    {
        return None;
    }
    Some(length)
}
