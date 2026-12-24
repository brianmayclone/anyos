//! Releases of anyOS on GitHub and the installers kept from them
use crate::net::{self, Error, Result, Stop};
use serde_json::Value;
use std::{fs, path::{Path, PathBuf}};

const RELEASES: &str = "https://api.github.com/repos/brianmayclone/anyos/releases?per_page=40";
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
    image: String,
    sums: String,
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
        // It becomes a file name.
        let plain = !tag.is_empty() && tag.len() < 60 && !tag.contains("..") && tag.bytes().all(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c));
        (plain && r["draft"] != true).then_some(())?;
        Some(Release {
            version: tag.trim_start_matches('v').split('-').next()?.into(),
            tag,
            date: text(&r["published_at"])?.get(..10)?.into(),
            preview: r["prerelease"] == true,
            bytes: image["size"].as_u64()?,
            image: ours(&image["browser_download_url"])?,
            sums: ours(&sums["browser_download_url"])?,
        })
    };
    let mut found: Vec<_> = all.as_array().into_iter().flatten().filter_map(read).collect();
    found.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.tag.cmp(&a.tag)));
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
            let old = parse(&fs::read_to_string(file).unwrap_or_default());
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
    fn reads_checksums() {
        let hex = "58".repeat(32);
        assert_eq!(checksum(&format!("00  other\n{hex}  {IMAGE}\n")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{hex} *{IMAGE}")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{}  {IMAGE}", "5".repeat(63))), None);
    }
}
