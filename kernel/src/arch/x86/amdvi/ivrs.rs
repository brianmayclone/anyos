//! Single-segment IVRS discovery. Never guess a requester ID from bus topology.
//! IVHD 10h and 11h/40h may describe the same unit on the same machine.
use alloc::vec::Vec;
pub type Result<T> = core::result::Result<T, &'static str>;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Unit {
    pub registers: u64,
    pub bdf: u16,
    pub cap: u8,
}

#[derive(Debug)]
pub struct Scope {
    pub unit: Unit,
    ranges: Vec<(u16, u16, bool)>,
    aliases: Vec<u16>,
}

impl Scope {
    pub fn covers(&self, id: u16) -> bool {
        if id == self.unit.bdf || self.aliases.contains(&id) {
            return false;
        }
        let mut matched = false;
        for &(lo, hi, allowed) in &self.ranges {
            if (lo..=hi).contains(&id) {
                if !allowed || matched {
                    return false;
                }
                matched = true;
            }
        }
        matched
    }

    fn entries(&mut self, mut bytes: &[u8]) -> Result<()> {
        self.ranges
            .try_reserve_exact(bytes.len() / 4)
            .map_err(|_| "no IVHD range memory")?;
        self.aliases
            .try_reserve_exact(bytes.len() / 8)
            .map_err(|_| "no IVHD alias memory")?;
        let mut pending = None;
        while !bytes.is_empty() {
            let tag = bytes[0];
            let size = 4 << (tag >> 6);
            let e = bytes.get(..size).ok_or("short IVHD entry")?;
            bytes = &bytes[size..];
            let id = word(e, 1);
            let allowed = e[3] == 0;
            if pending.is_some() && tag != 4 {
                return Err("unterminated IVHD range");
            }
            match tag {
                0 | 0x40 => (),
                1 => self.ranges.push((0, u16::MAX, allowed)),
                2 => self.ranges.push((id, id, allowed)),
                3 => pending = Some((id, allowed)),
                4 => {
                    let (lo, ok) = pending.take().ok_or("unexpected IVHD end")?;
                    if lo > id {
                        return Err("inverted IVHD range");
                    }
                    self.ranges.push((lo, id, ok && allowed));
                }
                0x42 | 0x43 | 0x46 | 0x47 => {
                    if tag <= 0x43 {
                        self.aliases.push(word(e, 5));
                    }
                    if tag & 1 == 0 {
                        self.ranges.push((id, id, false));
                    } else {
                        pending = Some((id, false));
                    }
                }
                0x48 => self.aliases.push(word(e, 5)),
                _ => return Err("unsupported IVHD entry"),
            }
        }
        if pending.is_some() {
            return Err("missing IVHD end");
        }
        Ok(())
    }
}

fn word(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
pub fn parse(b: &[u8]) -> Result<Scope> {
    if b.len() < 48
        || b.len() > 65536
        || &b[..4] != b"IVRS"
        || u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize != b.len()
        || b.iter().fold(0u8, |n, x| n.wrapping_add(*x)) != 0
    {
        return Err("invalid IVRS header");
    }
    let mut bytes = &b[48..];
    let mut selected: Option<Scope> = None;
    let mut seen = 0;
    while !bytes.is_empty() {
        let (header, bit) = match bytes[0] {
            0x10 => (24, 1),
            0x11 => (40, 2),
            0x40 => (40, 4),
            _ => return Err("unsupported IVRS block or reserved DMA memory"),
        };
        if bytes.len() < header || seen & bit != 0 {
            return Err("short or duplicate IVHD");
        }
        let len = word(bytes, 2) as usize;
        if len < header || len > bytes.len() || word(bytes, 16) != 0 {
            return Err("invalid IVHD length or segment");
        }
        let cap = word(bytes, 6);
        let registers = u64::from_le_bytes(bytes[8..16].try_into().unwrap());
        if !(0x40..=0xe8).contains(&cap)
            || cap & 3 != 0
            || registers == 0
            || registers & 0x3fff != 0
            || registers >= 1 << 52
        {
            return Err("invalid IVHD base");
        }
        let unit = Unit {
            registers,
            bdf: word(bytes, 4),
            cap: cap as u8,
        };
        let mut scope = Scope {
            unit,
            ranges: Vec::new(),
            aliases: Vec::new(),
        };
        scope.entries(&bytes[header..len])?;
        if let Some(old) = &selected {
            if old.unit != unit || old.ranges != scope.ranges || old.aliases != scope.aliases {
                return Err("conflicting IVHD descriptions");
            }
        }
        selected = Some(scope);
        seen |= bit;
        bytes = &bytes[len..];
    }
    selected.ok_or("no IVHD")
}
