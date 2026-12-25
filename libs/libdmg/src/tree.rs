//! The list of files of an archive, which names whole paths.
use crate::read::{Error, Result};
use crate::volume::{node, Kind, Node, Record, MAX_RECORDS};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

const BAD: Error = Error::Damaged("file names");

#[derive(Default)]
pub(crate) struct Tree {
    pub records: Vec<Record>,
    /// Number of the record plus one, by path. The top folder has the number 0.
    known: BTreeMap<String, u64>,
}

/// Parts of a path without empty ones and dots.
pub(crate) fn parts(path: &str) -> Result<Vec<&str>> {
    let list: Vec<&str> = path.split('/').filter(|p| !matches!(*p, "" | ".")).collect();
    if list.contains(&"..") || list.len() > 128 { Err(BAD) } else { Ok(list) }
}

impl Tree {
    /// Adds an entry, and the folders above that no part of the package has named.
    pub fn put(&mut self, path: &[&str], kind: Kind) -> Result<Option<usize>> {
        let (mut parent, mut name) = (0, String::new());
        for (depth, part) in path.iter().enumerate() {
            if depth != 0 {
                name.push('/');
            }
            name.push_str(part);
            let last = depth + 1 == path.len();
            let kind = if last { kind } else { Kind::Folder };
            if let Some(&id) = self.known.get(&name) {
                let old = &mut self.records[id as usize - 1].node;
                if last && kind != Kind::Folder && old.kind != Kind::Folder {
                    // A later part replaces the file of an earlier one.
                    *old = node((*part).into(), kind);
                } else if old.kind != kind {
                    return Err(Error::Damaged("a file in place of a folder"));
                }
                parent = id;
                continue;
            }
            if self.records.len() >= MAX_RECORDS {
                return Err(Error::Damaged("too many files"));
            }
            self.records.push(Record { parent, id: self.records.len() as u64 + 1, node: node((*part).into(), kind) });
            parent = self.records.len() as u64;
            self.known.insert(name.clone(), parent);
        }
        Ok((parent as usize).checked_sub(1))
    }

    pub fn find(&self, path: &[&str]) -> Option<&Node> {
        self.known.get(&path.join("/")).map(|&id| &self.records[id as usize - 1].node)
    }
}
