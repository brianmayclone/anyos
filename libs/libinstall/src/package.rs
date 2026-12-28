use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::{format, fs};

use crate::transaction::{has_pending_upgrade, UpgradeTransaction};
use crate::util::{ensure_dir, ensure_parent_dirs, join_root};

/// The files that a package brought
pub struct PackageInstallResult {
    pub files: Vec<String>,
}

const UNPACKED: &str = "/.anyos-package";

/// A name that stays in its folder, for files that are named by an index.
pub fn plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() < 200
        && !name.bytes().any(|c| c < 32 || c == 127 || b"/\\:*?\"<>|".contains(&c))
}

struct Entry {
    index: u32,
    path: String,
    folder: bool,
}

/// What the archive wants to put where. Nothing has been written yet.
fn plan(reader: &libzip_client::TarReader) -> Result<Vec<Entry>, &'static str> {
    let names: Vec<String> = (0..reader.entry_count()).map(|i| reader.entry_name(i)).collect();
    let folder = names
        .iter()
        .find_map(|name| name.strip_suffix("/pkg.json").filter(|folder| plain_name(folder)))
        .ok_or("no pkg.json")?;
    let mut entries: Vec<Entry> = Vec::new();
    for (index, name) in (0u32..).zip(&names) {
        let folder_entry = reader.entry_is_dir(index);
        // Links and extended headers have no place in a package.
        if name.is_empty() || !matches!(reader.entry_typeflag(index) as u8, 0 | b'0' | b'5') {
            return Err("an entry of an unknown kind");
        }
        let Some(path) = name.strip_prefix(folder).and_then(|rest| rest.strip_prefix("/files/")) else {
            continue;
        };
        let path = path.strip_suffix('/').unwrap_or(path);
        if path.is_empty() {
            continue;
        }
        // The system cuts off paths above 255 bytes.
        if path.len() > 200 || !path.split('/').all(plain_name) {
            return Err("an invalid path");
        }
        if entries.iter().any(|e| !(e.folder && folder_entry) && e.path.eq_ignore_ascii_case(path)) {
            return Err("the same path twice");
        }
        entries.push(Entry { index, path: String::from(path), folder: folder_entry });
    }
    Ok(entries)
}

/// Installs all files of a package or none. Everything is unpacked beside the
/// system first. Init undoes an exchange that was interrupted.
pub fn install_package_archive(archive_path: &str, root: &str) -> Result<PackageInstallResult, String> {
    if has_pending_upgrade(root) {
        return Err(String::from("an update was interrupted, restart anyOS first"));
    }
    let reader = libzip_client::TarReader::open(archive_path)
        .ok_or_else(|| format!("could not open archive {}", archive_path))?;
    let entries = plan(&reader).map_err(|why| format!("archive {} is refused: {}", archive_path, why))?;
    let unpacked = join_root(root, UNPACKED);
    let _ = fs::remove_tree(&unpacked);
    ensure_dir(&unpacked);
    let result = unpack(&reader, &entries, &unpacked).and_then(|()| exchange(&entries, &unpacked, root));
    let _ = fs::remove_tree(&unpacked);
    result.map(|files| PackageInstallResult { files })
}

fn unpack(reader: &libzip_client::TarReader, entries: &[Entry], unpacked: &str) -> Result<(), String> {
    for entry in entries {
        let path = format!("{}/{}", unpacked, entry.path);
        if entry.folder {
            ensure_dir(&path);
            continue;
        }
        ensure_parent_dirs(&path);
        if !reader.extract_to_file(entry.index, &path) {
            return Err(format!("failed to extract {}", entry.path));
        }
    }
    Ok(())
}

fn exchange(entries: &[Entry], unpacked: &str, root: &str) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    let mut change = UpgradeTransaction::new(root);
    change.begin()?;
    let result = (|| {
        for entry in entries {
            let target = join_root(root, &format!("/{}", entry.path));
            if entry.folder {
                ensure_dir(&target);
                continue;
            }
            ensure_parent_dirs(&target);
            change.replace_file_from_path(&format!("{}/{}", unpacked, entry.path), &target)?;
            files.push(target);
        }
        change.commit()
    })();
    if result.is_err() {
        change.rollback();
    }
    change.finish();
    result.map(|()| files)
}
