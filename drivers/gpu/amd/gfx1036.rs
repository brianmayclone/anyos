//! Granite Ridge MEC preparation, performed after IP discovery. Keeping the
//! jump table separate allows the PSP owner to stage the two images on
//! distinct page boundaries. No CPU address is used as a DMA address.

pub const MEC_PATH: &str = "/System/Drivers/amdgpu/gc_10_3_6_mec.bin";
pub const MEC_BYTES: usize = 268592;
const MEC_HASH: &[u8; 64] = b"350c480c7b6653b0b5c7b947798095aee81842fe4045df2d8c2d363cad4f441c";

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Header,
    JumpTable,
    Version,
}

pub struct Mec<'a> {
    pub version: u32,
    pub feature: u32,
    pub instructions: &'a [u8],
    pub jump_table: &'a [u8],
}

/// AMD gfx_firmware_header_v1_0. Only this known, local release is supported.
/// A pinned digest checks file identity. PSP authentication is still required.
pub fn mec(bytes: &[u8], sha256_hex: fn(&[u8]) -> [u8; 64]) -> Result<Mec<'_>, Error> {
    let word = |n: usize| u32::from_le_bytes(bytes[n * 4..n * 4 + 4].try_into().unwrap());
    if bytes.len() != MEC_BYTES
        || word(0) as usize != MEC_BYTES
        || word(1) != 44
        || word(2) != 1
        || word(3) != 0x3000a
        || word(4) == 0
        || word(5) as usize != MEC_BYTES - 256
        || word(6) != 256
    {
        return Err(Error::Header);
    }
    // Jump table offset and length are DWORDs relative to the ucode.
    let payload = &bytes[256..];
    if word(9) == 0
        || word(10) == 0
        || word(9).checked_add(word(10)) != Some((payload.len() / 4) as u32)
    {
        return Err(Error::JumpTable);
    }
    if &sha256_hex(bytes) != MEC_HASH {
        return Err(Error::Version);
    }
    let (instructions, jump_table) = payload.split_at(word(9) as usize * 4);
    Ok(Mec {
        version: word(4),
        feature: word(8),
        instructions,
        jump_table,
    })
}
