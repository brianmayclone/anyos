//! WXE licensing worker. A context is a private pair of inherited pipes.
//! An installed document and a positive entitlement are separate operations.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::xml::{Document, Element};
use anyos_std::{fs, process};

const HELLO: u32 = 0x534c4301;
const CLOSE: u32 = 1;
const STATUS: u32 = 2;
const INSTALL: u32 = 3;
const REMOVE: u32 = 4;
const LIST: u32 = 5;
const INFO: u32 = 6;
const PERSIST: u32 = 7;
const PKEY_PROVIDER: u32 = 8;
const POLICY: u32 = 9;
const SERVICE_INFO: u32 = 10;
const INVALID: u32 = 0x80070057;
const NO_PRODUCT: u32 = 0xc004f012;
const NOT_INSTALLED: u32 = 0xc004f011;
const INVALID_LICENSE: u32 = 0xc004f01f;
const ADMIN_REQUIRED: u32 = 0xc004f025;

fn receive(mut bytes: &mut [u8]) -> bool {
    while !bytes.is_empty() {
        let n = fs::read(0, bytes) as usize;
        if n == 0 || n > bytes.len() {
            return false;
        }
        bytes = &mut bytes[n..];
    }
    true
}

fn reply(code: u32) -> bool {
    fs::write(1, &code.to_le_bytes()) == 4
}

const STORE_ERROR: u32 = 0x8007001d;
const REL: &str = "urn:mpeg:mpeg21:2003:01-REL-R-NS";

fn local(node: &Element) -> &str {
    node.name().rsplit(':').next().unwrap_or("")
}

fn document_id(node: &Element) -> Option<[u8; 16]> {
    if local(node) != "license" {
        return None;
    }
    let id = node
        .attr("licenseId")?
        .strip_prefix('{')?
        .strip_suffix('}')?;
    if id.len() != 36 || !id.is_ascii() {
        return None;
    }
    let mut bytes = [0; 16];
    let mut pos = 0;
    for (i, b) in bytes.iter_mut().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            if id.as_bytes()[pos] != b'-' {
                return None;
            }
            pos += 1;
        }
        *b = u8::from_str_radix(&id[pos..pos + 2], 16).ok()?;
        pos += 2;
    }
    bytes[..4].reverse();
    bytes[4..6].reverse();
    bytes[6..8].reverse();
    if bytes == [0; 16] {
        return None;
    }
    let issuer = node.child_elements().find(|e| local(e) == "issuer")?;
    let signature = issuer.child_elements().find(|e| local(e) == "Signature")?;
    for name in ["SignedInfo", "SignatureValue"] {
        signature.child_elements().find(|e| local(e) == name)?;
    }
    Some(bytes)
}

// File storage only. These documents remain untrusted. Neither a GUID nor
// the presence of a signature element is evidence of an entitlement.
fn parse_document(blob: &[u8]) -> Option<Document> {
    let text = core::str::from_utf8(blob)
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim_end_matches('\0');
    if text.contains('\0') || text.contains("<!DOCTYPE") || text.matches('<').count() > 1024 {
        return None;
    }
    let doc = Document::parse(text).ok()?;
    let root = &doc.root;
    let ns = root
        .name()
        .split_once(':')
        .map(|(p, _)| format!("xmlns:{p}"))
        .unwrap_or_else(|| String::from("xmlns"));
    if root.attr(&ns) != Some(REL) {
        return None;
    }
    Some(doc)
}

fn document_ids(blob: &[u8]) -> Option<Vec<[u8; 16]>> {
    let doc = parse_document(blob)?;
    let root = &doc.root;
    if local(root) == "licenseGroup" {
        let mut group = root.child_elements();
        let mut ids = vec![document_id(group.next()?)?];
        for entry in group {
            ids.push(document_id(entry)?);
        }
        Some(ids)
    } else {
        Some(vec![document_id(root)?])
    }
}

/// The store lies where Windows has it. Approved installations change what is
/// below `C:\Windows`, but not the database of WXE, which held it before.
fn store(name: &str) -> [String; 2] {
    let config = libwxecore::config::WxeConfig::defaults();
    [
        format!("{}/Windows/System32/spp/{name}", config.drive_c),
        format!("{}/{name}", config.db),
    ]
}

fn make_store(dir: &str) {
    if let Some((parent, _)) = dir.rsplit_once('/') {
        let _ = fs::mkdir(parent);
    }
    let _ = fs::mkdir(dir);
}

fn is_folder(path: &str) -> bool {
    let mut stat = [0; 7];
    fs::lstat(path, &mut stat) == 0 && stat[0] == 1 && stat[2] & 1 == 0
}

/// Move a store of an older version to its new place. Approved installations
/// could not remove anything from the old one. Only root can do this, and what
/// fails is tried again at the next start.
pub fn move_old_stores() {
    for name in ["license-documents", "policy-cache"] {
        let [new, old] = store(name);
        if !is_folder(&old) {
            continue;
        }
        make_store(&new);
        // No link may lead out of the folder of Windows.
        if !is_folder(&new) || !new.rsplit_once('/').is_some_and(|(parent, _)| is_folder(parent)) {
            continue;
        }
        for entry in fs::read_dir(&old).into_iter().flatten() {
            if !entry.is_file() || entry.is_symlink {
                continue;
            }
            let (from, to) = (format!("{old}/{}", entry.name), format!("{new}/{}", entry.name));
            if exists(&to) { fs::unlink(&from) } else { fs::rename(&from, &to) };
        }
        if fs::read_dir(&old).is_ok_and(|mut left| left.next().is_none()) {
            fs::unlink(&old);
        }
    }
}

fn filenames(id: [u8; 16]) -> [String; 2] {
    store("license-documents").map(|dir| format!("{dir}/{:032x}.xrm-ms", u128::from_be_bytes(id)))
}

fn exists(path: &str) -> bool {
    fs::lstat(path, &mut [0; 7]) == 0
}

/// The file of a document. If there is none, where a new one goes.
fn filename(id: [u8; 16]) -> String {
    let [new, old] = filenames(id);
    if !exists(&new) && exists(&old) { old } else { new }
}

fn install(blob: &[u8]) -> Result<[u8; 16], u32> {
    let id = document_ids(blob).ok_or(INVALID_LICENSE)?[0];
    let [dir, _] = store("license-documents");
    make_store(&dir);
    let path = filename(id);
    let mut stat = [0; 7];
    if fs::lstat(&path, &mut stat) == 0 {
        if stat[0] != 0
            || stat[2] & 1 != 0
            || stat[1] as usize != blob.len()
            || fs::read_to_vec(&path).ok().as_deref() != Some(blob)
        {
            return Err(INVALID_LICENSE);
        }
        return Ok(id);
    }
    let tmp = format!("{dir}/{}.tmp", process::getpid());
    if fs::write_bytes(&tmp, blob).is_err() || fs::rename(&tmp, &path) != 0 {
        fs::unlink(&tmp);
        return Err(STORE_ERROR);
    }
    Ok(id)
}

// Only the file-to-document relation is established by storage. Other
// relations require product metadata from a trusted licensing provider.
fn list_ids(query: &[u8]) -> Result<Vec<[u8; 16]>, u32> {
    let source = u32::from_le_bytes(query[..4].try_into().unwrap());
    let target = u32::from_le_bytes(query[4..8].try_into().unwrap());
    let id: [u8; 16] = query[8..].try_into().unwrap();
    match (source, target) {
        (0, 0 | 1) | (1, 0 | 1 | 2 | 4) | (3, 0 | 1) => return Err(NO_PRODUCT),
        (2, 3) | (3, 2) if id != [0; 16] => {}
        (6, 2) | (5, 3) => {}
        _ => return Err(0xc004f016),
    }
    let mut ids = Vec::new();
    for entry in store("license-documents").iter().filter_map(|dir| fs::read_dir(dir).ok()).flatten() {
        if !entry.is_file() || entry.is_symlink || entry.size > 4 * 1024 * 1024 {
            continue;
        }
        let Some(stem) = entry.name.strip_suffix(".xrm-ms").filter(|s| s.len() == 32) else {
            continue;
        };
        let Ok(value) = u128::from_str_radix(stem, 16) else {
            continue;
        };
        let file = value.to_be_bytes();
        if source == 2 && file != id {
            continue;
        }
        if source == 6 {
            ids.push(file)
        } else {
            let data = fs::read_to_vec(&filename(file)).map_err(|_| STORE_ERROR)?;
            let group = document_ids(&data).ok_or(INVALID_LICENSE)?;
            if group[0] != file {
                return Err(INVALID_LICENSE);
            }
            if source == 3 {
                if group.contains(&id) {
                    ids.push(file);
                }
            } else {
                ids.extend(group)
            }
        }
        if ids.len() > 4096 {
            return Err(0x8007000e);
        }
    }
    if ids.is_empty() {
        return Err(NO_PRODUCT);
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

// Only expose explicit metadata belonging to this license. Never infer
// policy, activation or a license type from the enclosing file.
fn license_info(query: &[u8]) -> Result<Vec<u8>, u32> {
    let key = match u32::from_le_bytes(query[16..].try_into().unwrap()) {
        1 => "description",
        2 => "licenseType",
        3 => "version",
        _ => return Err(NO_PRODUCT),
    };
    let id: [u8; 16] = query[..16].try_into().unwrap();
    let mut lookup = [0; 24];
    lookup[0] = 3;
    lookup[4] = 2;
    lookup[8..].copy_from_slice(&id);
    let files = list_ids(&lookup)?;
    if files.len() != 1 {
        return Err(INVALID_LICENSE);
    }
    let bytes = fs::read_to_vec(&filename(files[0])).map_err(|_| STORE_ERROR)?;
    let doc = parse_document(&bytes).ok_or(INVALID_LICENSE)?;
    let entry = if local(&doc.root) == "licenseGroup" {
        doc.root
            .child_elements()
            .find(|e| document_id(e) == Some(id))
    } else {
        Some(&doc.root).filter(|e| document_id(e) == Some(id))
    }
    .ok_or(NO_PRODUCT)?;
    let value = entry
        .attr(key)
        .or_else(|| entry.child_elements().find(|e| local(e) == key)?.text())
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.contains('\0'))
        .ok_or(NO_PRODUCT)?;
    Ok(value
        .encode_utf16()
        .chain(core::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect())
}

// Only disclose service properties owned by this worker. In particular,
// a session nonce or an XrML ID cannot stand in for a trusted store ID.
fn service_info(key: &[u8]) -> Result<Vec<u8>, u32> {
    match key {
        [1] => Ok(concat!(env!("CARGO_PKG_VERSION"), ".0\0")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect()),
        [2] => Ok(vec![0; 4]), // No plugin host. Empty REG_MULTI_SZ.
        _ => Err(NO_PRODUCT),
    }
}

// SLPersistApplicationPolicies returns the cache update status. Without
// a trusted policy provider, consumption fails, which invalidates any
// persisted entry for this exact application and optional SKU. A later
// SLLoadApplicationPolicies must then report missing policies.
fn invalidate(query: &[u8]) -> u32 {
    let [dir, old] = store("policy-cache");
    make_store(&dir);
    if exists(&old) && invalidate_in(&old, query) != 0 {
        return STORE_ERROR;
    }
    invalidate_in(&dir, query)
}

fn invalidate_in(dir: &str, query: &[u8]) -> u32 {
    let mut stat = [0; 7];
    if fs::lstat(dir, &mut stat) != 0 || stat[0] != 1 || stat[2] & 1 != 0 {
        return STORE_ERROR;
    }
    let app = u128::from_be_bytes(query[..16].try_into().unwrap());
    let name = match query[16..].try_into() {
        Ok(id) => format!("{app:032x}-{:032x}.bin", u128::from_be_bytes(id)),
        Err(_) => format!("{app:032x}.bin"),
    };
    let path = format!("{dir}/{name}");
    if fs::lstat(&path, &mut stat) == 0
        && (stat[0] != 0 || stat[2] & 1 != 0 || fs::unlink(&path) != 0)
    {
        return STORE_ERROR;
    }
    match fs::read_dir(dir) {
        Ok(mut entries) => {
            if entries.any(|e| e.name.eq_ignore_ascii_case(&name)) {
                STORE_ERROR
            } else {
                0
            }
        }
        _ => STORE_ERROR,
    }
}

pub fn serve() {
    if !reply(HELLO) {
        return;
    }
    let mut header = [0; 8];
    while receive(&mut header) {
        let op = u32::from_le_bytes(header[..4].try_into().unwrap());
        let n = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        if n > 4 * 1024 * 1024 {
            return;
        }
        let mut data = vec![0; n];
        if !receive(&mut data) {
            return;
        }
        let hr = match (op, n) {
            (CLOSE, 0) => 0,
            (STATUS, 16) => NO_PRODUCT,
            // Stored XrML documents cannot establish a product key identity.
            (PKEY_PROVIDER, 0) => 0xc004f014, // SL_E_PKEY_NOT_INSTALLED
            (POLICY, 2..=65534) if n % 2 == 0 => {
                let units = data.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]]));
                if core::char::decode_utf16(units).all(|c| matches!(c, Ok(ch) if ch != '\0')) {
                    // There is no verified application policy in this session.
                    0xc004f012 // SL_E_VALUE_NOT_FOUND
                } else {
                    INVALID
                }
            }
            (INFO, 20) | (SERVICE_INFO, 1) => {
                let info = if op == INFO {
                    license_info(&data)
                } else {
                    service_info(&data)
                };
                match info {
                    Err(hr) => hr,
                    Ok(bytes) => {
                        if !reply(0) || !reply(bytes.len() as u32) {
                            return;
                        }
                        for chunk in bytes.chunks(512) {
                            if fs::write(1, chunk) as usize != chunk.len() {
                                return;
                            }
                        }
                        continue;
                    }
                }
            }
            (LIST, 24) => match list_ids(&data) {
                Err(hr) => hr,
                Ok(ids) => {
                    if !reply(0) || !reply(ids.len() as u32) {
                        return;
                    }
                    for id in ids {
                        if fs::write(1, &id) != 16 {
                            return;
                        }
                    }
                    continue;
                }
            },
            (PERSIST, 16 | 32) | (INSTALL, 1..) | (REMOVE, 16) if !matches!(process::getuid(), 0 | 900) => {
                ADMIN_REQUIRED
            }
            (PERSIST, 16 | 32) => invalidate(&data),
            (REMOVE, 16) => {
                let mut paths = filenames(data.as_slice().try_into().unwrap()).into_iter().filter(|p| exists(p)).peekable();
                if paths.peek().is_none() {
                    NOT_INSTALLED
                } else if paths.any(|p| fs::unlink(&p) != 0) {
                    STORE_ERROR
                } else {
                    0
                }
            }
            (INSTALL, 1..) => match install(&data) {
                Err(hr) => hr,
                Ok(id) => {
                    if !reply(0) || fs::write(1, &id) != 16 {
                        return;
                    }
                    continue;
                }
            },
            _ => INVALID,
        };
        if !reply(hr) || op == CLOSE {
            return;
        }
    }
}
