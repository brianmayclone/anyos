// SPDX-License-Identifier: MIT
//! Pascal GP108 (Quadro P520) CPU staging. Reference: Linux nvkm
//! engine/gr/{gp108,gm200,gk20a}.c and subdev/acr/lsfw.c. This prepares
//! images for a later authenticated ACR launch. It never writes registers,
//! touches scanout, enables DMA or authenticates firmware on the CPU.
use crate::crypto::sha256::sha256_hex;
use alloc::vec::Vec;
#[path = "gp108/copy.rs"]
pub(crate) mod copy;

const MANIFEST: &str = include_str!("gp108.manifest");
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Device,
    Missing,
    Mismatch,
    Layout,
    Memory,
}
type Result<T> = core::result::Result<T, Error>;

pub struct Falcon {
    pub image: Vec<u8>,
    pub imem_offset: u32,
    pub code_start: usize,
    pub data_start: usize,
    pub signature: [u8; 192],
}
pub struct Plan {
    pub fecs: Falcon,
    pub gpccs: Falcon,
    // Preserve the original signed ACR and SEC2 files as one verified set.
    files: Vec<(&'static str, Vec<u8>)>,
}
fn word(bytes: &[u8], off: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(off..off + 4)
            .ok_or(Error::Layout)?
            .try_into()
            .unwrap(),
    ))
}
fn get<'a>(files: &'a [(&str, Vec<u8>)], name: &str) -> Result<&'a [u8]> {
    files
        .iter()
        .find(|f| f.0 == name)
        .map(|f| f.1.as_slice())
        .ok_or(Error::Missing)
}
fn falcon(bl: &[u8], inst: &[u8], data: &[u8], sig: &[u8], id: u32) -> Result<Falcon> {
    // nvfw_bin_hdr and nvfw_bl_desc. The bootloader container also has
    // a separate data area which is not the resident GR application data.
    let header = word(bl, 12)? as usize;
    let payload = word(bl, 16)? as usize;
    let size = word(bl, 20)? as usize;
    if word(bl, 0)? != 0x3b1d14f0
        || word(bl, 4)? != 1
        || header < 24
        || header + 24 > payload
        || payload + size != bl.len()
        || word(sig, 72)? != id
        || sig.len() != 192
        || inst.is_empty()
        || data.is_empty()
    {
        return Err(Error::Layout);
    }
    let tag = word(bl, header)?;
    let bytes = word(bl, header + 12)? as usize;
    if tag > 0xffff || bytes == 0 || bytes.next_multiple_of(256) > size {
        return Err(Error::Layout);
    }
    let code_start = bytes.next_multiple_of(256);
    let data_start = code_start + inst.len().next_multiple_of(256);
    let total = data_start + data.len().next_multiple_of(256);
    let mut image = Vec::new();
    image.try_reserve_exact(total).map_err(|_| Error::Memory)?;
    image.resize(total, 0);
    image[..code_start].copy_from_slice(&bl[payload..payload + code_start]);
    image[code_start..code_start + inst.len()].copy_from_slice(inst);
    image[data_start..data_start + data.len()].copy_from_slice(data);
    Ok(Falcon {
        image,
        imem_offset: tag << 8,
        code_start,
        data_start,
        signature: sig.try_into().unwrap(),
    })
}
impl Plan {
    pub fn prepare(pci: u32, mut load: impl FnMut(&str, usize) -> Result<Vec<u8>>) -> Result<Self> {
        if pci != 0x1d34_10de {
            return Err(Error::Device);
        }
        let mut files = Vec::new();
        files.try_reserve_exact(19).map_err(|_| Error::Memory)?;
        for line in MANIFEST.lines() {
            let mut fields = line.split_whitespace();
            let hash = fields.next().ok_or(Error::Layout)?;
            let n = fields
                .next()
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|&n| (1..=131072).contains(&n))
                .ok_or(Error::Layout)?;
            let name = fields.next().ok_or(Error::Layout)?;
            let bytes = load(name, n)?;
            if bytes.len() != n || sha256_hex(&bytes) != hash.as_bytes() {
                return Err(Error::Mismatch);
            }
            files.push((name, bytes));
        }
        let take = |name: &str| get(&files, name);
        for name in [
            "acr/bl.bin",
            "acr/ucode_load.bin",
            "acr/unload_bl.bin",
            "acr/ucode_unload.bin",
        ] {
            let part = take(name)?;
            if word(part, 0)? != 0x10de
                || word(part, 4)? != 1
                || word(part, 8)? as usize != part.len()
                || word(part, 12)? >= word(part, 16)?
                || word(part, 16)?.checked_add(word(part, 20)?) != Some(part.len() as u32)
            {
                return Err(Error::Layout);
            }
        }
        let descriptor = take("sec2/desc.bin")?;
        if word(descriptor, 0)? as usize != descriptor.len()
            || word(take("sec2/sig.bin")?, 72)? != 7
            || take("sec2/image.bin")?.is_empty()
        {
            return Err(Error::Layout);
        }
        let fecs = falcon(
            take("gr/fecs_bl.bin")?,
            take("gr/fecs_inst.bin")?,
            take("gr/fecs_data.bin")?,
            take("gr/fecs_sig.bin")?,
            2,
        )?;
        let gpccs = falcon(
            take("gr/gpccs_bl.bin")?,
            take("gr/gpccs_inst.bin")?,
            take("gr/gpccs_data.bin")?,
            take("gr/gpccs_sig.bin")?,
            3,
        )?;
        for (name, stride) in [
            ("gr/sw_ctx.bin", 12),
            ("gr/sw_nonctx.bin", 8),
            ("gr/sw_bundle_init.bin", 8),
            ("gr/sw_method_init.bin", 8),
        ] {
            if take(name)?.len() % stride != 0 {
                return Err(Error::Layout);
            }
        }
        Ok(Self { fecs, gpccs, files })
    }
    /// Decode method records separately from register addresses.
    pub fn methods(&self) -> impl Iterator<Item = (u16, u32, u32)> + '_ {
        get(&self.files, "gr/sw_method_init.bin")
            .unwrap()
            .chunks_exact(8)
            .map(|record| {
                let packed = word(record, 0).unwrap();
                (packed as u16, (packed >> 16) * 4, word(record, 4).unwrap())
            })
    }
}

/// Invoked only after GP108 identity has also been confirmed in BOOT0.
/// A matching set indicates a CPU-staged image, never a live graphics engine.
#[cfg(not(test))]
pub(crate) fn check(pci: u32) -> u32 {
    use crate::drivers::firmware::File;
    use libgpu_abi::encode::{ALLOC_FAILED, FAULT, FIRMWARE_MISSING, IMAGE_OK};
    match Plan::prepare(pci, |name, size| {
        let file = File::open(&alloc::format!("/System/Drivers/nvidia/gp108/{}", name))
            .ok_or(Error::Missing)?;
        if file.size != size {
            return Err(Error::Mismatch);
        }
        file.contents(size).ok_or(Error::Layout)
    }) {
        Ok(plan) => {
            crate::serial_println!(
                "NVIDIA GP108: FECS {} bytes, GPCCS {} bytes, {} methods, CPU staging only",
                plan.fecs.image.len(),
                plan.gpccs.image.len(),
                plan.methods().count()
            );
            IMAGE_OK
        }
        Err(Error::Missing) => FIRMWARE_MISSING,
        Err(Error::Memory) => ALLOC_FAILED,
        Err(_) => FAULT,
    }
}
