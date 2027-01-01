//! Host tests for displayd configuration keys, without a GPU.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/gpu/output.rs"]
mod output;
use output::{edid_hash, settings_key, MAX_OUTPUTS};

fn keys(outputs: &[(u32, u64)]) -> Vec<u64> {
    let mut result = Vec::new();
    for &(id, hash) in outputs {
        let next = settings_key(hash, id, |key| result.contains(&key));
        result.push(next);
    }
    result
}

#[test]
fn existing_single_and_distinct_monitors_keep_their_keys() {
    assert_eq!(keys(&[(4, 17)]), [17]);
    assert_eq!(keys(&[(1, 23), (0, 17)]), [23, 17]);
    assert_eq!(keys(&[(0, 0), (1, 0)]), [0, 0]);
}

#[test]
fn equal_panels_keep_independent_scales_when_enumerated_again() {
    let hash = edid_hash(&[42; 128]);
    let pair = [(0, hash), (1, hash)];
    let first = keys(&pair);
    let config = std::collections::BTreeMap::from([(first[0], 200), (first[1], 100)]);
    let again = keys(&pair);
    assert_eq!((config[&again[0]], config[&again[1]]), (200, 100));
    assert_eq!(again[0], hash);
    assert_ne!(again[1], 0);
    assert_ne!(again[1], keys(&[(0, hash), (2, hash)])[1]);
}

#[test]
fn collision_with_an_earlier_key_is_resolved() {
    let other = keys(&[(0, 17), (2, 17)])[1];
    let actual = keys(&[(0, 17), (1, other), (2, 17)]);
    assert_eq!(&actual[..2], &[17, other]);
    assert!(![0, 17, other].contains(&actual[2]));
}

#[test]
fn every_identical_scanout_has_a_nonzero_key() {
    let outputs = (0..MAX_OUTPUTS)
        .map(|id| (id as u32, 99))
        .collect::<Vec<_>>();
    let mut all = keys(&outputs);
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), MAX_OUTPUTS);
    assert_ne!(all[0], 0);
}

#[test]
fn saving_the_remaining_twin_does_not_change_the_other_profile() {
    let hash = edid_hash(&[42; 128]);
    let pair = [(0, hash), (1, hash)];
    for keep in 0..2 {
        let mut state = output::SettingsKeys::new();
        let initial = state.assign(&pair);
        assert_eq!(&initial[..2], keys(&pair).as_slice());
        let mut scales = std::collections::BTreeMap::from([(initial[0], 200), (initial[1], 100)]);
        let remaining = state.assign(&[pair[keep]])[0];
        assert_eq!(remaining, initial[keep]);
        scales.insert(remaining, 150);
        let back = state.assign(&pair);
        assert_eq!(&back[..2], &initial[..2]);
        assert_eq!(scales[&back[keep]], 150);
        assert_eq!(scales[&back[1 - keep]], [200, 100][1 - keep]);
    }
}

#[test]
fn lower_numbered_twin_cannot_take_a_connected_outputs_key() {
    let mut state = output::SettingsKeys::new();
    let b = state.assign(&[(1, 17)])[0];
    assert_eq!(b, 17);
    let joined = state.assign(&[(0, 17), (1, 17)]);
    assert_eq!(joined[1], b);
    assert!(![0, b].contains(&joined[0]));
    let reversed = state.assign(&[(1, 17), (0, 17)]);
    assert_eq!(&reversed[..2], &[b, joined[0]]);
}

#[test]
fn single_monitor_keeps_legacy_profile_after_port_change() {
    let mut state = output::SettingsKeys::new();
    assert_eq!(state.assign(&[(0, 17)])[0], 17);
    state.assign(&[]);
    assert_eq!(state.assign(&[(4, 17)])[0], 17);
    assert_eq!(state.assign(&[(1, 17)])[0], 17);
}

#[test]
fn swapping_distinct_panels_follows_their_edids() {
    let mut state = output::SettingsKeys::new();
    assert_eq!(&state.assign(&[(0, 17), (1, 23)])[..2], &[17, 23]);
    assert_eq!(&state.assign(&[(0, 23), (1, 17)])[..2], &[23, 17]);
}

#[test]
fn incoming_hash_collision_cannot_displace_a_retained_twin() {
    let mut state = output::SettingsKeys::new();
    let old = state.assign(&[(0, 17), (2, 17)]);
    let collision = old[1];
    let now = state.assign(&[(0, 17), (1, collision), (2, 17)]);
    assert_eq!([now[0], now[2]], [17, collision]);
    assert!(![0, 17, collision].contains(&now[1]));
    assert_eq!(state.assign(&[(1, collision), (2, 17)])[1], collision);
}

#[test]
fn all_twin_keys_survive_rotated_enumeration() {
    let mut state = output::SettingsKeys::new();
    let mut outputs = (0..MAX_OUTPUTS).map(|i| (i as u32, 99)).collect::<Vec<_>>();
    let original = state.assign(&outputs);
    for _ in 0..MAX_OUTPUTS {
        outputs.rotate_left(1);
        let current = state.assign(&outputs);
        for (i, &(port, _)) in outputs.iter().enumerate() {
            assert_eq!(current[i], original[port as usize]);
        }
    }
}

#[test]
fn no_history_after_last_disconnect_or_cold_start() {
    let mut state = output::SettingsKeys::new();
    let pair = [(0, 17), (1, 17)];
    let b = state.assign(&pair)[1];
    assert_ne!(b, 17);
    assert_eq!(state.assign(&pair[1..])[0], b);
    state.assign(&[]);
    assert_eq!(state.assign(&pair[1..])[0], 17);
    assert_eq!(output::SettingsKeys::new().assign(&pair[1..])[0], 17);
}
