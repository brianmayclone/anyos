//! macOS programs that the App Store offers and `mxe get` installs.
//!
//! The list is a part of the system. Nothing from the network can add a
//! program, an address or a checksum. The programs come from their makers.
use alloc::vec::Vec;

const LIST: &str = include_str!("../catalog.tsv");

#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// Name on the command line.
    pub id: &'static str,
    /// Empty, or the language for which the maker has a file of its own.
    pub language: &'static str,
    pub name: &'static str,
    /// Identifier of the bundle, which the file must contain.
    pub bundle: &'static str,
    pub version: &'static str,
    pub category: &'static str,
    /// Used by hand in anyOS and found working. Otherwise something important is missing.
    pub tested: bool,
    pub size: u64,
    pub sha256: &'static str,
    pub url: &'static str,
    pub description: &'static str,
}

fn parse(line: &'static str) -> Option<Item> {
    let mut parts = line.split('\t');
    let mut next = || parts.next();
    let item = Item {
        id: next()?, language: next()?, name: next()?, bundle: next()?, version: next()?, category: next()?,
        tested: match next()? { "tested" => true, "limited" => false, _ => return None },
        size: next()?.parse().ok()?, sha256: next()?, url: next()?, description: next()?,
    };
    next().is_none().then_some(item)
}

fn lines() -> impl Iterator<Item = Item> {
    LIST.lines().filter(|l| !l.starts_with('#')).filter_map(parse)
}

/// Every program once, for the language of the user where there is a choice.
pub fn items(language: &str) -> Vec<Item> {
    lines().filter(|i| i.language.is_empty()).map(|i| find(i.id, language).unwrap_or(i)).collect()
}

pub fn find(id: &str, language: &str) -> Option<Item> {
    let own = lines().find(|i| i.id == id && !language.is_empty() && i.language == language);
    own.or_else(|| lines().find(|i| i.id == id && i.language.is_empty()))
}

#[test]
fn list_is_complete() {
    let all: Vec<Item> = lines().collect();
    assert_eq!(all.len(), LIST.lines().filter(|l| !l.starts_with('#')).count());
    for (n, i) in all.iter().enumerate() {
        assert!(!i.id.is_empty() && i.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'), "{}", i.id);
        assert!(i.sha256.len() == 64 && i.sha256.bytes().all(|b| b.is_ascii_hexdigit()) && i.size > 0 && i.size < 1 << 31);
        assert!(i.url.starts_with("https://") && i.url.len() < 200 && !i.url.contains([' ', '"', '\\']), "{}", i.url);
        assert!([i.name, i.bundle, i.version, i.category, i.description].iter().all(|s| !s.is_empty() && s.trim() == *s));
        assert!(all[..n].iter().all(|o| (o.id, o.language) != (i.id, i.language)), "{} twice", i.id);
    }
    assert!(items("").iter().all(|i| i.language.is_empty()) && items("de").len() == items("").len());
    assert_eq!((find("firefox", "de").unwrap().language, find("firefox", "xx").unwrap().language), ("de", ""));
    assert!(find("", "").is_none() && find("--help", "de").is_none());
}
