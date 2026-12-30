//! Header and load commands.
use crate::read::{bytes, cstr, le32, le64, name16, Error, Result};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    pub name: &'a str,
    pub vmaddr: u64,
    pub vmsize: u64,
    pub fileoff: u64,
    pub filesize: u64,
    /// 1 read, 2 write, 4 execute.
    pub maxprot: u32,
    pub initprot: u32,
    pub flags: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Section<'a> {
    pub name: &'a str,
    pub segment: &'a str,
    pub addr: u64,
    pub size: u64,
    pub offset: u32,
    pub flags: u32,
}

impl Section<'_> {
    pub const MOD_INIT_POINTERS: u32 = 9;
    pub const MOD_TERM_POINTERS: u32 = 10;
    pub const TLV_DESCRIPTORS: u32 = 0x13;
    pub const TLV_REGULAR: u32 = 0x11;
    pub const TLV_ZEROFILL: u32 = 0x12;
    pub const INIT_OFFSETS: u32 = 0x16;

    pub fn kind(&self) -> u32 {
        self.flags & 0xff
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DylibKind {
    Normal,
    /// The program starts even when the library is missing.
    Weak,
    Reexport,
}

#[derive(Clone, Copy, Debug)]
pub struct Dylib<'a> {
    pub path: &'a str,
    pub kind: DylibKind,
    pub current: u32,
    pub compatibility: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    None,
    /// File offset of `main`, started through the C runtime.
    Main { offset: u64, stack: u64 },
    /// Unslid address where the first instruction expects the raw stack.
    Thread { address: u64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Symbol<'a> {
    pub name: &'a str,
    pub kind: u8,
    pub section: u8,
    pub desc: u16,
    pub value: u64,
}

impl Symbol<'_> {
    pub fn is_debug(&self) -> bool {
        self.kind & 0xe0 != 0
    }
    pub fn is_external(&self) -> bool {
        self.kind & 1 != 0
    }
    pub fn is_defined(&self) -> bool {
        self.kind & 0x0e == 0x0e || self.kind & 0x0e == 2
    }
    pub fn is_weak_definition(&self) -> bool {
        self.desc & 0x80 != 0
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Table {
    pub offset: u32,
    pub size: u32,
}

impl Table {
    pub fn of<'a>(&self, data: &'a [u8]) -> Result<&'a [u8]> {
        bytes(data, self.offset as usize, self.size as usize)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct DyldInfo {
    pub rebase: Table,
    pub bind: Table,
    pub weak: Table,
    pub lazy: Table,
}

/// A parsed image. `data` is one architecture, see [`crate::slices`].
#[derive(Debug)]
pub struct Image<'a> {
    pub data: &'a [u8],
    pub cpu: u32,
    pub subtype: u32,
    pub filetype: u32,
    pub flags: u32,
    pub segments: Vec<Segment<'a>>,
    pub sections: Vec<Section<'a>>,
    pub dylibs: Vec<Dylib<'a>>,
    pub rpaths: Vec<&'a str>,
    pub id: Option<&'a str>,
    pub entry: Entry,
    pub uuid: Option<[u8; 16]>,
    /// Platform number and minimum system version (`xxxx.yy.zz`).
    pub platform: Option<(u32, u32)>,
    pub sdk: u32,
    /// Offset and size of the code signature.
    pub signature: Option<(u32, u32)>,
    pub encrypted: bool,
    pub(crate) info: Option<DyldInfo>,
    pub(crate) chained: Option<Table>,
    pub(crate) exports: Option<Table>,
    symtab: Option<(u32, u32, u32, u32)>,
    pub(crate) relocations: bool,
}

const MAX_COMMANDS: u32 = 4096;
pub(crate) const PAGE: u64 = 4096;

impl<'a> Image<'a> {
    pub const EXECUTE: u32 = 2;
    pub const DYLIB: u32 = 6;
    pub const DYLINKER: u32 = 7;
    pub const BUNDLE: u32 = 8;
    pub const FLAG_WEAK_DEFINES: u32 = 0x8000;
    pub const FLAG_BINDS_TO_WEAK: u32 = 0x10000;
    pub const FLAG_PIE: u32 = 0x20_0000;

    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let image = Self::from_commands(data)?;
        image.check_layout()?;
        Ok(image)
    }

    /// Direct dependencies of one architecture, in load order. Only the
    /// 32-byte header and its load commands are needed. This does not verify
    /// that the file contains the segments; use [`Self::parse`] before loading it.
    pub fn dependencies(header_and_commands: &'a [u8]) -> Result<Vec<Dylib<'a>>> {
        Ok(Self::from_commands(header_and_commands)?.dylibs)
    }

    fn from_commands(data: &'a [u8]) -> Result<Self> {
        if le32(data, 0)? != crate::MH_MAGIC_64 {
            return Err(Error::NotMachO);
        }
        let mut image = Image {
            data,
            cpu: le32(data, 4)?,
            subtype: le32(data, 8)?,
            filetype: le32(data, 12)?,
            flags: le32(data, 24)?,
            segments: Vec::new(),
            sections: Vec::new(),
            dylibs: Vec::new(),
            rpaths: Vec::new(),
            id: None,
            entry: Entry::None,
            uuid: None,
            platform: None,
            sdk: 0,
            signature: None,
            encrypted: false,
            info: None,
            chained: None,
            exports: None,
            symtab: None,
            relocations: false,
        };
        let count = le32(data, 16)?;
        let size = le32(data, 20)? as usize;
        if count > MAX_COMMANDS {
            return Err(Error::Malformed("too many load commands"));
        }
        let commands = bytes(data, 32, size)?;
        let mut at = 0;
        for _ in 0..count {
            let len = le32(commands, at + 4)? as usize;
            if len < 8 || len % 4 != 0 {
                return Err(Error::Malformed("load command size"));
            }
            image.command(le32(commands, at)?, bytes(commands, at, len)?)?;
            at += len;
        }
        Ok(image)
    }

    fn command(&mut self, id: u32, c: &'a [u8]) -> Result<()> {
        const REQUIRED: u32 = 0x8000_0000;
        let table = || Ok(Table { offset: le32(c, 8)?, size: le32(c, 12)? });
        match id {
            0x19 => self.segment(c)?,
            0x2 => self.symtab = Some((le32(c, 8)?, le32(c, 12)?, le32(c, 16)?, le32(c, 20)?)),
            // Local and external relocation counts of old executables.
            0xb => self.relocations = le32(c, 68)? != 0 || le32(c, 76)? != 0,
            0xc | 0x20 => self.dylib(c, DylibKind::Normal)?,
            0x8000_0018 => self.dylib(c, DylibKind::Weak)?,
            0x8000_001f => self.dylib(c, DylibKind::Reexport)?,
            // An upward link marks a cycle. Lookup works as for any library.
            0x8000_0023 => self.dylib(c, DylibKind::Normal)?,
            0xd => self.id = Some(cstr(c, le32(c, 8)? as usize)?),
            0x8000_001c => self.rpaths.push(cstr(c, le32(c, 8)? as usize)?),
            0x8000_0028 => self.entry = Entry::Main { offset: le64(c, 8)?, stack: le64(c, 16)? },
            0x4 | 0x5 => self.thread(c)?,
            0x1b => self.uuid = bytes(c, 8, 16)?.try_into().ok(),
            0x22 | 0x8000_0022 => {
                let t = |at| Ok(Table { offset: le32(c, at)?, size: le32(c, at + 4)? });
                self.info = Some(DyldInfo { rebase: t(8)?, bind: t(16)?, weak: t(24)?, lazy: t(32)? });
                self.exports = Some(t(40)?);
            }
            0x8000_0034 => self.chained = Some(table()?),
            0x8000_0033 => self.exports = Some(table()?),
            0x1d => self.signature = Some((le32(c, 8)?, le32(c, 12)?)),
            0x21 | 0x2c => self.encrypted |= le32(c, 16)? != 0,
            0x24 => {
                self.platform = Some((1, le32(c, 8)?));
                self.sdk = le32(c, 12)?;
            }
            0x32 => {
                self.platform = Some((le32(c, 8)?, le32(c, 12)?));
                self.sdk = le32(c, 16)?;
            }
            _ if id & REQUIRED != 0 => return Err(Error::Unsupported("required load command")),
            _ => {}
        }
        Ok(())
    }

    fn segment(&mut self, c: &'a [u8]) -> Result<()> {
        let mut segment = Segment {
            name: name16(c, 8)?,
            vmaddr: le64(c, 24)?,
            vmsize: le64(c, 32)?,
            fileoff: le64(c, 40)?,
            filesize: le64(c, 48)?,
            maxprot: le32(c, 56)?,
            initprot: le32(c, 60)?,
            flags: le32(c, 68)?,
        };
        if segment.vmsize == 0 {
            // It takes no memory. The linker of Go keeps what debuggers read this way.
            segment.filesize = 0;
            self.segments.push(segment);
            return Ok(());
        }
        for i in 0..le32(c, 64)? as usize {
            let s = bytes(c, 72usize.checked_add(i.checked_mul(80).ok_or(Error::Range)?).ok_or(Error::Range)?, 80)?;
            let section = Section {
                name: name16(s, 0)?,
                segment: name16(s, 16)?,
                addr: le64(s, 32)?,
                size: le64(s, 40)?,
                offset: le32(s, 48)?,
                flags: le32(s, 64)?,
            };
            let end = section.addr.checked_add(section.size).ok_or(Error::Range)?;
            let limit = segment.vmaddr.checked_add(segment.vmsize).ok_or(Error::Range)?;
            if section.size != 0 && (section.addr < segment.vmaddr || end > limit) {
                return Err(Error::Malformed("section outside its segment"));
            }
            self.sections.push(section);
        }
        self.segments.push(segment);
        Ok(())
    }

    fn dylib(&mut self, c: &'a [u8], kind: DylibKind) -> Result<()> {
        self.dylibs.push(Dylib {
            path: cstr(c, le32(c, 8)? as usize)?,
            kind,
            current: le32(c, 16)?,
            compatibility: le32(c, 20)?,
        });
        Ok(())
    }

    fn thread(&mut self, c: &'a [u8]) -> Result<()> {
        // x86_THREAD_STATE64 keeps RIP in slot 16, ARM_THREAD_STATE64 PC in 32.
        let slot = match (self.cpu, le32(c, 8)?) {
            (crate::CPU_X86_64, 4) => 16,
            (crate::CPU_ARM64, 6) => 32,
            _ => return Err(Error::Unsupported("thread state")),
        };
        self.entry = Entry::Thread { address: le64(c, 16 + slot * 8)? };
        Ok(())
    }

    /// Segments must be disjoint, ordered pages backed by the file.
    fn check_layout(&self) -> Result<()> {
        let mut previous = 0u64;
        for s in self.segments.iter() {
            let end = s.vmaddr.checked_add(s.vmsize).ok_or(Error::Range)?;
            if s.vmaddr % PAGE != 0 || end >= 1 << 47 {
                return Err(Error::Range);
            }
            if s.vmsize == 0 {
                continue;
            }
            if s.vmaddr < previous {
                return Err(Error::Malformed("overlapping segments"));
            }
            previous = end.checked_add(PAGE - 1).ok_or(Error::Range)? & !(PAGE - 1);
            if s.filesize > s.vmsize && s.name != "__PAGEZERO" {
                return Err(Error::Malformed("segment larger in file than in memory"));
            }
            let file_end = s.fileoff.checked_add(s.filesize).ok_or(Error::Range)?;
            if file_end > self.data.len() as u64 {
                return Err(Error::Truncated);
            }
            if s.filesize != 0 && s.fileoff % PAGE != 0 {
                return Err(Error::Unsupported("segment not aligned in file"));
            }
        }
        Ok(())
    }

    /// Address range of everything that is mapped, without the zero page.
    pub fn span(&self) -> Result<(u64, u64)> {
        let mapped = || self.segments.iter().filter(|s| s.vmsize != 0 && s.maxprot | s.initprot != 0);
        let start = mapped().map(|s| s.vmaddr).min().ok_or(Error::Malformed("no segments"))?;
        let end = mapped().map(|s| s.vmaddr + s.vmsize).max().unwrap_or(start);
        Ok((start, (end + PAGE - 1) & !(PAGE - 1)))
    }

    /// Unslid address of the Mach-O header.
    pub fn header_address(&self) -> Result<u64> {
        self.segments
            .iter()
            .find(|s| s.fileoff == 0 && s.filesize != 0)
            .map(|s| s.vmaddr)
            .ok_or(Error::Malformed("header is not mapped"))
    }

    /// File bytes behind an unslid address. Zero-fill has none.
    pub fn at_address(&self, addr: u64, len: usize) -> Result<&'a [u8]> {
        let s = self
            .segments
            .iter()
            .find(|s| addr >= s.vmaddr && addr - s.vmaddr < s.filesize)
            .ok_or(Error::Range)?;
        let skip = addr - s.vmaddr;
        if len as u64 > s.filesize - skip {
            return Err(Error::Truncated);
        }
        bytes(self.data, (s.fileoff + skip) as usize, len)
    }

    pub fn section(&self, segment: &str, name: &str) -> Option<&Section<'a>> {
        self.sections.iter().find(|s| s.segment == segment && s.name == name)
    }

    /// Entries of the symbol table. Unreadable names are skipped.
    pub fn symbols(&self) -> impl Iterator<Item = Symbol<'a>> + '_ {
        (0..self.symtab.map_or(0, |t| t.1)).map_while(|i| self.symbol_entry(i)).flatten()
    }

    /// One entry. The outer value is missing after the last one, the inner one
    /// if its name cannot be read.
    fn symbol_entry(&self, index: u32) -> Option<Option<Symbol<'a>>> {
        let (offset, count, strings, size) = self.symtab.unwrap_or_default();
        let table = bytes(self.data, offset as usize, (count as usize).saturating_mul(16)).ok()?;
        let n = table.get(index as usize * 16..index as usize * 16 + 16)?;
        let strings = bytes(self.data, strings as usize, size as usize).unwrap_or(&[]);
        let read = || {
            Some(Symbol {
                name: cstr(strings, le32(n, 0).ok()? as usize).ok()?,
                kind: n[4],
                section: n[5],
                desc: u16::from_le_bytes([n[6], n[7]]),
                value: le64(n, 8).ok()?,
            })
        };
        Some(read())
    }

    /// The entry with this number, if it can be read.
    pub fn symbol(&self, index: u32) -> Option<Symbol<'a>> {
        self.symbol_entry(index)?
    }

    /// Value and number of the entries that name a place in a section, by value.
    pub fn places(&self) -> Vec<(u64, u32)> {
        let named = |i| self.symbol(i).filter(|s| !s.is_debug() && s.is_defined() && s.section != 0).map(|s| (s.value, i));
        let mut all: Vec<_> = (0..self.symtab.map_or(0, |t| t.1)).map_while(|i| self.symbol_entry(i).map(|_| i)).filter_map(named).collect();
        all.sort_unstable();
        all
    }

    /// Whether the export trie is present. Old libraries only have symbols.
    pub fn has_export_trie(&self) -> bool {
        self.exports.is_some_and(|t| t.size != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependencies_without_segment_contents() {
        // LC_SEGMENT_64 maps a page, followed by two library commands.
        let mut data = [
            crate::MH_MAGIC_64, crate::CPU_ARM64, 0, Image::EXECUTE, 3, 72 + 32 + 32, 0, 0,
            0x19, 72, 0, 0, 0, 0, 0, 0, 4096, 0, 0, 0, 4096, 0, 5, 5, 0, 0,
            0xc, 32, 24, 0, 2, 1,
        ].map(u32::to_le_bytes).concat();
        data.extend_from_slice(b"one\0\0\0\0\0");
        data.extend([0x8000_0018u32, 32, 24, 0, 3, 2].map(u32::to_le_bytes).concat());
        data.extend_from_slice(b"two\0\0\0\0\0");
        let deps = Image::dependencies(&data).unwrap();
        assert_eq!(deps.len(), 2);
        assert_eq!((deps[0].path, deps[0].kind), ("one", DylibKind::Normal));
        assert_eq!((deps[1].path, deps[1].kind), ("two", DylibKind::Weak));
        assert_eq!(Image::parse(&data).unwrap_err(), Error::Truncated);
        data.resize(4096, 0);
        assert_eq!(Image::parse(&data).unwrap().dylibs.len(), 2);
    }

    #[test]
    fn dependencies_check_command_bounds() {
        let mut data = [
            crate::MH_MAGIC_64, crate::CPU_X86_64, 3, Image::EXECUTE, 1, 32, 0, 0,
            0x8000_001f, 32, 24, 0, 1, 1,
        ].map(u32::to_le_bytes).concat();
        data.extend_from_slice(b"lib.test");
        assert_eq!(Image::dependencies(&data[..63]).unwrap_err(), Error::Truncated);
        assert!(Image::dependencies(&data).is_err()); // no terminating NUL
        data[63] = 0;
        assert_eq!(Image::dependencies(&data).unwrap()[0].kind, DylibKind::Reexport);
        data[36] = 40; // cmdsize exceeds sizeofcmds
        assert_eq!(Image::dependencies(&data).unwrap_err(), Error::Truncated);
    }
}
