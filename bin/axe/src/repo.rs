//! The signed entry.jar of a source authenticates index-v2.json, including the
//! digest, manifest package ID and expected signing certificate of each APK.
extern crate alloc;
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use anyos_std::{i18n::t, json::Value};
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

/// A signed file of a source.
pub struct Signed {
    pub size: usize,
    pub digest: String,
}
impl Signed {
    pub fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && hex(&sha256(bytes)) == self.digest
    }
}
pub struct Entry {
    pub timestamp: u64,
    pub index: Signed,
    /// What has changed since an earlier catalog, by its timestamp.
    pub changes: Vec<(u64, Signed)>,
}
impl Entry {
    /// The changes since `base`, if they are worth it: the ones of an old
    /// catalog are large, and every reading has to apply them again.
    pub fn since(&self, base: u64) -> Option<&Signed> {
        self.changes.iter().find(|c| c.0 == base).map(|c| &c.1).filter(|c| c.size <= self.index.size / 5)
    }
}
/// The parts of a catalog. Only checks against the signatures create one.
pub struct Snapshot {
    index: Vec<u8>,
    changes: Option<Vec<u8>>,
}
impl Snapshot {
    pub fn whole(entry: &Entry, index: Vec<u8>) -> Option<Self> {
        entry.index.matches(&index).then_some(Self { index, changes: None })
    }
    /// The signed old catalog with the signed changes since then.
    pub fn changed(entry: &Entry, base: &Entry, index: Vec<u8>, changes: Vec<u8>) -> Option<Self> {
        (base.index.matches(&index) && entry.since(base.timestamp)?.matches(&changes))
            .then_some(Self { index, changes: Some(changes) })
    }
}
pub fn entry(jar: Vec<u8>, now: u64, source: &Source) -> Option<Entry> {
    signed(jar, Some(now), source)
}
/// The entry of the catalog that changes refer to. It may be old: only
/// together with changes of a current entry does it say anything.
pub fn base(jar: Vec<u8>, source: &Source) -> Option<Entry> {
    signed(jar, None, source)
}
fn signed(jar: Vec<u8>, now: Option<u64>, source: &Source) -> Option<Entry> {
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
    if now.is_some_and(|now| timestamp > now.saturating_add(86400000)
        || now.saturating_sub(timestamp) > days * 86400000)
    {
        return None;
    }
    let file = |doc: &Value, name: &str| {
        let size = doc["size"].as_u64()? as usize;
        let digest = doc["sha256"].as_str()?;
        (size <= INDEX_LIMIT && is_hash(digest) && doc["name"].as_str()? == name)
            .then(|| Signed { size, digest: digest.into() })
    };
    // Unusable changes only cost a complete download.
    let changes = doc["diffs"].as_object().map(|all| {
        all.iter()
            .filter_map(|(since, doc)| {
                let since = since.parse().ok().filter(|&t: &u64| t < timestamp)?;
                Some((since, file(doc, &changes_name(since))?))
            })
            .collect()
    });
    Some(Entry { timestamp, index: file(&doc["index"], "/index-v2.json")?, changes: changes.unwrap_or_default() })
}
pub fn changes_name(since: u64) -> String {
    format!("/diff/{since}.json")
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
    if !(path.starts_with(&format!("/{id}/")) || libaxe::shared_icon(path, id))
        || path.len() > 480
        || ![".png", ".jpg", ".jpeg"].iter().any(|end| path.ends_with(end))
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
/// English first. Some apps list their icon for another language only. The
/// order is fixed, so the icon stays the same from one catalog to the next.
fn icon_of(id: &str, icons: &Value, source: &Source) -> Option<String> {
    let mut languages: Vec<&str> = icons.as_object()?.iter().map(|(language, _)| language.as_ref()).collect();
    languages.sort_unstable_by_key(|language| (*language != "en-US", *language != "en", *language));
    languages.iter().find_map(|language| icon_row(id, &icons[*language], source))
}
/// Apps that are of no use without web pages, which Android apps cannot show in
/// anyOS yet. Found by starting them, see docs/axe/apps.md. The Store says so
/// before anybody installs one.
fn needs_web_pages(id: &str) -> bool {
    include_str!("web_pages.txt").lines().any(|known| known == id)
}
fn about(id: &str, summary: &str) -> String {
    if needs_web_pages(id) {
        return format!("{} {summary}", t("Does not work yet: this app needs web pages."));
    }
    summary.into()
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
            summary: clean(&about(id, summary), 240),
            version: clean(m["versionName"].as_str()?, 32),
            code: number,
            icon: icon_of(id, &meta["icon"], source),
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
/// Every package of `{"repo": ..., "packages": {...}}` as text, without the
/// memory that a tree of the whole catalog would need.
fn packages<'a>(document: &'a [u8], mut each: impl FnMut(&'a str, &'a str)) -> Option<()> {
    let text = core::str::from_utf8(document).ok()?.trim();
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
    if let Some(tail) = rest.strip_prefix('}') {
        return (tail.trim() == "}").then_some(());
    }
    loop {
        let (id, tail) = rest.strip_prefix('"')?.split_once('"')?;
        let tail = tail.trim_start().strip_prefix(':')?.trim_start();
        let (body, next) = match tail.strip_prefix("null") {
            Some(next) => ("null", next),
            None => object(tail)?,
        };
        each(id, body);
        let next = next.trim_start();
        if let Some(tail) = next.strip_prefix('}') {
            return (tail.trim() == "}").then_some(());
        }
        rest = next.strip_prefix(',')?.trim_start();
    }
}
/// JSON Merge Patch, RFC 7396: null removes, an object goes deeper and
/// anything else replaces.
fn merge(target: &mut Value, patch: &Value, depth: usize) -> Option<()> {
    let Some(changes) = patch.as_object() else {
        *target = patch.clone();
        return Some(());
    };
    if depth == 0 {
        return None;
    }
    if target.as_object().is_none() {
        *target = Value::new_object();
    }
    let object = target.as_object_mut()?;
    for (key, change) in changes.iter() {
        if change.is_null() {
            object.remove(key);
        } else {
            if !object.contains_key(key) {
                object.insert(key.into(), Value::Null);
            }
            merge(object.get_mut(key)?, change, depth - 1)?;
        }
    }
    Some(())
}
/// The packages of a catalog whose parts were checked.
pub fn catalog(snapshot: &Snapshot, source: &'static Source, emit: impl FnMut(Package)) -> Option<usize> {
    select(snapshot, source, None, emit)
}
/// One package of a catalog whose parts were checked.
pub fn find(snapshot: &Snapshot, source: &'static Source, id: &str) -> Option<Package> {
    let mut found = None;
    select(snapshot, source, Some(id), |p| found = Some(p))?;
    found
}
fn select(snapshot: &Snapshot, source: &'static Source, only: Option<&str>, mut emit: impl FnMut(Package)) -> Option<usize> {
    const LIMIT: usize = 2 * 1024 * 1024;
    let mut changed = BTreeMap::new();
    if let Some(changes) = &snapshot.changes {
        packages(changes, |id, body| {
            changed.insert(id, body);
        })?;
    }
    let mut count = 0;
    let mut add = |id: &str, old: Option<&str>, patch: Option<&str>| {
        if only.is_some_and(|only| only != id) || !valid_id(id) || old.map_or(0, str::len) > LIMIT || patch.map_or(0, str::len) > LIMIT {
            return;
        }
        let found = || {
            let mut doc = old.map_or(Some(Value::Null), |body| Value::parse(body).ok())?;
            if let Some(patch) = patch {
                merge(&mut doc, &Value::parse(patch).ok()?, 32)?;
            }
            package(id, &doc, source)
        };
        if let Some(p) = found() {
            emit(p);
            count += 1;
        }
    };
    packages(&snapshot.index, |id, body| add(id, Some(body), changed.remove(id)))?;
    // What the old catalog did not have.
    for (id, body) in changed {
        add(id, None, Some(body));
    }
    (count > 0).then_some(count)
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
