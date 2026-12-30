// SPDX-License-Identifier: MIT
//! Recover a product code only from a WXE package cache and its receipt.
//! The MSI worker rechecks the ProductCode inside the package on removal.
use super::discover::{directory, read, size, DRIVE};
use alloc::{format, string::String};
use anyos_std::fs;
use libtls::crypto::sha256::Sha256;

const BASE: &str = "Program Files (x86)";
const ERROR: &str = "Cannot inspect Windows Installer cache";
const AMBIGUOUS: &str = "Ambiguous Windows Installer cache";
// worker::cached bounds the selected features, directories and Registry rows.
const MAX_RECEIPT: usize = 32 + 512 * 129 + 16384 + 65536 + 2 + "!ClassViews=2".len();

pub(super) fn code(sha256: &str) -> Result<Option<String>, &'static str> {
    scan(&format!("{DRIVE}/{BASE}"), sha256)
}

// Match the MSI worker's single, safe installation directory component.
fn product_folder(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 54
        && !name.starts_with(' ')
        && !name.ends_with(['.', ' '])
        && !name
            .get(..4)
            .is_some_and(|s| s.eq_ignore_ascii_case(".wxe"))
        && name
            .bytes()
            .all(|c| (32..127).contains(&c) && !b"<>:\"/\\|?*[]".contains(&c))
        && !matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL")
        && !(stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
}

fn guid(file: &str) -> Option<&str> {
    let id = file.strip_prefix("wxe-")?.strip_suffix(".msi")?;
    (id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        }))
    .then_some(id)
}

// staged::receipt stores the raw digest for an empty selection. Otherwise
// the first 32 bytes bind both the digest and the exact UTF-8 selection.
fn receipt(dir: &str, digest: &[u8; 32]) -> bool {
    let Some(bytes) = read(&format!("{dir}/.wxe-msi"), MAX_RECEIPT) else {
        return false;
    };
    if bytes.len() <= 32 {
        return bytes.as_slice() == digest;
    }
    let (stored, selection) = bytes.split_at(32);
    if core::str::from_utf8(selection).is_err() {
        return false;
    }
    let mut hash = Sha256::new();
    hash.update(digest);
    hash.update(selection);
    stored == hash.finalize()
}

fn scan(base: &str, sha256: &str) -> Result<Option<String>, &'static str> {
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid MSI checksum");
    }
    let mut digest = [0; 32];
    for (i, b) in digest.iter_mut().enumerate() {
        *b = u8::from_str_radix(&sha256[2 * i..2 * i + 2], 16)
            .map_err(|_| "Invalid MSI checksum")?;
    }
    // lstat on a leaf alone would still follow links above it.
    if !base.starts_with('/')
        || base
            .match_indices('/')
            .skip(1)
            .any(|(i, _)| !directory(&base[..i]))
        || !directory(base)
    {
        return Ok(None);
    }
    let mut found = None;
    for entry in fs::read_dir(base).map_err(|_| ERROR)? {
        if entry.file_type != 1 || !product_folder(&entry.name) {
            continue;
        }
        let dir = format!("{base}/{}", entry.name);
        if !directory(&dir) || !receipt(&dir, &digest) {
            continue;
        }
        for file in fs::read_dir(&dir).map_err(|_| ERROR)? {
            let Some(id) = guid(&file.name) else { continue };
            let path = format!("{dir}/{}", file.name);
            let Some(len) = size(&path) else { continue };
            if !crate::download::verified(&path, sha256, len) {
                continue;
            }
            if found.is_some() {
                return Err(AMBIGUOUS);
            }
            found = Some((
                file.name.clone(),
                format!("{{{}}}", id.to_ascii_uppercase()),
            ));
        }
    }
    let Some((file, code)) = found else {
        return Ok(None);
    };
    // cached() refuses duplicate product codes even if the second copy has
    // different bytes or a stale receipt.
    let mut copies = 0;
    for entry in fs::read_dir(base).map_err(|_| ERROR)? {
        if entry.file_type == 1 && product_folder(&entry.name) {
            let dir = format!("{base}/{}", entry.name);
            let mut stat = [0; 7];
            if directory(&dir)
                && fs::lstat(&format!("{dir}/{file}"), &mut stat) == 0
                && stat[0] == 0
                && stat[2] & 1 == 0
            {
                copies += 1;
            }
        }
    }
    if copies != 1 {
        return Err(AMBIGUOUS);
    }
    Ok(Some(code))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use std::fs;

    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const FILE: &str = "wxe-3bdb6920-8a74-46c9-bde8-ab876113adb1.msi";

    #[test]
    fn exact_cache_and_receipt() {
        let root = std::env::temp_dir().join(format!("msstore-msi-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let base = root.join(BASE);
        let folder = base.join("Demo");
        fs::create_dir_all(&folder).unwrap();
        let locate = || scan(base.to_str().unwrap(), HASH);
        let package = folder.join(FILE);
        let proof = folder.join(".wxe-msi");
        let mut sha = Sha256::new();
        sha.update(b"abc");
        let digest = sha.finalize();
        let expected = Some(String::from("{3BDB6920-8A74-46C9-BDE8-AB876113ADB1}"));
        fs::write(&package, b"abc").unwrap();
        assert_eq!(locate(), Ok(None));
        fs::write(&proof, digest).unwrap();
        assert_eq!(locate().unwrap(), expected);
        for bad in [b"ab".as_slice(), b"abd", b"abcd"] {
            fs::write(&package, bad).unwrap();
            assert_eq!(locate(), Ok(None));
        }
        fs::write(&package, b"abc").unwrap();
        let mut bytes = digest.to_vec();
        bytes.extend_from_slice(b"Main;;!ClassViews=2");
        fs::write(&proof, &bytes).unwrap();
        assert_eq!(locate(), Ok(None));
        let mut sha = Sha256::new();
        sha.update(&bytes);
        bytes[..32].copy_from_slice(&sha.finalize());
        fs::write(&proof, &bytes).unwrap();
        assert_eq!(locate().unwrap(), expected);
        let other = base.join("Other");
        fs::create_dir(&other).unwrap();
        for stale in [b"xyz".as_slice(), b""] {
            fs::write(other.join(FILE), stale).unwrap();
            assert_eq!(locate(), Err(AMBIGUOUS));
        }
        fs::remove_file(other.join(FILE)).unwrap();
        fs::write(other.join(FILE.replace("adb1", "adb2")), b"abc").unwrap();
        fs::write(other.join(".wxe-msi"), digest).unwrap();
        assert_eq!(locate(), Err(AMBIGUOUS));
        fs::remove_dir_all(other).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            for leaf in [&package, &proof, &folder, &base] {
                let saved = root.join("saved");
                fs::rename(leaf, &saved).unwrap();
                symlink(&saved, leaf).unwrap();
                assert_eq!(locate(), Ok(None));
                fs::remove_file(leaf).unwrap();
                fs::rename(&saved, leaf).unwrap();
            }
        }
        fs::remove_dir_all(root).unwrap();
    }
}
