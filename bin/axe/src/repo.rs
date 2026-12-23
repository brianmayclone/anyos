//! The signed entry.jar of a source authenticates index-v2.json, including the
//! digest, manifest package ID and expected signing certificate of each APK.
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;
use libaxe::{Source, SOURCES, UPSTREAM};
use libtls::crypto::sha256::sha256;
use libzip::zip::ZipReader;
pub const INDEX_LIMIT: usize = 112 * 1024 * 1024;
pub const APK_LIMIT: usize = 512 * 1024 * 1024;

pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 15) as usize] as char);
    }
    out
}
fn base64_digest(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(44);
    for part in sha256(data).chunks(3) {
        let word = ((part[0] as u32) << 16)
            | ((part[1] as u32) << 8)
            | part.get(2).copied().unwrap_or(0) as u32;
        for shift in [18, 12, 6, 0] {
            out.push(if shift == 0 && part.len() == 2 {
                '='
            } else {
                TABLE[((word >> shift) & 63) as usize] as char
            });
        }
    }
    out
}
pub(crate) fn member(zip: &ZipReader, name: &str, limit: usize) -> Option<Vec<u8>> {
    let mut found = zip.entries.iter().filter(|e| e.name == name);
    let e = found.next()?;
    if found.next().is_some() || e.uncompressed_size as usize > limit {
        return None;
    }
    let start = e.data_offset as usize;
    let input = zip.data.get(start..start + e.compressed_size as usize)?;
    let bytes = match e.method {
        0 if input.len() <= limit => input.to_vec(),
        8 => libzip::inflate::inflate_with_limit(input, limit)?,
        _ => return None,
    };
    (bytes.len() == e.uncompressed_size as usize && libzip::crc32::crc32(&bytes) == e.crc32)
        .then_some(bytes)
}

pub struct Entry {
    pub timestamp: u64,
    pub size: usize,
    pub digest: String,
}
pub fn entry(jar: Vec<u8>, now: u64, source: &Source) -> Option<Entry> {
    if jar.len() > 65536 {
        return None;
    }
    let zip = ZipReader::parse(jar)?;
    if zip.entries.len() != 4 {
        return None;
    }
    // One signature file with its message next to the list and the entry.
    let mut lists = zip.entries.iter().map(|e| e.name.as_str()).filter(|n| n.ends_with(".SF"));
    let name = lists.next()?;
    let stem = name.strip_prefix("META-INF/")?.strip_suffix(".SF")?;
    if lists.next().is_some() || stem.is_empty() || stem.contains('/') {
        return None;
    }
    let cms = member(&zip, &format!("META-INF/{stem}.RSA"), 8192)?;
    let sf = member(&zip, name, 512)?;
    let manifest = member(&zip, "META-INF/MANIFEST.MF", 512)?;
    let data = member(&zip, "entry.json", 65536)?;
    if crate::signature::cms(&cms, &sf)?.ok()? != source.signer {
        return None;
    }
    let section = format!(
        "Name: entry.json\r\nSHA-256-Digest: {}\r\n\r\n",
        base64_digest(&data)
    );
    if manifest != format!("Manifest-Version: 1.0\r\n\r\n{section}").as_bytes() {
        return None;
    }
    let expected_sf = format!("Signature-Version: 1.0\r\nCreated-By: 1.0 (Android)\r\nSHA-256-Digest-Manifest: {}\r\n\r\nName: entry.json\r\nSHA-256-Digest: {}\r\n\r\n",base64_digest(&manifest),base64_digest(section.as_bytes()));
    if sf != expected_sf.as_bytes() {
        return None;
    }
    let doc = Value::parse(core::str::from_utf8(&data).ok()?).ok()?;
    let timestamp = doc["timestamp"].as_u64()?;
    // F-Droid names a limit. A source without one is only kept from going back.
    let days = match doc["maxAge"].as_u64() {
        Some(days) => days.min(14),
        None if source.key == SOURCES[0].key => return None,
        None => u64::MAX / 86400000,
    };
    let index = &doc["index"];
    let size = index["size"].as_u64()? as usize;
    let digest = index["sha256"].as_str()?;
    if timestamp > now.saturating_add(86400000)
        || now.saturating_sub(timestamp) > days * 86400000
        || size > INDEX_LIMIT
        || !is_hash(digest)
        || index["name"].as_str()? != "/index-v2.json"
    {
        return None;
    }
    Some(Entry {
        timestamp,
        size,
        digest: digest.into(),
    })
}
fn is_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
pub fn valid_id(s: &str) -> bool {
    s.len() <= 220
        && s.contains('.')
        && s.split('.').all(|part| {
            let mut b = part.bytes();
            b.next().is_some_and(|c| c.is_ascii_alphabetic())
                && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

pub struct Package {
    pub id: String,
    pub title: String,
    pub summary: String,
    pub version: String,
    pub code: u64,
    pub icon: Option<String>,
    pub digest: String,
    pub signer: String,
    pub path: String,
    pub size: usize,
    /// Key of the source.
    pub source: &'static str,
}
fn clean(text: &str, max: usize) -> String {
    text.chars()
        .take(max)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
fn icon_row(id: &str, icon: &Value, source: &Source) -> Option<String> {
    let path = icon["name"].as_str()?;
    let hash = icon["sha256"].as_str()?;
    let size = icon["size"].as_u64()?;
    if !path.starts_with(&format!("/{id}/"))
        || path.len() > 480
        || !path.ends_with(".png")
        || !is_hash(hash)
        || !(1..=1024 * 1024).contains(&size)
        || path[1..].split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.=-".contains(&b))
        })
    {
        return None;
    }
    Some(format!("{id}\t{path}\t{hash}\t{size}\t{}\n", source.key))
}
fn package(id: &str, doc: &Value, source: &'static Source) -> Option<Package> {
    let meta = &doc["metadata"];
    let title = meta["name"]["en-US"].as_str().unwrap_or(id);
    let summary = meta["summary"]["en-US"].as_str().unwrap_or("");
    let preferred = meta["preferredSigner"].as_str()?;
    if !is_hash(preferred) {
        return None;
    }
    // Best version made for this processor, and best one for ARM64.
    let mut best: [Option<Package>; 2] = [None, None];
    for (digest, version) in doc["versions"].as_object()?.iter() {
        let m = &version["manifest"];
        let file = &version["file"];
        let size = file["size"].as_u64()? as usize;
        let number = m["versionCode"].as_u64()?;
        let path = file["name"].as_str()?;
        let signer = m["signer"]["sha256"].as_array()?;
        let made_for = |name: &str| m["nativecode"].as_array().is_none_or(|v| v.is_empty() || v.iter().any(|abi| abi.as_str() == Some(name)));
        let translated = !made_for("x86_64");
        if best[translated as usize].as_ref().is_some_and(|b| number <= b.code)
            || size > APK_LIMIT
            || size == 0
            || !is_hash(digest)
            || digest != file["sha256"].as_str()?
            || signer.len() != 1
            || signer[0].as_str()? != preferred
            || m["usesSdk"]["minSdkVersion"].as_u64().unwrap_or(1) > 34
            || (translated && !made_for("arm64-v8a"))
            || !path.starts_with('/')
            || !path.ends_with(".apk")
            || path.len() > 250
            || !path[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            continue;
        }
        best[translated as usize] = Some(Package {
            id: id.into(),
            title: clean(title, 80),
            summary: clean(summary, 180),
            version: clean(m["versionName"].as_str()?, 32),
            code: number,
            icon: icon_row(id, &meta["icon"]["en-US"], source),
            digest: digest.into(),
            signer: preferred.into(),
            path: path.into(),
            size,
            source: source.key,
        });
    }
    match best {
        // Builds of one version for several processors have different codes.
        [Some(own), Some(arm)] if arm.code > own.code && arm.version != own.version => Some(arm),
        [Some(own), _] => Some(own),
        [None, arm] => arm,
    }
}

// Parse one package at a time after the signed hash covers the whole index.
// The upstream v2 map is flat at this level. Balance braces outside strings.
fn object(data: &str) -> Option<(&str, &str)> {
    if !data.starts_with('{') {
        return None;
    }
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for (i, c) in data.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == b'\\' && quoted {
            escaped = true;
            continue;
        }
        if c == b'"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        if c == b'{' {
            depth += 1;
        }
        if c == b'}' {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(data.split_at(i + 1));
            }
        }
    }
    None
}
pub fn catalog(index: &[u8], entry: &Entry, source: &'static Source, mut emit: impl FnMut(Package)) -> Option<usize> {
    if index.len() != entry.size || hex(&sha256(index)) != entry.digest {
        return None;
    }
    let text = core::str::from_utf8(index).ok()?.trim();
    let repo = text
        .strip_prefix('{')?
        .trim_start()
        .strip_prefix("\"repo\"")?
        .trim_start()
        .strip_prefix(':')?
        .trim_start();
    let (_, tail) = object(repo)?;
    let mut rest = tail
        .trim_start()
        .strip_prefix(',')?
        .trim_start()
        .strip_prefix("\"packages\"")?
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('{')?
        .trim_start();
    let mut count = 0;
    loop {
        let (id, tail) = rest.strip_prefix('"')?.split_once('"')?;
        let (body, next) = object(tail.trim_start().strip_prefix(':')?.trim_start())?;
        if valid_id(id) && body.len() <= 2 * 1024 * 1024 {
            if let Some(p) = Value::parse(body).ok().and_then(|v| package(id, &v, source)) {
                emit(p);
                count += 1;
            }
        }
        let next = next.trim_start();
        if let Some(tail) = next.strip_prefix('}') {
            return (tail.trim() == "}" && count > 0).then_some(count);
        }
        rest = next.strip_prefix(',')?.trim_start();
    }
}

pub fn verify_apk(bytes: Vec<u8>, p: &Package) -> Result<Vec<u8>, &'static str> {
    if bytes.len() != p.size {
        return Err("APK size mismatch");
    }
    verify_identity(bytes, &p.id, &p.digest, &p.signer)
}
pub fn verify_identity(
    bytes: Vec<u8>,
    id: &str,
    digest: &str,
    signer: &str,
) -> Result<Vec<u8>, &'static str> {
    if hex(&sha256(&bytes)) != digest {
        return Err("APK digest mismatch");
    }
    let zip = ZipReader::parse(bytes).ok_or("Invalid APK ZIP")?;
    let xml = member(&zip, "AndroidManifest.xml", 4 << 20).ok_or("Invalid Android manifest")?;
    let manifest = libaxe::manifest_info(&xml).ok_or("Invalid Android manifest")?;
    if manifest.package != id {
        return Err("APK identity mismatch");
    }
    if crate::signature::publisher(&zip, manifest.target)? != signer {
        return Err("The package comes from a different publisher");
    }
    Ok(zip.data)
}

// The APK is published by the 2FAS project, independently of F-Droid.
// Never let repository metadata or an editable catalog choose its URL or signer.
pub const TWO_FAS: &str = "com.twofasapp";
const TWO_FAS_URL: &str =
    "https://github.com/twofas/2fas-android/releases/download/6.1.0/TwoFas-6.1.0-41.apk";

impl Package {
    /// Address of the package file.
    pub fn url(&self) -> String {
        match libaxe::source(self.source) {
            Some(source) => format!("{}{}", source.base, self.path),
            None => self.path.clone(),
        }
    }
}

pub fn original() -> Package {
    Package {
        id: TWO_FAS.into(),
        title: "2FAS Auth".into(),
        summary: "Two-factor authenticator from the official 2FAS Android release".into(),
        version: "6.1.0".into(),
        code: 0,
        icon: None,
        digest: "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739".into(),
        signer: "b1950ed556e13602771138c935a143d128d020af62cb06fe7e411eed39890c0b".into(),
        path: TWO_FAS_URL.into(),
        size: 61_500_372,
        source: UPSTREAM,
    }
}
