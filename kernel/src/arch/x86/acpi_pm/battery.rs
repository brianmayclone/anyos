// SPDX-License-Identifier: MIT
//! Read-only subset of the ACPI 6.6 control-method battery interface.
//! Walk AML object boundaries, never search arbitrary buffers for devices.
//! Unsupported methods stay unknown. No firmware bytecode is executed.
#[path = "../../../../../drivers/platform/acpi_fan.rs"]
mod fan;
#[path = "../../../../../drivers/platform/usb_c.rs"]
mod usb_c;

const UNKNOWN: u32 = u32::MAX;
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
    match byte(b)? {
        0 => Some(0),
        1 => Some(1),
        255 => Some(UNKNOWN),
        10 => Some(byte(b)? as u32),
        11 => Some(u16::from_le_bytes(take(b, 2)?.try_into().ok()?) as u32),
        12 => Some(u32::from_le_bytes(take(b, 4)?.try_into().ok()?)),
        14 => u64::from_le_bytes(take(b, 8)?.try_into().ok()?)
            .try_into()
            .ok(),
        _ => None,
    }
}
fn length(b: &mut Bytes<'_>) -> Option<usize> {
    let lead = byte(b)?;
    let extra = lead >> 6;
    if extra != 0 && lead & 48 != 0 {
        return None;
    }
    let mut n = (lead & 63) as usize;
    for i in 0..extra {
        n |= (byte(b)? as usize) << (4 + 8 * i);
    }
    Some(n)
}
fn package<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    let start = b.len();
    let n = length(b)?;
    take(b, n.checked_sub(start - b.len())?)
}
fn path<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    let original = *b;
    while matches!(b.first(), Some(b'\\' | b'^')) {
        byte(b)?;
    }
    let count = match b.first()? {
        0 => {
            byte(b)?;
            0
        }
        0x2e => {
            byte(b)?;
            2
        }
        0x2f => {
            byte(b)?;
            byte(b)? as usize
        }
        _ => 1,
    };
    let s = take(b, count * 4)?;
    if !s
        .iter()
        .enumerate()
        .all(|(i, c)| *c == b'_' || c.is_ascii_uppercase() || (i % 4 != 0 && c.is_ascii_digit()))
    {
        return None;
    }
    Some(&original[..original.len() - b.len()])
}
fn data<'a>(b: &mut Bytes<'a>) -> Option<Bytes<'a>> {
    let original = *b;
    match b.first()? {
        13 => {
            take(b, b.iter().position(|v| *v == 0)? + 1)?;
        }
        0x11..=0x13 => {
            byte(b)?;
            package(b)?;
        }
        0 | 1 | 10..=12 | 14 | 255 => {
            uint(b)?;
        }
        _ => {
            path(b)?;
        }
    }
    Some(&original[..original.len() - b.len()])
}
fn object<'a>(b: &mut Bytes<'a>) -> Option<(u8, Bytes<'a>, Bytes<'a>)> {
    let op = byte(b)?;
    let skip = (0, &[][..], &[][..]);
    match op {
        8 => Some((8, path(b)?, data(b)?)),
        0x10 | 0x14 => {
            let mut p = package(b)?;
            Some((op, path(&mut p)?, p))
        }
        0x5b => match byte(b)? {
            0x82 => {
                let mut p = package(b)?;
                Some((0x82, path(&mut p)?, p))
            }
            0x80 => {
                let name = path(b)?;
                let start = *b;
                byte(b)?;
                data(b)?;
                data(b)?;
                Some((0x80, name, &start[..start.len() - b.len()]))
            }
            0x81 => {
                let mut p = package(b)?;
                Some((0x81, path(&mut p)?, p))
            }
            0x83..=0x87 => {
                package(b)?;
                Some(skip)
            }
            ext @ (1 | 2) => {
                path(b)?;
                if ext == 1 {
                    byte(b)?;
                }
                Some(skip)
            }
            _ => None,
        },
        6 => {
            path(b)?;
            path(b)?;
            Some(skip)
        }
        0x15 => {
            path(b)?;
            take(b, 2)?;
            Some(skip)
        }
        0xa0..=0xa2 => {
            package(b)?;
            Some(skip)
        }
        0xa3 => Some(skip),
        _ => None,
    }
}
fn returned(mut b: Bytes<'_>) -> Option<Bytes<'_>> {
    if byte(&mut b)? & 7 != 0 || byte(&mut b)? != 0xa4 {
        return None;
    }
    let result = data(&mut b)?;
    b.is_empty().then_some(result)
}
fn lookup<'a>(mut body: Bytes<'a>, key: &[u8]) -> Option<Option<Bytes<'a>>> {
    let mut found = None;
    while !body.is_empty() {
        let (op, name, v) = object(&mut body)?;
        if name == key {
            if found.is_some() {
                return None;
            }
            found = Some(match op {
                8 => v,
                0x14 => returned(v)?,
                _ => return None,
            });
        }
    }
    Some(found)
}
fn resolve<'a>(body: Bytes<'a>, v: Bytes<'a>) -> Bytes<'a> {
    if v.len() == 4 && (v[0] == b'_' || v[0].is_ascii_uppercase()) {
        lookup(body, v).flatten().unwrap_or(v)
    } else {
        v
    }
}

fn keyboard_id(id: &[u8]) -> bool {
    matches!(id, b"\x0dPNP0303\0" | b"\x0dPNP030B\0" |
                 b"\x0c\x41\xd0\x03\x03" | b"\x0c\x41\xd0\x03\x0b")
}

// _CID may be one ID or a package of compatible IDs. Only examine complete
// literal package elements, including every element after a matching ID.
fn compatible_id(mut value: &[u8], matches_id: fn(&[u8]) -> bool) -> Option<bool> {
    if value.first() != Some(&0x12) {
        return Some(matches_id(value));
    }
    byte(&mut value)?;
    let mut entries = package(&mut value)?;
    let count = byte(&mut entries)?;
    let mut found = false;
    for _ in 0..count {
        let id = data(&mut entries)?;
        if !matches!(id.first(), Some(0x0c | 0x0d)) {
            return None;
        }
        found |= matches_id(id);
    }
    (entries.is_empty() && value.is_empty()).then_some(found)
}

#[derive(Clone, Copy)]
enum Value {
    Missing,
    Number(u32),
    Field(u8, u8, u8),
}
impl Value {
    fn read(self, ec: &mut impl FnMut(u8) -> Option<u8>) -> Option<u32> {
        match self {
            Self::Missing => None,
            Self::Number(n) => (n != UNKNOWN).then_some(n),
            Self::Field(offset, shift, bits) => {
                let mut n = 0u32;
                for i in 0..(shift + bits).div_ceil(8) {
                    n |= (ec(offset + i)? as u32) << (i * 8);
                }
                Some((n >> shift) & (u32::MAX >> (32 - bits)))
            }
        }
    }
}
// Only the standard, unshared ACPI EC ports from a literal _CRS resource
// template are accepted. Never access a port supplied by arbitrary AML.
fn controller(body: &[u8]) -> bool {
    let Some(mut resource) = lookup(body, b"_CRS").flatten() else {
        return false;
    };
    if byte(&mut resource) != Some(0x11) {
        return false;
    }
    let Some(mut r) = package(&mut resource) else {
        return false;
    };
    if uint(&mut r) != Some(r.len() as u32) {
        return false;
    }
    for port in [0x62, 0x66] {
        match byte(&mut r) {
            Some(0x47) => {
                let Some(d) = take(&mut r, 7) else {
                    return false;
                };
                if d[1..5] != [port, 0, port, 0] || d[6] != 1 {
                    return false;
                }
            }
            Some(0x4b) => {
                if take(&mut r, 3) != Some(&[port, 0, 1][..]) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    matches!(r, [0x79, _]) && matches!(lookup(body, b"_GLK"), Some(None | Some([0])))
}
fn field(mut ec: &[u8], name: &[u8]) -> Option<Value> {
    let mut region = None;
    while !ec.is_empty() {
        let (op, id, mut v) = object(&mut ec)?;
        if op == 0x80 && byte(&mut v)? == 3 && uint(&mut v)? == 0 {
            region = Some((id, uint(&mut v)?.min(256) as usize));
        }
        if op != 0x81 {
            continue;
        }
        let (reg, limit) = region?;
        if id != reg || byte(&mut v)? & 0x1f > 1 {
            continue;
        }
        let mut bit = 0usize;
        while !v.is_empty() {
            let key = if v[0] == 0 {
                byte(&mut v)?;
                &[][..]
            } else {
                path(&mut v)?
            };
            let count = length(&mut v)?;
            let end = bit.checked_add(count)?;
            if end > limit * 8 {
                return None;
            }
            if key == name && count > 0 && count <= 32 && count + bit % 8 <= 32 {
                return Some(Value::Field((bit / 8) as u8, (bit % 8) as u8, count as u8));
            }
            bit = end;
        }
    }
    None
}
fn number(body: &[u8], ec: &[u8], v: &[u8]) -> Value {
    let mut v = resolve(body, v);
    if v.len() == 4 || (v.len() == 5 && v[0] == b'^') {
        if let Some(f) = field(ec, &v[v.len() - 4..]) {
            return f;
        }
    }
    uint(&mut v).map_or(Value::Missing, Value::Number)
}
fn list<const N: usize>(body: &[u8], ec: &[u8], key: &[u8], min: usize) -> Option<[Value; N]> {
    let mut v = resolve(body, lookup(body, key)??);
    if byte(&mut v)? != 0x12 {
        return None;
    }
    let mut p = package(&mut v)?;
    let count = byte(&mut p)? as usize;
    if count < min {
        return None;
    }
    let mut fields = [Value::Missing; N];
    for i in 0..count {
        let v = data(&mut p)?;
        if i < N {
            fields[i] = number(body, ec, v);
        }
    }
    p.is_empty().then_some(fields)
}
#[derive(Clone, Copy)]
struct Adapter {
    status: Value,
    online: Value,
}

#[derive(Clone, Copy)]
struct Battery {
    status: Value,
    state: Value,
    remaining: Value,
    full: Value,
    unit: Value,
}
/// Many notebooks choose their I2C touchpad from a list of addresses and names.
/// The last entry stands for "none" and names a mouse that does not exist.
const NO_TOUCHPAD: &[u8] = b"\x0a\xff\x0a\xff\x0a\xff\x0dMSFT0003\0\x0c";
pub struct Sources {
    pub at_keyboard: bool,
    /// The tables name a PS/2 keyboard, a PS/2 mouse
    named: [bool; 2],
    pub connectors: usb_c::Registry,
    fans: [Option<fan::Fan>; 16],
    batteries: [Option<Battery>; 8],
    adapters: [Option<Adapter>; 8],
    extra_adapters: bool,
}
impl Sources {
    pub const fn new() -> Self {
        Self {
            at_keyboard: false,
            named: [false; 2],
            connectors: usb_c::Registry::new(),
            fans: [None; 16],
            batteries: [None; 8],
            adapters: [None; 8],
            extra_adapters: false,
        }
    }
    pub fn discover(&mut self, table: &[u8]) {
        if table.len() < 36
            || !matches!(&table[..4], b"DSDT" | b"SSDT")
            || u32::from_le_bytes(table[4..8].try_into().unwrap()) as usize != table.len()
            || table.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0
        {
            return;
        }
        for (named, class) in self.named.iter_mut().zip([0x03, 0x0f]) {
            let text = [b'P', b'N', b'P', b'0', if class == 3 { b'3' } else { b'F' }];
            *named |= table.windows(3).enumerate().any(|(i, w)| {
                w == [0x41, 0xd0, class] && !table[..i].ends_with(NO_TOUCHPAD)
            }) || table.windows(5).any(|w| w == text);
        }
        self.connectors.discover(&table[36..], 0);
        self.walk(&table[36..], &[], 0);
    }
    fn walk(&mut self, mut b: &[u8], ec: &[u8], depth: u8) {
        if depth > 16 {
            return;
        }
        while let Some((op, _, body)) = object(&mut b) {
            if op == 0x10 {
                self.walk(body, &[], depth + 1);
                continue;
            }
            if op != 0x82 {
                continue;
            }
            let hid = lookup(body, b"_HID").flatten();
            let cid = lookup(body, b"_CID").flatten();
            let identifies = |test: fn(&[u8]) -> bool| {
                hid.is_some_and(test) || cid.and_then(|v| compatible_id(v, test)) == Some(true)
            };
            if identifies(keyboard_id) {
                self.at_keyboard |= match lookup(body, b"_STA") {
                    Some(None) => true,
                    Some(Some(v)) => matches!(number(body, ec, v), Value::Number(n) if n != UNKNOWN && n & 3 == 3),
                    None => false,
                };
            }
            let mut parent = &[][..];
            match hid {
                Some(b"\x0dPNP0C0A\0" | b"\x0c\x41\xd0\x0c\x0a") => {
                    let status = match lookup(body, b"_STA") {
                        Some(None) => Value::Number(0x1f),
                        Some(Some(v)) => number(body, ec, v),
                        None => Value::Missing,
                    };
                    let [state, _, remaining, _] =
                        list(body, ec, b"_BST", 4).unwrap_or([Value::Missing; 4]);
                    let (unit, full) = if let Some([_, u, _, f]) = list(body, ec, b"_BIX", 20) {
                        (u, f)
                    } else if let Some([u, _, f]) = list(body, ec, b"_BIF", 13) {
                        (u, f)
                    } else {
                        (Value::Missing, Value::Missing)
                    };
                    if let Some(slot) = self.batteries.iter_mut().find(|x| x.is_none()) {
                        *slot = Some(Battery {
                            status,
                            state,
                            remaining,
                            full,
                            unit,
                        });
                    }
                }
                Some(b"\x0dACPI0003\0") => {
                    if let Some(slot) = self.adapters.iter_mut().find(|a| a.is_none()) {
                        *slot = Some(Adapter {
                            status: match lookup(body, b"_STA") {
                                Some(None) => Value::Number(0x0f),
                                Some(Some(v)) => number(body, ec, v),
                                None => Value::Missing,
                            },
                            online: lookup(body, b"_PSR")
                                .flatten()
                                .map_or(Value::Missing, |v| number(body, ec, v)),
                        });
                    } else {
                        self.extra_adapters = true;
                    }
                }
                Some(b"\x0dPNP0C09\0" | b"\x0c\x41\xd0\x0c\x09") if controller(body) => {
                    parent = body
                }
                Some([0x0c | 0x0d, ..]) if identifies(fan::id) => {
                    if let Some(slot) = self.fans.iter_mut().find(|f| f.is_none()) {
                        *slot = Some(fan::Fan::discover(body, ec));
                    }
                }
                _ => {}
            }
            self.walk(body, parent, depth + 1);
        }
    }
    /// The firmware has a PS/2 keyboard, but knows of no PS/2 mouse at all.
    pub fn keyboard_port_only(&self) -> bool {
        self.named == [true, false]
    }
    pub fn fans(&self, out: &mut [u32; 16], mut read: impl FnMut(u8) -> Option<u8>) -> usize {
        let mut count = 0;
        for fan in self.fans.iter().flatten() {
            if let Some(speed) = fan.sample(&mut read) {
                out[count] = speed;
                count += 1;
            }
        }
        count
    }
    pub(super) fn static_power(&self) -> Self {
        Self {
            batteries: self.batteries,
            adapters: self.adapters,
            extra_adapters: self.extra_adapters,
            ..Self::new()
        }
    }

    /// Convert one firmware generation to the same units and validity rules
    /// used by the static decoder. Never combine fields from different polls.
    pub(super) fn firmware_sample(packs: &[[u32; 5]], online: u32) -> Option<[u32; 5]> {
        let mut sources = Self::new();
        sources.adapters[0] = Some(Adapter {
            status: Value::Number(0x0f),
            online: Value::Number(online),
        });
        for (slot, &[status, state, remaining, full, unit]) in sources.batteries.iter_mut().zip(packs) {
            *slot = Some(Battery {
                status: Value::Number(status),
                state: Value::Number(state),
                remaining: Value::Number(remaining),
                full: Value::Number(full),
                unit: Value::Number(unit),
            });
        }
        sources.sample(|_| None)
    }

    pub fn sample(&self, mut read: impl FnMut(u8) -> Option<u8>) -> Option<[u32; 5]> {
        let mut count = 0;
        let mut present = Some(0u32);
        let mut state = Some(0);
        let mut unit = None;
        let mut capacity = Some((0u64, 0u64));
        for b in self.batteries.iter().flatten() {
            count += 1;
            let Some(status) = b.status.read(&mut read) else {
                present = None;
                continue;
            };
            if status & 17 != 17 {
                continue;
            }
            present = present.map(|n| n + 1);
            state = state
                .zip(b.state.read(&mut read))
                .and_then(|(old, n)| ((old | n) & 3 != 3).then_some((old | n) & 7));
            capacity = capacity.and_then(|(sum, total)| {
                let u = b.unit.read(&mut read)?;
                let f = b.full.read(&mut read)?;
                let r = b.remaining.read(&mut read)?;
                if u > 1 || unit.is_some_and(|x| x != u) || f == 0 || r > f {
                    return None;
                }
                unit = Some(u);
                Some((sum + r as u64, total + f as u64))
            });
        }
        if count == 0 && self.adapters[0].is_none() {
            return None;
        }
        // A single positive _PSR confirms mains. Disconnection requires
        // every adapter to answer, including any beyond the inventory limit.
        let mut ac = if self.extra_adapters || self.adapters[0].is_none() {
            UNKNOWN
        } else {
            0
        };
        for adapter in self.adapters.iter().flatten() {
            // Match the interpreter's present, enabled and functioning check.
            if !adapter.status.read(&mut read).is_some_and(|s| s & 0x0b == 0x0b) {
                ac = UNKNOWN;
                continue;
            }
            match adapter.online.read(&mut read) {
                Some(1) => {
                    ac = 1;
                    break;
                }
                Some(0) => {}
                _ => ac = UNKNOWN,
            }
        }
        let usable = present.is_some_and(|n| n > 0);
        let percent = capacity
            .filter(|(_, f)| *f != 0 && usable)
            .map(|(r, f)| ((r * 100 + f / 2) / f) as u32);
        Some([
            count,
            present.unwrap_or(UNKNOWN),
            ac,
            state.filter(|_| usable).unwrap_or(UNKNOWN),
            percent.unwrap_or(UNKNOWN),
        ])
    }
}
/// Too little left to go on, and nothing charges it.
pub(super) fn exhausted([_, present, adapter, _, percent]: [u32; 5]) -> bool {
    matches!(present, 1..=8) && adapter == 0 && percent <= 2
}
