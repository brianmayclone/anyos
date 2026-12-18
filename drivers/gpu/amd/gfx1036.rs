//! Granite Ridge MEC preparation. MP0 13.0.5 autoload receives only
//! the instruction region. The jump table is checked separately and is
//! never appended to LOAD_IP_FW. CPU addresses never enter PSP commands.

pub mod queue;

pub const MEC_PATH: &str = "/System/Drivers/amdgpu/gc_10_3_6_mec.bin";
pub const MEC_BYTES: usize = 268592;
const MEC_HASH: &[u8; 64] = b"350c480c7b6653b0b5c7b947798095aee81842fe4045df2d8c2d363cad4f441c";

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Header,
    JumpTable,
    Version,
    Staging,
}

pub struct Mec<'a> {
    raw: &'a [u8],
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
        raw: instructions,
        version: word(4),
        feature: word(8),
        instructions,
        jump_table,
    })
}

impl Mec<'_> {
    pub fn staging_bytes(&self) -> usize {
        self.raw.len().next_multiple_of(4096)
    }

    /// The PSP reads only the signed payload. Zero unused bytes even if
    /// the area previously carried a larger microcode image.
    pub fn stage(&self, out: &mut [u8]) -> Result<(), Error> {
        if out.len() != self.staging_bytes() {
            return Err(Error::Staging);
        }
        out[..self.raw.len()].copy_from_slice(self.raw);
        out[self.raw.len()..].fill(0);
        Ok(())
    }
}
