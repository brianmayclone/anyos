//! Icons that vendors publish, in `vendor-icons.tsv`.
const VENDORS: &str = include_str!("../vendor-icons.tsv");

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
