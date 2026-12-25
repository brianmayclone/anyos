//! Libraries that hold nothing but resources, such as the translated texts of
//! a program. They have no code, so a process of either width can map them.
use super::*;

const CODE: u32 = 0x20; // IMAGE_SCN_CNT_CODE
const EXECUTE: u32 = 0x2000_0000; // IMAGE_SCN_MEM_EXECUTE

/// Without an entry point, imports, exports, TLS callbacks, a CLR header and
/// executable sections the machine of the file does not matter.
pub(super) fn only(data: &[u8], info: &PeImageInfo) -> bool {
    let managed = || -> Option<bool> {
        let optional = read_u32(data, 0x3c).ok()? as usize + 24;
        let plus = if info.i386 { 0 } else { 16 };
        let count = read_u32(data, optional + 92 + plus).ok()?;
        Some(count > 14 && read_data_dir(data, optional + 96 + plus, count, 14).ok()?.0 != 0)
    };
    info.is_dll
        && info.entry_rva == 0
        && info.import_rva == 0
        && info.export_rva == 0
        && info.tls_rva == 0
        && managed() == Some(false)
        && (0..info.section_count as usize).all(|i| {
            read_u32(data, info.sections_offset + i * 40 + 36).is_ok_and(|flags| flags & (CODE | EXECUTE) == 0)
        })
}
