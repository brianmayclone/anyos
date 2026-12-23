//! Files the file system stores compressed (`com.apple.decmpfs`).
use crate::codec::{self, lzfse};
use crate::read::{be32, bytes, le32, le64, Error, Result, Source};
use crate::volume::{read_extents, Data, Extent};
use alloc::{vec, vec::Vec};
use core::cell::RefCell;

const BLOCK: u64 = 64 << 10;
const BAD: Error = Error::Damaged("compressed file");

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Zlib,
    Lzvn,
    Lzfse,
}

pub(crate) struct Packed {
    method: Method,
    fork: Vec<Extent>,
    fork_size: u64,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// Position and size of each block in the fork.
    table: Option<Vec<(u64, u64)>>,
    block: Option<(usize, Vec<u8>)>,
}

/// Interprets the attribute. `fork` is the resource fork and its size.
/// Returns the content and its real size.
pub(crate) fn open(attribute: &[u8], fork: Option<(Vec<Extent>, u64)>) -> Result<(Data, u64)> {
    if bytes(attribute, 0, 4)? != b"fpmc" {
        return Err(BAD);
    }
    let (kind, size) = (le32(attribute, 4)?, le64(attribute, 8)?);
    let inline = &attribute[16..];
    let method = match kind {
        1 => {
            let data = bytes(inline, 0, usize::try_from(size).map_err(|_| BAD)?)?;
            return Ok((Data::Bytes(data.to_vec()), size));
        }
        3 | 4 => Method::Zlib,
        7 | 8 => Method::Lzvn,
        11 | 12 => Method::Lzfse,
        _ => return Err(Error::Unsupported("compression of a file in this image")),
    };
    if matches!(kind, 3 | 7 | 11) {
        if size > BLOCK {
            return Err(BAD);
        }
        return Ok((Data::Bytes(unpack(method, inline, size as usize)?), size));
    }
    let (fork, fork_size) = fork.ok_or(BAD)?;
    Ok((Data::Packed(Packed { method, fork, fork_size, state: RefCell::default() }), size))
}

fn unpack(method: Method, data: &[u8], size: usize) -> Result<Vec<u8>> {
    let first = data.first().copied().unwrap_or(0);
    let plain = match method {
        Method::Zlib => first & 15 == 15,
        Method::Lzvn => first == 6,
        Method::Lzfse => first == 0xff,
    };
    let out = match method {
        _ if size == 0 => Vec::new(),
        _ if plain => data[1..].to_vec(),
        Method::Zlib => codec::zlib(data, size)?,
        Method::Lzvn => lzfse::lzvn(data, size)?,
        Method::Lzfse => lzfse::decode(data, size)?,
    };
    if out.len() != size { Err(BAD) } else { Ok(out) }
}

impl Packed {
    fn load(&self, source: &dyn Source, at: u64, len: u64) -> Result<Vec<u8>> {
        if at.checked_add(len).is_none_or(|end| end > self.fork_size) || len > 64 << 20 {
            return Err(BAD);
        }
        let mut data = vec![0; len as usize];
        read_extents(source, &self.fork, at, &mut data)?;
        Ok(data)
    }

    fn table(&self, source: &dyn Source, blocks: u64) -> Result<Vec<(u64, u64)>> {
        if self.method == Method::Zlib {
            let base = be32(&self.load(source, 0, 4)?, 0)? as u64 + 4;
            if le32(&self.load(source, base, 4)?, 0)? as u64 != blocks {
                return Err(BAD);
            }
            let t = self.load(source, base + 4, blocks * 8)?;
            t.chunks_exact(8).map(|e| Ok((base + le32(e, 0)? as u64, le32(e, 4)? as u64))).collect()
        } else {
            let t = self.load(source, 0, (blocks + 1) * 4)?;
            (0..blocks as usize)
                .map(|i| {
                    let (from, to) = (le32(&t, i * 4)? as u64, le32(&t, i * 4 + 4)? as u64);
                    Ok((from, to.checked_sub(from).ok_or(BAD)?))
                })
                .collect()
        }
    }

    pub fn read_at(&self, source: &dyn Source, size: u64, mut at: u64, mut buf: &mut [u8]) -> Result<()> {
        let mut state = self.state.borrow_mut();
        if state.table.is_none() {
            state.table = Some(self.table(source, size.div_ceil(BLOCK))?);
        }
        while !buf.is_empty() {
            let index = (at / BLOCK) as usize;
            if state.block.as_ref().is_none_or(|(n, _)| *n != index) {
                let (from, len) = *state.table.as_ref().and_then(|t| t.get(index)).ok_or(BAD)?;
                let want = (size - index as u64 * BLOCK).min(BLOCK) as usize;
                state.block = Some((index, unpack(self.method, &self.load(source, from, len)?, want)?));
            }
            let Some((_, data)) = &state.block else { return Err(BAD) };
            let from = (at % BLOCK) as usize;
            let n = (data.len() - from).min(buf.len());
            let (part, rest) = buf.split_at_mut(n);
            part.copy_from_slice(&data[from..from + n]);
            at += n as u64;
            buf = rest;
        }
        Ok(())
    }
}
