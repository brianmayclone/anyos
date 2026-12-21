#[path = "../../drivers/usb/xhci/legacy.rs"]
mod legacy;

#[test]
fn writes_only_preserved_fields_and_w1c_events() {
    let support = 1 | legacy::OS_OWNED;
    assert_eq!(legacy::disable_smi(support, 0), Some(0xe0000000));
    assert_eq!(legacy::disable_smi(support, 0x7fff_ffff), Some(0xe00e1fee));
    for bit in [0, 4, 13, 14, 15, 16, 20] {
        assert_eq!(legacy::disable_smi(support, 1 << bit), Some(0xe0000000));
    }
}

#[test]
fn rejects_firmware_owned_or_invalid_capabilities() {
    for support in [
        1,
        1 | legacy::BIOS_OWNED,
        1 | legacy::BIOS_OWNED | legacy::OS_OWNED,
        2 | legacy::OS_OWNED,
        u32::MAX,
    ] {
        assert_eq!(legacy::disable_smi(support, 0), None);
    }
    assert_eq!(legacy::disable_smi(1 | legacy::OS_OWNED, u32::MAX), None);
}

#[test]
fn detects_enabled_smi_on_readback() {
    assert!(legacy::smi_disabled(0xe00e1fee));
    assert!(legacy::smi_disabled((1 << 16) | (1 << 20)));
    for bit in [0, 4, 13, 14, 15] {
        assert!(!legacy::smi_disabled(1 << bit));
    }
    assert!(!legacy::smi_disabled(u32::MAX));
}
