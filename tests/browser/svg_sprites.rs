extern crate alloc;
#[path = "../../apps/surf/src/svg_sprites.rs"]
mod svg_sprites;
use svg_sprites::{SpriteStore, MAX_BYTES};

#[test]
fn refresh_existing_icons_after_fetch_and_preserve_sources_for_resize() {
    let mut store = SpriteStore::default();
    let request = format!("{}https://example.test/icons.svg", svg_sprites::PREFIX);
    let url = request.strip_prefix(svg_sprites::PREFIX).unwrap();
    let svg = "<svg><symbol id='icon'/></svg>";
    assert!(!store.finish(url, svg.as_bytes().to_vec()));
    assert!(store.request(url));
    assert!(!store.request(url));
    assert!(store.loaded().next().is_none());
    let before = store.revision();
    assert!(store.finish(url, svg.as_bytes().to_vec()));
    assert_ne!(before, store.revision());
    for _ in 0..2 {
        assert_eq!(store.loaded().next(), Some((url, svg)));
        assert!(!store.request(url));
    }
    store.clear();
    assert!(store.loaded().next().is_none());
    assert_eq!(store.revision(), 0);
    assert!(!store.finish(url, svg.as_bytes().to_vec()));
}

#[test]
fn malformed_and_over_budget_documents_do_not_invalidate_icons() {
    let mut store = SpriteStore::default();
    assert!(store.request("a"));
    assert!(store.request("b"));
    assert!(!store.finish("a", vec![0xff]));
    assert!(store.finish("a", b"<svg/>".to_vec()));
    let before = store.revision();
    assert!(!store.finish("a", b"<svg/>".to_vec()));
    assert!(!store.finish("b", vec![b' '; MAX_BYTES]));
    assert_eq!(store.revision(), before);
}
