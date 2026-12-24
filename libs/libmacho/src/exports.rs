//! Export trie.
use crate::image::Image;
use crate::read::{bytes, cstr, uleb, until_nul, Error, Result};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportKind<'a> {
    /// Offset from the Mach-O header.
    Regular(u64),
    ThreadLocal(u64),
    Absolute(u64),
    /// Function at `resolver` returns the address to use.
    Resolver { stub: u64, resolver: u64 },
    Reexport { ordinal: u64, name: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Export<'a> {
    pub kind: ExportKind<'a>,
    pub weak: bool,
}

fn terminal<'a>(trie: &'a [u8], at: usize) -> Result<(Option<Export<'a>>, usize)> {
    let mut pos = at;
    let size = uleb(trie, &mut pos)? as usize;
    let children = pos.checked_add(size).ok_or(Error::Range)?;
    if size == 0 {
        return Ok((None, children));
    }
    let info = bytes(trie, pos, size)?;
    let mut p = 0;
    let flags = uleb(info, &mut p)?;
    let kind = if flags & 8 != 0 {
        let ordinal = uleb(info, &mut p)?;
        ExportKind::Reexport { ordinal, name: cstr(info, p)? }
    } else {
        let value = uleb(info, &mut p)?;
        match flags & 3 {
            0 if flags & 0x10 != 0 => {
                ExportKind::Resolver { stub: value, resolver: uleb(info, &mut p)? }
            }
            0 => ExportKind::Regular(value),
            1 => ExportKind::ThreadLocal(value),
            2 => ExportKind::Absolute(value),
            _ => return Err(Error::Malformed("export kind")),
        }
    };
    Ok((Some(Export { kind, weak: flags & 4 != 0 }), children))
}

impl<'a> Image<'a> {
    fn trie(&self) -> Result<&'a [u8]> {
        self.exports.map_or(Ok(&[][..]), |t| t.of(self.data))
    }

    /// Looks up one exported name.
    pub fn export(&self, name: &str) -> Result<Option<Export<'a>>> {
        let trie = self.trie()?;
        if trie.is_empty() {
            return Ok(None);
        }
        let (mut node, mut rest) = (0usize, name.as_bytes());
        // Each step consumes at least one byte or ends the search, except for
        // edges without text. Newer linkers write them, also in front of the
        // rest of longer names. They are tried after the others, and their
        // number is limited here.
        let mut later: Vec<(usize, &[u8])> = Vec::new();
        let mut empty = 0;
        loop {
            let (export, mut at) = terminal(trie, node)?;
            if rest.is_empty() && export.is_some() {
                return Ok(export);
            }
            let count = *trie.get(at).ok_or(Error::Truncated)?;
            at += 1;
            let mut found = None;
            for _ in 0..count {
                let edge = until_nul(trie, at)?;
                at += edge.len() + 1;
                let next = uleb(trie, &mut at)? as usize;
                if edge.is_empty() {
                    empty += 1;
                    if empty > 64 {
                        return Err(Error::Malformed("export trie loops"));
                    }
                    later.push((next, rest));
                } else if found.is_none() && rest.starts_with(edge) {
                    found = Some((next, &rest[edge.len()..]));
                }
            }
            match found.or_else(|| later.pop()) {
                Some(step) => (node, rest) = step,
                None => return Ok(None),
            }
        }
    }

    /// Visits every export in trie order.
    pub fn for_each_export(&self, mut f: impl FnMut(&str, Export<'a>)) -> Result<()> {
        let trie = self.trie()?;
        if trie.is_empty() {
            return Ok(());
        }
        let mut stack: Vec<(usize, String)> = alloc::vec![(0, String::new())];
        // A valid trie visits each node once, so its size bounds the walk.
        let mut budget = trie.len();
        while let Some((node, prefix)) = stack.pop() {
            budget = budget.checked_sub(1).ok_or(Error::Malformed("export trie loops"))?;
            let (export, mut at) = terminal(trie, node)?;
            if let Some(export) = export {
                f(&prefix, export);
            }
            let count = *trie.get(at).ok_or(Error::Truncated)?;
            at += 1;
            for _ in 0..count {
                let edge = cstr(trie, at)?;
                at += edge.len() + 1;
                let next = uleb(trie, &mut at)? as usize;
                if prefix.len() + edge.len() > 65536 {
                    return Err(Error::Malformed("export name too long"));
                }
                let mut name = prefix.clone();
                name.push_str(edge);
                stack.push((next, name));
            }
        }
        Ok(())
    }
}
