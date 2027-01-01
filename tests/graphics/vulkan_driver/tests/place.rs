//! Which card belongs to a device
use libgpu::adapters::{AdapterInfo, HAS_3D, MAKER, RENDER};
use vulkan::place::{find, Said};

fn card(bdf: u16, vendor: u16, device: u16, flags: u32) -> AdapterInfo {
    AdapterInfo { bdf, vendor, device, flags, ..Default::default() }
}
fn said(vendor: u32, device: u32, at: [u32; 4]) -> Said {
    Said { vendor, device, at: Some(at) }
}

#[test]
fn a_card_is_found_where_its_driver_says() {
    let cards = [card(0, 0x1002, 1, MAKER), card(0x100, 0x10de, 2, MAKER), card(0x208, 0x10de, 2, MAKER)];
    let at = |said| find(said, false, cards.into_iter());
    assert_eq!(at(said(0x10de, 2, [0, 1, 0, 0])), Some(0x100));
    assert_eq!(at(said(0x10de, 2, [0, 2, 1, 0])), Some(0x208));
    // Place 0 is one too.
    assert_eq!(at(said(0x1002, 1, [0; 4])), Some(0));
}

#[test]
fn what_does_not_fit_is_unknown() {
    let cards = [card(0x100, 0x10de, 2, MAKER), card(0x200, 0x10de, 2, 0)];
    let at = |said| find(said, false, cards.into_iter());
    for wrong in [
        said(0x1002, 2, [0, 1, 0, 0]),
        said(0x10de, 3, [0, 1, 0, 0]),
        said(0x10de, 2, [0, 3, 0, 0]),
        said(0x10de, 2, [1, 1, 0, 0]),
        said(0x10de, 2, [0, 257, 0, 0]),
        said(0x10de, 2, [0, 0, 32, 0]),
        said(0x10de, 2, [0, 0, 0, 256]),
        // The driver of its maker does not run this one.
        said(0x10de, 2, [0, 2, 0, 0]),
        Said { vendor: 0x10de, device: 2, at: None },
    ] {
        assert_eq!(at(wrong), None);
    }
}

#[test]
fn a_virtual_card_is_not_the_one_of_its_host() {
    let host = said(0x10de, 2, [0, 1, 0, 0]);
    let seen = [card(0x100, 0x10de, 2, MAKER), card(0x10, 0x1af4, 0x1050, RENDER | HAS_3D)];
    assert_eq!(find(host, true, seen[1..].iter().copied()), Some(0x10));
    assert_eq!(find(host, true, seen.into_iter()), None);
    assert_eq!(find(host, true, seen[..1].iter().copied()), None);
    let two = [seen[1], card(0x18, 0x1af4, 0x1050, RENDER | HAS_3D)];
    assert_eq!(find(host, true, two.into_iter()), None);
}

#[test]
fn the_only_card_with_its_numbers_needs_no_slot() {
    let cards = [card(0x40, 0x10de, 2, MAKER), card(0x10, 0x8086, 3, MAKER), card(0x18, 0x1002, 4, 0)];
    let at = |said| find(said, false, cards.into_iter());
    for slot in [None, Some([0, 1, 0, 0]), Some([7, 0, 8, 0])] {
        assert_eq!(at(Said { vendor: 0x10de, device: 2, at: slot }), Some(0x40));
        // The driver of its maker does not run this one.
        assert_eq!(at(Said { vendor: 0x1002, device: 4, at: slot }), None);
        assert_eq!(at(Said { vendor: 0x10de, device: 3, at: slot }), None);
    }
}
