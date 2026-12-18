//! Blackwell GB20x, GSP-RM 570.144 cold-boot inputs. This stage never
//! starts firmware. Signature verification by the FSP/GSP is still required.
//! Keep the 60+ MiB RISC-V image out of the kernel heap. Read headers first,
//! then stream into the DMA provider's pinned buffers in bounded pieces.
use alloc::vec::Vec;

pub const PAGE: usize = 4096;
const FANOUT: usize = PAGE / 8;
const MAX_IMAGE: usize = 128 << 20;
type Result<T> = core::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Read,
    Header,
    Range,
    Section,
    Version,
    Checksum,
    Digest,
    Descriptor,
    Dma,
    Memory,
}

pub trait File {
    fn size(&self) -> usize;
    fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<()>;
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    // All callers pass fixed offsets within previously read fixed headers.
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn quad(bytes: &[u8], offset: usize) -> usize {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap()) as usize
}

fn block<const N: usize>(file: &dyn File, offset: usize) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_at(offset, &mut bytes)?;
    Ok(bytes)
}

#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub offset: usize,
    pub len: usize,
}

impl Part {
    fn checked(offset: usize, len: usize, max: usize) -> Result<Self> {
        if len == 0 || offset.checked_add(len).is_none_or(|end| end > max) {
            return Err(Error::Range);
        }
        Ok(Self { offset, len })
    }

    /// The caller holds the same file handle for inspection and staging.
    pub fn copy(self, file: &dyn File, dest: &mut [u8]) -> Result<()> {
        if self.len != dest.len() {
            return Err(Error::Range);
        }
        Self::checked(self.offset, self.len, file.size())?;
        for (i, dst) in dest.chunks_mut(65536).enumerate() {
            file.read_at(self.offset + i * 65536, dst)?;
        }
        Ok(())
    }
}

fn section_name(strings: &[u8], pos: u32) -> Result<&[u8]> {
    let tail = strings.get(pos as usize..).ok_or(Error::Section)?;
    Ok(&tail[..tail.iter().position(|&b| b == 0).ok_or(Error::Section)?])
}

pub struct Fmc {
    pub image: Part,
    pub hash: [u8; 48],
    pub signature: [u8; 96],
    pub public_key: [u8; 97],
}

fn crc32(file: &dyn File, part: Part) -> Result<u32> {
    let mut bytes = [0; 1024];
    let mut crc = !0u32;
    for offset in (0..part.len).step_by(bytes.len()) {
        let n = (part.len - offset).min(bytes.len());
        file.read_at(part.offset + offset, &mut bytes[..n])?;
        for &b in &bytes[..n] {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            }
        }
    }
    Ok(!crc)
}

fn fmc(file: &dyn File) -> Result<Fmc> {
    // This signed envelope has a fixed ELF32 layout. sh_info contains the
    // IEEE CRC32 of the payload, not a cryptographic signature verdict.
    let h = block::<52>(file, 0)?;
    if file.size() > 1024 * 1024
        || &h[..7] != b"\x7fELF\x01\x01\x01"
        || h[7..20].iter().any(|&v| v != 0)
        || word(&h, 20) != 1
        || word(&h, 24) != 0
        || word(&h, 28) != 0
        || word(&h, 32) != 52
        || word(&h, 36) != 0
        || word(&h, 40) != 52
        || word(&h, 44) != 40 << 16
        || word(&h, 48) != (1 << 16) | 6
    {
        return Err(Error::Header);
    }
    let table = block::<240>(file, 52)?;
    if table[..40].iter().any(|&v| v != 0)
        || word(&table, 44) != 3
        || word(&table, 48) != 32
        || word(&table, 56) != 292
        || word(&table, 60) != 42
    {
        return Err(Error::Section);
    }
    let strings = block::<42>(file, 292)?;
    let mut prev = 334;
    let mut parts = [Part { offset: 0, len: 0 }; 4];
    for (i, (name, size)) in [
        (b"hash".as_slice(), 48),
        (b"signature", 96),
        (b"publickey", 97),
        (b"image", 0),
    ]
    .into_iter()
    .enumerate()
    {
        let sh = &table[(i + 2) * 40..];
        let part = Part::checked(word(sh, 16) as usize, word(sh, 20) as usize, file.size())?;
        if section_name(&strings, word(sh, 0))? != name
            || word(sh, 4) != 1
            || word(sh, 8) != 0xfff00102
            || part.offset < prev
            || part.offset % 4 != 0
            || (size != 0 && part.len != size)
        {
            return Err(Error::Section);
        }
        if crc32(file, part)? != word(sh, 28) {
            return Err(Error::Checksum);
        }
        prev = part.offset + part.len;
        parts[i] = part;
    }
    if prev != file.size() {
        return Err(Error::Range);
    }
    Ok(Fmc {
        image: parts[3],
        hash: block(file, parts[0].offset)?,
        signature: block(file, parts[1].offset)?,
        public_key: block(file, parts[2].offset)?,
    })
}

pub struct Bootloader {
    pub app_version: u32,
    pub image: Part,
    pub manifest: Part,
    pub data: Part,
    pub code: Part,
}

fn boot(file: &dyn File) -> Result<Bootloader> {
    let h = block::<108>(file, 0)?;
    // NVIDIA bin header followed by RM_RISCV_UCODE_DESC v5. The reported
    // container length includes 256-byte alignment missing on disk.
    if file.size() > 1024 * 1024
        || word(&h, 0) != 0x10de
        || word(&h, 4) != 1
        || word(&h, 8) as usize != file.size().next_multiple_of(256)
        || word(&h, 12) != 24
        || word(&h, 16) != 108
        || word(&h, 24) != 5
        || word(&h, 80) != 1
    {
        return Err(Error::Header);
    }
    let image = Part::checked(108, word(&h, 20) as usize, file.size())?;
    let segment = |i| Part::checked(word(&h, i) as usize, word(&h, i + 4) as usize, image.len);
    let (manifest, data, code) = (segment(56)?, segment(64)?, segment(72)?);
    if image.offset + image.len != file.size()
        || manifest.offset + manifest.len > data.offset
        || data.offset + data.len > code.offset
    {
        return Err(Error::Descriptor);
    }
    Ok(Bootloader {
        app_version: word(&h, 52),
        image,
        manifest,
        data,
        code,
    })
}

fn rm(file: &dyn File) -> Result<(Part, Part)> {
    let h = block::<64>(file, 0)?;
    if file.size() > MAX_IMAGE
        || &h[..7] != b"\x7fELF\x02\x01\x01"
        || word(&h, 16) != (243 << 16) | 1
        || word(&h, 20) != 1
        || word(&h, 52) != 64
        || word(&h, 56) != 64 << 16
        || word(&h, 60) != (13 << 16) | 14
    {
        return Err(Error::Header);
    }
    let table = quad(&h, 40);
    if table.checked_add(14 * 64) != Some(file.size()) {
        return Err(Error::Range);
    }
    let sections = block::<896>(file, table)?;
    let shstr = &sections[13 * 64..];
    if word(shstr, 4) != 3 || quad(shstr, 32) > 1024 {
        return Err(Error::Section);
    }
    let names = Part::checked(quad(shstr, 24), quad(shstr, 32), table)?;
    let mut strings = [0; 1024];
    names.copy(file, &mut strings[..names.len])?;
    let mut image = None;
    let mut version = None;
    let mut signature = None;
    let mut end = 64;
    // R570 ELF data is monotonically ordered, with the section table last.
    for sh in sections.chunks_exact(64).skip(1) {
        let part = Part::checked(quad(sh, 24), quad(sh, 32), table)?;
        if part.offset < end {
            return Err(Error::Range);
        }
        end = part.offset + part.len;
        let slot = match section_name(&strings[..names.len], word(sh, 0))? {
            b".fwimage" => &mut image,
            b".fwversion" => &mut version,
            b".fwsignature_gb20x" => &mut signature,
            _ => continue,
        };
        if word(sh, 4) != 1 || slot.replace(part).is_some() {
            return Err(Error::Section);
        }
    }
    let image = image.ok_or(Error::Section)?;
    let signature = signature.ok_or(Error::Section)?;
    let version = version.ok_or(Error::Section)?;
    if image.len % PAGE != 0 || signature.len != PAGE {
        return Err(Error::Section);
    }
    if version.len != 8 || &block::<8>(file, version.offset)? != b"570.144\0" {
        return Err(Error::Version);
    }
    Ok((image, signature))
}

pub struct Bundle {
    pub fmc: Fmc,
    pub boot: Bootloader,
    pub image: Part,
    pub signature: Part,
}

pub fn inspect(fmc_file: &dyn File, boot_file: &dyn File, rm_file: &dyn File) -> Result<Bundle> {
    let (image, signature) = rm(rm_file)?;
    Ok(Bundle {
        fmc: fmc(fmc_file)?,
        boot: boot(boot_file)?,
        image,
        signature,
    })
}

/// Addresses here are DMA bus addresses from the provider. Neither x86
/// physical addresses nor the channel's GPU virtual addresses belong here.
fn valid_dma(addr: u64) -> bool {
    addr != 0 && addr % PAGE as u64 == 0 && addr < 1 << 47
}

impl Bundle {
    pub fn table_pages(&self) -> usize {
        2 + (self.image.len / PAGE).div_ceil(FANOUT)
    }

    /// Populate preallocated radix-3 pages in order (root, directory,
    /// leaves). The caller retains all pinned mappings through GSP shutdown.
    pub fn radix3(
        &self,
        image: &[u64],
        addresses: &[u64],
        tables: &mut [[u64; FANOUT]],
    ) -> Result<u64> {
        if image.len() != self.image.len / PAGE
            || addresses.len() != self.table_pages()
            || tables.len() != addresses.len()
            || addresses.len() > FANOUT + 2
        {
            return Err(Error::Dma);
        }
        let mut pages = Vec::new();
        pages
            .try_reserve_exact(image.len() + addresses.len())
            .map_err(|_| Error::Memory)?;
        pages.extend_from_slice(image);
        pages.extend_from_slice(addresses);
        pages.sort_unstable();
        if pages.iter().any(|&p| !valid_dma(p)) || pages.windows(2).any(|p| p[0] == p[1]) {
            return Err(Error::Dma);
        }
        tables.fill([0; FANOUT]);
        tables[0][0] = addresses[1];
        tables[1][..addresses.len() - 2].copy_from_slice(&addresses[2..]);
        for (dst, src) in tables[2..].iter_mut().zip(image.chunks(FANOUT)) {
            dst[..src.len()].copy_from_slice(src);
        }
        Ok(addresses[0])
    }
}

/// Addresses are bus mappings in the device's DMA domain. All buffers must
/// remain owned by the caller until shutdown. The manager selects the heap
/// from the detected VRAM and firmware policy, independently of PCI BAR size.
#[derive(Clone, Copy)]
pub struct ColdBoot {
    pub radix_root: u64,
    pub bootloader: u64,
    pub rm_signature: u64,
    pub metadata: u64,
    pub libos_args: u64,
    pub firmware_heap_bytes: u64,
}

/// R570 cold-boot descriptors, before FSP authentication. No resume flags,
/// no partition RPC, and no "verified" status supplied by the CPU.
pub struct BootArgs {
    pub wpr: [u8; 256],
    pub params: [u8; 80],
    pub reserved_bytes: u32,
}

impl Bundle {
    pub fn cold_boot(&self, boot: ColdBoot) -> Result<BootArgs> {
        const NON_WPR: u32 = 0x220000;
        const PMU: u32 = 0x1820000;
        if boot.firmware_heap_bytes == 0 || boot.firmware_heap_bytes % (1 << 20) != 0 {
            return Err(Error::Descriptor);
        }
        let spans = [
            (boot.radix_root, PAGE),
            (boot.bootloader, self.boot.image.len),
            (boot.rm_signature, self.signature.len),
            (boot.metadata, PAGE),
            (boot.libos_args, PAGE),
        ];
        for (i, &(base, len)) in spans.iter().enumerate() {
            if !valid_dma(base)
                || base + len as u64 > 1 << 47
                || spans[..i]
                    .iter()
                    .any(|&(other, n)| base < other + n as u64 && other < base + len as u64)
            {
                return Err(Error::Dma);
            }
        }
        let mut wpr = [0; 256];
        // GspFwWprMeta rev 1. Offsets for FB carveouts are firmware owned.
        for (offset, value) in [
            (0, 0xdc3aae21371a60b3u64),
            (8, 1),
            (16, boot.radix_root),
            (24, self.image.len as u64),
            (32, boot.bootloader),
            (40, self.boot.image.len as u64),
            (48, self.boot.code.offset as u64),
            (56, self.boot.data.offset as u64),
            (64, self.boot.manifest.offset as u64),
            (72, boot.rm_signature),
            (80, self.signature.len as u64),
            (104, NON_WPR as u64),
            (128, boot.firmware_heap_bytes),
            (160, 1 << 20),
            (192, 128 << 10),
        ] {
            wpr[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
        }
        wpr[244..248].copy_from_slice(&PMU.to_le_bytes());
        let mut params = [0; 80];
        // GSP_FMC_BOOT_PARAMS, bootGspRmParams and gspRmParams.
        params[8] = 1; // coherent system memory
        params[12..16].copy_from_slice(&256u32.to_le_bytes());
        params[16..24].copy_from_slice(&boot.metadata.to_le_bytes());
        params[36] = 1; // cold GSP-RM boot
        params[40] = 2; // non-coherent system memory
        params[48..56].copy_from_slice(&boot.libos_args.to_le_bytes());
        Ok(BootArgs {
            wpr,
            params,
            reserved_bytes: (NON_WPR + PMU).next_multiple_of(2 << 20),
        })
    }
}
