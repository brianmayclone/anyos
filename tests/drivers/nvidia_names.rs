//! Every NVIDIA card that the driver knows has a proper name.
#[allow(dead_code)]
#[path = "../../drivers/gpu/nvidia/identity.rs"]
mod identity;
#[path = "../../libs/libdevices/src/nvidia.rs"]
mod names;

#[test]
fn every_known_card_has_a_name_and_no_other() {
    let mut count = 0;
    for device in 0..=u16::MAX {
        let name = names::name(device);
        assert_eq!(identity::family(device).is_some(), name.is_some(), "{device:04x}");
        if let Some(name) = name {
            count += 1;
            assert!(name.starts_with("NVIDIA ") && name.len() <= 48 && name.is_ascii(), "{name}");
            assert!(!name.contains("  ") && name.trim() == name, "{name}");
        }
    }
    assert!(count >= 226, "{count}");
}

#[test]
fn names_match_the_cards() {
    for (device, name) in [
        (0x139a, "NVIDIA GeForce GTX 950M"),
        (0x1b80, "NVIDIA GeForce GTX 1080"),
        (0x1b06, "NVIDIA GeForce GTX 1080 Ti"),
        (0x1d34, "NVIDIA Quadro P520"),
        (0x24e0, "NVIDIA GeForce RTX 3070 Ti Laptop GPU"),
        (0x27b0, "NVIDIA RTX 4000 SFF Ada Generation"),
        (0x2b85, "NVIDIA GeForce RTX 5090"),
    ] {
        assert_eq!(names::name(device), Some(name));
    }
}
