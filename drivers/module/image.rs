//! Linker for relocatable x86-64 ELF modules (`ld -r` output).
//!
//! The kernel resolves undefined symbols only through the lookup supplied by
//! the caller. Sections are grouped by permission so that no page is both
//! writable and executable. All offsets in the file are untrusted.
use alloc::{string::String, vec::Vec};

pub const PAGE: usize = 4096;
type Result<T> = core::result::Result<T, String>;

const SHT_SYMTAB: u32 = 2;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHF_WRITE: u64 = 1;
const SHF_ALLOC: u64 = 2;
const SHF_EXEC: u64 = 4;

fn bad<T>(why: &str) -> Result<T> {
    Err(String::from(why))
}
fn bytes(file: &[u8], at: u64, len: u64) -> Result<&[u8]> {
    let end = at.checked_add(len).filter(|&e| e <= file.len() as u64);
    match end {
        Some(end) => Ok(&file[at as usize..end as usize]),
        None => bad("range outside module file"),
    }
}
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

#[derive(Clone, Copy)]
struct Section {
    kind: u32,
    flags: u64,
    offset: u64,
    size: u64,
    link: u32,
    info: u32,
    align: u64,
    /// Offset in the loaded image, valid for allocated sections.
    place: usize,
}
impl Section {
    fn loaded(&self) -> bool {
        self.flags & SHF_ALLOC != 0
    }
}

/// Page ranges of the loaded image: code, read-only data, writable data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub code: usize,
    pub constants: usize,
    pub data: usize,
}
impl Layout {
    pub fn pages(&self) -> usize {
        self.code + self.constants + self.data
    }
}

pub struct Module<'a> {
    file: &'a [u8],
    sections: Vec<Section>,
    symbols: &'a [u8],
    names: &'a [u8],
    pub layout: Layout,
}

impl<'a> Module<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Self> {
        let head = bytes(file, 0, 64)?;
        // 64-bit little endian, relocatable, x86-64.
        if &head[..6] != b"\x7fELF\x02\x01" || u16_at(head, 16) != 1 || u16_at(head, 18) != 62 {
            return bad("not a relocatable x86-64 ELF module");
        }
        if u16_at(head, 58) != 64 {
            return bad("unexpected section header size");
        }
        let table = u64_at(head, 40);
        // Section 0 carries the real count once it exceeds 16 bits.
        let mut count = u16_at(head, 60) as u64;
        if count == 0 {
            count = u64_at(bytes(file, table, 64)?, 32);
        }
        if count == 0 || count > file.len() as u64 / 64 {
            return bad("invalid section count");
        }
        let table = bytes(file, table, count * 64)?;
        let mut sections = Vec::new();
        if sections.try_reserve_exact(count as usize).is_err() {
            return bad("out of memory");
        }
        for h in table.chunks_exact(64) {
            sections.push(Section {
                kind: u32_at(h, 4),
                flags: u64_at(h, 8),
                offset: u64_at(h, 24),
                size: u64_at(h, 32),
                link: u32_at(h, 40),
                info: u32_at(h, 44),
                align: u64_at(h, 48).max(1),
                place: 0,
            });
        }
        let mut layout = [0usize; 3];
        let mut at = 0usize;
        for (group, pages) in layout.iter_mut().enumerate() {
            let start = at;
            for s in sections.iter_mut().filter(|s| s.loaded()) {
                let class = match s.flags & (SHF_WRITE | SHF_EXEC) {
                    0 => 1,
                    SHF_WRITE => 2,
                    SHF_EXEC => 0,
                    _ => return bad("module section is writable and executable"),
                };
                if class != group {
                    continue;
                }
                if !s.align.is_power_of_two() || s.align > PAGE as u64 {
                    return bad("unsupported section alignment");
                }
                if s.kind != SHT_NOBITS {
                    bytes(file, s.offset, s.size)?;
                }
                if s.size > 1 << 30 {
                    return bad("module section too large");
                }
                at = at.next_multiple_of(s.align as usize);
                s.place = at;
                at += s.size as usize;
                if at > 1 << 30 {
                    return bad("module too large");
                }
            }
            at = at.next_multiple_of(PAGE);
            *pages = (at - start) / PAGE;
        }
        let mut tables = sections.iter().filter(|s| s.kind == SHT_SYMTAB);
        let (Some(symtab), None) = (tables.next(), tables.next()) else {
            return bad("module needs exactly one symbol table");
        };
        let symbols = bytes(file, symtab.offset, symtab.size)?;
        let Some(strings) = sections.get(symtab.link as usize) else {
            return bad("missing symbol names");
        };
        let names = bytes(file, strings.offset, strings.size)?;
        Ok(Self {
            file,
            symbols,
            names,
            layout: Layout { code: layout[0], constants: layout[1], data: layout[2] },
            sections,
        })
    }

    fn name(&self, sym: &[u8]) -> Result<&'a str> {
        let rest = self.names.get(u32_at(sym, 0) as usize..).unwrap_or(&[]);
        let Some(len) = rest.iter().position(|&b| b == 0) else {
            return bad("unterminated symbol name");
        };
        core::str::from_utf8(&rest[..len]).or(bad("invalid symbol name"))
    }

    /// Address of a symbol defined by the module itself.
    fn defined(&self, sym: &[u8], base: u64) -> Result<Option<u64>> {
        let value = u64_at(sym, 8);
        match u16_at(sym, 6) {
            0 => Ok(None),
            0xfff1 => Ok(Some(value)),
            index if index < 0xff00 => match self.sections.get(index as usize) {
                Some(s) if s.loaded() && value <= s.size => {
                    Ok(Some(base + s.place as u64 + value))
                }
                // Debug and note sections are never referenced by code.
                _ => Ok(None),
            },
            _ => bad("unsupported symbol placement, link the module with ld -r -d"),
        }
    }

    /// Resolve all symbols first, so that every missing name is reported.
    fn resolve(&self, base: u64, lookup: &dyn Fn(&str) -> Option<u64>) -> Result<Vec<u64>> {
        let mut out = Vec::new();
        if out.try_reserve_exact(self.symbols.len() / 24).is_err() {
            return bad("out of memory");
        }
        let mut missing = String::new();
        for (i, sym) in self.symbols.chunks_exact(24).enumerate() {
            let mut address = self.defined(sym, base)?;
            if i != 0 && address.is_none() && u16_at(sym, 6) == 0 {
                let name = self.name(sym)?;
                address = lookup(name);
                let weak = sym[4] >> 4 == 2;
                if address.is_none() && !weak {
                    missing.push(' ');
                    missing.push_str(name);
                }
            }
            out.push(address.unwrap_or(0));
        }
        if missing.is_empty() {
            Ok(out)
        } else {
            Err(alloc::format!("missing kernel symbols:{missing}"))
        }
    }

    /// Copy and relocate the module into `image`, which must be zeroed and
    /// appears to the CPU at `base`.
    pub fn link(
        &self,
        image: &mut [u8],
        base: u64,
        lookup: &dyn Fn(&str) -> Option<u64>,
    ) -> Result<()> {
        if image.len() != self.layout.pages() * PAGE || base % PAGE as u64 != 0 {
            return bad("module buffer does not match its layout");
        }
        let symbols = self.resolve(base, lookup)?;
        for s in self.sections.iter().filter(|s| s.loaded() && s.kind != SHT_NOBITS) {
            image[s.place..s.place + s.size as usize]
                .copy_from_slice(bytes(self.file, s.offset, s.size)?);
        }
        for table in &self.sections {
            let Some(target) = self.sections.get(table.info as usize) else {
                continue;
            };
            if !target.loaded() {
                continue;
            }
            match table.kind {
                SHT_RELA => {}
                9 => return bad("relocations without addend are unsupported"),
                _ => continue,
            }
            if target.kind == SHT_NOBITS {
                return bad("relocation in zeroed section");
            }
            for r in bytes(self.file, table.offset, table.size)?.chunks_exact(24) {
                let (offset, info, addend) = (u64_at(r, 0), u64_at(r, 8), u64_at(r, 16));
                let Some(&symbol) = symbols.get((info >> 32) as usize) else {
                    return bad("relocation without symbol");
                };
                let kind = info as u32;
                let width = match kind {
                    0 => continue,
                    1 | 24 => 8,
                    2 | 4 | 10 | 11 => 4,
                    _ => return Err(alloc::format!("unsupported relocation type {kind}")),
                };
                if offset.checked_add(width).map_or(true, |end| end > target.size) {
                    return bad("relocation outside its section");
                }
                let at = target.place + offset as usize;
                let absolute = symbol.wrapping_add(addend);
                let relative = absolute.wrapping_sub(base + at as u64);
                let value = match kind {
                    1 | 10 | 11 => absolute,
                    _ => relative,
                };
                let fits = match kind {
                    10 => value <= u32::MAX as u64,
                    2 | 4 | 11 => value as i64 == value as i32 as i64,
                    _ => true,
                };
                if !fits {
                    return bad("relocation target out of range");
                }
                image[at..at + width as usize]
                    .copy_from_slice(&value.to_le_bytes()[..width as usize]);
            }
        }
        Ok(())
    }

    /// Where the loaded sections lie in the image, in the order of the file.
    pub fn places(&self) -> impl Iterator<Item = usize> + '_ {
        self.sections.iter().filter(|s| s.loaded()).map(|s| s.place)
    }

    /// Address of a global function or object defined by the module.
    pub fn export(&self, name: &str, base: u64) -> Option<u64> {
        self.symbols
            .chunks_exact(24)
            .filter(|s| s[4] >> 4 != 0 && self.name(s) == Ok(name))
            .find_map(|s| self.defined(s, base).ok().flatten())
    }
}

