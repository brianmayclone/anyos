//! Files that are already unpacked as a [`Volume`], for a program that somebody
//! took out of an archive. The caller lists them, so nothing here opens a file.
use crate::read::{Error, Result, Source};
use crate::tree::{parts, Tree};
use crate::volume::{Data, Extent, Kind, Volume};
use alloc::{boxed::Box, string::String, vec, vec::Vec};

pub struct Item {
    /// Below the folder, with slashes.
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    /// Whether it is a program.
    pub executable: bool,
    /// Where a link leads.
    pub target: String,
}

/// `source` holds the content of all files one after the other, in the order of the list.
pub fn open(items: &[Item], source: Box<dyn Source>) -> Result<Volume> {
    let (mut tree, mut disk) = (Tree::default(), 0u64);
    for item in items {
        let Some(index) = tree.put(&parts(&item.path)?, item.kind)? else { continue };
        let node = &mut tree.records[index].node;
        node.mode = if item.executable { 0o755 } else { 0o644 };
        match item.kind {
            Kind::Folder => {}
            Kind::Link => (node.size, node.data) = (item.target.len() as u64, Data::Bytes(item.target.as_bytes().to_vec())),
            Kind::File => {
                (node.size, node.data) = (item.size, Data::Extents(vec![Extent { at: 0, disk, len: item.size }]));
                disk = disk.checked_add(item.size).ok_or(Error::Truncated)?;
            }
        }
    }
    if disk > source.len() { Err(Error::Truncated) } else { Volume::build(String::new(), source, 0, tree.records) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(path: &str, kind: Kind, size: u64, target: &str) -> Item {
        Item { path: path.into(), kind, size, executable: path.ends_with("run"), target: target.into() }
    }
    #[test]
    fn files_lie_one_after_the_other() {
        let list = [item("A.app", Kind::Folder, 0, ""), item("A.app/run", Kind::File, 3, ""), item("A.app/empty", Kind::File, 0, ""),
            item("A.app/way", Kind::Link, 0, "run"), item("A.app/two", Kind::File, 2, "")];
        let v = open(&list, Box::new(b"onexy".to_vec())).unwrap();
        let text = |path| v.content(v.find(path).unwrap(), 100).unwrap();
        assert_eq!((text("A.app/run"), text("A.app/empty"), text("A.app/way"), text("A.app/two")), (b"one".to_vec(), vec![], b"run".to_vec(), b"xy".to_vec()));
        assert_eq!((v.nodes[v.find("A.app/run").unwrap()].mode, v.nodes[v.find("A.app/two").unwrap()].mode), (0o755, 0o644));
        assert!(open(&list, Box::new(b"one".to_vec())).is_err());
        assert!(open(&[item("../a", Kind::File, 1, "")], Box::new(b"x".to_vec())).is_err());
    }
}
