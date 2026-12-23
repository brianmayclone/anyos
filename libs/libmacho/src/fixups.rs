//! Addresses the loader has to write: chained fixups and the older opcodes.
use crate::image::{Image, PAGE};
use crate::read::{bytes, cstr, le16, le32, le64, sleb, uleb, Error, Result};
use alloc::vec::Vec;

/// Which library a symbol is looked up in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ordinal {
    /// Zero-based index into [`Image::dylibs`].
    Library(usize),
    This,
    MainExecutable,
    /// Every image in load order.
    Flat,
    /// C++ definitions shared by all images.
    Weak,
}

impl Ordinal {
    fn new(value: i64) -> Result<Self> {
        Ok(match value {
            0 => Ordinal::This,
            -1 => Ordinal::MainExecutable,
            -2 => Ordinal::Flat,
            -3 => Ordinal::Weak,
            n if n > 0 => Ordinal::Library(n as usize - 1),
            _ => return Err(Error::Malformed("library ordinal")),
        })
    }
}

/// arm64e pointer signature parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerAuth {
    pub key: u8,
    pub address_diversity: bool,
    pub diversity: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bind<'a> {
    pub name: &'a str,
    pub ordinal: Ordinal,
    pub addend: i64,
    /// A missing symbol becomes a null pointer instead of an error.
    pub optional: bool,
}

/// Addresses are unslid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixup<'a> {
    /// Write `target` plus the slide. `high` goes into the top byte.
    Rebase { at: u64, target: u64, high: u8, auth: Option<PointerAuth> },
    Bind { at: u64, bind: Bind<'a>, auth: Option<PointerAuth> },
    /// Replace the pointer if another image provides the C++ definition.
    Coalesce { at: u64, bind: Bind<'a> },
}

fn sign_extend(value: u64, bits: u32) -> i64 {
    ((value << (64 - bits)) as i64) >> (64 - bits)
}

impl<'a> Image<'a> {
    /// Reports all fixups. Lazy bindings are resolved like the others.
    pub fn for_each_fixup(&self, f: &mut dyn FnMut(Fixup<'a>) -> Result<()>) -> Result<()> {
        if let Some(table) = self.chained {
            return self.chained_fixups(table.of(self.data)?, f);
        }
        if let Some(info) = self.info {
            self.rebase_opcodes(info.rebase.of(self.data)?, f)?;
            self.bind_opcodes(info.bind.of(self.data)?, Stream::Normal, f)?;
            self.bind_opcodes(info.lazy.of(self.data)?, Stream::Lazy, f)?;
            return self.bind_opcodes(info.weak.of(self.data)?, Stream::Weak, f);
        }
        if self.relocations {
            return Err(Error::Unsupported("relocations of programs before Mac OS X 10.6"));
        }
        Ok(())
    }

    /// Checks that a pointer-sized write stays inside one mapped segment.
    fn slot(&self, segment: usize, offset: u64) -> Result<u64> {
        let s = self.segments.get(segment).ok_or(Error::Malformed("fixup segment"))?;
        if offset.checked_add(8).ok_or(Error::Range)? > s.vmsize {
            return Err(Error::Malformed("fixup outside its segment"));
        }
        Ok(s.vmaddr + offset)
    }

    /// A skip may wrap around, so the slot check alone does not end a run.
    fn check_count(&self, segment: usize, count: u64) -> Result<()> {
        let s = self.segments.get(segment).ok_or(Error::Malformed("fixup segment"))?;
        if count > s.vmsize / 8 {
            return Err(Error::Malformed("fixup count"));
        }
        Ok(())
    }

    fn rebase_opcodes(&self, ops: &'a [u8], f: &mut dyn FnMut(Fixup<'a>) -> Result<()>) -> Result<()> {
        let (mut segment, mut offset, mut kind) = (usize::MAX, 0u64, 0u8);
        let mut emit = |segment: usize, offset: u64, kind: u8| -> Result<()> {
            if kind != 1 {
                return Err(Error::Unsupported("rebase kind"));
            }
            let at = self.slot(segment, offset)?;
            let target = le64(self.at_address(at, 8)?, 0)?;
            f(Fixup::Rebase { at, target, high: 0, auth: None })
        };
        let mut at = 0;
        while let Some(&op) = ops.get(at) {
            at += 1;
            let imm = op & 0xf;
            let (count, skip) = match op >> 4 {
                0 => break,
                1 => {
                    kind = imm;
                    continue;
                }
                2 => {
                    segment = imm as usize;
                    offset = uleb(ops, &mut at)?;
                    continue;
                }
                3 => {
                    offset = offset.wrapping_add(uleb(ops, &mut at)?);
                    continue;
                }
                4 => {
                    offset = offset.wrapping_add(imm as u64 * 8);
                    continue;
                }
                5 => (imm as u64, 0),
                6 => (uleb(ops, &mut at)?, 0),
                7 => (1, uleb(ops, &mut at)?),
                8 => (uleb(ops, &mut at)?, uleb(ops, &mut at)?),
                _ => return Err(Error::Malformed("rebase opcode")),
            };
            self.check_count(segment, count)?;
            for _ in 0..count {
                emit(segment, offset, kind)?;
                offset = offset.wrapping_add(8).wrapping_add(skip);
            }
        }
        Ok(())
    }

    fn bind_opcodes(
        &self,
        ops: &'a [u8],
        stream: Stream,
        f: &mut dyn FnMut(Fixup<'a>) -> Result<()>,
    ) -> Result<()> {
        let (mut segment, mut offset, mut kind) = (usize::MAX, 0u64, 1u8);
        let mut bind = Bind { name: "", ordinal: Ordinal::This, addend: 0, optional: false };
        let mut at = 0;
        while let Some(&op) = ops.get(at) {
            at += 1;
            let imm = op & 0xf;
            let (count, skip) = match op >> 4 {
                // The lazy stream ends every entry with this opcode.
                0 if stream == Stream::Lazy => continue,
                0 => break,
                1 => {
                    bind.ordinal = Ordinal::new(imm as i64)?;
                    continue;
                }
                2 => {
                    let value = i64::try_from(uleb(ops, &mut at)?).map_err(|_| Error::Range)?;
                    bind.ordinal = Ordinal::new(value)?;
                    continue;
                }
                3 => {
                    bind.ordinal = Ordinal::new(if imm == 0 { 0 } else { (imm | 0xf0) as i8 as i64 })?;
                    continue;
                }
                4 => {
                    bind.name = cstr(ops, at)?;
                    at += bind.name.len() + 1;
                    bind.optional = imm & 1 != 0;
                    continue;
                }
                5 => {
                    kind = imm;
                    continue;
                }
                6 => {
                    bind.addend = sleb(ops, &mut at)?;
                    continue;
                }
                7 => {
                    segment = imm as usize;
                    offset = uleb(ops, &mut at)?;
                    continue;
                }
                8 => {
                    offset = offset.wrapping_add(uleb(ops, &mut at)?);
                    continue;
                }
                9 => (1, 0),
                10 => (1, uleb(ops, &mut at)?),
                11 => (1, imm as u64 * 8),
                12 => (uleb(ops, &mut at)?, uleb(ops, &mut at)?),
                _ => return Err(Error::Unsupported("threaded binding")),
            };
            if kind != 1 {
                return Err(Error::Unsupported("bind kind"));
            }
            self.check_count(segment, count)?;
            for _ in 0..count {
                let at = self.slot(segment, offset)?;
                f(match stream {
                    Stream::Weak => {
                        Fixup::Coalesce { at, bind: Bind { ordinal: Ordinal::Weak, ..bind } }
                    }
                    _ => Fixup::Bind { at, bind, auth: None },
                })?;
                offset = offset.wrapping_add(8).wrapping_add(skip);
            }
        }
        Ok(())
    }

    fn chained_fixups(&self, table: &'a [u8], f: &mut dyn FnMut(Fixup<'a>) -> Result<()>) -> Result<()> {
        if le32(table, 0)? != 0 {
            return Err(Error::Unsupported("chained fixups version"));
        }
        let starts = le32(table, 4)? as usize;
        let imports = chained_imports(table)?;
        let base = self.header_address()?;
        let segments = le32(table, starts)? as usize;
        if segments > self.segments.len() {
            return Err(Error::Malformed("chained fixups segments"));
        }
        for index in 0..segments {
            let offset = le32(table, starts + 4 + index * 4)? as usize;
            if offset == 0 {
                continue;
            }
            let at = starts.checked_add(offset).ok_or(Error::Range)?;
            let page_size = le16(table, at + 4)? as u64;
            let format = le16(table, at + 6)?;
            let pages = le16(table, at + 20)? as usize;
            if page_size != PAGE && page_size != 4 * PAGE {
                return Err(Error::Malformed("chained fixups page size"));
            }
            for page in 0..pages {
                let start = le16(table, at + 22 + page * 2)?;
                if start == 0xffff {
                    continue;
                }
                if start & 0x8000 != 0 {
                    return Err(Error::Unsupported("several chains per page"));
                }
                let offset = page as u64 * page_size + start as u64;
                self.chain(index, offset, page_size, format, base, &imports, f)?;
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn chain(
        &self,
        segment: usize,
        mut offset: u64,
        page_size: u64,
        format: u16,
        base: u64,
        imports: &[Bind<'a>],
        f: &mut dyn FnMut(Fixup<'a>) -> Result<()>,
    ) -> Result<()> {
        let page = offset / page_size;
        let import = |index: u64, extra: i64| -> Result<Bind<'a>> {
            let mut bind = *imports.get(index as usize).ok_or(Error::Malformed("import index"))?;
            bind.addend = bind.addend.wrapping_add(extra);
            Ok(bind)
        };
        loop {
            let at = self.slot(segment, offset)?;
            let raw = le64(self.at_address(at, 8)?, 0)?;
            let next = match format {
                // Generic 64-bit pointers. Format 6 stores header offsets.
                2 | 6 => {
                    if raw >> 63 != 0 {
                        let bind = import(raw & 0xff_ffff, (raw >> 24 & 0xff) as i64)?;
                        f(Fixup::Bind { at, bind, auth: None })?;
                    } else {
                        let mut target = raw & 0xf_ffff_ffff;
                        if format == 6 {
                            target = target.checked_add(base).ok_or(Error::Range)?;
                        }
                        f(Fixup::Rebase { at, target, high: (raw >> 36) as u8, auth: None })?;
                    }
                    (raw >> 51 & 0xfff) * 4
                }
                // arm64e: address, header offset or 24-bit import form.
                1 | 9 | 12 => {
                    let signed = raw >> 63 != 0;
                    let auth = signed.then_some(PointerAuth {
                        diversity: (raw >> 32) as u16,
                        address_diversity: raw >> 48 & 1 != 0,
                        key: (raw >> 49 & 3) as u8,
                    });
                    if raw >> 62 & 1 != 0 {
                        let index = raw & if format == 12 { 0xff_ffff } else { 0xffff };
                        let extra = if signed { 0 } else { sign_extend(raw >> 32 & 0x7_ffff, 19) };
                        f(Fixup::Bind { at, bind: import(index, extra)?, auth })?;
                    } else {
                        let (mut target, high) = if signed {
                            (raw & 0xffff_ffff, 0)
                        } else {
                            (raw & 0x7ff_ffff_ffff, (raw >> 43) as u8)
                        };
                        if signed || format != 1 {
                            target = target.checked_add(base).ok_or(Error::Range)?;
                        }
                        f(Fixup::Rebase { at, target, high, auth })?;
                    }
                    (raw >> 51 & 0x7ff) * 8
                }
                _ => return Err(Error::Unsupported("chained pointer format")),
            };
            if next == 0 {
                return Ok(());
            }
            offset += next;
            if offset / page_size != page {
                return Err(Error::Malformed("chain leaves its page"));
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    Normal,
    Lazy,
    Weak,
}

fn chained_imports(table: &[u8]) -> Result<Vec<Bind<'_>>> {
    let imports = le32(table, 8)? as usize;
    let strings = le32(table, 12)? as usize;
    let count = le32(table, 16)? as usize;
    let format = le32(table, 20)?;
    if le32(table, 24)? != 0 {
        return Err(Error::Unsupported("compressed symbol names"));
    }
    let names = table.get(strings..).ok_or(Error::Truncated)?;
    let width = match format {
        1 => 4,
        2 => 8,
        3 => 16,
        _ => return Err(Error::Unsupported("chained import format")),
    };
    let raw = bytes(table, imports, count.checked_mul(width).ok_or(Error::Range)?)?;
    raw.chunks_exact(width)
        .map(|e| {
            let (ordinal, optional, name, addend) = if format == 3 {
                let v = le64(e, 0)?;
                (v as u16 as i16 as i64, v >> 16 & 1, v >> 32, le64(e, 8)? as i64)
            } else {
                let v = le32(e, 0)? as u64;
                let addend = if format == 2 { le32(e, 4)? as i32 as i64 } else { 0 };
                // Small negative numbers are special, the rest is unsigned.
                let ordinal = v & 0xff;
                let ordinal = if ordinal > 0xf0 { ordinal as i64 - 256 } else { ordinal as i64 };
                (ordinal, v >> 8 & 1, v >> 9, addend)
            };
            Ok(Bind {
                name: cstr(names, name as usize)?,
                ordinal: Ordinal::new(ordinal)?,
                addend,
                optional: optional != 0,
            })
        })
        .collect()
}
