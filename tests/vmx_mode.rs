#[path = "../kernel/src/arch/x86/virt/vmx_mode.rs"]
mod mode;

#[test]
fn cr4_reset_and_pae_keep_hardware_vmxe_hidden() {
    const VMXE: u64 = 1 << 13;
    for value in [0, 1 << 5, (1 << 5) | (1 << 7), VMXE | (1 << 5)] {
        let (hardware, shadow) = mode::guest_cr4(value);
        assert_ne!(hardware & VMXE, 0);
        assert_eq!((hardware & !VMXE) | shadow, value & !VMXE);
    }
}

#[test]
fn legacy_to_long_mode_and_back() {
    let entry = (1 << 15) | 3;
    let efer = (1 << 11) | 1; // NXE and SCE must survive mode changes.
    assert_eq!(mode::guest_mode(0x30, efer, entry), (efer, entry));
    let enabled = efer | (1 << 8);
    assert_eq!(mode::guest_mode(0x31, enabled, entry), (enabled, entry));
    let active = mode::guest_mode(0x8000_0031, enabled, entry);
    assert_eq!(active, (enabled | (1 << 10), entry | (1 << 9)));
    // A userspace EFER update may omit the read-only LMA bit.
    assert_eq!(mode::guest_mode(0x8000_0031, enabled, active.1), active);
    assert_eq!(mode::guest_mode(0x31, active.0, active.1), (enabled, entry));
}

#[test]
fn legacy_paging_does_not_enable_long_mode() {
    assert_eq!(mode::guest_mode(0x8000_0031, 0, 1 << 15), (0, 1 << 15));
}
