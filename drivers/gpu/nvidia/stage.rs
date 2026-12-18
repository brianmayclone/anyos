//! GB202 R570.144 boot buffers, before any device receives an address.
//! The caller owns the staged image. Drop reclaims all unpublished buffers,
//! including on a failed allocation or a file read partway through staging.
#[path = "stage/address.rs"]
pub mod address;
#[path = "stage/boot.rs"]
pub mod boot;
#[path = "stage/graphics.rs"]
pub mod graphics;

use super::{
    gsp::{Bundle, ColdBoot, Error, File, Part, PAGE},
    rpc,
};
use alloc::vec::Vec;

// Use the existing streaming implementation without linking any TLS code.
#[path = "../../../libs/libtls/src/crypto/sha256.rs"]
#[allow(dead_code)]
mod sha256;

// Uncompressed SHA-256 digests match scripts/stage-gpu-firmware.py.
const BOOTLOADER: [u8; 32] = [
    0xd4, 0x0b, 0x48, 0xe4, 0x31, 0xd1, 0x70, 0x7d, 0xc7, 0x7a, 0xf3, 0x60, 0x5d, 0xb3, 0x58, 0xed,
    0x7a, 0x32, 0xeb, 0xfc, 0x28, 0x30, 0xeb, 0x74, 0xde, 0x2e, 0xdd, 0xb4, 0xd3, 0x02, 0x50, 0x71,
];
const FMC: [u8; 32] = [
    0xcb, 0x59, 0xa3, 0x5c, 0x1d, 0x4b, 0xd1, 0x27, 0x4d, 0x72, 0x67, 0xfd, 0x10, 0x24, 0x3c, 0x29,
    0xf8, 0x43, 0xff, 0x41, 0xc8, 0x51, 0xb9, 0xcb, 0xd5, 0x9f, 0x5a, 0xf2, 0xdd, 0xd7, 0xfe, 0xce,
];
const GSP: [u8; 32] = [
    0xa8, 0xc3, 0xeb, 0xee, 0xd2, 0x80, 0x32, 0x3a, 0xed, 0xb5, 0x1c, 0x06, 0x1f, 0x32, 0x1e, 0x73,
    0x37, 0x9c, 0xce, 0x7a, 0x9a, 0xe6, 0x43, 0xa3, 0x3d, 0xd0, 0x39, 0x15, 0xdf, 0x02, 0x7f, 0x7f,
];

/// Hash the actual DMA copies in their original file order. Only gaps
/// (headers, metadata and unused signatures) come from the file again.
/// This pins the R570.144 artifacts without a second 60 MiB I/O pass.
struct Digest<'a> {
    file: &'a dyn File,
    offset: usize,
    hash: sha256::Sha256,
}

impl<'a> Digest<'a> {
    fn new(file: &'a dyn File) -> Self {
        Self {
            file,
            offset: 0,
            hash: sha256::Sha256::new(),
        }
    }
    fn add(&mut self, offset: usize, staged: &[u8]) -> Result<(), Error> {
        if self.offset > offset
            || offset
                .checked_add(staged.len())
                .is_none_or(|end| end > self.file.size())
        {
            return Err(Error::Range);
        }
        let mut buf = [0; 1024];
        while self.offset < offset {
            let count = (offset - self.offset).min(buf.len());
            self.file.read_at(self.offset, &mut buf[..count])?;
            self.hash.update(&buf[..count]);
            self.offset += count;
        }
        self.hash.update(staged);
        self.offset += staged.len();
        Ok(())
    }
    fn verify(mut self, expected: &[u8; 32]) -> Result<(), Error> {
        self.add(self.file.size(), &[])?;
        if self.hash.finalize() != *expected {
            return Err(Error::Digest);
        }
        Ok(())
    }
}

const QUEUE_PAGES: usize = 64;
const SHARED_PAGES: usize = 1 + 2 * QUEUE_PAGES;
const CHUNK_PAGES: usize = 16;
const LOG_PAGES: usize = 16;
const MIB: u64 = 1 << 20;

/// NVIDIA R570 production LibOS3 heap policy for a physical GB20x.
/// The 170 MiB minimum belongs to the coverage-instrumented firmware.
pub fn heap_size(fb_mib: u32) -> Result<u64, Error> {
    if !(256..=65536).contains(&fb_mib) {
        return Err(Error::Range);
    }
    let fb_gib = u64::from(fb_mib).div_ceil(1024);
    let fb_charge = (fb_gib * 96 * 1024).next_multiple_of(MIB);
    let channel_charge = (2048 * 48 * 1024u64).next_multiple_of(MIB);
    Ok((22 * MIB + 14 * MIB + fb_charge + channel_charge).max(88 * MIB))
}

/// Exclusive 4 KiB runs from the device owner's allocator. Addresses are
/// candidate DMA addresses pending validation against the DMA domain.
pub trait Memory: Sized {
    fn new(count: usize) -> Option<Self>;
    fn addr(&self) -> u64;
    fn bytes(&self) -> &[u8];
    fn bytes_mut(&mut self) -> &mut [u8];
}

fn u32_at(dst: &mut [u8], offset: usize, value: u32) {
    dst[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn u64_at(dst: &mut [u8], offset: usize, value: u64) {
    dst[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn run<P: Memory>(count: usize) -> Result<P, Error> {
    let mut m = P::new(count).ok_or(Error::Memory)?;
    if count == 0
        || m.bytes().len() != count * PAGE
        || m.addr() == 0
        || m.addr() % PAGE as u64 != 0
        || m.addr()
            .checked_add((count * PAGE) as u64)
            .filter(|&v| v <= 1 << 47)
            .is_none()
    {
        return Err(Error::Dma);
    }
    m.bytes_mut().fill(0);
    Ok(m)
}

fn load<P: Memory>(source: &dyn File, section: Part) -> Result<P, Error> {
    let mut dest = run::<P>(section.len.div_ceil(PAGE))?;
    section.copy(source, &mut dest.bytes_mut()[..section.len])?;
    Ok(dest)
}

fn write_ptes<P: Memory>(m: &mut P, offset: usize, base: u64) {
    let count = m.bytes().len() / PAGE;
    let dst = m.bytes_mut();
    for i in 0..count {
        u64_at(dst, offset + i * 8, base + (i * PAGE) as u64);
    }
}

fn region<P: Memory>(args: &mut [u8], index: usize, name: &[u8], region: &P) {
    // LibOS id8 packs the first character into the highest occupied byte.
    let id = name.iter().fold(0u64, |id, &b| (id << 8) | u64::from(b));
    let offset = index * 32;
    u64_at(args, offset, id);
    u64_at(args, offset + 8, region.addr());
    u64_at(args, offset + 16, region.bytes().len() as u64);
    args[offset + 24] = 1; // LIBOS_MEMORY_REGION_CONTIGUOUS
    args[offset + 25] = 1; // LIBOS_MEMORY_REGION_LOC_SYSMEM
}

/// Complete system-memory staging, with the COT packet retained as CPU
/// bytes. Publishing COT requires a separate handoff with device ownership,
/// mapped DMA, reserved VRAM and a functioning RM initialization path.
pub struct Stage<P: Memory> {
    app_version: u32,
    pub image: Vec<P>,
    pub radix: P,
    pub boot: P,
    pub fmc: P,
    pub signature: P,
    pub wpr: P,
    pub fmc_args: P,
    pub libos: P,
    pub rm_args: P,
    pub logs: [P; 3],
    pub shared: P,
    pub cot: [u8; 868],
    pub minimum_fb_bytes: u64,
}

/// PCI segment zero, from the kernel's live config-space view. These are
/// device aperture bases. The CPU framebuffer address can be offset within
/// an aperture and must not be substituted for the physical FB BAR here.
#[derive(Clone, Copy)]
pub struct BootDevice {
    pub bdf: (u8, u8, u8),
    pub gop_owner: Option<(u8, u8, u8)>,
    pub subsystem: u32,
    pub revision: u8,
    pub apertures: [u64; 3],
    pub wide_bar0: bool,
    pub clock_boost: bool,
}

impl BootDevice {
    /// R570 GspSystemInfo for a primary, bare-metal GB202. Unknown
    /// optional ACPI and PCIe capabilities are left invalid/disabled.
    fn info(self) -> Result<[u8; 928], Error> {
        let (bus, slot, function) = self.bdf;
        if self.gop_owner != Some(self.bdf)
            || slot >= 32
            || function >= 8
            || matches!(self.subsystem, 0 | u32::MAX)
        {
            return Err(Error::Descriptor);
        }
        let mut info = [0; 928];
        for (i, &base) in self.apertures.iter().enumerate() {
            if base < 0x100000
                || base % PAGE as u64 != 0
                || base >= 1 << 52
                || self.apertures[..i].contains(&base)
            {
                return Err(Error::Range);
            }
            u64_at(&mut info, i * 8, base);
        }
        u64_at(
            &mut info,
            32,
            (u64::from(bus) << 8) | u64::from(slot << 3 | function),
        );
        u64_at(&mut info, 72, 1 << 47); // end of low x86-64 canonical addresses
        u32_at(&mut info, 80, 0x92000); // NV_EP_PCFGM
        u32_at(&mut info, 84, 0x1000);
        u32_at(&mut info, 88, 0x2b8510de);
        u32_at(&mut info, 92, self.subsystem);
        u32_at(&mut info, 96, u32::from(self.revision));
        info[126] = self.wide_bar0 as u8;
        info[896] = 1; // bIsPrimary, checked against the EFI GOP owner
        info[912] = self.clock_boost as u8;
        u64_at(&mut info, 920, PAGE as u64);
        Ok(info)
    }
}

impl<P: Memory> Stage<P> {
    pub fn queue_boot(&mut self, device: BootDevice) -> Result<rpc::Counters, Error> {
        let end = (QUEUE_PAGES + 1) * PAGE;
        rpc::boot_commands(&mut self.shared.bytes_mut()[PAGE..end], &device.info()?)
            .map_err(|_| Error::Descriptor)
    }

    pub fn prepare(
        bundle: &Bundle,
        fmc_file: &dyn File,
        boot_file: &dyn File,
        rm_file: &dyn File,
        fb_mib: u32,
    ) -> Result<Self, Error> {
        let heap = heap_size(fb_mib)?;
        let pages = bundle.image.len / PAGE;
        if pages == 0 || pages > 32768 || bundle.image.len % PAGE != 0 {
            return Err(Error::Range);
        }
        let mut rm_hash = Digest::new(rm_file);
        let mut image = Vec::new();
        let mut addresses = Vec::new();
        image
            .try_reserve_exact(pages.div_ceil(CHUNK_PAGES))
            .map_err(|_| Error::Memory)?;
        addresses
            .try_reserve_exact(pages)
            .map_err(|_| Error::Memory)?;
        // Stream from the validated section straight into frame runs.
        for first in (0..pages).step_by(CHUNK_PAGES) {
            let count = (pages - first).min(CHUNK_PAGES);
            let section = Part {
                offset: bundle
                    .image
                    .offset
                    .checked_add(first * PAGE)
                    .ok_or(Error::Range)?,
                len: count * PAGE,
            };
            let chunk = load::<P>(rm_file, section)?;
            rm_hash.add(section.offset, chunk.bytes())?;
            addresses.extend((0..count).map(|p| chunk.addr() + (p * PAGE) as u64));
            image.push(chunk);
        }

        let n = bundle.table_pages();
        let mut radix = run::<P>(n)?;
        let mut phys = Vec::new();
        let mut tables = Vec::new();
        phys.try_reserve_exact(n).map_err(|_| Error::Memory)?;
        tables.try_reserve_exact(n).map_err(|_| Error::Memory)?;
        phys.extend((0..n).map(|p| radix.addr() + (p * PAGE) as u64));
        tables.resize(n, [0; 512]);
        let root = bundle.radix3(&addresses, &phys, &mut tables)?;
        for (page, entries) in radix.bytes_mut().chunks_exact_mut(PAGE).zip(tables.iter()) {
            for (i, &addr) in entries.iter().enumerate() {
                u64_at(page, 8 * i, addr);
            }
        }
        drop(tables);
        drop(addresses);

        let boot = load::<P>(boot_file, bundle.boot.image)?;
        let fmc = load::<P>(fmc_file, bundle.fmc.image)?;
        let signature = load::<P>(rm_file, bundle.signature)?;
        rm_hash.add(bundle.signature.offset, signature.bytes())?;
        rm_hash.verify(&GSP)?;
        let mut boot_hash = Digest::new(boot_file);
        boot_hash.add(
            bundle.boot.image.offset,
            &boot.bytes()[..bundle.boot.image.len],
        )?;
        boot_hash.verify(&BOOTLOADER)?;
        let mut fmc_hash = Digest::new(fmc_file);
        fmc_hash.add(0x150, &bundle.fmc.hash)?;
        fmc_hash.add(0x180, &bundle.fmc.signature)?;
        fmc_hash.add(0x1e0, &bundle.fmc.public_key)?;
        fmc_hash.add(
            bundle.fmc.image.offset,
            &fmc.bytes()[..bundle.fmc.image.len],
        )?;
        fmc_hash.verify(&FMC)?;
        let mut shared = run::<P>(SHARED_PAGES)?;
        let shared_base = shared.addr();
        write_ptes(&mut shared, 0, shared_base);
        let status = (QUEUE_PAGES + 1) * PAGE;
        rpc::init_command(&mut shared.bytes_mut()[PAGE..status]).map_err(|_| Error::Descriptor)?;
        // The peer initializes the status queue. Never fabricate its header.
        let mut rm_args = run::<P>(1)?;
        let rm = rm_args.bytes_mut();
        u64_at(rm, 0, shared.addr());
        u32_at(rm, 8, SHARED_PAGES as u32);
        u64_at(rm, 16, PAGE as u64);
        u64_at(rm, 24, status as u64);
        rm[48] = 1; // bDmemStack, cold boot, no power transition

        let mut logs = [run::<P>(LOG_PAGES)?, run(LOG_PAGES)?, run(LOG_PAGES)?];
        let mut libos = run::<P>(1)?;
        for (i, (log, name)) in logs
            .iter_mut()
            .zip([b"LOGINIT".as_slice(), b"LOGINTR", b"LOGRM"])
            .enumerate()
        {
            write_ptes(log, 8, log.addr());
            region(libos.bytes_mut(), i, name, log);
        }
        region(libos.bytes_mut(), 3, b"RMARGS", &rm_args);
        let mut wpr = run::<P>(1)?;
        let mut fmc_args = run::<P>(1)?;
        let args = bundle.cold_boot(ColdBoot {
            radix_root: root,
            bootloader: boot.addr(),
            rm_signature: signature.addr(),
            metadata: wpr.addr(),
            libos_args: libos.addr(),
            firmware_heap_bytes: heap,
        })?;
        wpr.bytes_mut()[..256].copy_from_slice(&args.wpr);
        fmc_args.bytes_mut()[..80].copy_from_slice(&args.params);

        // NVIDIA NVDM_PAYLOAD_COT v2, packed. Unused portions of the
        // variable-algorithm signature and key fields remain zeroed.
        let mut cot = [0u8; 868];
        u32_at(&mut cot, 0, 0xc0000000);
        u32_at(&mut cot, 4, 0x1410de7e);
        let payload = &mut cot[8..];
        u32_at(payload, 0, 2 | (860 << 16));
        u64_at(payload, 4, fmc.addr());
        u64_at(payload, 24, u64::from(args.reserved_bytes));
        u32_at(payload, 32, 1 << 20);
        payload[36..84].copy_from_slice(&bundle.fmc.hash);
        payload[84..181].copy_from_slice(&bundle.fmc.public_key);
        payload[468..564].copy_from_slice(&bundle.fmc.signature);
        u64_at(payload, 852, fmc_args.addr());

        // This is a lower bound, before firmware alignment and LSB headers.
        // On Hopper+ ACR, not the CPU, places WPR2 at the top of VRAM.
        let minimum_fb_bytes = u64::from(args.reserved_bytes)
            + MIB
            + bundle.boot.image.len as u64
            + bundle.image.len as u64
            + heap
            + 0x220000
            + 256;
        if minimum_fb_bytes > u64::from(fb_mib) * MIB || minimum_fb_bytes > 256 * MIB {
            return Err(Error::Range);
        }
        let staged = Self {
            app_version: bundle.boot.app_version,
            minimum_fb_bytes,
            image,
            radix,
            boot,
            fmc,
            signature,
            wpr,
            fmc_args,
            libos,
            rm_args,
            logs,
            shared,
            cot,
        };
        staged.check_disjoint()?;
        Ok(staged)
    }

    fn buffers(&self) -> impl Iterator<Item = &P> {
        self.image.iter().chain(self.logs.iter()).chain([
            &self.radix,
            &self.boot,
            &self.fmc,
            &self.signature,
            &self.wpr,
            &self.fmc_args,
            &self.libos,
            &self.rm_args,
            &self.shared,
        ])
    }
    fn check_disjoint(&self) -> Result<(), Error> {
        let mut spans = Vec::new();
        spans
            .try_reserve_exact(self.image.len() + 12)
            .map_err(|_| Error::Memory)?;
        spans.extend(
            self.buffers()
                .map(|b| (b.addr(), b.addr() + b.bytes().len() as u64)),
        );
        spans.sort_unstable();
        if spans.windows(2).any(|s| s[0].1 > s[1].0) {
            return Err(Error::Dma);
        }
        Ok(())
    }
    pub fn pages(&self) -> usize {
        self.buffers().map(|p| p.bytes().len() / PAGE).sum()
    }
}
