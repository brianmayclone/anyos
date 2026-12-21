//! Strict static AML subset for a direct PCI controller under _SB.
//! Walk object boundaries, never search arbitrary AML for byte signatures.
//! A dynamic method, power dependency or ambiguous path prevents binding.

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub slot: u8,
    pub function: u8,
    pub address: u8,
    pub descriptor: u16,
    pub hz: u32,
    pub gsi: u32,
}

type Bytes<'a> = &'a [u8];
fn take<'a>(b: &mut Bytes<'a>, n: usize) -> Option<Bytes<'a>> {
    let (a, rest) = b.split_at_checked(n)?;
    *b = rest;
    Some(a)
}
fn byte(b: &mut Bytes<'_>) -> Option<u8> {
    Some(take(b, 1)?[0])
}
fn uint(b: &mut Bytes<'_>) -> Option<u32> {
    Some(match byte(b)? {
        0 => 0,
        1 => 1,
        0xff => u32::MAX,
        0x0a => byte(b)? as u32,
        0x0b => u16::from_le_bytes(take(b, 2)?.try_into().ok()?) as u32,
        0x0c => u32::from_le_bytes(take(b, 4)?.try_into().ok()?),
        _ => return None,
    })
}

fn package<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    let lead = byte(b)?;
    let extra = usize::from(lead >> 6);
    let mut length = usize::from(lead & 0x3f);
    if extra != 0 {
        if lead & 0x30 != 0 {
            return None;
        }
        for i in 0..extra {
            length |= usize::from(byte(b)?) << (4 + 8 * i);
        }
    }
    take(b, length.checked_sub(1 + extra)?)
}

fn buffer<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    if byte(b)? != 0x11 {
        return None;
    }
    let mut p = package(b)?;
    let len = uint(&mut p)? as usize;
    (len == p.len()).then_some(p)
}

fn value<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    let original = *b;
    match *b.first()? {
        0x0d => {
            let len = b.iter().position(|v| *v == 0)?;
            take(b, len + 1)?;
        }
        0x0e => {
            take(b, 9)?;
        }
        0x11..=0x13 => {
            byte(b)?;
            package(b)?;
        }
        _ => {
            uint(b)?;
        }
    }
    Some(&original[..original.len() - b.len()])
}

fn object<'a>(b: &mut Bytes<'a>) -> Option<(u8, Bytes<'a>, Bytes<'a>)> {
    match byte(b)? {
        0x08 => Some((8, take(b, 4)?, value(b)?)),
        0x14 => {
            let mut method = package(b)?;
            let name = take(&mut method, 4)?;
            Some((0x14, name, method))
        }
        op @ (0x10 | 0x5b) => {
            if op == 0x5b && byte(b)? != 0x82 {
                return None;
            }
            let mut body = package(b)?;
            if op == 0x10 && body.first() == Some(&0x5c) {
                byte(&mut body)?;
            }
            let name = take(&mut body, 4)?;
            Some((op, name, body))
        }
        _ => None,
    }
}

/// Evaluate only the exact GUID and function-one branch from a static
/// HID _DSM. Accept a side-effect-free function-zero query before it.
fn descriptor(mut method: Bytes<'_>) -> Option<u16> {
    const GUID: [u8; 16] = [
        0xf7, 0xf6, 0xdf, 0x3c, 0x67, 0x42, 0x55, 0x45, 0xad, 5, 0xb3, 10, 0x3d, 0x89, 0x38, 0xde,
    ];
    if byte(&mut method)? & 7 != 4 || byte(&mut method)? != 0xa0 {
        return None;
    }
    let mut branch = package(&mut method)?;
    if take(&mut branch, 2)? != [0x93, 0x68] || buffer(&mut branch)? != GUID {
        return None;
    }
    while !branch.is_empty() {
        if byte(&mut branch)? != 0xa0 {
            return None;
        }
        let mut condition = package(&mut branch)?;
        if take(&mut condition, 2)? != [0x93, 0x6a] {
            return None;
        }
        let function = uint(&mut condition)?;
        if byte(&mut condition)? != 0xa4 {
            return None;
        }
        match function {
            0 => {
                if buffer(&mut condition)?.first()? & 2 == 0 || !condition.is_empty() {
                    return None;
                }
            }
            1 => {
                let reg = uint(&mut condition)?;
                return (condition.is_empty() && (1..=0xffff).contains(&reg)).then_some(reg as u16);
            }
            _ => return None,
        }
    }
    None
}

fn resources(mut data: Bytes<'_>, root: Bytes<'_>, bus: Bytes<'_>) -> Option<(u8, u32, u32)> {
    let mut serial = None;
    let mut irq = None;
    let all = data;
    loop {
        let kind = byte(&mut data)?;
        if kind == 0x79 {
            let checksum = byte(&mut data)?;
            if !data.is_empty()
                || (checksum != 0 && all.iter().fold(0u8, |a, &v| a.wrapping_add(v)) != 0)
            {
                return None;
            }
            let (address, speed) = serial?;
            return Some((address, speed, irq?));
        }
        let len = u16::from_le_bytes(take(&mut data, 2)?.try_into().ok()?);
        let mut body = take(&mut data, len as usize)?;
        match kind {
            // Consumer, controller initiated, exclusive, seven-bit, no vendor data.
            0x8e if serial.is_none() => {
                let revision = byte(&mut body)?;
                if !matches!(revision, 1 | 2) || take(&mut body, 8)? != [0, 1, 2, 0, 0, 1, 6, 0] {
                    return None;
                }
                let hz = u32::from_le_bytes(take(&mut body, 4)?.try_into().ok()?);
                let address = u16::from_le_bytes(take(&mut body, 2)?.try_into().ok()?);
                if !matches!(hz, 100_000 | 400_000) || !(8..=0x77).contains(&address) {
                    return None;
                }
                let mut path = body
                    .strip_prefix(b"\\_SB.")
                    .or_else(|| body.strip_prefix(b"\\_SB_."))?;
                if take(&mut path, 4)? != root
                    || byte(&mut path)? != b'.'
                    || take(&mut path, 4)? != bus
                    || path != [0]
                {
                    return None;
                }
                serial = Some((address as u8, hz));
            }
            // Exclusive level-triggered, active low Extended Interrupt.
            0x89 if irq.is_none() && len == 6 && body[..2] == [5, 1] => {
                let gsi = u32::from_le_bytes(body[2..].try_into().ok()?);
                if !(16..=119).contains(&gsi) {
                    return None;
                }
                irq = Some(gsi);
            }
            _ => return None,
        }
    }
}

fn hid(id: &[u8]) -> bool {
    matches!(
        id,
        b"\x0dPNP0C50\0" | b"\x0dACPI0C50\0" | b"\x0c\x41\xd0\x0c\x50"
    )
}
fn allowed(kind: u8, name: &[u8], mut data: &[u8]) -> bool {
    match name {
        b"_STA" => kind == 8 && uint(&mut data).is_some_and(|s| s & 0x0b == 0x0b),
        b"_DEP" | b"_INI" | b"_PR0" | b"_PR3" | b"_PS0" | b"_PS3" | b"_PSC" | b"_REG" => false,
        _ => true,
    }
}

fn touchpad(mut b: Bytes<'_>, root: &[u8], bus: &[u8], adr: u32) -> Option<Target> {
    let mut compatible = false;
    let mut reg = None;
    let mut resource = None;
    while !b.is_empty() {
        let (kind, name, mut val) = object(&mut b)?;
        if !allowed(kind, name, val) {
            return None;
        }
        match (kind, name) {
            (8, b"_HID" | b"_CID") => compatible |= hid(val),
            (8, b"_CRS") if resource.is_none() => {
                resource = Some(resources(buffer(&mut val)?, root, bus)?)
            }
            (0x14, b"_DSM") if reg.is_none() => reg = Some(descriptor(val)?),
            (8, _) | (0x14, _) if !matches!(name, b"_DSM" | b"_CRS") => {}
            _ => return None,
        }
    }
    if !compatible || adr & !0x001f0007 != 0 {
        return None;
    }
    let (address, hz, gsi) = resource?;
    Some(Target {
        slot: (adr >> 16) as u8,
        function: (adr & 7) as u8,
        address,
        hz,
        gsi,
        descriptor: reg?,
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Ambiguous;

fn add_candidate(found: &mut Option<Target>, candidate: Target) -> Result<(), Ambiguous> {
    if found.is_some() {
        return Err(Ambiguous);
    }
    *found = Some(candidate);
    Ok(())
}

fn bus(b: Bytes<'_>, root: &[u8], name: &[u8]) -> Option<Result<Target, Ambiguous>> {
    let mut adr = None;
    let mut properties = b;
    while !properties.is_empty() {
        let (kind, key, mut v) = object(&mut properties)?;
        if !allowed(kind, key, v) {
            return None;
        }
        match (kind, key) {
            (8, b"_ADR") if adr.is_none() => adr = Some(uint(&mut v)?),
            (0x5b, _) => {}
            (8, _) | (0x14, _) if key != b"_ADR" => {}
            _ => return None,
        }
    }
    let adr = adr?;
    let mut found = None;
    let mut children = b;
    while !children.is_empty() {
        let (kind, _, body) = object(&mut children)?;
        if kind == 0x5b {
            if let Some(target) = touchpad(body, root, name, adr) {
                if add_candidate(&mut found, target).is_err() {
                    return Some(Err(Ambiguous));
                }
            }
        }
    }
    found.map(Ok)
}

fn root(mut b: Bytes<'_>, name: &[u8]) -> Option<Result<Target, Ambiguous>> {
    let mut bridge = false;
    let mut found = Ok(None);
    while !b.is_empty() {
        let (kind, key, mut v) = object(&mut b)?;
        if !allowed(kind, key, v) {
            return None;
        }
        match (kind, key) {
            (8, b"_HID") => {
                bridge = matches!(
                    v,
                    b"\x0c\x41\xd0\x0a\x08"
                        | b"\x0c\x41\xd0\x0a\x03"
                        | b"\x0dPNP0A08\0"
                        | b"\x0dPNP0A03\0"
                )
            }
            (_, b"_BBN" | b"_SEG") if kind != 8 || uint(&mut v)? != 0 => return None,
            (0x5b, _) => {
                if let Some(candidate) = bus(v, name, key) {
                    found = found.and_then(|mut target| {
                        add_candidate(&mut target, candidate?)?;
                        Ok(target)
                    });
                }
            }
            _ => {}
        }
    }
    if bridge {
        found.transpose()
    } else {
        None
    }
}

fn parse_table(table: &[u8]) -> Option<Result<Option<Target>, Ambiguous>> {
    if table.len() < 36
        || !matches!(&table[..4], b"DSDT" | b"SSDT")
        || u32::from_le_bytes(table[4..8].try_into().ok()?) as usize != table.len()
        || table.iter().fold(0u8, |a, &v| a.wrapping_add(v)) != 0
    {
        return None;
    }
    let mut b = &table[36..];
    let mut found = Ok(None);
    while !b.is_empty() {
        let (op, name, mut body) = object(&mut b)?;
        if op == 0x10 && name == b"_SB_" {
            while !body.is_empty() {
                let (kind, path, v) = object(&mut body)?;
                if kind == 0x5b {
                    if let Some(candidate) = root(v, path) {
                        found = found.and_then(|mut target| {
                            add_candidate(&mut target, candidate?)?;
                            Ok(target)
                        });
                    }
                }
            }
        }
    }
    Some(found)
}

/// Accept a complete static hierarchy from either a DSDT or an SSDT.
/// Distinguish multiple supported paths from an unsupported table, so the
/// caller can preserve ambiguity across the entire table enumeration.
pub(super) fn discover_table(table: &[u8]) -> Result<Option<Target>, Ambiguous> {
    parse_table(table).unwrap_or(Ok(None))
}

#[cfg(test)]
pub(super) fn discover(table: &[u8]) -> Option<Target> {
    discover_table(table).ok().flatten()
}
