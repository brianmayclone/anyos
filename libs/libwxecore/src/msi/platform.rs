//! Pick the Windows Installer that can load a package's in-process DLLs.
//! This is an architecture hint only. The installer still validates the
//! database and requests approval in the usual way.
use super::compound::{long, open_stream};
use alloc::vec::Vec;

pub(super) fn is_x64(size: usize, mut read: impl FnMut(usize, &mut [u8]) -> Option<()>) -> bool {
    let Some(stream) = open_stream(size, &mut read, "\u{5}SummaryInformation") else {
        return false;
    };
    let mut bytes = Vec::new();
    if stream.len > 64 * 1024 || bytes.try_reserve_exact(stream.len).is_err() {
        return false;
    }
    bytes.resize(stream.len, 0);
    stream.read_at(&mut read, 0, &mut bytes).is_some() && template_x64(&bytes) == Some(true)
}

// SummaryInformation has one property set. PID_TEMPLATE (7) is a
// VT_LPSTR (30) with a byte count including the terminating NUL.
fn template_x64(bytes: &[u8]) -> Option<bool> {
    const SUMMARY: [u8; 16] = [
        0xe0, 0x85, 0x9f, 0xf2, 0xf9, 0x4f, 0x68, 0x10, 0xab, 0x91, 0x08, 0x00, 0x2b, 0x27, 0xb3,
        0xd9,
    ];
    if bytes.get(..2)? != [0xfe, 0xff] || long(bytes, 24)? != 1 || bytes.get(28..44)? != SUMMARY {
        return None;
    }
    let start = long(bytes, 44)?;
    if start < 48 || start % 4 != 0 {
        return None;
    }
    let section = bytes.get(start..)?;
    let section = section.get(..long(section, 0)?)?;
    let end = long(section, 4)?.checked_mul(8)?.checked_add(8)?;
    let mut template = None;
    for row in section.get(8..end)?.chunks_exact(8) {
        if long(row, 0)? != 7 {
            continue;
        }
        let offset = long(row, 4)?;
        if template.is_some() || offset < end || offset % 4 != 0 {
            return None;
        }
        let value = section.get(offset..)?;
        if long(value, 0)? != 30 {
            return None;
        }
        let text = value.get(8..)?.get(..long(value, 4)?)?.strip_suffix(&[0])?;
        if text.contains(&0) {
            return None;
        }
        let (platform, _) = text.split_at(text.iter().position(|&b| b == b';')?);
        template = Some(platform.eq_ignore_ascii_case(b"x64"));
    }
    template
}
