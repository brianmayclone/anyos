//! WXE licensing worker. A context is a private pair of inherited pipes.
//! An installed document and a positive entitlement are separate operations.
use alloc::{format, string::String, vec};
use anyos_std::xml::{Document, Element};
use anyos_std::{fs, process};

const HELLO: u32 = 0x534c4301;
const CLOSE: u32 = 1;
const STATUS: u32 = 2;
const INSTALL: u32 = 3;
const REMOVE: u32 = 4;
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
fn file_id(blob: &[u8]) -> Option<[u8; 16]> {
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
    if local(root) == "licenseGroup" {
        let mut group = root.child_elements();
        let first = document_id(group.next()?)?;
        for entry in group {
            document_id(entry)?;
        }
        Some(first)
    } else {
        document_id(root)
    }
}

fn directory() -> String {
    format!(
        "{}/license-documents",
        libwxecore::config::WxeConfig::defaults().db
    )
}

fn filename(id: [u8; 16]) -> String {
    format!("{}/{:032x}.xrm-ms", directory(), u128::from_be_bytes(id))
}

fn install(blob: &[u8]) -> Result<[u8; 16], u32> {
    let id = file_id(blob).ok_or(INVALID_LICENSE)?;
    let dir = directory();
    let _ = fs::mkdir(&dir);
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
            (INSTALL, 1..) | (REMOVE, 16) if process::getuid() != 0 => ADMIN_REQUIRED,
            (REMOVE, 16) => {
                let path = filename(data.as_slice().try_into().unwrap());
                if fs::lstat(&path, &mut [0; 7]) != 0 {
                    NOT_INSTALLED
                } else if fs::unlink(&path) != 0 {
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
