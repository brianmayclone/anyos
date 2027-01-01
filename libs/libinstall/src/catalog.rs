//! Admission rules for a replacement native package catalog.
use alloc::{collections::BTreeMap, string::String};
use anyos_std::{
    json::{Number, Value},
    timezone::{civil_from_days, days_from_civil},
};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;

// apkg-index emits UTC as YYYY-MM-DDTHH:MM:SS, without a zone suffix.
fn generated(input: &str) -> Option<u64> {
    let b = input.as_bytes();
    if b.len() != 19 || [b[4], b[7], b[10], b[13], b[16]] != *b"--T::" {
        return None;
    }
    let digits = |part: &[u8]| {
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0u32, |n, d| n * 10 + u32::from(*d - b'0')))
    };
    let year = digits(&b[..4])? as i32;
    let month = digits(&b[5..7])?;
    let day = digits(&b[8..10])?;
    let days = days_from_civil(year, month, day);
    let hour = digits(&b[11..13])?;
    let minute = digits(&b[14..16])?;
    let second = digits(&b[17..])?;
    if days < 0
        || civil_from_days(days) != (year, month, day)
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return None;
    }
    Some(days as u64 * 86400 + u64::from(hour * 3600 + minute * 60 + second))
}

// Bound recursion before handing data to the general JSON parser.
fn bounded(data: &[u8]) -> bool {
    if data.len() > MAX_BYTES {
        return false;
    }
    let mut depth = 0;
    let mut quoted = false;
    let mut escape = false;
    for &byte in data {
        if escape {
            escape = false;
        } else if quoted && byte == b'\\' {
            escape = true;
        } else if byte == b'"' {
            quoted = !quoted;
        } else if !quoted {
            match byte {
                b'{' | b'[' => depth += 1,
                b'}' | b']' => depth -= 1,
                _ => continue,
            }
            if !(0..=8).contains(&depth) {
                return false;
            }
        }
    }
    !quoted && depth == 0
}

fn segment(name: &str) -> bool {
    crate::plain_name(name)
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.+".contains(&c))
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = [0; 3];
    for (i, part) in text.split('.').enumerate() {
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *parts.get_mut(i)? = part.parse().ok()?;
    }
    Some(parts)
}

struct Catalog {
    time: u64,
    versions: BTreeMap<String, [u32; 3]>,
}

fn parse(data: &[u8], arch: &str) -> Option<Catalog> {
    if !bounded(data) {
        return None;
    }
    let index = Value::parse(core::str::from_utf8(data).ok()?).ok()?;
    let time = generated(index["generated"].as_str()?)?;
    let mut versions = BTreeMap::new();
    for row in index["packages"].as_array()? {
        let name = row["name"].as_str()?;
        let file = row["filename"].as_str()?;
        let digest = row["md5"].as_str()?;
        if !segment(name)
            || !segment(file)
            || !file.ends_with(".tar.gz")
            || row["arch"].as_str()? != arch
            || digest.len() != 32
            || !digest.bytes().all(|c| c.is_ascii_hexdigit())
            || !matches!(row["size"], Value::Number(Number::Int(n)) if n > 0)
        {
            return None;
        }
        let release = version(row["version"].as_str()?)?;
        if versions
            .insert(name.to_ascii_lowercase(), release)
            .is_some()
        {
            return None;
        }
    }
    Some(Catalog { time, versions })
}

/// Compare the two catalog contents, never file dates or HTTP headers.
/// An unset clock (earlier than the installed index) cannot date the response.
pub fn acceptable(current: &[u8], candidate: &[u8], arch: &str, now: u64) -> bool {
    let Some(old) = parse(current, arch) else {
        return false;
    };
    if current == candidate {
        return true;
    }
    let Some(new) = parse(candidate, arch) else {
        return false;
    };
    new.time > old.time
        && (now < old.time || new.time <= now.saturating_add(86400))
        && (!new.versions.is_empty() || old.versions.is_empty())
        && new.versions.iter().all(|(name, release)| {
            old.versions
                .get(name)
                .is_none_or(|previous| release >= previous)
        })
}

/// Only a compatible cache may supersede the bundled system catalog.
/// None means neither copy is usable. A false result also tells the service
/// to replace the cache even when the response matches the bundled data.
pub fn use_cached(bundled: &[u8], cached: &[u8], arch: &str) -> Option<bool> {
    if acceptable(bundled, cached, arch, 0) {
        Some(true)
    } else if acceptable(bundled, bundled, arch, 0) {
        Some(false)
    } else {
        None
    }
}
