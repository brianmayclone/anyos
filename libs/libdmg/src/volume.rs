//! Files of an image, independent of its file system.
use crate::decmpfs::Packed;
use crate::read::{Error, Result, Source};
use alloc::{boxed::Box, collections::BTreeMap, string::String, vec, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    /// The content is the target path.
    Link,
}

/// A piece of a file: position in the file, position on the disk, length.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Extent {
    pub at: u64,
    pub disk: u64,
    pub len: u64,
}

pub(crate) enum Data {
    None,
    Extents(Vec<Extent>),
    Bytes(Vec<u8>),
    Packed(Packed),
}

pub struct Node {
    pub name: String,
    pub kind: Kind,
    /// Permission bits.
    pub mode: u16,
    /// Seconds since 1970.
    pub modified: i64,
    pub size: u64,
    pub parent: usize,
    pub children: Vec<usize>,
    /// Code signatures that are kept beside the content, by attribute name.
    pub signature: Vec<(String, Vec<u8>)>,
    pub(crate) data: Data,
}

pub struct Volume {
    pub name: String,
    /// The first node is the root folder.
    pub nodes: Vec<Node>,
    source: Box<dyn Source>,
}

pub(crate) struct Record {
    pub parent: u64,
    pub id: u64,
    pub node: Node,
}

/// Limits the memory a hostile image can claim.
pub(crate) const MAX_RECORDS: usize = 4 << 20;
const DEPTH: usize = 128;

pub(crate) fn node(name: String, kind: Kind) -> Node {
    Node { name, kind, mode: 0o755, modified: 0, size: 0, parent: 0, children: Vec::new(), signature: Vec::new(), data: Data::None }
}

/// Prefix of the attributes with signatures, and their limits per file.
pub(crate) const SIGNATURE: &str = "com.apple.cs.";
pub(crate) const SIGNATURE_PARTS: usize = 16;
pub(crate) const SIGNATURE_SIZE: u64 = 1 << 20;

impl Volume {
    /// Builds the tree below `root`. Unreachable records are dropped, so
    /// loops in the image cannot occur in the result.
    pub(crate) fn build(name: String, source: Box<dyn Source>, root: u64, records: Vec<Record>) -> Result<Volume> {
        let mut folders: BTreeMap<u64, Vec<Record>> = BTreeMap::new();
        for r in records {
            folders.entry(r.parent).or_default().push(r);
        }
        let mut nodes = vec![node(String::new(), Kind::Folder)];
        let mut open = vec![(root, 0, 0)];
        while let Some((id, index, depth)) = open.pop() {
            // Taking the list also ends loops: every folder is visited once.
            for r in folders.remove(&id).unwrap_or_default() {
                let mut child = r.node;
                // A slash inside a name is shown as a colon, as on macOS.
                child.name = child.name.replace('/', ":");
                if matches!(child.name.as_str(), "" | "." | "..") || child.name.contains('\0') {
                    return Err(Error::Damaged("file name"));
                }
                child.parent = index;
                let n = nodes.len();
                if child.kind == Kind::Folder {
                    if depth == DEPTH {
                        return Err(Error::Damaged("folders nested too deeply"));
                    }
                    open.push((r.id, n, depth + 1));
                }
                nodes[index].children.push(n);
                nodes.push(child);
            }
        }
        Ok(Volume { name, nodes, source })
    }

    pub fn path(&self, mut index: usize) -> String {
        let mut parts = Vec::new();
        while index != 0 {
            parts.push(self.nodes[index].name.as_str());
            index = self.nodes[index].parent;
        }
        parts.reverse();
        parts.join("/")
    }

    pub fn child(&self, folder: usize, name: &str) -> Option<usize> {
        self.nodes[folder].children.iter().copied().find(|&c| self.nodes[c].name == name)
    }

    /// Looks up a path without following links.
    pub fn find(&self, path: &str) -> Option<usize> {
        path.split('/').filter(|p| !p.is_empty()).try_fold(0, |at, part| self.child(at, part))
    }

    pub fn read(&self, index: usize, at: u64, buf: &mut [u8]) -> Result<()> {
        let node = &self.nodes[index];
        if at.checked_add(buf.len() as u64).is_none_or(|end| end > node.size) {
            return Err(Error::Truncated);
        }
        match &node.data {
            Data::None => {
                buf.fill(0);
                Ok(())
            }
            Data::Extents(e) => read_extents(&*self.source, e, at, buf),
            Data::Bytes(b) => b.read_at(at, buf),
            Data::Packed(p) => p.read_at(&*self.source, node.size, at, buf),
        }
    }

    /// The whole content of a small file.
    pub fn content(&self, index: usize, limit: u64) -> Result<Vec<u8>> {
        let size = self.nodes[index].size;
        if size > limit {
            return Err(Error::Unsupported("file is too large"));
        }
        let mut data = vec![0; size as usize];
        self.read(index, 0, &mut data)?;
        Ok(data)
    }
}

/// `extents` are sorted. Holes read as zeros.
pub(crate) fn read_extents(source: &dyn Source, extents: &[Extent], mut at: u64, mut buf: &mut [u8]) -> Result<()> {
    let mut i = extents.partition_point(|e| e.at + e.len <= at);
    while !buf.is_empty() {
        let (inside, n) = match extents.get(i) {
            Some(e) if e.at <= at => (Some(e.disk + (at - e.at)), e.at + e.len - at),
            Some(e) => (None, e.at - at),
            None => (None, u64::MAX),
        };
        let n = n.min(buf.len() as u64) as usize;
        let (part, rest) = buf.split_at_mut(n);
        match inside {
            Some(disk) => {
                source.read_at(disk, part)?;
                i += 1;
            }
            None => part.fill(0),
        }
        at += n as u64;
        buf = rest;
    }
    Ok(())
}

/// Builds extents from block runs, dropping what lies behind `size`.
pub(crate) fn extents(
    runs: impl Iterator<Item = (u64, u64, u64)>,
    block: u64,
    size: u64,
) -> Result<Vec<Extent>> {
    const BAD: Error = Error::Damaged("file position");
    let mut list: Vec<Extent> = Vec::new();
    for (at, disk, blocks) in runs {
        let scale = |n: u64| n.checked_mul(block).filter(|&n| n < 1 << 60).ok_or(BAD);
        let e = Extent { at, disk: scale(disk)?, len: scale(blocks)? };
        if at >= 1 << 60 || list.last().is_some_and(|l| l.at + l.len > at) {
            return Err(BAD);
        }
        if at < size && e.len != 0 {
            list.push(e);
        }
    }
    Ok(list)
}
