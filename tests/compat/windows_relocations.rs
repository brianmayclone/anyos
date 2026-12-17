//! rustc --edition 2021 --test tests/compat/windows_relocations.rs
#[path = "../../kernel/src/task/loader/windows/reloc.rs"]
mod reloc;

fn image() -> Vec<u8> {
    let mut image = vec![0u8; 8192];
    image[..12].copy_from_slice(&[0, 16, 0, 0, 12, 0, 0, 0, 1, 0xa0, 0, 0]);
    image[4097..4105].copy_from_slice(&0x180000200_u64.to_le_bytes());
    image
}

#[test]
fn amd64_dir64_and_alignment_padding() {
    for base in [0x100000000_u64, 0x230000000] {
        let mut data = image();
        let delta = base.wrapping_sub(0x180000000);
        reloc::apply(&mut data, 0..12, delta, 8192, |_, rva, _| {
            Some(rva as usize)
        })
        .unwrap();
        assert_eq!(&data[4097..4105], &(base + 512).to_le_bytes());
        assert_eq!(&data[..4097], &image()[..4097]);
        assert_eq!(&data[4105..], &image()[4105..]);
    }
}

#[test]
fn rejects_bad_blocks_and_targets() {
    for (offset, value) in [
        (0, 1),
        (1, 32),
        (4, 0),
        (4, 10),
        (4, 16),
        (9, 0x40),
        (9, 0xaf),
    ] {
        let mut data = image();
        data[offset] = value;
        if value == 0xaf {
            data[8] = 0xff;
        }
        assert!(reloc::apply(&mut data, 0..12, 1, 8192, |_, rva, _| Some(rva as usize)).is_err());
    }
    for target in [None, Some(4), Some(8185), Some(usize::MAX)] {
        assert!(reloc::apply(&mut image(), 0..12, 1, 8192, |_, _, _| target).is_err());
    }
    for dir in [0..0, 0..11, 0..14, 0..8193] {
        assert!(reloc::apply(&mut image(), dir, 1, 8192, |_, rva, _| Some(rva as usize)).is_err());
    }
}
