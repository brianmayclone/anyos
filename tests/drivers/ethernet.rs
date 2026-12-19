#[path = "../../drivers/network/e1000/controller.rs"]
mod intel;

#[test]
fn separate_pci_and_pcie_models() {
    let pci = intel::Controller::identify(0x100f).unwrap();
    let pcie = intel::Controller::identify(0x10d3).unwrap();
    assert_eq!(pci.driver(), "e1000");
    assert_eq!(pcie.driver(), "e1000e");
    assert_eq!(pcie.name(), "Intel 82574L");
    assert!(intel::Controller::identify(0xffff).is_none());
}

#[test]
fn register_aperture_must_be_memory_aligned_and_addressable() {
    assert_eq!(intel::registers(0x810a0000, 0x1234), Some(0x810a0000));
    assert_eq!(intel::registers(0x810a0004, 1), Some(0x1810a0000));
    for bar in [0, 1, 0x810a0001, 0x810a1000, 0x810a0008, 0xffffffff] {
        assert_eq!(intel::registers(bar, 0), None);
    }
    assert_eq!(intel::registers(4, 1 << 20), None);
}

#[test]
fn pcie_descriptor_threshold_does_not_change_prefetch() {
    assert_eq!(intel::tx_writeback(0x003f1234), 0x01411234);
}
