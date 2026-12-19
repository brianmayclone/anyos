//! Single request, caller-owned pipes. The caller supplies MSI bytes or a product
//! code, never a native path, executable, command line or installation directory.
use super::transaction::{check, read, transaction, RECEIPT};
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::fs;

const MAX_PACKAGE: usize = super::compound::MAX_INPUT;
const INVALID: u32 = 87;
const FAILED: u32 = 1603;
const UNKNOWN: u32 = 1605;
const BAD_PACKAGE: u32 = 1620;

fn receive(mut dst: &mut [u8]) -> Result<(), u32> {
    while !dst.is_empty() {
        let n = fs::read(0, dst) as usize;
        if n == 0 || n > dst.len() {
            return Err(INVALID);
        }
        dst = &mut dst[n..];
    }
    Ok(())
}

fn cache_name(code: &str) -> String {
    format!("wxe-{}.msi", code[1..37].to_ascii_lowercase())
}

fn cached(base: &str, code: &str) -> Result<Option<(String, Vec<u8>)>, u32> {
    let cache = cache_name(code);
    let mut found = None;
    for entry in fs::read_dir(base).map_err(|_| FAILED)? {
        if entry.file_type != 1 || entry.is_symlink || !super::safe(&entry.name) {
            continue;
        }
        let dir = format!("{base}/{}", entry.name);
        let path = format!("{dir}/{cache}");
        if check(&dir, 1).is_none() || check(&path, 0).is_none() {
            continue;
        }
        if found.is_some() {
            return Err(FAILED);
        }
        let data = read(&path, MAX_PACKAGE).ok_or(FAILED)?;
        let receipt = read(&format!("{dir}/{RECEIPT}"), 32).ok_or(FAILED)?;
        if receipt.as_slice() != libtls::crypto::sha256::sha256(&data) {
            return Err(FAILED);
        }
        found = Some((entry.name, data));
    }
    Ok(found)
}

fn request(response: &mut [u8; 256]) -> Result<(), u32> {
    let mut header = [0; 8];
    receive(&mut header)?;
    let op = u16::from_le_bytes(header[..2].try_into().unwrap());
    let units = u16::from_le_bytes(header[2..4].try_into().unwrap()) as usize;
    if units > 8192 || (op == 3 && units != 0) {
        return Err(INVALID);
    }
    let size = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
    if !matches!((op, size), (1, 512..=MAX_PACKAGE) | (2 | 3, 38)) {
        return Err(INVALID);
    }
    let mut bytes = vec![0; size];
    receive(&mut bytes)?;
    let mut raw = vec![0; units * 2];
    receive(&mut raw)?;
    let line = String::from_utf16(
        &raw.chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>(),
    )
    .map_err(|_| 1639u32)?;
    let options = super::options::Options::parse(&line)?;
    options.validate_install(op == 2)?;
    let drive = crate::config::WxeConfig::defaults().drive_c;
    let base = format!("{drive}/Program Files (x86)");
    if check(&drive, 1).is_none() || check(&base, 1).is_none() {
        return Err(FAILED);
    }
    let existing = if op != 1 {
        let code = core::str::from_utf8(&bytes).map_err(|_| INVALID)?;
        if !super::product_code(code) {
            return Err(INVALID);
        }
        let (dir, data) = cached(&base, code)?.ok_or(UNKNOWN)?;
        let existing = (dir, code.to_ascii_uppercase());
        bytes = data;
        Some(existing)
    } else {
        None
    };
    let db = super::compound::decode(&bytes).ok_or(BAD_PACKAGE)?;
    if op == 1 && !options.values.is_empty() {
        let selection = super::sequence::with_options(&db, &options).ok_or(BAD_PACKAGE)?;
        if let Some(add) = options.get("ADDLOCAL") {
            if !add.eq_ignore_ascii_case("ALL")
                && add
                    .split(',')
                    .any(|name| !selection.features.iter().any(|(id, _)| *id == name))
            {
                return Err(1606);
            }
        }
        // The transactional file plan currently represents one complete
        // feature only. Never silently install an excluded component.
        if selection
            .features
            .iter()
            .any(|(_, selected)| *selected != Some(true))
            || selection
                .components
                .iter()
                .any(|(_, selected)| *selected != Some(true))
        {
            return Err(50);
        }
    }
    let mut package = super::plan(&db).ok_or(BAD_PACKAGE)?;
    drop(db);
    if let Some((dir, code)) = existing {
        if !package.code.eq_ignore_ascii_case(&code) || dir != package.directory {
            return Err(FAILED);
        }
    } else if cached(&base, &package.code)?.is_some() {
        return Err(1638);
    }
    if op == 3 {
        let path = format!(
            "C:\\Program Files (x86)\\{}\\{}",
            package.directory,
            cache_name(&package.code)
        );
        response[..path.len()].copy_from_slice(path.as_bytes());
        return Ok(());
    }
    let dir = format!("{base}/{}", package.directory);
    package.files.push((
        RECEIPT.into(),
        libtls::crypto::sha256::sha256(&bytes).to_vec(),
    ));
    // Keep the source in the same transaction. Removal verifies every file,
    // the product code, cache, installation directory and receipt before unlink.
    package.files.push((cache_name(&package.code), bytes));
    transaction(&dir, &package.files, op == 2, |_| true).map_err(|_| FAILED)
}

pub(crate) fn run() {
    let mut response = [0; 256];
    let status = request(&mut response).err().unwrap_or(0);
    if fs::write(1, &status.to_le_bytes()) == 4 && status == 0 && response[0] != 0 {
        fs::write(1, &response);
    }
}
