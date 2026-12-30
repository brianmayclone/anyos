//! File.Attributes includes msidbFileAttributesChecksum for PE images.
//! This is independent of the CAB block checksum and MsiFileHash.
use super::{long, word, Content};

pub(super) const CHECKSUM: usize = 0x400;

pub(super) fn verify(data: &impl Content) -> Option<()> {
    let mut dos = [0; 64];
    data.read_at(0, &mut dos)?;
    let pe = long(&dos, 60)?;
    if !dos.starts_with(b"MZ") || pe < dos.len() || pe % 2 != 0 {
        return None;
    }
    let mut header = [0; 0x5c];
    data.read_at(pe, &mut header)?;
    let optional = word(&header, 20)?;
    if !header.starts_with(b"PE\0\0")
        || !matches!(word(&header, 24)?, 0x10b | 0x20b)
        || optional < 68
        || pe.checked_add(24 + optional)? > data.len()
    {
        return None;
    }
    let stored = long(&header, 0x58)?;
    let field = pe + 0x58;
    // As in CheckSumMappedFile, use little-endian words with end-around
    // carry, treating the four CheckSum bytes and any final padding as zero.
    let mut buf = alloc::vec![0; data.len().min(32768)];
    let mut sum = 0usize;
    for offset in (0..data.len()).step_by(buf.len()) {
        let n = buf.len().min(data.len() - offset);
        data.read_at(offset, &mut buf[..n])?;
        for i in field..field + 4 {
            if (offset..offset + n).contains(&i) {
                buf[i - offset] = 0;
            }
        }
        for pair in buf[..n].chunks(2) {
            sum += u16::from_le_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]) as usize;
            sum = (sum & 0xffff) + (sum >> 16);
        }
    }
    (sum + data.len() == stored).then_some(())
}
