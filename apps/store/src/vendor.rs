//! Icons that vendors publish, in `vendor-icons.tsv`.
const VENDORS: &str = include_str!("../vendor-icons.tsv");

/// Only the local table can name a remote icon. Never construct a URL
/// from the display name or an identifier returned by a catalog.
pub fn windows_icon(product: &str) -> Option<&'static str> {
    VENDORS.lines().find_map(|line| {
        let (key, _) = line.split_once('\t')?;
        (key.strip_prefix("windows/")? == product).then_some(key)
    })
}

#[test]
fn windows_icons_require_the_exact_catalog_identifier() {
    for id in [
        "7zip.7zip", "Notepad++.Notepad++", "SumatraPDF.SumatraPDF",
        "XP89DCGQ3K6VLD", "XP8LFCZM790F6B", "9NKSQGP7F2NH", "9NBDXK71NK08",
    ] {
        let key = windows_icon(id).unwrap();
        assert_eq!(key, format!("windows/{id}"));
        assert!(vendor(key).is_some());
    }
    // The stable release uses its own cross-platform icon.
    assert_eq!(windows_icon("XP9KHM4BK9FZ7Q"), None);
    assert_eq!(windows_icon("XP8LFCZM790F6B.beta"), None);
    for id in ["7-Zip", "7zip.7zip.beta", "7zip.7zip/other", "Notepad++", "WhatsApp", "WhatsApp Beta", ""] {
        assert_eq!(windows_icon(id), None);
    }
}

/// ID, size, SHA-256 and address of the icon of a vendor.
pub fn vendor(id: &str) -> Option<(u32, &'static str, &'static str)> {
    VENDORS.lines().find_map(|line| {
        let mut fields = line.split('\t');
        (fields.next()? == id).then_some(())?;
        Some((fields.next()?.parse().ok()?, fields.next()?, fields.next()?))
    })
}

#[test]
fn vendor_icons_are_complete() {
    let rows = VENDORS.lines().filter(|line| !line.starts_with('#'));
    let mut ids = std::collections::BTreeSet::new();
    for row in rows {
        let id = row.split('\t').next().unwrap();
        assert!(ids.insert(id), "{id} is listed twice");
        let (size, digest, url) = vendor(id).unwrap();
        assert!((1..=1024 * 1024).contains(&size), "{id}");
        assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
        assert!(url.starts_with("https://") && url.len() <= 170, "{id}");
        assert!(url.bytes().all(|b| b.is_ascii_graphic()), "{id}");
    }
    assert!(ids.len() >= 20);
    // Every macOS program on offer has one.
    let offers = include_str!("../../../libs/libmxecore/catalog.tsv");
    for id in offers.lines().filter(|line| !line.starts_with('#')).filter_map(|line| line.split('\t').next()) {
        assert!(vendor(&format!("mac/{id}")).is_some(), "{id}");
    }
}
