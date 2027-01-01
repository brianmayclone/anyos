//! rustc --edition 2021 --test tests/compat/store_market.rs -o /tmp/store-market-test
//! Exercise the real Windows edition selection and cross-platform grouping
//! without starting the Store, accessing an account or downloading installers.
extern crate alloc;

#[path = "../../apps/store/src/catalog.rs"]
mod catalog;
#[path = "../../apps/store/src/grouping.rs"]
mod grouping;
#[path = "../../apps/store/src/identity.rs"]
mod identity;
#[path = "../../apps/store/src/windows_choices.rs"]
mod windows_choices;

use identity::Platform::{Linux, Windows};
use windows_choices::{choose, snapshot_available, Offer};

const TESTED: &str = include_str!("../../apps/store/catalog.tsv");
const DEBIAN: &str = include_str!("../../apps/store/debian.tsv");
const WINGET: &str = include_str!("../../libs/libmsstore/winget/catalog.tsv");
const PUTTY: &str = "PuTTY.PuTTY";
const STORE_PUTTY: &str = "XPFNZKSKLBP7RJ";

fn available<'a>(id: &'a str, version: &'a str) -> Offer<'a> {
    Offer {
        id,
        version,
        installable: true,
    }
}

fn receipt(id: &str, version: &str, path: &str) -> (String, String, String) {
    (id.into(), version.into(), path.into())
}

#[test]
fn live_putty_replaces_uninstalled_snapshot_and_groups_with_linux() {
    let mut offers: Vec<_> = WINGET
        .lines()
        .map(|line| {
            let mut fields = line.split('\t');
            available(fields.next().unwrap(), fields.next().unwrap())
        })
        .filter(|p| snapshot_available(p.id, p.version))
        .collect();
    let count = offers.len();
    assert!(offers.iter().any(|o| o.id == PUTTY));
    offers.push(available(STORE_PUTTY, "0.85"));
    let choices = choose(&offers, &[]);
    assert_eq!(choices.len(), count);
    assert!(choices.iter().any(|c| c.index == count));
    assert!(choices.iter().all(|c| c.bundle.is_none() && !c.outdated));

    let mut rows: Vec<_> = choices
        .iter()
        .map(|choice| grouping::Offer {
            platform: Windows,
            id: offers[choice.index].id,
            level: None,
            eligible: true,
            rank: Some(0),
        })
        .collect();
    rows.push(grouping::Offer {
        platform: Linux,
        id: "putty",
        level: None,
        eligible: true,
        rank: Some(0),
    });
    let groups = grouping::group(&rows);
    assert_eq!(groups.len(), count);
    let joined = groups.iter().find(|g| g.selected == count).unwrap();
    assert_eq!(joined.variants.len(), 2);
    assert_eq!(rows[joined.variants[1]].id, STORE_PUTTY);
}

#[test]
fn codeblocks_search_joins_only_the_two_reviewed_editions() {
    let linux = catalog::search_debian(DEBIAN, &[], "code::blocks");
    let ide = linux.iter().find(|app| app.id == "codeblocks").unwrap();
    let windows = "XPDM24HMT29WSS";
    let offers = [
        grouping::Offer {
            platform: Windows,
            id: windows,
            level: identity::evidence(Windows, windows, "25.03"),
            eligible: true,
            rank: Some(0),
        },
        grouping::Offer {
            platform: Linux,
            id: &ide.id,
            level: Some(1),
            eligible: true,
            rank: Some(0),
        },
    ];
    let groups = grouping::search(&offers, "code::blocks");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].variants, [1, 0]);
    assert_eq!(groups[0].selected, 1);
    assert_eq!(offers[0].level, None);
    assert_eq!(identity::category(Windows, windows), Some("dev"));
}

#[test]
fn unsupported_store_package_never_displaces_installable_inkscape() {
    let store = Offer {
        id: "9PD9BHGLFC7H",
        version: "Unknown",
        installable: false,
    };
    let offers = [available("Inkscape.Inkscape", "1.4.5"), store];
    let choice = choose(&offers, &[]);
    assert_eq!(choice.len(), 1);
    assert_eq!(choice[0].index, 0);
    // Without an alternative it remains visible as informational only.
    assert_eq!(choose(&offers[1..], &[]).len(), 1);
}

#[test]
fn update_is_numeric_installable_and_from_exact_receipt() {
    let installed = [receipt(PUTTY, "0.84", "/Applications/PuTTY.app")];
    let offers = [
        available(PUTTY, "0.84"),
        available(STORE_PUTTY, "1.20"),
        available(PUTTY, "0.84.0"),
        available(PUTTY, "Unknown"),
        Offer {
            id: PUTTY,
            version: "1.2",
            installable: false,
        },
        available(PUTTY, "0.86"),
        available(PUTTY, "0.85"),
    ];
    let before = choose(&offers[..5], &installed);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].index, 0);
    assert!(!before[0].outdated);
    let after = choose(&offers, &installed);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].index, 5);
    assert!(after[0].outdated);
    assert_eq!(after[0].bundle, Some("/Applications/PuTTY.app"));
}

#[test]
fn two_installed_products_keep_their_own_shortcuts() {
    let installed = [
        receipt(PUTTY, "0.84", "local.app"),
        receipt(STORE_PUTTY, "0.85", "store.app"),
    ];
    let offers = [
        available(PUTTY, "0.84"),
        available(STORE_PUTTY, "0.85"),
        available(PUTTY, "0.85"),
    ];
    let result = choose(&offers, &installed);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].bundle, Some("local.app"));
    assert!(result[0].outdated);
    assert_eq!(result[1].bundle, Some("store.app"));
    assert!(!result[1].outdated);
}

#[test]
fn unmapped_products_merge_only_by_exact_id() {
    let installed = [receipt("org.wxe.putty", "0.81", "shortcut.app")];
    let offers = [
        available("7zip.7zip", "26.06"),
        available("Notepad++.Notepad++", "8.9.9.1"),
        available("7zip.7zip", "26.06"),
        available(PUTTY, "0.85"),
    ];
    let rows = choose(&offers, &installed);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.bundle.is_none() && !row.outdated));
}

#[test]
fn failed_powertoys_setup_keeps_the_shortcut_and_skips_only_that_update() {
    let id = "XP89DCGQ3K6VLD";
    let saved = [receipt(id, "0.103.3621.0", "/Applications/PowerToys.app")];
    let failed = choose(&[available(id, "0.103.3622.0")], &saved);
    assert_eq!(failed[0].bundle, Some("/Applications/PowerToys.app"));
    assert!(!failed[0].outdated);
    assert!(choose(&[available(id, "0.103.3623.0")], &saved)[0].outdated);
}

#[test]
fn blocked_snapshots_do_not_remove_existing_shortcuts() {
    assert!(!snapshot_available("VideoLAN.VLC", "3.0.24"));
    assert!(!snapshot_available("Inkscape.Inkscape", "1.4.4"));
    assert!(snapshot_available("Inkscape.Inkscape", "1.4.5"));
    let saved = [receipt("VideoLAN.VLC", "3.0.24", "/Applications/VLC.app")];
    let choice = choose(&[available("VideoLAN.VLC", "3.0.24")], &saved);
    assert_eq!(choice[0].bundle, Some("/Applications/VLC.app"));
}

#[test]
fn pending_updates_follow_each_edition_across_catalog_reordering() {
    use identity::Platform::Mac;
    // The highest-rated edition is already current. Both other editions
    // have updates. Completing one must leave the other as the row action.
    let mut offers = [
        grouping::Offer { platform: Linux, id: "inkscape", level: Some(3), eligible: false, rank: Some(0) },
        grouping::Offer { platform: Mac, id: "org.inkscape.Inkscape", level: Some(2), eligible: true, rank: Some(0) },
        grouping::Offer { platform: Windows, id: "Inkscape.Inkscape", level: None, eligible: true, rank: Some(0) },
    ];
    for expected in [Mac, Windows] {
        let rows = grouping::group(&offers);
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(offers[row.selected].platform, expected);
        let cards: Vec<_> = row.variants.iter().map(|&i| offers[i].platform).collect();
        assert_eq!(cards, [Linux, Mac, Windows]);
        offers[row.selected].eligible = false;
        offers.reverse();
    }
    assert!(grouping::group(&offers).is_empty());
    // The open detail page still has all three cards after the final update.
    let editions = offers.iter().map(|o| (o.platform, o.id, o.level));
    let unrelated = (Windows, "inkscape", Some(3));
    let cards = grouping::catalog_variants("inkscape", editions.chain([unrelated]));
    assert_eq!(cards, [0, 1, 2]);
}
