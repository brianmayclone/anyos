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

fn unpadded_pair() -> Vec<u8> {
    let mut data = image();
    data.resize(12288, 0);
    data[4] = 10;
    // The second header starts immediately after the first DIR64 entry.
    data[10..20].copy_from_slice(&[0, 32, 0, 0, 10, 0, 0, 0, 3, 0xa0]);
    data[8195..8203].copy_from_slice(&0x180000400_u64.to_le_bytes());
    data
}

#[test]
fn amd64_consecutive_unpadded_dir64_blocks() {
    let mut data = unpadded_pair();
    let mut expected = data.clone();
    expected[4097..4105].copy_from_slice(&0x280000200_u64.to_le_bytes());
    expected[8195..8203].copy_from_slice(&0x280000400_u64.to_le_bytes());
    reloc::apply(&mut data, 0..20, 0x100000000, 12288, |_, rva, width| {
        assert_eq!(width, 8);
        Some(rva as usize)
    })
    .unwrap();
    assert_eq!(data, expected);
}

#[test]
fn unpadded_blocks_still_require_complete_headers_and_whole_entries() {
    // Incomplete second header or entry, even with readable bytes after the directory.
    for end in 11..20 {
        let mut data = unpadded_pair();
        assert!(reloc::apply(&mut data, 0..end, 1, 12288, |_, rva, _| Some(rva as usize)).is_err());
    }
    for size in [0_u32, 6, 9, 11, 12, u32::MAX] {
        let mut data = unpadded_pair();
        data[14..18].copy_from_slice(&size.to_le_bytes());
        let end = match size {
            9 => 19,
            11 => 21,
            _ => 20,
        };
        assert!(reloc::apply(&mut data, 0..end, 1, 12288, |_, rva, _| Some(rva as usize)).is_err());
    }
}

#[test]
fn unpadded_dir64_cannot_overwrite_the_next_header_or_entry() {
    for target in [10, 19] {
        let mut data = unpadded_pair();
        assert!(reloc::apply(&mut data, 0..20, 1, 12288, |_, _, _| Some(target)).is_err());
        assert_eq!(&data[..20], &unpadded_pair()[..20]);
    }
}

#[test]
fn i386_rejects_unpadded_highlow_even_with_an_aligned_directory_size() {
    for end in [10, 20] {
        let mut data = unpadded_pair();
        data[9] = 0x30;
        data[19] = 0x30;
        assert!(reloc::apply_image(&mut data, 0..end, 1, 12288, true, |_, _, _| {
            panic!("unaligned i386 block reached target lookup")
        })
        .is_err());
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

#[test]
fn i386_highlow_rebases_only_four_bytes_and_checks_machine() {
    for base in [0x10000000_u32, 0x98000000] {
        let mut data = image();
        data[9] = 0x30;
        let delta = u64::from(base).wrapping_sub(0x80000000);
        reloc::apply_image(&mut data, 0..12, delta, 8192, true, |_, rva, width| {
            assert_eq!(width, 4);
            Some(rva as usize)
        })
        .unwrap();
        assert_eq!(&data[4097..4101], &(base + 512).to_le_bytes());
        assert_eq!(&data[4101..], &image()[4101..]);
        assert!(reloc::apply(&mut data, 0..12, 1, 8192, |_, rva, _| Some(rva as usize)).is_err());
    }
    assert!(
        reloc::apply_image(&mut image(), 0..12, 1, 8192, true, |_, rva, _| Some(
            rva as usize
        ))
        .is_err()
    );
}
