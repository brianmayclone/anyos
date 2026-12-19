// SPDX-License-Identifier: MIT
//! Host-side checks of the kernel's native class and external package rules.
extern crate alloc;
#[path = "../../kernel/src/drivers/kdrv/catalog.rs"]
mod catalog;
#[path = "../../drivers/usb/class.rs"]
mod usb;
use usb::Class;

#[test]
fn most_specific_rule_wins_regardless_of_line_order() {
    let rules = catalog::parse(
        "exec=d.kdrv\ntype=storage\nmatch=1234:abcd\nmatch_class=01:08:02\nmatch_class=01:08",
    )
    .unwrap();
    assert_eq!(rules.exec, "d.kdrv");
    assert_eq!(rules.driver_type_str, "storage");
    assert_eq!(rules.rank((0x1234, 0xabcd), (1, 8, 2)), Some(3));
    assert_eq!(rules.rank((0, 0), (1, 8, 2)), Some(2));
    assert_eq!(rules.rank((0, 0), (1, 8, 1)), Some(1));
    assert_eq!(rules.rank((0, 0), (1, 6, 1)), None);
}

#[test]
fn invalid_bundles_cannot_expand_a_class_match() {
    for selector in ["01", "01:08:", "01:08:02:ff", "01:08:100"] {
        assert!(catalog::parse(&format!("exec=x\nmatch_class={selector}")).is_none());
    }
    for path in ["", ".", "../d", "nested/d", "nested\\d", "a\0b"] {
        assert!(catalog::parse(&format!("exec={path}\nmatch=1:2")).is_none());
    }
}

#[test]
fn interfaces_have_independent_probe_candidates() {
    for (triple, kind) in [
        ((3, 1, 1), Class::Hid),
        ((1, 2, 0), Class::Audio),
        ((14, 2, 1), Class::Camera),
        ((2, 2, 1), Class::Serial),
        ((2, 2, 7), Class::Other),
        ((2, 2, 0xff), Class::Rndis),
        ((2, 6, 0), Class::Ethernet),
        ((7, 1, 2), Class::Printer),
        ((7, 1, 4), Class::Other),
        ((8, 6, 0x50), Class::Storage),
        ((8, 2, 0x50), Class::Storage),
        ((8, 6, 0x62), Class::Uas),
        ((8, 1, 0x50), Class::Other),
        ((0xe0, 1, 1), Class::Bluetooth),
        ((0xe0, 1, 2), Class::Other),
        ((9, 0, 3), Class::Hub),
        ((255, 0, 0), Class::Vendor),
    ] {
        assert_eq!(Class::identify(triple.0, triple.1, triple.2), kind);
        assert!(kind.name().len() < 20);
    }
}
