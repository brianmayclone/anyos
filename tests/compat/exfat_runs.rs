//! rustc --edition 2021 --test tests/compat/exfat_runs.rs -o build/exfat-runs
extern crate alloc;

#[path = "../../kernel/src/fs/exfat/runs.rs"]
mod runs;

#[test]
fn empty_single_then_fragmented() {
    let mut plan = runs::Runs::default();
    assert!(plan.is_empty());
    let mut expected = Vec::new();
    for i in 0..257 {
        let run = (30_000 - 100 * i, i % 23 + 1);
        plan.push(run);
        expected.push(run);
        assert_eq!(&*plan, &expected[..]);
    }
}
