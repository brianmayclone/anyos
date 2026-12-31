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
    let outputs = (0..MAX_OUTPUTS).map(|id| (id as u32, 99)).collect::<Vec<_>>();
    let mut all = keys(&outputs);
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), MAX_OUTPUTS);
    assert_ne!(all[0], 0);
}
