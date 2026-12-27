//! Which size of the shadow map is used.
#[path = "../../libs/libgl/src/shadow_size.rs"]
mod shadow_size;
use shadow_size::MapSize;

#[test]
fn only_a_driver_gets_a_large_map() {
    let mut s = MapSize::new();
    assert_eq!((s.now(true), s.now(false)), (1024, 1024));
    s.wish(2048);
    assert_eq!((s.now(true), s.now(false)), (2048, 1024));
    for odd in [0, 512, 1500, 8192, u32::MAX] {
        s.wish(odd);
        assert_eq!(s.now(true), 2048, "{odd}");
    }
}

#[test]
fn a_refused_size_is_not_tried_again() {
    let mut s = MapSize::new();
    s.wish(4096);
    assert!(s.refused());
    s.wish(4096);
    assert_eq!(s.now(true), 1024);
    assert!(!s.refused(), "nothing smaller is left");
}
