// SPDX-License-Identifier: MIT
//! Host-side checks of the kernel's native class and external package rules.
extern crate alloc;
#[allow(dead_code)]
#[path = "../../kernel/src/drivers/kdrv/abi.rs"]
mod abi;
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
        ((2, 13, 0), Class::Ncm),
        ((2, 13, 1), Class::Other),
        ((7, 1, 2), Class::Printer),
        ((7, 1, 4), Class::Other),
        ((8, 6, 0x50), Class::Storage),
        ((8, 2, 0x50), Class::Storage),
        ((8, 6, 0x62), Class::Uas),
        ((8, 1, 0x50), Class::Other),
        ((0xe0, 1, 1), Class::Bluetooth),
        ((0xe0, 1, 2), Class::Other),
        ((0xe0, 1, 3), Class::Rndis),
        ((9, 0, 3), Class::Hub),
        ((255, 0, 0), Class::Vendor),
    ] {
        assert_eq!(Class::identify(triple.0, triple.1, triple.2), kind);
        assert!(kind.name().len() < 20);
    }
}

#[test]
fn legacy_packages_defer_to_image_and_explicit_abi_must_match() {
    let legacy = catalog::parse("exec=d\nmatch=1:2").unwrap();
    assert!(legacy.accepts_image(1) && legacy.accepts_image(2));
    let explicit = catalog::parse("exec=d\nmatch=1:2\nabi=1.0").unwrap();
    assert!(explicit.accepts_image(1));
    assert!(!explicit.accepts_image(2));
    #[cfg(target_arch = "x86_64")]
    {
        let sample = catalog::parse(include_str!(
            "../../examples/drivers/pci_identity/Info.conf"
        ))
        .unwrap();
        assert!(sample.accepts_image(2));
        assert!(!sample.accepts_image(1));
    }
}

#[test]
fn unsupported_incomplete_and_conflicting_metadata_is_skipped() {
    for metadata in [
        "schema=3",
        "schema=2\nabi=2",
        "schema=2\narch=x86_64",
        "arch=aarch64",
        "abi=2.1",
        "abi=3",
        "abi=",
        "abi=1\nabi=2",
        "arch=x86_64\narch=x86_64",
        "schema=1\nschema=1",
        "exec=second",
    ] {
        assert!(
            catalog::parse(&format!("exec=d\nmatch=1:2\n{metadata}")).is_none(),
            "{metadata}"
        );
    }
}

#[test]
fn live_binding_requires_explicit_abi_and_one_exact_pci_match() {
    let source = "schema=2\narch=x86_64\nabi=2.0\nexec=driver.kdrv\ntype=serial\nmatch=1b36:0002\n";
    let legacy = catalog::parse(source).unwrap();
    assert_eq!(legacy.live, None);
    let live = catalog::parse(&format!("{source}live=1")).unwrap();
    assert_eq!(live.live, Some(true));
    assert!(live.live_target((0x1b36, 2)));
    assert!(!live.live_target((0x1b36, 3)));
    for suffix in ["live=1\nlive=1", "live=2", "live=yes", "live="] {
        assert!(catalog::parse(&format!("{source}{suffix}")).is_none());
    }
    for suffix in ["match=1b36:0003", "match_class=07:00"] {
        let multi = catalog::parse(&format!("{source}live=1\n{suffix}")).unwrap();
        assert!(!multi.live_target((0x1b36, 2)));
    }
    let old = catalog::parse(&source.replace("abi=2.0", "abi=1")).unwrap();
    assert!(!old.live_target((0x1b36, 2)));
}
