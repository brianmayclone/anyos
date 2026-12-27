//! Synthetic Mach-O headers. No Apple tooling or external binaries needed.
use libmacho::{arm64_slice, Error, Slice, CPU_ARM64, CPU_X86_64};

fn thin(cpu: u32, subtype: u32) -> [u8; 32] {
    let mut image = [0; 32];
    image[..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
    image[4..8].copy_from_slice(&cpu.to_le_bytes());
    image[8..12].copy_from_slice(&subtype.to_le_bytes());
    image[12..16].copy_from_slice(&2u32.to_le_bytes());
    image
}

fn universal(wide: bool, cpus: &[(u32, u32)]) -> Vec<u8> {
    let mut data = Vec::new();
    let magic: u32 = if wide { 0xcafe_babf } else { 0xcafe_babe };
    data.extend(magic.to_be_bytes());
    data.extend((cpus.len() as u32).to_be_bytes());
    for (i, &(cpu, subtype)) in cpus.iter().enumerate() {
        let offset = 256 + i as u32 * 32;
        data.extend(cpu.to_be_bytes());
        data.extend(subtype.to_be_bytes());
        if wide {
            data.extend(u64::from(offset).to_be_bytes());
            data.extend(32u64.to_be_bytes());
            data.extend([0; 8]);
        } else {
            data.extend(offset.to_be_bytes());
            data.extend(32u32.to_be_bytes());
            data.extend([0; 4]);
        }
    }
    data.resize(256, 0);
    for &(cpu, subtype) in cpus {
        data.extend(thin(cpu, subtype));
    }
    data
}

#[test]
fn thin_header() {
    assert_eq!(CPU_ARM64, 0x0100_000c);
    assert_eq!(
        arm64_slice(&thin(CPU_ARM64, 0)),
        Ok(Slice { cpu: CPU_ARM64, subtype: 0, offset: 0, size: 32 })
    );
    assert!(arm64_slice(&thin(CPU_X86_64, 3)).is_err());
    assert!(arm64_slice(&thin(12, 0)).is_err());
    let image = thin(CPU_ARM64, 0);
    for len in 0..image.len() {
        assert!(arm64_slice(&image[..len]).is_err());
    }
}

#[test]
fn universal_both_orders_and_widths() {
    for wide in [false, true] {
        let intel = (CPU_X86_64, 3);
        let arm = (CPU_ARM64, 0);
        for (cpus, offset) in [([intel, arm], 288), ([arm, intel], 256)] {
            let image = universal(wide, &cpus);
            assert_eq!(
                arm64_slice(&image),
                Ok(Slice { cpu: CPU_ARM64, subtype: 0, offset, size: 32 })
            );
        }
        assert!(arm64_slice(&universal(wide, &[intel])).is_err());
    }
}

#[test]
fn prefer_generic_over_pointer_authentication() {
    let arm64e = (CPU_ARM64, 0x8000_0002);
    let generic = (CPU_ARM64, 0);
    for wide in [false, true] {
        let image = universal(wide, &[arm64e, generic]);
        assert_eq!(arm64_slice(&image).unwrap().offset, 288);
        assert_eq!(arm64_slice(&universal(wide, &[arm64e])).unwrap().subtype, arm64e.1);
    }
}

#[test]
fn check_inner_header_and_slice_bounds() {
    for wide in [false, true] {
        let image = universal(wide, &[(CPU_ARM64, 0)]);
        for header in [thin(CPU_X86_64, 3), thin(CPU_ARM64, 2), [0; 32]] {
            let mut bad = image.clone();
            bad[256..].copy_from_slice(&header);
            assert!(arm64_slice(&bad).is_err());
        }
        let mut short = image.clone();
        short[if wide { 31 } else { 23 }] = 12;
        assert_eq!(arm64_slice(&short), Err(Error::Truncated));
        for len in 0..image.len() {
            assert!(arm64_slice(&image[..len]).is_err());
        }
    }
}

#[test]
fn fat64_rejects_high_offsets_and_overflow() {
    let mut image = universal(true, &[(CPU_ARM64, 0)]);
    image[16..24].copy_from_slice(&0x1_0000_0100u64.to_be_bytes());
    assert_eq!(arm64_slice(&image), Err(Error::Truncated));
    image[16..24].copy_from_slice(&u64::MAX.to_be_bytes());
    assert_eq!(arm64_slice(&image), Err(Error::Range));
}
