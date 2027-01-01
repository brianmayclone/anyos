//! Reconcile Windows receipts, bundled packages and online offers before
//! grouping the resulting Windows editions with other platforms. Only exact
//! product IDs can acquire a local shortcut or advertise an update.
use crate::identity::{self, Platform::Windows};
use alloc::{string::String, vec::Vec};

/// The pinned VLC URL redirects to rotating mirrors, including HTTP.
/// The pinned Inkscape MSI exits with 1620 on WXE. Keep existing receipts.
pub fn snapshot_available(id: &str, version: &str) -> bool {
    !matches!(
        (id, version),
        ("VideoLAN.VLC", "3.0.24") | ("Inkscape.Inkscape", "1.4.4")
    )
}

pub struct Offer<'a> {
    pub id: &'a str,
    pub version: &'a str,
    pub installable: bool,
}

impl Offer<'_> {
    fn supported(&self) -> bool {
        self.installable && identity::evidence(Windows, self.id, self.version) != Some(0)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Choice<'a> {
    pub index: usize,
    pub bundle: Option<&'a str>,
    pub outdated: bool,
}

/// Input order is installed snapshots, bundled offers, then live results.
/// Store IDs and dotted WinGet IDs have distinct namespaces. A curated match
/// between them is useful for browsing but never transfers installation state.
pub fn choose<'a>(
    offers: &[Offer<'_>],
    installed: &'a [(String, String, String)],
) -> Vec<Choice<'a>> {
    let mut choices: Vec<Choice<'a>> = Vec::new();
    for (index, item) in offers.iter().enumerate() {
        let receipt = installed.iter().find(|(id, _, _)| id == item.id);
        let candidate = Choice {
            index,
            bundle: receipt.map(|(_, _, path)| path.as_str()),
            outdated: receipt.is_some_and(|(_, version, _)| {
                item.supported() && identity::newer_release(version, item.version)
            }),
        };
        let product = identity::lookup(Windows, item.id);
        let existing = choices.iter_mut().find(|old| {
            let other = &offers[old.index];
            other.id == item.id
                || (product.is_some()
                    && identity::lookup(Windows, other.id) == product
                    && !(candidate.bundle.is_some() && old.bundle.is_some()))
        });
        let Some(old) = existing else {
            choices.push(candidate);
            continue;
        };
        let previous = &offers[old.index];
        let replace = match (old.bundle, candidate.bundle) {
            (Some(_), None) => false,
            (None, Some(_)) => true,
            // Keep the installed version unless the same source offers a
            // verified upgrade. Never downgrade a better update already seen.
            (Some(_), Some(_)) => {
                candidate.outdated
                    && (!old.outdated || identity::newer_release(previous.version, item.version))
            }
            (None, None) => item.supported(),
        };
        if replace {
            *old = candidate;
        }
    }
    choices
}

/// A group can contain several editions with independent installation records.
pub fn installed_version<'a>(
    records: &'a [(String, String, String)],
    id: &str,
    path: &str,
) -> Option<&'a str> {
    let mut matches = records.iter().filter(|(key, _, bundle)| key == id && bundle == path);
    let version = matches.next()?.1.as_str();
    matches.next().is_none().then_some(version)
}

#[test]
fn installed_version_requires_one_matching_source_and_bundle() {
    let mut records = alloc::vec![("A".into(), "2".into(), "one".into())];
    assert_eq!(installed_version(&records, "A", "one"), Some("2"));
    assert_eq!(installed_version(&records, "B", "one"), None);
    assert_eq!(installed_version(&records, "A", "two"), None);
    records.push(("A".into(), "3".into(), "one".into()));
    assert_eq!(installed_version(&records, "A", "one"), None);
}
