//! rustc --edition 2021 --test tests/compat/linux_path_cache.rs
extern crate alloc;
#[path = "../../kernel/src/syscall/linux/path/cache.rs"]
mod cache;
use cache::Cache;

#[test]
fn collision_update_and_invalidation_preserve_other_roots_and_modes() {
    type Paths = Cache<(&'static str, &'static str, bool, i32), 1>;
    let mut paths = Paths::new();
    let i = Paths::bucket("/app");
    let insert = |paths: &mut Paths, item| {
        paths.insert(i, item, |a, b| a.0 == b.0 && a.1 == b.1 && a.2 == b.2);
    };
    insert(&mut paths, ("a", "/app", true, 1));
    insert(&mut paths, ("b", "/app", true, 2));
    insert(&mut paths, ("a", "/app", false, 3));
    insert(&mut paths, ("a", "/other", true, 4));
    insert(&mut paths, ("a", "/app", true, 5));
    assert_eq!(paths.entries(i).len(), 4);
    assert_eq!(paths.entries(i)[0].3, 5);
    paths.retain(|entry| entry.0 != "a" || entry.1 != "/app");
    assert_eq!(
        paths.entries(i),
        &[("b", "/app", true, 2), ("a", "/other", true, 4)]
    );
}

#[test]
fn bounded_eviction_and_cross_bucket_purge() {
    let mut paths = Cache::<usize, 2>::new();
    paths.insert(1, 21, |a, b| a == b);
    for n in 0..20 {
        paths.insert(0, n, |a, b| a == b);
    }
    assert_eq!(paths.entries(0), &[12, 13, 14, 15, 16, 17, 18, 19]);
    assert_eq!(paths.entries(1), &[21]);
    paths.retain(|n| n % 2 == 0);
    assert_eq!(paths.entries(0), &[12, 14, 16, 18]);
    assert!(paths.entries(1).is_empty());
}
