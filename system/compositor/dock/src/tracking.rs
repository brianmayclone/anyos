//! Map actual window owners to Dock entries. Spawn notifications also
//! describe background work and carry only twelve bytes of the name.
use crate::types::DockItem;
use alloc::collections::BTreeSet;
use alloc::string::String;
#[cfg(test)]
use alloc::vec::Vec;

pub enum Target {
    Pinned(usize),
    Transient(String),
}

/// Match the bundle stem without touching the filesystem. For aliases and
/// transient apps, resolve the executable once and reuse the result for both
/// the pinned match and the icon. Pinned bundles can live outside /Applications.
pub fn native_target(
    items: &[DockItem],
    name: &str,
    resolve: impl FnOnce(&str) -> String,
    display: impl Fn(&str) -> String,
) -> Target {
    let available = || {
        items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.pinned && i.tid == 0)
    };
    for (index, item) in available() {
        let file = item.bin_path.rsplit('/').next().unwrap_or("");
        if file
            .strip_suffix(".app")
            .unwrap_or(file)
            .eq_ignore_ascii_case(name)
        {
            return Target::Pinned(index);
        }
    }

    let path = resolve(name);
    for (index, item) in available() {
        if item.bin_path == path
            || (item.bin_path.ends_with(".app")
                && !item.bin_path.starts_with("/Applications/")
                && display(&item.bin_path).eq_ignore_ascii_case(name))
        {
            return Target::Pinned(index);
        }
    }
    Target::Transient(path)
}

/// Reject partial responses (dropped events) and overlapping responses.
/// Never remove icons on the basis of an incomplete window list.
pub fn complete_list(tids: &[u32], count: u32) -> Option<BTreeSet<u32>> {
    if tids.len() != count as usize {
        return None;
    }
    let owners: BTreeSet<_> = tids.iter().copied().collect();
    (owners.len() == tids.len() && !owners.contains(&0)).then_some(owners)
}

/// A closing app must not transfer a pending click to its neighbour.
pub fn after_removal(index: usize, removed: usize) -> Option<usize> {
    match index.cmp(&removed) {
        core::cmp::Ordering::Less => Some(index),
        core::cmp::Ordering::Equal => None,
        core::cmp::Ordering::Greater => Some(index - 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(path: &str, tid: u32) -> DockItem {
        DockItem {
            name: String::new(),
            bin_path: path.into(),
            icon: None,
            icon_hires: None,
            running: tid != 0,
            tid,
            others: Vec::new(),
            pinned: true,
            ..DockItem::default()
        }
    }

    #[test]
    fn exact_owner_uses_no_filesystem_lookups_and_skips_occupied_slots() {
        let items = [
            item("/Applications/Finder.app", 0),
            item("/Applications/Terminal.app", 41),
            item("/Applications/Tools/Terminal.app", 0),
        ];
        let target = native_target(&items, "terminal", |_| panic!("scan"), |_| panic!("read"));
        assert!(matches!(target, Target::Pinned(2)));
    }

    #[test]
    fn aliases_and_unpinned_windows_resolve_once_even_with_many_pins() {
        let items: Vec<_> = (0..32)
            .map(|n| item(&format!("/Applications/Tools/Tool {n}.app"), 0))
            .collect();
        let mut scans = 0;
        for (name, path) in [
            ("tool31", "/Applications/Tools/Tool 31.app"),
            ("editor", "/System/bin/editor"),
        ] {
            let target = native_target(
                &items,
                name,
                |_| {
                    scans += 1;
                    path.into()
                },
                |_| panic!("duplicate metadata read"),
            );
            match target {
                Target::Pinned(31) => assert_eq!(name, "tool31"),
                Target::Transient(p) => assert_eq!(p, "/System/bin/editor"),
                _ => panic!("wrong pin"),
            }
        }
        assert_eq!(scans, 2);
    }

    #[test]
    fn custom_pinned_bundles_still_match_their_display_name() {
        let items = [item("/Tools/abc.app", 0)];
        let target = native_target(
            &items,
            "Example",
            |_| "/System/bin/Example".into(),
            |_| "Example".into(),
        );
        assert!(matches!(target, Target::Pinned(0)));
    }

    #[test]
    fn only_a_complete_unique_list_can_retire_existing_owners() {
        assert!(complete_list(&[1, 3, 5], 3).is_some());
        assert!(complete_list(&[], 0).is_some());
        assert!(complete_list(&[1, 3], 3).is_none());
        assert!(complete_list(&[1, 3, 5], 2).is_none());
        assert!(complete_list(&[1, 0, 3], 3).is_none());
        assert!(complete_list(&[1, 3, 1], 3).is_none());
    }

    #[test]
    fn closing_a_window_keeps_an_existing_click_target_or_cancels_it() {
        assert_eq!(after_removal(1, 2), Some(1));
        assert_eq!(after_removal(2, 2), None);
        assert_eq!(after_removal(3, 2), Some(2));
        assert_eq!(after_removal(0, 0), None);
    }
}
