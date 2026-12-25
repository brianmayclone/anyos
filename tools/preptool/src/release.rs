//! Releases of anyOS on GitHub and the installers kept from them
use crate::net::{self, Error, Result, Stop};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

const RELEASES: &str = "https://api.github.com/repos/brianmayclone/anyos/releases?per_page=40";
const SITE: &str = "https://github.com/brianmayclone/anyos/releases";
const IMAGE: &str = "anyos-x86_64.iso";
const SUMS: &str = "SHA256SUMS";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: String,
    /// Year, month, day
    pub date: String,
    pub preview: bool,
    pub bytes: u64,
    pub image: String,
    pub sums: String,
}
/// A tag becomes a file name.
fn plain(tag: &str) -> bool {
    !tag.is_empty() && tag.len() < 60 && !tag.contains("..") && tag.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
}
fn version(tag: &str) -> String {
    tag.trim_start_matches('v').split('-').next().unwrap_or(tag).into()
}
/// The numbers of a version, to compare: 0.5.5400 is above 0.4.9999, and
/// 0.5.10000 above 0.5.9999
fn rank(tag: &str) -> Vec<u32> {
    version(tag).split('.').map(|n| n.parse().unwrap_or(0)).collect()
}
/// Whether a release came after the one that was known last
pub fn newer(tag: &str, known: &str) -> bool {
    rank(tag) > rank(known)
}
fn sort(all: &mut [Release]) {
    all.sort_by(|a, b| rank(&b.tag).cmp(&rank(&a.tag)).then_with(|| b.date.cmp(&a.date)));
}
/// `Thu, 24 Dec 2026 07:53:37 GMT` as year, month, day
fn day(http: &str) -> Option<String> {
    let mut f = http.split_whitespace().skip(1);
    let (d, m, y) = (f.next()?, f.next()?, f.next()?);
    let m = "JanFebMarAprMayJunJulAugSepOctNovDec".find(m).filter(|i| m.len() == 3 && i % 3 == 0)? / 3 + 1;
    Some(format!("{y}-{m:02}-{d:0>2}"))
}
/// The newest release from the web pages. The interface for programs answers
/// only 60 times an hour for everyone behind the same address.
fn latest() -> Result<Release> {
    let odd = || Error::Network("release".into());
    let (at, _, _) = net::look(&format!("{SITE}/latest"), &Stop::default())?;
    let tag = at.strip_prefix(SITE).and_then(|t| t.strip_prefix("/tag/")).filter(|t| plain(t)).ok_or_else(odd)?.to_string();
    let asset = |name: &str| format!("{SITE}/download/{tag}/{name}");
    let (image, sums) = (asset(IMAGE), asset(SUMS));
    let (_, bytes, changed) = net::look(&image, &Stop::default())?;
    let date = day(&changed).filter(|_| bytes > 0).ok_or_else(odd)?;
    Ok(Release { version: version(&tag), date, preview: false, bytes, image, sums, tag })
}
/// Releases with an installer and its checksum, the newest first
pub fn parse(text: &str) -> Vec<Release> {
    let all: Value = serde_json::from_str(text).unwrap_or_default();
    let read = |r: &Value| {
        let text = |v: &Value| v.as_str().map(String::from);
        let asset = |name: &str| r["assets"].as_array()?.iter().find(|a| a["name"] == name).cloned();
        let ours = |v: &Value| text(v).filter(|u| u.starts_with("https://github.com/brianmayclone/anyos/releases/download/"));
        let (image, sums) = (asset(IMAGE)?, asset(SUMS)?);
        let tag = text(&r["tag_name"])?;
        (plain(&tag) && r["draft"] != true).then_some(())?;
        Some(Release {
            version: version(&tag),
            tag,
            date: text(&r["published_at"])?.get(..10)?.into(),
            preview: r["prerelease"] == true,
            bytes: image["size"].as_u64()?,
            image: ours(&image["browser_download_url"])?,
            sums: ours(&sums["browser_download_url"])?,
        })
    };
    let mut found: Vec<_> = all.as_array().into_iter().flatten().filter_map(read).collect();
    sort(&mut found);
    found
}
/// The newest finished one, or the newest at all
pub fn newest(all: &[Release]) -> usize {
    all.iter().position(|r| !r.preview).unwrap_or(0)
}
/// Ask GitHub. Without a network the last answer serves; the second value
/// tells whether the list is current.
pub fn list(cache: &Path) -> Result<(Vec<Release>, bool)> {
    let file = cache.join("releases.json");
    match net::text(RELEASES, None, &Stop::default()) {
        Ok(text) if !parse(&text).is_empty() => {
            let _ = fs::create_dir_all(cache).and_then(|_| fs::write(&file, &text));
            Ok((parse(&text), true))
        }
        other => {
            let mut old = parse(&fs::read_to_string(file).unwrap_or_default());
            if let Ok(new) = latest() {
                if !old.iter().any(|r| r.tag == new.tag) {
                    old.push(new);
                    sort(&mut old);
                }
                return Ok((old, true));
            }
            if old.is_empty() { Err(other.err().unwrap_or(Error::Network("empty".into()))) } else { Ok((old, false)) }
        }
    }
}

impl Release {
    fn path(&self, cache: &Path) -> PathBuf {
        cache.join("iso").join(format!("{}.iso", self.tag))
    }
    pub fn kept(&self, cache: &Path) -> bool {
        self.path(cache).is_file()
    }
    /// Bytes of an unfinished download
    pub fn begun(&self, cache: &Path) -> u64 {
        fs::metadata(self.path(cache).with_extension("part")).map_or(0, |m| m.len().min(self.bytes))
    }
    pub fn forget(&self, cache: &Path) {
        for end in ["iso", "part", "sha256"] {
            let _ = fs::remove_file(cache.join("iso").join(format!("{}.{end}", self.tag)));
        }
    }
    /// The published checksum. A kept one serves without a network.
    fn sum(&self, cache: &Path, stop: &Stop) -> Result<[u8; 32]> {
        let file = cache.join("iso").join(format!("{}.sha256", self.tag));
        let text = match net::text(&self.sums, None, stop) {
            Ok(text) => {
                fs::write(&file, &text).map_err(Error::Disk)?;
                text
            }
            Err(e) => fs::read_to_string(&file).map_err(|_| e)?,
        };
        checksum(&text).ok_or(Error::Damaged)
    }
    /// Load the installer unless it is there, and check it in any case.
    /// `progress` gets the part that is loaded and the part that is checked.
    pub fn get(&self, cache: &Path, stop: &Stop, progress: &mut dyn FnMut(f32, f32)) -> Result<PathBuf> {
        fs::create_dir_all(cache.join("iso")).map_err(Error::Disk)?;
        let sum = self.sum(cache, stop)?;
        let whole = self.path(cache);
        let part = whole.with_extension("part");
        for again in [false, true] {
            if !whole.is_file() {
                net::file(&self.image, &part, self.bytes, stop, &mut |n, all| progress(n as f32 / all as f32, 0.0))?;
            }
            let there = if whole.is_file() { &whole } else { &part };
            if net::digest(there, stop, &mut |n, all| progress(1.0, n as f32 / all as f32))? == sum {
                if there == &part {
                    fs::rename(&part, &whole).map_err(Error::Disk)?;
                }
                return Ok(whole);
            }
            // Once more from the start
            let _ = fs::remove_file(there);
            if again {
                break;
            }
        }
        Err(Error::Damaged)
    }
}
fn checksum(sums: &str) -> Option<[u8; 32]> {
    let line = sums.lines().find(|l| l.split_whitespace().nth(1).is_some_and(|n| n.trim_start_matches('*') == IMAGE))?;
    let hex = line.split_whitespace().next().filter(|h| h.len() == 64 && h.is_ascii())?;
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(tag: &str, date: &str, pre: bool, names: &[&str]) -> Value {
        let url = |n: &str| format!("https://github.com/brianmayclone/anyos/releases/download/{tag}/{n}");
        let assets: Vec<_> = names.iter().map(|n| serde_json::json!({"name": n, "size": 7, "browser_download_url": url(n)})).collect();
        serde_json::json!({"tag_name": tag, "published_at": date, "prerelease": pre, "draft": false, "assets": assets})
    }
    #[test]
    fn lists_releases_with_a_checked_installer() {
        let both = [IMAGE, SUMS];
        let all = serde_json::json!([
            entry("v0.4.1", "2026-12-01T00:00:00Z", false, &both),
            entry("v0.4.3-media", "2026-12-03T00:00:00Z", true, &both),
            entry("v0.4.2", "2026-12-02T00:00:00Z", false, &both),
            entry("drivers-v0.4.9", "2026-12-09T00:00:00Z", true, &["anyos-x86_64.drivers"]),
            entry("v0.4.8", "2026-12-08T00:00:00Z", false, &[IMAGE]),
            entry("../x", "2026-12-08T00:00:00Z", false, &both),
        ]);
        let found = parse(&all.to_string());
        let tags: Vec<_> = found.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(tags, ["v0.4.3-media", "v0.4.2", "v0.4.1"]);
        assert_eq!((newest(&found), found[0].version.as_str()), (1, "0.4.3"));
    }
    #[test]
    fn compares_versions_by_number() {
        let both = [IMAGE, SUMS];
        let best = |tags: &[(&str, &str)]| {
            let all: Vec<_> = tags.iter().map(|(tag, day)| entry(tag, &format!("2027-01-{day}T00:00:00Z"), false, &both)).collect();
            let found = parse(&Value::from(all).to_string());
            found[newest(&found)].version.clone()
        };
        // Usual order, the same day, and a late correction of the old line
        assert_eq!(best(&[("v0.4.4850", "01"), ("v0.5.5400", "02")]), "0.5.5400");
        assert_eq!(best(&[("v0.4.9999", "02"), ("v0.5.5400", "02")]), "0.5.5400");
        assert_eq!(best(&[("v0.5.5400", "02"), ("v0.4.5500", "09")]), "0.5.5400");
        assert_eq!(best(&[("v0.5.9999", "02"), ("v0.5.10000", "02")]), "0.5.10000");
        assert_eq!(best(&[("v0.9.1", "02"), ("v0.10.1", "02")]), "0.10.1");
        // The note about a new version
        assert!(newer("v0.5.5400", "v0.4.4850") && newer("v0.4.4850", ""));
        assert!(!newer("v0.4.4850", "v0.5.5400") && !newer("v0.5.5400", "v0.5.5400"));
    }
    #[test]
    fn reads_the_date_of_a_file() {
        assert_eq!(day("Thu, 24 Dec 2026 07:53:37 GMT").as_deref(), Some("2026-12-24"));
        assert_eq!(day("Fri, 1 Jan 2027 00:00:00 GMT").as_deref(), Some("2027-01-01"));
        assert_eq!(day("soon"), None);
    }
    /// With a network: `cargo test -- --ignored`
    #[test]
    #[ignore]
    fn finds_the_newest_without_the_interface() {
        let r = latest().unwrap();
        println!("{r:?}");
        assert!(r.tag.starts_with('v') && r.bytes > 100 << 20);
        let cache = std::env::temp_dir().join(format!("anyos-prep-{}", std::process::id()));
        fs::create_dir_all(cache.join("iso")).unwrap();
        r.sum(&cache, &Stop::default()).unwrap();
        fs::remove_dir_all(cache).unwrap();
    }
    #[test]
    fn reads_checksums() {
        let hex = "58".repeat(32);
        assert_eq!(checksum(&format!("00  other\n{hex}  {IMAGE}\n")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{hex} *{IMAGE}")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{}  {IMAGE}", "5".repeat(63))), None);
    }
}
