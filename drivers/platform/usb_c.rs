// SPDX-License-Identifier: MIT
//! ACPI 6.6 §§9.12 and 6.1.8. Decode static USB-C port descriptions under
//! a PCI root, controller, root hub (address 0) and one-based downstream port.
//! No AML execution, UCSI mailbox access, _OSC negotiation or route changes.
use super::{byte, data, lookup, object, package, resolve, uint};

#[derive(Clone, Copy)]
struct Connector {
    controller: [u8; 3],
    ports: [u8; 3],
    kind: u8,
    caps: u8,
    location: [u8; 20],
}

pub struct Registry([Option<Connector>; 32]);

fn integer(body: &[u8], key: &[u8], default: Option<u32>) -> Option<u32> {
    match lookup(body, key)? {
        None => default,
        Some(v) => uint(&mut resolve(body, v)),
    }
}

fn present(body: &[u8]) -> bool {
    integer(body, b"_STA", Some(15)).is_some_and(|s| s & 1 != 0)
}

fn devices(mut body: &[u8], mut visit: impl FnMut(&[u8])) {
    while let Some((op, name, child)) = object(&mut body) {
        if op == 0x82 && name.len() == 4 && present(child) {
            visit(child);
        }
    }
}

fn elements<'a>(body: &'a [u8], key: &[u8], count: u8) -> Option<&'a [u8]> {
    let mut value = resolve(body, lookup(body, key)??);
    if byte(&mut value)? != 0x12 {
        return None;
    }
    let mut fields = package(&mut value)?;
    (byte(&mut fields)? == count).then_some(fields)
}

fn location(body: &[u8]) -> Option<[u8; 20]> {
    let mut fields = elements(body, b"_PLD", 1)?;
    let mut value = resolve(body, data(&mut fields)?);
    if !fields.is_empty() || byte(&mut value)? != 0x11 {
        return None;
    }
    let mut buf = package(&mut value)?;
    let size = uint(&mut buf)? as usize;
    if size != buf.len()
        || !matches!((buf.first()? & 0x7f, size), (1, 16) | (2, 20))
        || buf[8] & 1 == 0
    // _UPC connector type is undefined on hidden ports
    {
        return None;
    }
    let mut bytes = [0; 20];
    bytes[..size].copy_from_slice(buf);
    Some(bytes)
}

impl Connector {
    fn parse(controller: [u8; 3], body: &[u8]) -> Option<Self> {
        let port = u8::try_from(integer(body, b"_ADR", None)?).ok()?;
        let mut fields = elements(body, b"_UPC", 4)?;
        let mut next = || uint(&mut resolve(body, data(&mut fields)?));
        let connectable = next()?;
        let kind = next()?;
        let caps = next()?;
        let reserved = next()?;
        if port == 0
            || !matches!(connectable, 1..=255 | u32::MAX)
            || !(8..=10).contains(&kind)
            || caps & !0x3f != 0
            || caps & 3 == 3
            || (caps & 16 != 0 && (kind == 8 || caps & 8 == 0))
            || reserved != 0
            || !fields.is_empty()
        {
            return None;
        }
        Some(Self {
            controller,
            ports: [port, 0, 0],
            kind: kind as u8,
            // Only report retimers, DP Alt Mode and USB4. PCIe tunneling
            // requires _OSC and is not inferred from _UPC.
            caps: caps as u8 & 0x1b,
            location: location(body)?,
        })
    }
}

impl Registry {
    pub const fn new() -> Self {
        Self([None; 32])
    }

    pub(super) fn discover(&mut self, mut body: &[u8], depth: u8) {
        if depth > 16 {
            return;
        }
        while let Some((op, _, child)) = object(&mut body) {
            if op == 0x10 {
                self.discover(child, depth + 1);
            } else if op == 0x82
                && matches!(
                    lookup(child, b"_HID").flatten(),
                    Some(
                        b"\x0dPNP0A03\0"
                            | b"\x0dPNP0A08\0"
                            | b"\x0c\x41\xd0\x0a\x03"
                            | b"\x0c\x41\xd0\x0a\x08"
                    )
                )
                && present(child)
                && integer(child, b"_SEG", Some(0)) == Some(0)
            {
                let Some(bus @ 0..=255) = integer(child, b"_BBN", Some(0)) else {
                    continue;
                };
                devices(child, |controller| {
                    let Some(addr) = integer(controller, b"_ADR", None) else {
                        return;
                    };
                    if addr & !0x001f_0007 != 0 {
                        return;
                    }
                    let bdf = [bus as u8, (addr >> 16) as u8, addr as u8];
                    devices(controller, |hub| {
                        if integer(hub, b"_ADR", None) != Some(0) {
                            return;
                        }
                        devices(hub, |port| {
                            if let Some(connector) = Connector::parse(bdf, port) {
                                self.add(connector);
                            }
                        });
                    });
                });
            }
        }
    }

    fn add(&mut self, c: Connector) {
        for existing in self.0.iter_mut().flatten() {
            if existing.controller != c.controller {
                continue;
            }
            if existing.ports.contains(&c.ports[0]) {
                return;
            }
            if existing.location == c.location && existing.kind == c.kind && existing.caps == c.caps
            {
                let max = if c.kind == 10 { 3 } else { c.kind as usize - 7 };
                if let Some(slot) = existing.ports[..max].iter_mut().find(|p| **p == 0) {
                    *slot = c.ports[0];
                    return;
                }
            }
        }
        if let Some(slot) = self.0.iter_mut().find(|s| s.is_none()) {
            *slot = Some(c);
        }
    }

    pub fn inventory(&self, out: &mut [u8]) -> usize {
        let mut count = 0;
        for (c, row) in self.0.iter().flatten().zip(out.chunks_exact_mut(12)) {
            row[..3].copy_from_slice(&c.controller);
            row[3..6].copy_from_slice(&c.ports);
            let pld = u32::from_le_bytes(c.location[8..12].try_into().unwrap());
            row[6..].copy_from_slice(&[
                c.kind,
                c.caps,
                ((pld >> 3) & 7) as u8,
                (pld >> 15) as u8,
                (pld >> 23) as u8,
                0,
            ]);
            count += 1;
        }
        count
    }
}
