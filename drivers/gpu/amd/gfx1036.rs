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

/// A distinct file is required for each GC 10.3 family. Keep the
/// Granite Ridge loader constrained to its original digest and API.
pub(crate) struct Release {
    pub path: &'static str,
    pub size: usize,
    hash: &'static [u8; 64],
}
const GRANITE: Release = Release {
    path: MEC_PATH,
    size: MEC_BYTES,
    hash: MEC_HASH,
};

pub(crate) fn release(device: super::radeon::Inventory) -> Option<Release> {
    let (path, hash) = match device.graphics().gc {
        (10, 3, 0) => (
            "/System/Drivers/amdgpu/sienna_cichlid_mec.bin",
            b"287ea64144d388a05a879ba319ecee0b8cd85466f9b178c78a1bdf8610e600d8",
        ),
        (10, 3, 2) => (
            "/System/Drivers/amdgpu/navy_flounder_mec.bin",
            b"6f0c23ba10696eb60b44dff855f29fb11740ae15aeaf22a4adec06bd8a25c44b",
        ),
        (10, 3, 3) => (
            "/System/Drivers/amdgpu/yellow_carp_mec.bin",
            b"d99c2c18c22217468afb4018ef665918243ece306af11ffc1c4cf13a6dc2ec1d",
        ),
        (10, 3, 4) => (
            "/System/Drivers/amdgpu/dimgrey_cavefish_mec.bin",
            b"f1bd4659b59e5b7b222711d60cc0080c8d98eeabd4f6138aeca785b90c05af1a",
        ),
        (10, 3, 5) => (
            "/System/Drivers/amdgpu/beige_goby_mec.bin",
            b"2c9843bec4610ae5aba975b5464bd27450b4863095540abb5307f6cf5a8638ee",
        ),
        (10, 3, 6) => return Some(GRANITE),
        _ => return None,
    };
    Some(Release {
        path,
        size: 268160,
        hash,
    })
}

/// AMD gfx_firmware_header_v1_0. Only this known, local release is supported.
/// A pinned digest checks file identity. PSP authentication is still required.
pub fn mec(bytes: &[u8], sha256_hex: fn(&[u8]) -> [u8; 64]) -> Result<Mec<'_>, Error> {
    GRANITE.parse(bytes, sha256_hex)
}

impl Release {
    pub fn parse<'a>(
        &self,
        bytes: &'a [u8],
        sha256_hex: fn(&[u8]) -> [u8; 64],
    ) -> Result<Mec<'a>, Error> {
        let word = |n: usize| u32::from_le_bytes(bytes[n * 4..n * 4 + 4].try_into().unwrap());
        if bytes.len() != self.size
            || word(0) as usize != self.size
            || word(1) != 44
            || word(2) != 1
            || word(3) != 0x3000a
            || word(4) == 0
            || word(5) as usize != self.size - 256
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
        if &sha256_hex(bytes) != self.hash || !super::valid_crc(bytes, word(7)) {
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
