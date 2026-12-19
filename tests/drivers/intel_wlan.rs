//! Offline PCI configuration, identity and transport preflight. No hardware I/O.
extern crate self as libwifi;
#[path = "../../libs/libwifi/src/iwl_firmware.rs"]
pub mod iwl_firmware;
#[path = "../../kernel/src/crypto/sha256.rs"]
pub mod sha256;
pub mod crypto {
    pub use crate::sha256;
}
#[path = "../../drivers/network/iwl_wifi/preflight.rs"]
mod preflight;
use preflight::{candidate, identify, verify, Family};

fn config(id: u16) -> [u32; 64] {
    let mut pci = [0; 64];
    pci[0] = u32::from(id) << 16 | 0x8086;
    pci[1] = (1 << 20) | 2;
    pci[2] = 0x0280001a;
    pci[4] = 0xc0400004;
    pci[5] = 0x11;
    pci[11] = 0x00848086;
    pci[13] = 0xc0;
    pci[0xc0 / 4] = 0x4005;
    pci[0x40 / 4] = 0x0001;
    pci
}

#[test]
fn pci_and_radio_pair_must_match() {
    for (device, rev, rf, family) in [
        (0x2723, 0x340, 0x10a100, Family::Ax200),
        (0x2725, 0x420, 0x10d000, Family::Ax210),
        (0x51f0, 0x370, 0x10d000, Family::Ax211),
        (0x7af0, 0x371, 0x10d100, Family::Ax211),
        (0x2526, 0x324, 0x105100, Family::Ac9260),
    ] {
        let c = config(device);
        let id = candidate(device, |at| c[at as usize / 4]).unwrap();
        assert_eq!(id.base, 0x11_c040_0000);
        assert_eq!(id.revision, 0x1a);
        let mut offsets = Vec::new();
        assert_eq!(
            identify(id, |offset| {
                offsets.push(offset);
                match offset {
                    0x28 => rev,
                    0x9c => rf,
                    _ => panic!(),
                }
            }),
            Ok(family)
        );
        assert_eq!(offsets, [0x28, 0x9c, 0x28, 0x9c]);
        assert!(identify(id, |at| if at == 0x28 { rev } else { rf ^ 0x1000 }).is_err());
        assert!(identify(id, |_| u32::MAX).is_err());
        let mut seq = [rev, rf, rev, 0].into_iter();
        assert!(identify(id, |_| seq.next().unwrap()).is_err());
    }
}

#[test]
fn reject_powered_down_ambiguous_or_malformed_pci() {
    assert!(candidate(0x272b, |_| panic!("must not read")).is_err());
    for (offset, invalid) in [
        (0, 0x27238086),
        (4, 1 << 20),
        (4, 2),
        (8, 0x02000000),
        (12, 0x10000),
        (16, 0),
        (16, 0x80000001),
        (16, 0xfffffff4),
        (20, 0xffffffff),
        (0x2c, 0x15518086),
        (0x34, 0x11),
        (0x34, 0),
        (0x40, 0xc001),
        (0x40, 0x05),
        (0x44, 1),
        (0x44, 2),
        (0x44, 3),
        (0xc0, 0x4101),
    ] {
        let mut c = config(0x2526);
        c[offset / 4] = invalid;
        assert!(
            candidate(0x2526, |a| c[a as usize / 4]).is_err(),
            "at {offset:x}, got {invalid:x}"
        );
    }
}

#[test]
fn pinned_images_and_paging_layout() {
    for (family, cpu, paging, css) in [
        (Family::Ax200, [14, 15], 0x8f000, 1656),
        (Family::Ax210, [15, 16], 720896, 1656),
        (Family::Ax211, [15, 16], 749568, 1656),
        (Family::Ac9260, [4, 4], 0x3b000, 664),
    ] {
        let (file, api) = family.file();
        let mut bytes = std::fs::read(format!("sysroot/System/Drivers/wifi/{file}")).unwrap();
        let plan = verify(family, &bytes).unwrap();
        assert_eq!(plan.image.api, api);
        assert_eq!(plan.image.cpu_sections, cpu);
        assert!(plan.cpu_bytes.iter().all(|n| *n > 0));
        assert_eq!(plan.paging_bytes, paging);
        assert_eq!(plan.paging_css_bytes, css);
        let other = if family == Family::Ax200 {
            Family::Ac9260
        } else {
            Family::Ax200
        };
        assert!(verify(other, &bytes).is_err());
        // Corrupt the descriptive header string without changing TLV structure.
        bytes[8] ^= 0x40;
        assert!(iwl_firmware::inspect(&bytes, api).is_ok());
        assert_eq!(verify(family, &bytes).unwrap_err(), "image digest mismatch");
    }
}

#[test]
fn shared_cnvi_ids_reject_other_radios() {
    for device in [0x51f0, 0x51f1, 0x54f0, 0x7a70, 0x7af0] {
        let mut c = config(device);
        let id = candidate(device, |at| c[at as usize / 4]).unwrap();
        assert!(identify(id, |at| if at == 0x28 { 0x370 } else { 0x10e000 }).is_err());
        c[11] = 0x16918086;
        assert!(candidate(device, |at| c[at as usize / 4]).is_err());
    }
}

#[test]
fn active_low_hardware_switch_needs_two_valid_samples() {
    for (a, b, expect) in [
        (0, 1, Some(true)),
        (1 << 27, (1 << 27) | 2, Some(false)),
        (0, 1 << 27, None),
        (u32::MAX, u32::MAX, None),
    ] {
        let mut samples = [a, b].into_iter();
        assert_eq!(
            preflight::radio_blocked(|at| {
                assert_eq!(at, 0x24);
                samples.next().unwrap()
            }),
            expect
        );
    }
}
