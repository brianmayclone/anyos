//! rustc --edition 2021 --test tests/compat/windows_pe.rs
extern crate alloc;
#[path = "../../libs/libwxecore/src/pe.rs"]
mod pe;

const PE: usize = 0x80;
const OPT: usize = PE + 24;

fn header(wide: bool) -> Vec<u8> {
    let (machine, magic, dirs): (u16, u16, usize) = if wide {
        (0x8664, 0x20b, 112)
    } else {
        (0x14c, 0x10b, 96)
    };
    let mut image = vec![0; OPT + dirs + 16 * 8];
    image[..2].copy_from_slice(b"MZ");
    image[60] = PE as u8;
    image[PE..PE + 4].copy_from_slice(b"PE\0\0");
    image[PE + 4..PE + 6].copy_from_slice(&machine.to_le_bytes());
    image[PE + 20] = (dirs + 16 * 8) as u8;
    image[PE + 22] = 2;
    image[OPT..OPT + 2].copy_from_slice(&magic.to_le_bytes());
    image[OPT + 68] = 3;
    // The PE32 BaseOfData field occupies the low half of the PE32+ ImageBase.
    image[OPT + 24..OPT + 32].copy_from_slice(&0x00400000_10000000u64.to_le_bytes());
    image[OPT + dirs - 4] = 16;
    for i in [1, 5, 9] {
        let start = OPT + dirs + i * 8;
        image[start] = i as u8;
        image[start + 4] = i as u8 * 2;
    }
    image
}

#[test]
fn paired_i386_and_amd64_executables_are_candidates() {
    for wide in [false, true] {
        let mut image = header(wide);
        let info = pe::inspect(&image).unwrap();
        assert_eq!(
            info.image_base,
            if wide {
                0x00400000_10000000
            } else {
                0x00400000
            }
        );
        assert_eq!((info.import_rva, info.import_size), (1, 2));
        assert_eq!((info.reloc_rva, info.reloc_size), (5, 10));
        assert_eq!((info.tls_rva, info.tls_size), (9, 18));
        assert!(info.launchable_tier0());
        let label = if wide {
            "PE32+ image\n  machine: amd64"
        } else {
            "PE32 image\n  machine: i386"
        };
        assert!(pe::diagnose(&image).starts_with(label));
        image[PE + 23] = 0x20;
        assert!(!pe::inspect(&image).unwrap().launchable_tier0());
        image[PE + 23] = 0;
        let wrong: u16 = if wide { 0x14c } else { 0x8664 };
        image[PE + 4..PE + 6].copy_from_slice(&wrong.to_le_bytes());
        assert!(!pe::inspect(&image).unwrap().launchable_tier0());
        image[PE + 4..PE + 6].copy_from_slice(&0xaa64u16.to_le_bytes());
        assert!(!pe::inspect(&image).unwrap().launchable_tier0());
    }
}

#[test]
fn optional_header_bounds_exclude_trailing_section_data() {
    for wide in [false, true] {
        let mut image = header(wide);
        for end in 0..image.len() {
            assert!(pe::inspect(&image[..end]).is_err());
        }
        let dirs = if wide { 112 } else { 96 };
        image[PE + 20] = dirs;
        assert!(pe::inspect(&image).is_err());
        image[OPT + dirs as usize - 4] = 0;
        assert_eq!(pe::inspect(&image).unwrap().import_rva, 0);
        image[PE + 20] = dirs - 1;
        assert!(pe::inspect(&image).is_err());
    }
}

#[test]
fn sparse_installer_preflight_reads_only_headers() {
    for wide in [false, true] {
        let mut image = header(wide);
        let offset = 0x0800_0000u32;
        image[60..64].copy_from_slice(&offset.to_le_bytes());
        let mut bytes = 0;
        let info = pe::inspect_reader(|pos, buf| {
            let start = if pos == 0 {
                0
            } else {
                PE + (pos - u64::from(offset)) as usize
            };
            bytes += buf.len();
            buf.copy_from_slice(&image[start..start + buf.len()]);
            Some(())
        })
        .unwrap();
        assert!(info.launchable_tier0());
        assert_eq!(bytes, 64 + image.len() - PE);
    }
}
