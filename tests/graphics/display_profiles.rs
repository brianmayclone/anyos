//! Host tests for live output references and persisted monitor combinations.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../system/daemons/displayd/src/keys.rs"]
mod keys;
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/gpu/output.rs"]
mod output;
#[path = "../../system/daemons/displayd/src/profiles.rs"]
mod profiles;
use profiles::Profiles;
#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfValue {
    Bool(bool),
    Int(i64),
    String(String),
}
fn topology(ports: &[(u32, u64, u64)]) -> Profiles {
    Profiles::new(ports.to_vec())
}
#[test]
fn old_pair_layout_is_preserved_in_both_connection_orders() {
    let h = 17;
    let pair = [(0, h), (1, h)];
    let canonical = output::SettingsKeys::new().assign(&pair);
    for first in 0..2 {
        let mut state = output::SettingsKeys::new();
        let alone = state.assign(&[pair[first]])[0];
        let single = topology(&[(pair[first].0, alone, h)]);
        assert_eq!(single.stored(alone), Some(h));
        assert_eq!(single.hash, keys::compute_setup_hash(&[h]));

        let both = state.assign(&pair);
        assert_eq!(both[first], alone);
        let joined = topology(&[(0, both[0], h), (1, both[1], h)]);
        assert_eq!(joined.hash, keys::compute_setup_hash(&canonical[..2]));
        for i in 0..2 {
            assert_eq!(joined.stored(both[i]), Some(canonical[i]));
            assert_eq!(joined.live(canonical[i]), Some(both[i]));
            assert!(!joined.keep_running(&single, both[i]));
        }
    }
}

#[test]
fn surviving_twin_keeps_live_settings_and_uses_legacy_single_setup() {
    let h = 17;
    let pair = [(0, h), (1, h)];
    for keep in 0..2 {
        let mut state = output::SettingsKeys::new();
        let both = state.assign(&pair);
        let initial = topology(&[(0, both[0], h), (1, both[1], h)]);
        let remaining = state.assign(&[pair[keep]])[0];
        let single = topology(&[(pair[keep].0, remaining, h)]);
        assert_eq!(remaining, both[keep]);
        assert!(single.keep_running(&initial, remaining));
        assert_eq!(single.hash, keys::compute_setup_hash(&[h]));
        assert_eq!(single.stored(remaining), Some(h));
        assert_eq!(single.live(h), Some(remaining));
        assert_eq!(single.stored(both[1 - keep]), None);

        let back = state.assign(&pair);
        let restored = topology(&[(0, back[0], h), (1, back[1], h)]);
        assert_eq!(restored.hash, initial.hash);
        for i in 0..2 {
            assert!(!restored.keep_running(&single, back[i]));
            assert_eq!(restored.live(both[i]), Some(back[i]));
        }
    }
}

#[test]
fn different_panels_use_saved_setup_and_follow_port_switch() {
    let mut state = output::SettingsKeys::new();
    let both = state.assign(&[(0, 17), (1, 23)]);
    let joined = topology(&[(0, both[0], 17), (1, both[1], 23)]);
    assert_eq!(joined.hash, keys::compute_setup_hash(&[17, 23]));
    for h in [17, 23] {
        assert_eq!(joined.stored(h), Some(h));
        assert_eq!(joined.live(h), Some(h));
    }
    let one = state.assign(&[(1, 23)])[0];
    let single = topology(&[(1, one, 23)]);
    assert!(!single.keep_running(&joined, one));
    state.assign(&[]);
    let moved = state.assign(&[(4, 23)])[0];
    let next = topology(&[(4, moved, 23)]);
    assert_eq!(next.hash, single.hash);
    assert_eq!(next.stored(moved), Some(23));
    assert_eq!(next.live(23), Some(moved));
}

#[test]
fn old_display_list_without_raw_hash_uses_live_ids_and_rejects_unknown_refs() {
    let ids = output::SettingsKeys::new().assign(&[(0, 17), (1, 17)]);
    let old = topology(&[(0, ids[0], 0), (1, ids[1], 0)]);
    assert_eq!(old.hash, keys::compute_setup_hash(&ids[..2]));
    for &id in &ids[..2] {
        assert_eq!(old.stored(id), Some(id));
        assert_eq!(old.live(id), Some(id));
    }
    for missing in [0, 99] {
        assert_eq!(old.stored(missing), None);
        assert_eq!(old.live(missing), None);
    }
}

use keys::{edid_hex, output_key, setup_key, setup_output_key};
use ConfValue::{Bool, Int, String as Text};
type Registry = std::collections::BTreeMap<String, ConfValue>;
fn legacy(h: u64, b: u64) -> Registry {
    let one = keys::compute_setup_hash(&[h]);
    let pair = keys::compute_setup_hash(&[h, b]);
    Registry::from([
        (setup_key(&one, "edids"), Text(edid_hex(h))),
        (
            setup_output_key(&one, &edid_hex(h), "scale_percent"),
            Int(125),
        ),
        (
            setup_key(&pair, "edids"),
            Text(format!("{},{}", edid_hex(h), edid_hex(b))),
        ),
        (
            setup_output_key(&pair, &edid_hex(h), "scale_percent"),
            Int(200),
        ),
        (
            setup_output_key(&pair, &edid_hex(b), "scale_percent"),
            Int(100),
        ),
        (
            setup_output_key(&pair, &edid_hex(b), "mirror_of"),
            Text(edid_hex(h)),
        ),
        ("config/global/primary_edid_hash".into(), Text(edid_hex(h))),
    ])
}
fn scale(id: u64) -> String {
    output_key(&edid_hex(id), "scale_percent")
}
#[test]
fn save_after_removal_changes_only_the_single_profile() {
    for edit in [false, true] {
        let h = 17;
        let mut keys = output::SettingsKeys::new();
        let alone = topology(&[(0, keys.assign(&[(0, h)])[0], h)]);
        let both = keys.assign(&[(0, h), (1, h)]);
        let b = both[1];
        let pair = topology(&[(0, h, h), (1, b, h)]);
        let mut db = legacy(h, b);
        let before = db.clone();
        let a = alone.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
        assert!(a.contains(&(scale(h), Int(125))));
        let ab = pair.load(&alone, &a, |k| db.get(k).cloned());
        assert!(ab.contains(&(scale(h), Int(200))));
        assert!(ab.contains(&(scale(b), Int(100))));
        let single = topology(&[(1, keys.assign(&[(1, h)])[0], h)]);
        let warm = single.load(&pair, &ab, |k| db.get(k).cloned());
        assert!(warm.contains(&(scale(b), Int(100))));
        assert_eq!(db, before);
        if edit {
            db.extend(
                single
                    .edit(
                        Some(b),
                        &vec![
                            (scale(b), Int(150)),
                            (output_key(&edid_hex(b), "mirror_of"), Text(String::new())),
                        ],
                        None,
                    )
                    .unwrap(),
            );
            db.extend(
                single
                    .edit(
                        None,
                        &vec![
                            ("config/global/primary_edid_hash".into(), Text(edid_hex(b))),
                            ("config/global/mirror_mode".into(), Bool(false)),
                        ],
                        None,
                    )
                    .unwrap(),
            );
        }
        let mut restarted = output::SettingsKeys::new();
        let cold = topology(&[(1, restarted.assign(&[(1, h)])[0], h)]);
        let restored = cold.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
        assert!(restored.contains(&(scale(h), Int(if edit { 150 } else { 125 }))));
        let ids = restarted.assign(&[(0, h), (1, h)]);
        let joined = topology(&[(0, ids[0], h), (1, ids[1], h)]);
        let final_view = joined.load(&cold, &restored, |k| db.get(k).cloned());
        assert!(final_view.contains(&(scale(ids[0]), Int(200))));
        assert!(final_view.contains(&(scale(ids[1]), Int(100))));
        assert!(final_view.contains(&(
            "config/global/primary_edid_hash".into(),
            Text(edid_hex(ids[0]))
        )));
        assert!(final_view.contains(&(
            output_key(&edid_hex(ids[1]), "mirror_of"),
            Text(edid_hex(ids[0]))
        )));
        let prefix = setup_key(&single.hash, "");
        db.retain(|k, _| !edit || !k.starts_with(&prefix));
        let mut expected = before;
        expected.retain(|k, _| !edit || !k.starts_with(&prefix));
        assert_eq!(db, expected);
    }
}

#[test]
fn legacy_live_values_precede_the_shared_default_without_copying() {
    let h = 17;
    let b = output::SettingsKeys::new().assign(&[(0, h), (1, h)])[1];
    let pair = topology(&[(0, h, h), (1, b, h)]);
    let mut db = Registry::from([(scale(h), Int(200)), (scale(b), Int(100))]);
    let read = |db: &Registry| pair.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    let first = read(&db);
    assert!(first.contains(&(scale(h), Int(200))));
    assert!(first.contains(&(scale(b), Int(100))));
    db.remove(&scale(b));
    let one = keys::compute_setup_hash(&[h]);
    db.insert(
        setup_output_key(&one, &edid_hex(h), "scale_percent"),
        Int(125),
    );
    let inherited = read(&db);
    for id in [h, b] {
        assert!(inherited.contains(&(scale(id), Int(125))));
    }
    assert_eq!(db.len(), 2);
}

#[test]
fn wrong_index_and_missing_or_self_references_do_not_bind() {
    let h = 17;
    let b = output::SettingsKeys::new().assign(&[(0, h), (1, h)])[1];
    let pair = topology(&[(0, h, h), (1, b, h)]);
    let mut db = legacy(h, b);
    let primary = "config/global/primary_edid_hash".to_string();
    let mirror = output_key(&edid_hex(b), "mirror_of");
    db.insert(
        setup_key(&pair.hash, "edids"),
        Text(format!("{},{}", edid_hex(h), edid_hex(42))),
    );
    let unknown = pair.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    assert!(unknown.contains(&(primary.clone(), Text(String::new()))));
    assert!(unknown.contains(&(mirror.clone(), Text(String::new()))));
    assert!(pair
        .edit(Some(999), &vec![(scale(999), Int(100))], None)
        .is_none());
    assert!(pair
        .edit(None, &vec![(primary, Text(edid_hex(999)))], None)
        .is_none());
    db = legacy(h, b);
    db.insert(
        setup_output_key(&pair.hash, &edid_hex(b), "mirror_of"),
        Text(edid_hex(b)),
    );
    let invalid = pair.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    assert!(invalid.contains(&(mirror, Text(String::new()))));
}
#[test]
fn three_panels_roundtrip_all_join_orders() {
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let assign = |order: [u32; 3]| {
        let mut k = output::SettingsKeys::new();
        let mut ports = vec![];
        let mut ids = [0; output::MAX_OUTPUTS];
        for p in order {
            ports.push((p, 17));
            ports.sort();
            ids = k.assign(&ports);
        }
        (
            topology(&[(0, ids[0], 17), (1, ids[1], 17), (2, ids[2], 17)]),
            ids,
        )
    };
    for source in orders {
        let (from, ids) = assign(source);
        for primary in 0..3 {
            let mut db = Registry::new();
            let key = "config/global/primary_edid_hash".to_string();
            db.extend(
                from.edit(
                    None,
                    &vec![(key.clone(), Text(edid_hex(ids[primary])))],
                    Some(ids[0]),
                )
                .unwrap(),
            );
            for slot in 0..3 {
                let changes = vec![
                    (scale(ids[slot]), Int(100 + slot as i64 * 25)),
                    (
                        output_key(&edid_hex(ids[slot]), "mirror_of"),
                        Text(if slot == primary {
                            String::new()
                        } else {
                            edid_hex(ids[primary])
                        }),
                    ),
                ];
                db.extend(from.edit(Some(ids[slot]), &changes, None).unwrap());
            }
            for target in orders {
                let (to, now) = assign(target);
                let loaded = to.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
                assert!(loaded.contains(&(key.clone(), Text(edid_hex(now[primary])))));
                for slot in 0..3 {
                    assert!(loaded.contains(&(scale(now[slot]), Int(100 + slot as i64 * 25))));
                    assert!(loaded.contains(&(
                        output_key(&edid_hex(now[slot]), "mirror_of"),
                        Text(if slot == primary {
                            String::new()
                        } else {
                            edid_hex(now[primary])
                        })
                    )));
                }
            }
        }
    }
}
#[test]
fn malformed_single_index_does_not_bleed_into_pair() {
    let h = 17;
    let one = keys::compute_setup_hash(&[h]);
    let b = output::SettingsKeys::new().assign(&[(0, h), (1, h)])[1];
    let pair = topology(&[(0, h, h), (1, b, h)]);
    let mut db = Registry::new();
    db.insert(setup_key(&one, "edids"), Text(edid_hex(42)));
    db.insert(
        setup_output_key(&one, &edid_hex(h), "scale_percent"),
        Int(225),
    );
    let result = pair.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    assert!(!result.contains(&(scale(h), Int(225))));
}

#[test]
fn first_scale_edit_cannot_reactivate_an_unrelated_global_primary() {
    // Port 1 was connected first. Port 0 is now primary, but its live key
    // differs from its stored key. The old global preference points to C.
    let mut keys = output::SettingsKeys::new();
    keys.assign(&[(1, 17)]);
    let live = keys.assign(&[(0, 17), (1, 17), (2, 23)]);
    let first = topology(&[(0, live[0], 17), (1, live[1], 17), (2, 23, 23)]);
    let global = "config/global/primary_edid_hash".to_string();
    let mut db = Registry::from([(global.clone(), Text(edid_hex(23)))]);
    let current = first.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    assert!(current.contains(&(global.clone(), Text(String::new()))));
    db.extend(
        first
            .edit(Some(23), &vec![(scale(23), Int(150))], Some(live[0]))
            .unwrap(),
    );
    let cold = output::SettingsKeys::new().assign(&[(0, 17), (1, 17), (2, 23)]);
    let restarted = topology(&[(0, cold[0], 17), (1, cold[1], 17), (2, 23, 23)]);
    let view = restarted.load(&Profiles::default(), &vec![], |k| db.get(k).cloned());
    assert!(view.contains(&(global.clone(), Text(edid_hex(cold[0])))));
    assert!(view.contains(&(scale(23), Int(150))));
    assert_eq!(db[&global], Text(edid_hex(23)));
}
