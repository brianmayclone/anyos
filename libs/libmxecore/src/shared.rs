//! Files of a package that all its programs and users share. macOS keeps them
//! in `/Library/Application Support/MAKER`. Everything else below `/Library`
//! starts services or changes the system, so it is not taken.
use super::{allowed_name, below, walk};
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libdmg::{Error, Kind, Result, Volume};

/// The place of these files, in the package and in anyOS.
pub const FOLDER: &str = "Library/Application Support";

pub struct Shared {
    pub node: usize,
    /// Relative to `FOLDER`.
    pub path: String,
    pub folder: bool,
    /// The package lets every user change it.
    pub open: bool,
    /// It can be started. Then nobody but the owner may change it.
    pub program: bool,
    pub size: u64,
}

/// Whether a file holds code for macOS. Libraries often lack the right to be started.
fn code(volume: &Volume, node: usize) -> bool {
    let mut magic = [0u8; 4];
    volume.nodes[node].size >= 4 && volume.read(node, 0, &mut magic).is_ok()
        && matches!(u32::from_be_bytes(magic), 0xcafe_babe | 0xcafe_babf | 0xcffa_edfe | 0xcefa_edfe)
}

/// Folders come before their contents. Links are left out.
pub fn files(volume: &Volume) -> Result<Vec<Shared>> {
    let mut list = Vec::new();
    let mut seen = BTreeSet::new();
    let Some(top) = below(volume, 0, FOLDER) else { return Ok(list) };
    walk(volume, top, &mut |n, path| {
        let node = &volume.nodes[n];
        // Files need the folder of a maker.
        if node.kind == Kind::Link || (node.kind == Kind::File && !path.contains('/')) {
            return Ok(());
        }
        if path.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err(Error::Damaged("path"));
        }
        allowed_name(path, FOLDER.len() + 2)?;
        if !seen.insert(path.to_lowercase()) {
            return Err(Error::Unsupported("file names that differ only in case"));
        }
        let folder = node.kind == Kind::Folder;
        list.push(Shared { node: n, path: path.into(), folder, open: node.mode & 0o002 != 0, program: !folder && (node.mode & 0o111 != 0 || code(volume, n)), size: if folder { 0 } else { node.size } });
        Ok(())
    })?;
    Ok(list)
}
