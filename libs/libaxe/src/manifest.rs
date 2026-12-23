//! Read the binary XML root without loading code or resolving resources.
use alloc::{string::String, vec::Vec};
fn word(d: &[u8], p: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(p..p + 2)?.try_into().ok()?) as usize)
}
fn int(d: &[u8], p: usize) -> Option<usize> {
    Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?) as usize)
}
fn string(pool: &[u8], idx: usize) -> Option<String> {
    let header = word(pool, 2)?;
    let count = int(pool, 8)?;
    let start = int(pool, 20)?;
    if header < 28 || idx >= count || count > pool.len() / 4 || start < header + count * 4 {
        return None;
    }
    let s = pool.get(start + int(pool, header + 4 * idx)?..)?;
    if int(pool, 16)? & 256 != 0 {
        // Modified length prefixes for UTF-16 code units and UTF-8 bytes.
        let p = if *s.first()? & 128 == 0 { 1 } else { 2 };
        let b = *s.get(p)? as usize;
        let (p, n) = if b < 128 {
            (p + 1, b)
        } else {
            (p + 2, ((b & 127) << 8) + *s.get(p + 1)? as usize)
        };
        if n > 255 || *s.get(p + n)? != 0 {
            return None;
        }
        Some(core::str::from_utf8(&s[p..p + n]).ok()?.into())
    } else {
        let n = word(s, 0)?;
        if n > 255 || word(s, 2 + n * 2)? != 0 {
            return None;
        }
        let units: Vec<_> = s[2..2 + 2 * n]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }
}
#[derive(Default)]
pub struct ManifestInfo {
    pub package: String,
    pub version: Option<String>,
    pub code: u64,
    /// Not complete alone: a part of an app, or an app that needs its parts.
    pub split: bool,
    /// Name of this part, for example config.arm64_v8a. None for the app itself.
    pub part: Option<String>,
    /// Oldest Android version the app accepts, and the one it was made for.
    pub min: u32,
    pub target: u32,
}

/// Read the version limits of a uses-sdk element.
fn versions(pool: &[u8], ext: &[u8], info: &mut ManifestInfo) -> Option<()> {
    if string(pool, int(ext, 4)?).as_deref() != Some("uses-sdk") {
        return Some(());
    }
    let (start, stride, count) = (word(ext, 8)?, word(ext, 10)?, word(ext, 12)?);
    if start < 20 || stride < 20 || count > 256 {
        return None;
    }
    for attr in ext.get(start..start + stride * count)?.chunks_exact(stride) {
        // A name in place of a number means an unreleased version.
        let value = match attr[15] {
            16 | 17 => int(attr, 16)? as u32,
            _ => 10000,
        };
        match string(pool, int(attr, 4)?)?.as_str() {
            "minSdkVersion" => info.min = info.min.max(value),
            "targetSdkVersion" => info.target = info.target.max(value),
            _ => {}
        }
    }
    Some(())
}

pub fn package(xml: &[u8]) -> Option<String> {
    Some(parse(xml)?.package)
}

pub fn parse(xml: &[u8]) -> Option<ManifestInfo> {
    let mut info = ManifestInfo::default();
    let mut low = None;
    let mut high = None;
    if word(xml, 0)? != 3 || word(xml, 2)? != 8 || int(xml, 4)? != xml.len() {
        return None;
    }
    let mut rest = &xml[8..];
    let mut pool = None;
    let mut result = None;
    let mut depth = 0usize;
    while !rest.is_empty() {
        let h = word(rest, 2)?;
        let n = int(rest, 4)?;
        if h < 8 || n < h {
            return None;
        }
        let c = rest.get(..n)?;
        rest = &rest[n..];
        match word(c, 0)? {
            1 => {
                if pool.replace(c).is_some() {
                    return None;
                }
            }
            0x102 => {
                depth += 1;
                if depth == 2 {
                    versions(pool?, &c[h..], &mut info)?;
                }
                if depth != 1 {
                    continue;
                }
                let pool = pool?;
                let ext = &c[h..];
                if result.is_some() || h != 16 || string(pool, int(ext, 4)?)? != "manifest" {
                    return None;
                }
                let start = word(ext, 8)?;
                let stride = word(ext, 10)?;
                let count = word(ext, 12)?;
                if start < 20 || stride < 20 || count > 256 {
                    return None;
                }
                for attr in ext.get(start..start + stride * count)?.chunks_exact(stride) {
                    let name = string(pool, int(attr, 4)?)?;
                    let ns = int(attr, 0)?;
                    let value = int(attr, 16)?;
                    if ns != 0xffffffff {
                        if string(pool, ns)? == "http://schemas.android.com/apk/res/android" {
                            match name.as_str() {
                                "versionCode" | "versionCodeMajor" => {
                                    let slot = if name == "versionCode" {
                                        &mut low
                                    } else {
                                        &mut high
                                    };
                                    if !matches!(attr[15], 16 | 17) || slot.replace(value).is_some()
                                    {
                                        return None;
                                    }
                                }
                                "versionName" if attr[15] == 3 => {
                                    if info.version.replace(string(pool, value)?).is_some() {
                                        return None;
                                    }
                                }
                                "isSplitRequired" | "requiredSplitTypes" => {
                                    info.split |= value != 0 || attr[15] == 3
                                }
                                _ => {}
                            }
                        }
                        continue;
                    }
                    if name == "split" {
                        info.split = true;
                        info.part = Some(string(pool, value)?);
                    }
                    if name != "package" {
                        continue;
                    }
                    if attr[15] != 3 || result.is_some() {
                        return None;
                    }
                    let id = string(pool, int(attr, 16)?)?;
                    if !id.split('.').all(|s| {
                        s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    }) {
                        return None;
                    }
                    result = Some(id);
                }
            }
            0x103 => {
                depth = depth.checked_sub(1)?;
                if depth == 0 && string(pool?, int(c, h + 4)?)? != "manifest" {
                    return None;
                }
            }
            _ => {}
        }
    }
    if depth == 0 {
        info.package = result?;
        info.min = info.min.max(1);
        info.target = info.target.max(info.min);
        info.code = (high.unwrap_or(0) as u64) << 32 | low.unwrap_or(0) as u64;
        Some(info)
    } else {
        None
    }
}
