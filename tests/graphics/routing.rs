//! rustc --edition 2021 --test tests/graphics/routing.rs
extern crate alloc;
#[path = "../../drivers/gpu/routing.rs"]
mod routing;
use routing::{bdf, Routes};

#[test]
fn pci_addresses_include_bus_slot_and_function() {
    assert_eq!(bdf(0, 0, 0), 0);
    assert_eq!(bdf(255, 31, 7), 0xffff);
    assert_ne!(bdf(0, 3, 0), bdf(0, 3, 1));
    assert_ne!(bdf(0, 3, 0), bdf(1, 3, 0));
}

#[test]
fn probe_then_prefer_then_pin() {
    let mut routes = Routes::new();
    assert_eq!(routes.get(1, true), (true, false));
    assert!(routes.choose(1, Some(false)));
    assert_eq!(routes.pin(1, true), Some(false));
    assert!(!routes.choose(1, None));
    assert!(!routes.choose(1, Some(true)));
    assert_eq!(routes.pin(1, true), Some(false));
    assert_eq!(routes.pin(2, true), Some(true));
    assert_eq!(routes.pin(2, false), Some(true));
    assert_eq!(routes.retire(1), Some(false));
    assert_eq!(routes.retire(1), None);
    assert_eq!(routes.get(2, true), (true, true));
    assert!(routes.choose(1, Some(true)));
    assert_eq!(routes.retire(1), Some(true));
    assert_eq!(routes.retire(2), Some(true));
}

#[test]
fn video_tracking_and_auto_restore_do_not_bind_a_renderer() {
    let mut routes = Routes::new();
    routes.track(1);
    assert!(routes.choose(1, Some(true)));
    routes.track(1);
    assert_eq!(routes.get(1, false), (true, false));
    assert!(routes.choose(1, None));
    assert_eq!(routes.get(1, false), (false, false));
    assert_eq!(routes.get(1, true), (true, false));
    assert_eq!(routes.pin(1, false), Some(false));
    routes.track(1);
    assert_eq!(routes.get(1, true), (false, true));
    assert!(!routes.choose(0, Some(false)));
    assert_eq!(routes.pin(0, false), None);
}

#[test]
fn many_owners_retire_independently() {
    let mut routes = Routes::new();
    for i in 1..=512 {
        assert_eq!(routes.pin(i, i % 2 == 0), Some(i % 2 == 0));
    }
    for i in (1..=512).step_by(2) {
        assert_eq!(routes.retire(i), Some(false));
    }
    for i in (2..=512).step_by(2) {
        assert_eq!(routes.retire(i), Some(true));
    }
    assert_eq!(routes.retire(2), None);
}
