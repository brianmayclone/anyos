//! Releases of anyOS on GitHub
use crate::Net;
use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use serde_json::Value;

pub const RELEASES: &str = "https://api.github.com/repos/brianmayclone/anyos/releases?per_page=40";
const SITE: &str = "https://github.com/brianmayclone/anyos/releases";
/// Leads to the newest release
pub const LATEST: &str = "https://github.com/brianmayclone/anyos/releases/latest";
const IMAGE: &str = "anyos-x86_64.iso";
const SUMS: &str = "SHA256SUMS";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: String,
    /// Year, month, day
    pub date: String,
    /// A Testing version, see docs/releases.md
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
pub fn sort(all: &mut [Release]) {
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
pub fn latest<N: Net>(net: &N) -> Result<Release, N::Error> {
    let odd = || N::odd("release");
    let (at, _, _) = net.look(LATEST)?;
    let tag = at.strip_prefix(SITE).and_then(|t| t.strip_prefix("/tag/")).filter(|t| plain(t)).ok_or_else(odd)?.to_string();
    let asset = |name: &str| format!("{SITE}/download/{tag}/{name}");
    let (image, sums) = (asset(IMAGE), asset(SUMS));
    let (_, bytes, changed) = net.look(&image)?;
    let date = day(&changed).filter(|_| bytes > 0).ok_or_else(odd)?;
    Ok(Release { version: version(&tag), date, preview: false, bytes, image, sums, tag })
}
/// Releases with an installer and its checksum, the newest first. Empty if
/// only Testing versions are among them: one of those is never the choice of
/// the program, so the caller has to look for the `latest` one.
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
    if found.iter().all(|r| r.preview) {
        found.clear();
    }
    sort(&mut found);
    found
}
/// The newest Stable one
pub fn newest(all: &[Release]) -> usize {
    all.iter().position(|r| !r.preview).unwrap_or(0)
}
/// The checksum of the installer from the published list
pub fn checksum(sums: &str) -> Option<[u8; 32]> {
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
        // Only Testing versions: nothing that could be selected
        let all = serde_json::json!([entry("v0.4.3", "2026-12-03T00:00:00Z", true, &both)]);
        assert!(parse(&all.to_string()).is_empty());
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
    #[test]
    fn reads_checksums() {
        let hex = "58".repeat(32);
        assert_eq!(checksum(&format!("00  other\n{hex}  {IMAGE}\n")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{hex} *{IMAGE}")), Some([0x58; 32]));
        assert_eq!(checksum(&format!("{}  {IMAGE}", "5".repeat(63))), None);
    }
}
