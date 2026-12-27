//! rustc --edition 2021 --test tests/compat/windows_arm64.rs
//! Synthetic PE32+ headers. Nothing in these tests is loaded or executed.
extern crate alloc;
#[path = "../../libs/libwxecore/src/pe.rs"]
mod pe;

const PE: usize = 0x80;
const OPT: usize = PE + 24;
const TEXT: usize = OPT + 240;
const PDATA: usize = TEXT + 40;
const EXCEPTIONS: usize = OPT + 112 + 3 * 8;

fn word(file: &mut [u8], offset: usize, n: u16) {
    file[offset..offset + 2].copy_from_slice(&n.to_le_bytes());
}

fn dword(file: &mut [u8], offset: usize, n: u32) {
    file[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
}

fn image() -> Vec<u8> {
    let mut file = vec![0; 0x600];
    file[..2].copy_from_slice(b"MZ");
    dword(&mut file, 0x3c, PE as u32);
    file[PE..PE + 4].copy_from_slice(b"PE\0\0");
    word(&mut file, PE + 4, 0xaa64);
    word(&mut file, PE + 6, 2);
    word(&mut file, PE + 20, 240);
    word(&mut file, PE + 22, 0x22);
    word(&mut file, OPT, 0x20b);
    dword(&mut file, OPT + 16, 0x1000);
    dword(&mut file, OPT + 20, 0x1000);
    file[OPT + 24..OPT + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
    dword(&mut file, OPT + 32, 0x1000);
    dword(&mut file, OPT + 36, 0x200);
    dword(&mut file, OPT + 56, 0x3000);
    dword(&mut file, OPT + 60, 0x200);
    word(&mut file, OPT + 68, 3);
    dword(&mut file, OPT + 108, 16);
    dword(&mut file, EXCEPTIONS, 0x2000);
    dword(&mut file, EXCEPTIONS + 4, 8);

    file[TEXT..TEXT + 5].copy_from_slice(b".text");
    file[PDATA..PDATA + 6].copy_from_slice(b".pdata");
    for (offset, rva, raw, flags) in [
        (TEXT, 0x1000, 0x200, 0x6000_0020),
        (PDATA, 0x2000, 0x400, 0x4000_0040),
    ] {
        dword(&mut file, offset + 8, 0x200);
        dword(&mut file, offset + 12, rva);
        dword(&mut file, offset + 16, 0x200);
        dword(&mut file, offset + 20, raw);
        dword(&mut file, offset + 36, flags);
    }
    // One two-word ARM64 runtime function with packed unwind information.
    dword(&mut file, 0x400, 0x1000);
    dword(&mut file, 0x404, 5);
    file
}

fn read(file: &[u8], offset: u64, buf: &mut [u8]) -> Option<()> {
    let at = usize::try_from(offset).ok()?;
    buf.copy_from_slice(file.get(at..at.checked_add(buf.len())?)?);
    Some(())
}

fn reject(file: &[u8]) {
    assert!(pe::inspect_arm64(file).is_err());
    assert!(pe::inspect_arm64_reader(|at, buf| read(file, at, buf)).is_err());
}

#[test]
fn arm64_is_recognized_but_never_launched() {
    for subsystem in [2, 3] {
        let mut file = image();
        word(&mut file, OPT + 68, subsystem);
        for info in [
            pe::inspect_arm64(&file).unwrap(),
            pe::inspect_arm64_reader(|at, buf| read(&file, at, buf)).unwrap(),
        ] {
            assert_eq!(info.machine_name(), "arm64");
            assert_eq!(info.format_name(), "PE32+");
            assert_eq!(info.image_base, 0x1_4000_0000);
            assert_eq!(info.entry_rva, 0x1000);
            assert_eq!(info.subsystem, subsystem);
            assert!(!info.is_dll);
            assert!(!info.launchable_tier0());
        }
    }
}

#[test]
fn only_dlls_can_omit_the_entry_point() {
    let mut file = image();
    dword(&mut file, OPT + 16, 0);
    reject(&file);
    word(&mut file, PE + 22, 0x2022);
    let dll = pe::inspect_arm64(&file).unwrap();
    assert!(dll.is_dll);
    assert!(!dll.launchable_tier0());
    dword(&mut file, OPT + 16, 0x2000);
    reject(&file);
}

#[test]
fn reject_mismatched_machines_and_optional_headers() {
    for machine in [0x14c, 0x8664, 0xa641, 0xa64e, 0] {
        let mut file = image();
        word(&mut file, PE + 4, machine);
        reject(&file);
    }
    for (offset, value) in [
        (OPT, 0x10b),
        (OPT + 68, 10),
        (PE + 6, 0),
        (PE + 6, 97),
        (PE + 20, 111),
        (PE + 22, 0x20),
    ] {
        let mut file = image();
        word(&mut file, offset, value);
        reject(&file);
    }
}

#[test]
fn reject_invalid_section_and_entry_ranges() {
    for (offset, value) in [
        (OPT + 16, 0x1002), // unaligned
        (OPT + 16, 0x1800), // gap
        (OPT + 16, 0x2000), // non-executable
        (OPT + 16, 0x3000), // past the image
        (OPT + 56, 0x2000),
        (OPT + 60, 0x100), // cuts the section table
        (OPT + 60, 0x4000),
        (OPT + 108, 17),
        (TEXT + 36, 0x4000_0020),
        (TEXT + 12, 0xffff_f000),
        (PDATA + 8, u32::MAX),
        (PDATA + 20, 0xffff_fe00),
        (EXCEPTIONS, 0x3000),
        (EXCEPTIONS + 4, 12), // x64 record size, not ARM64
    ] {
        let mut file = image();
        dword(&mut file, offset, value);
        assert!(pe::inspect_arm64(&file).is_err(), "{offset:#x} = {value:#x}");
        reject(&file);
    }
}

#[test]
fn truncated_headers_and_raw_sections() {
    let file = image();
    for end in 0..file.len() {
        assert!(pe::inspect_arm64(&file[..end]).is_err(), "length {end}");
        reject(&file[..end]);
    }
}

#[test]
fn cli_preflight_checks_native_images_and_keeps_intel_metadata() {
    let preflight = |file: &[u8]| pe::preflight_reader(|at, buf| read(file, at, buf));
    let mut file = image();
    let result = preflight(&file);
    assert_eq!(result.unwrap().machine_name(), "arm64");
    assert_eq!(pe::describe(result), pe::diagnose(&file));

    // The DOS, COFF and optional headers still describe the file even when
    // the section table is incomplete. Native preflight must notice this.
    file.truncate(TEXT);
    assert!(pe::inspect(&file).is_ok());
    assert_eq!(preflight(&file).is_err(), cfg!(target_arch = "aarch64"));
    word(&mut file, PE + 4, 0x8664);
    assert_eq!(preflight(&file).unwrap().machine_name(), "amd64");
    word(&mut file, PE + 4, 0x14c);
    word(&mut file, OPT, 0x10b);
    assert_eq!(preflight(&file).unwrap().machine_name(), "i386");
}

#[test]
fn reject_invalid_alignment_and_unbacked_ranges() {
    for (offset, value) in [
        (OPT + 32, 0),
        (OPT + 36, 0),
        (OPT + 36, 0x300),
        (TEXT + 8, 3), // entry instruction extends beyond virtual size
        (PDATA + 8, 4), // only half of the exception record is backed
        (PDATA + 12, 0x1000), // overlaps .text
        (EXCEPTIONS, 0x1800), // in image but outside both sections
        (EXCEPTIONS, 0xffff_fffc),
    ] {
        let mut file = image();
        dword(&mut file, offset, value);
        reject(&file);
    }
}

#[test]
fn certificates_use_file_offsets_and_cannot_alias_sections() {
    let mut file = image();
    let cert = OPT + 112 + 4 * 8;
    dword(&mut file, cert, 0x600);
    dword(&mut file, cert + 4, 16);
    reject(&file);
    file.resize(0x610, 0);
    assert!(pe::inspect_arm64(&file).is_ok());
    dword(&mut file, cert, 0x400);
    reject(&file);
    let mut file = image();
    dword(&mut file, PDATA + 20, 0x200);
    reject(&file);
}
