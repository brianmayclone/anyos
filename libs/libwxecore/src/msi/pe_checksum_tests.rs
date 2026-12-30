use super::{cabinet, pe_checksum::verify};
use alloc::{vec, vec::Vec};

const CHECKSUM: usize = 1024;
const PE: usize = 0x80;
const FIELD: usize = PE + 0x58;

fn image(wide: bool, odd: bool) -> Vec<u8> {
    let mut bytes = vec![0; 1024];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[60] = PE as u8;
    bytes[PE..PE + 4].copy_from_slice(b"PE\0\0");
    let optional = if wide { 240u16 } else { 224u16 };
    let section = PE + 24 + usize::from(optional);
    for (offset, value) in [
        (PE + 4, if wide { 0x8664 } else { 0x14c }),
        (PE + 6, 1),
        (PE + 20, optional),
        (PE + 22, 2),
        (PE + 24, if wide { 0x20b } else { 0x10b }),
        (PE + 56, 4096),
        (PE + 60, 512),
        (PE + 80, 8192),
        (PE + 84, 512),
        (PE + 92, 3),
        (section + 8, 512),
        (section + 12, 4096),
        (section + 16, 512),
        (section + 20, 512),
    ] {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }
    bytes[section..section + 5].copy_from_slice(b".data");
    bytes[section + 36..section + 40].copy_from_slice(&0x40000040u32.to_le_bytes());
    for (i, byte) in bytes[512..].iter_mut().enumerate() {
        *byte = i as u8;
    }
    if odd {
        bytes.push(0xa5);
    }
    // Independent reference: sum the even bytes plus 256 times the odd
    // bytes, reduce modulo 65535, then add the unpadded file length.
    let expected = [[0x8a0cu32, 0x8ab2], [0x1035, 0x10db]][wide as usize][odd as usize];
    bytes[FIELD..FIELD + 4].copy_from_slice(&expected.to_le_bytes());
    bytes
}

fn embedded_cabinet(data: &[u8]) -> Vec<u8> {
    // One stored file "a". Omit the optional CFDATA checksum so the
    // cabinet decoder can still return a damaged PE to the MSI planner.
    let mut cab = vec![0; 70];
    cab[..4].copy_from_slice(b"MSCF");
    cab[8..12].copy_from_slice(&(70 + data.len() as u32).to_le_bytes());
    cab[16] = 44;
    cab[24..28].copy_from_slice(&[3, 1, 1, 0]);
    cab[28] = 1;
    cab[36] = 62;
    cab[40] = 1;
    cab[44..48].copy_from_slice(&(data.len() as u32).to_le_bytes());
    cab[60] = b'a';
    cab[66..68].copy_from_slice(&(data.len() as u16).to_le_bytes());
    cab[68..70].copy_from_slice(&(data.len() as u16).to_le_bytes());
    cab.extend_from_slice(data);
    cab
}

#[test]
fn embedded_file_checksum_rejects_changed_payload() {
    for wide in [false, true] {
        for odd in [false, true] {
            let original = image(wide, odd);
            let mut cab = embedded_cabinet(&original);
            let files = cabinet(&cab).unwrap();
            assert_eq!(files["a"], original);
            assert_eq!(verify(&files["a"]), Some(()));

            *cab.last_mut().unwrap() ^= 1;
            let changed = cabinet(&cab).unwrap();
            assert_ne!(changed["a"], original);
            assert_eq!(verify(&changed["a"]), None);
        }
    }
}

#[test]
fn embedded_file_checksum_compares_both_words_of_the_stored_value() {
    let mut bytes = image(true, true);
    bytes[FIELD + 2] ^= 1;
    assert_eq!(verify(&bytes), None);
}

#[test]
fn checksum_field_spans_two_reads() {
    // Place one word of CheckSum on either side of the 32 KiB boundary.
    // Both words must be nonzero to detect accidentally summing either.
    let field = 32768 - 2;
    let pe = field - (FIELD - PE);
    let mut bytes = image(true, true);
    let original_len = bytes.len();
    bytes.resize(65537, 0);
    bytes.copy_within(PE..original_len, pe);
    bytes[PE..pe].fill(0);
    bytes[60..64].copy_from_slice(&(pe as u32).to_le_bytes());
    bytes[field..field + 4].fill(0);
    let sum: u64 = bytes
        .iter()
        .enumerate()
        .map(|(i, b)| u64::from(*b) << (8 * (i % 2)))
        .sum();
    let expected = (sum % 65535) as u32 + bytes.len() as u32;
    assert_ne!(expected as u16, 0);
    bytes[field..field + 4].copy_from_slice(&expected.to_le_bytes());
    assert_eq!(verify(&bytes), Some(()));
    for offset in [field, field + 2] {
        bytes[offset] ^= 1;
        assert_eq!(verify(&bytes), None);
        bytes[offset] ^= 1;
    }
}

#[test]
#[ignore = "set WXE_TEST_INTEGRATION_MSI to the Office integration package"]
fn integration_cabinet_checks_every_flagged_image() {
    let path = std::env::var("WXE_TEST_INTEGRATION_MSI").unwrap();
    let input = std::fs::read(path).unwrap();
    let db = super::compound::decode(&input).unwrap();
    let pool = super::strings(&db).unwrap();
    let media = super::media::table(&db, &pool).unwrap();
    let table = &db["!File"];
    let rows = super::media::sequences(&db, &pool).unwrap().len();
    let mut checked = 0;
    for medium in media {
        let name = medium.cabinet.strip_prefix('#').unwrap();
        let mut files = cabinet(&db[name]).unwrap();
        for row in 0..rows {
            let flags = super::word(table, 14 * rows + 2 * row).unwrap() ^ 0x8000;
            if flags & CHECKSUM == 0 {
                continue;
            }
            let id = pool[super::word(table, 2 * row).unwrap()];
            let Some(mut file) = files.remove(id) else {
                continue;
            };
            assert_eq!(verify(&file), Some(()), "File row {row}");
            *file.last_mut().unwrap() ^= 1;
            assert_eq!(verify(&file), None);
            checked += 1;
        }
    }
    assert_eq!(checked, 13);
}

#[test]
fn planner_checks_the_file_attribute_before_installing() {
    let path = std::env::var("WXE_TEST_MSI").unwrap();
    let mut db = super::compound::decode(&std::fs::read(path).unwrap()).unwrap();
    let options = super::options::Options::default();
    assert!(super::plan(&db, &options).is_some());
    let pool = super::strings(&db).unwrap();
    let rows = super::media::sequences(&db, &pool).unwrap().len();
    // The WiX demo contains plain text. Its CAB and file hashes stay intact.
    let table = db.get_mut("!File").unwrap();
    table[14 * rows + 1] |= 4;
    assert!(super::plan(&db, &options).is_none());
}

#[test]
#[cfg(not(feature = "host"))]
fn staged_image_checks_the_last_chunk_and_propagates_read_errors() {
    use super::{transaction::Input, Content};
    let mut image = image(true, true);
    // Appending zero words changes only the length contribution.
    image.resize(image.len() + 65536, 0);
    image[FIELD + 2] += 1;
    let check = |bytes: &[u8], fail_at: usize| {
        let read = |at: usize, out: &mut [u8]| {
            assert!(out.len() <= 32768);
            if at == fail_at {
                return false;
            }
            let start = at - 17;
            out.copy_from_slice(&bytes[start..start + out.len()]);
            true
        };
        Input::Staged {
            at: 17,
            len: bytes.len(),
            read_at: &read,
        }
        .verify_image()
    };
    assert_eq!(check(&image, usize::MAX), Some(()));
    assert_eq!(check(&image, 17 + 32768), None);
    *image.last_mut().unwrap() = 1;
    assert_eq!(check(&image, usize::MAX), None);
}

#[test]
#[cfg(not(feature = "host"))]
#[ignore = "set WXE_CHECKSUM_DIR to the output of tests/compat/build-msi-pe-checksum.sh"]
fn checksum_packages_agree_in_memory_and_staged_plans() {
    use core::cell::RefCell;
    let dir = std::path::PathBuf::from(std::env::var("WXE_CHECKSUM_DIR").unwrap());
    for (name, valid) in [("good.msi", true), ("plain.msi", true), ("bad.msi", false)] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        assert_eq!(super::verify_payload(&bytes).is_some(), valid, "{name}");
        assert_eq!(super::parse(&bytes).is_some(), valid, "{name}");
        let scratch = RefCell::new(Vec::new());
        let read = |at: usize, out: &mut [u8]| {
            out.copy_from_slice(&scratch.borrow()[at..at + out.len()]);
            true
        };
        let mut prepared = false;
        let staged = super::stream::plan_staged(
            bytes.len(),
            |at, out| {
                out.copy_from_slice(bytes.get(at..at + out.len())?);
                Some(())
            },
            65536,
            |chunk| {
                scratch.borrow_mut().extend_from_slice(chunk);
                Some(())
            },
            |size| {
                assert_eq!(size, scratch.borrow().len());
                Some(&read)
            },
            |_| {
                prepared = true;
                Ok(Default::default())
            },
        );
        assert!(prepared, "{name} failed before planning");
        assert_eq!(staged.is_ok(), valid, "{name}");
    }
}
