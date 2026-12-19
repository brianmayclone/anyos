//! F-Droid's signed entry.jar authenticates index-v2.json, including the
//! digest, manifest package ID and expected signing certificate of each APK.
extern crate alloc;
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;
use libtls::{
    crypto::{
        rsa::{verify_pkcs1_v15, HashAlgorithm},
        sha256::sha256,
    },
    x509::{parse_certificate, PublicKey},
};
use libzip::zip::ZipReader;
pub const INDEX_LIMIT: usize = 112 * 1024 * 1024;
pub const APK_LIMIT: usize = 64 * 1024 * 1024;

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
pub fn entry(jar: Vec<u8>, now: u64) -> Option<Entry> {
    if jar.len() > 65536 {
        return None;
    }
    let zip = ZipReader::parse(jar)?;
    if zip.entries.len() != 4 {
        return None;
    }
    let cms = member(&zip, "META-INF/CIARANG.RSA", 1350)?;
    let sf = member(&zip, "META-INF/CIARANG.SF", 512)?;
    let manifest = member(&zip, "META-INF/MANIFEST.MF", 512)?;
    let data = member(&zip, "entry.json", 65536)?;
    // Only the official deterministic single-signer CMS layout is supported.
    // Pin the entire DER prefix, including the algorithms, signer, signature
    // length and certificate. Reject any other encoding or signed attributes.
    // https://f-droid.org/en/docs/Release_Channels_and_Signing_Keys/
    if cms.len() != 1350
        || hex(&sha256(&cms[..1094]))
            != "ebf2234db900f60eb4d107680b9db7045e73c313c7144979b5de04ea775c7eda"
        || hex(&sha256(&cms[60..926]))
            != "43238d512c1e5eb2d6569f4a3afbf5523418b82e0a3ed1552770abb9a9c9ccab"
    {
        return None;
    }
    let PublicKey::Rsa(key) = parse_certificate(&cms[60..926])?.public_key else {
        return None;
    };
    if !verify_pkcs1_v15(&key, &cms[1094..], &sha256(&sf), HashAlgorithm::Sha256) {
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
    let days = doc["maxAge"].as_u64()?.min(14);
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
    pub icon: Option<String>,
    pub digest: String,
    pub signer: String,
    pub path: String,
    pub size: usize,
}
fn clean(text: &str, max: usize) -> String {
    text.chars()
        .take(max)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}
fn icon_row(id: &str, icon: &Value) -> Option<String> {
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
    Some(format!("{id}\t{path}\t{hash}\t{size}\n"))
}
fn package(id: &str, doc: &Value) -> Option<Package> {
    let meta = &doc["metadata"];
    let title = meta["name"]["en-US"].as_str().unwrap_or(id);
    let summary = meta["summary"]["en-US"].as_str().unwrap_or("");
    let preferred = meta["preferredSigner"].as_str()?;
    if !is_hash(preferred) {
        return None;
    }
    let mut best = None;
    let mut code = 0;
    for (digest, version) in doc["versions"].as_object()?.iter() {
        let m = &version["manifest"];
        let file = &version["file"];
        let size = file["size"].as_u64()? as usize;
        let number = m["versionCode"].as_u64()?;
        let path = file["name"].as_str()?;
        let signer = m["signer"]["sha256"].as_array()?;
        if number <= code
            || size > APK_LIMIT
            || size == 0
            || !is_hash(digest)
            || digest != file["sha256"].as_str()?
            || signer.len() != 1
            || signer[0].as_str()? != preferred
            || m["usesSdk"]["minSdkVersion"].as_u64().unwrap_or(1) > 34
            || m["nativecode"].as_array().is_some_and(|v| {
                !v.is_empty() && !v.iter().any(|abi| abi.as_str() == Some("x86_64"))
            })
            || !path.starts_with('/')
            || !path.ends_with(".apk")
            || path.len() > 250
            || !path[1..]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        {
            continue;
        }
        code = number;
        best = Some(Package {
            id: id.into(),
            title: clean(title, 80),
            summary: clean(summary, 180),
            version: clean(m["versionName"].as_str()?, 32),
            icon: icon_row(id, &meta["icon"]["en-US"]),
            digest: digest.into(),
            signer: preferred.into(),
            path: path.into(),
            size,
        });
    }
    best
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
pub fn catalog(index: &[u8], entry: &Entry, mut emit: impl FnMut(Package)) -> Option<usize> {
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
            if let Some(p) = Value::parse(body).ok().and_then(|v| package(id, &v)) {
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

fn u32le(v: &[u8]) -> Option<usize> {
    Some(u32::from_le_bytes(v.get(..4)?.try_into().ok()?) as usize)
}
fn u64le(v: &[u8]) -> Option<usize> {
    usize::try_from(u64::from_le_bytes(v.get(..8)?.try_into().ok()?)).ok()
}
fn field<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32le(input)?;
    let bytes = input.get(4..)?;
    let result = bytes.get(..n)?;
    *input = bytes.get(n..)?;
    Some(result)
}
fn only(mut input: &[u8]) -> Option<&[u8]> {
    let result = field(&mut input)?;
    input.is_empty().then_some(result)
}
fn rsa_sha256(input: &[u8]) -> Option<&[u8]> {
    let record = only(input)?;
    if u32le(record)? != 0x0103 {
        return None;
    }
    only(&record[4..])
}

// Read exactly the SubjectPublicKeyInfo of the leaf certificate.
fn subject_key(cert: &[u8]) -> Option<&[u8]> {
    use libtls::x509::asn1::{parse_tlv, TlvIterator, TAG_CONTEXT_0, TAG_SEQUENCE};
    let seq = parse_tlv(cert)?;
    if seq.total_len != cert.len() || seq.tag != TAG_SEQUENCE {
        return None;
    }
    let tbs = parse_tlv(seq.value)?;
    if tbs.tag != TAG_SEQUENCE {
        return None;
    }
    let mut fields = TlvIterator::new(tbs.value);
    if fields.next()?.tag == TAG_CONTEXT_0 {
        fields.next()?;
    }
    // Skip signature algorithm, issuer, validity and subject.
    let key = fields.nth(4)?;
    (key.tag == TAG_SEQUENCE).then_some(key.value)
}

// Support the single RSA/SHA-256 signer layout used by the tested releases.
// https://source.android.com/docs/security/features/apksigning/v2
fn signed_by(apk: &[u8], signer: &str) -> Option<()> {
    (verified_signer(apk)? == signer).then_some(())
}

pub(crate) fn verified_signer(apk: &[u8]) -> Option<String> {
    use libtls::crypto::sha256::Sha256;
    let eocd = apk.len().checked_sub(22)?;
    let end = apk.get(eocd..)?;
    if !end.starts_with(b"PK\x05\x06") || end[20..] != [0, 0] {
        return None;
    }
    let cd = u32le(&end[16..])?;
    if cd.checked_add(u32le(&end[12..])?)? != eocd {
        return None;
    }
    let tail = cd.checked_sub(24)?;
    if &apk[tail + 8..cd] != b"APK Sig Block 42" {
        return None;
    }
    let size = u64le(&apk[tail..])?;
    let start = cd.checked_sub(size)?.checked_sub(8)?;
    if u64le(&apk[start..])? != size {
        return None;
    }
    let mut pairs = apk.get(start + 8..tail)?;
    let mut v2 = None;
    while !pairs.is_empty() {
        let n = u64le(pairs)?;
        let bytes = pairs.get(8..)?;
        let pair = bytes.get(..n)?;
        if u32le(pair)? == 0x7109871a && v2.replace(&pair[4..]).is_some() {
            return None;
        }
        pairs = bytes.get(n..)?;
    }
    let mut record = only(only(v2?)?)?;
    let signed = field(&mut record)?;
    let signature = rsa_sha256(field(&mut record)?)?;
    let spki = only(record)?;
    let mut inner = signed;
    let expected = rsa_sha256(field(&mut inner)?)?;
    let cert = only(field(&mut inner)?)?;
    let _attributes = field(&mut inner)?;
    let public = libtls::x509::asn1::parse_tlv(spki)?;
    if (!inner.is_empty() && inner != [0; 4])
        || spki.len() < 128
        || public.total_len != spki.len()
        || public.tag != libtls::x509::asn1::TAG_SEQUENCE
        || public.value != subject_key(cert)?
    {
        return None;
    }
    let PublicKey::Rsa(key) = parse_certificate(cert)?.public_key else {
        return None;
    };
    if key.n.bit_len() < 2048
        || key.n.bit_len() > 4096
        || !verify_pkcs1_v15(&key, signature, &sha256(signed), HashAlgorithm::Sha256)
    {
        return None;
    }
    let mut patched = end.to_vec();
    patched[16..20].copy_from_slice(&(start as u32).to_le_bytes());
    let mut digests = Vec::new();
    for section in [&apk[..start], &apk[cd..eocd], &patched] {
        for piece in section.chunks(1024 * 1024) {
            let mut chunk = Sha256::new();
            chunk.update(&[0xa5]);
            chunk.update(&(piece.len() as u32).to_le_bytes());
            chunk.update(piece);
            digests.extend_from_slice(&chunk.finalize());
        }
    }
    let mut root = Sha256::new();
    root.update(&[0x5a]);
    root.update(&((digests.len() / 32) as u32).to_le_bytes());
    root.update(&digests);
    (expected == root.finalize()).then(|| hex(&sha256(cert)))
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
    signed_by(&bytes, signer).ok_or("Unsupported or invalid APK v2 signature")?;
    let zip = ZipReader::parse(bytes).ok_or("Invalid APK ZIP")?;
    let xml = member(&zip, "AndroidManifest.xml", 1024 * 1024).ok_or("Invalid Android manifest")?;
    if libaxe::manifest_package(&xml).as_deref() != Some(id) {
        return Err("APK identity mismatch");
    }
    Ok(zip.data)
}

// The APK is published by the 2FAS project, independently of F-Droid.
// Never let repository metadata or an editable catalog choose its URL or signer.
pub const TWO_FAS: &str = "com.twofasapp";
const TWO_FAS_URL: &str =
    "https://github.com/twofas/2fas-android/releases/download/6.1.0/TwoFas-6.1.0-41.apk";

pub fn original() -> Package {
    Package {
        id: TWO_FAS.into(),
        title: "2FAS Auth".into(),
        summary: "Two-factor authenticator from the official 2FAS Android release".into(),
        version: "6.1.0".into(),
        icon: None,
        digest: "a2fcf26b4995e3add78b5508d3d434ebffff1e839ad0edee27a4d269f0ca1739".into(),
        signer: "b1950ed556e13602771138c935a143d128d020af62cb06fe7e411eed39890c0b".into(),
        path: TWO_FAS_URL.into(),
        size: 61_500_372,
    }
}
