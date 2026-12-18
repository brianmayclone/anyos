//! Native Granite Ridge early boot. All MMIO is confined to this module.
//! Only private GPU-local VRAM may be handed to the PSP. Kernel scratch
//! pages are CPU-owned and their physical addresses are never published.
use crate::sync::spinlock::Spinlock;
use crate::{
    arch::x86::pit,
    crypto::sha256::sha256,
    drivers::{
        gpu::video::{
            dma::Pages,
            file::File,
            probe,
            vcn::{self, bootstrap as boot, discovery, firmware, smu},
        },
        pci::PciDevice,
    },
};
use alloc::vec::Vec;
use libgpu_abi::encode::*;

const PAGE: usize = 4096;
struct Images {
    vcn: Vec<u8>,
    toc: Vec<u8>,
}
struct Stage {
    toc: Pages,
    code: Pages,
    cmd: Pages,
    runtime: Pages,
}

fn read(path: &str, limit: usize) -> Result<Vec<u8>, u32> {
    let Some(file) = File::open(path) else {
        crate::serial_println!("AMD: missing {}", path);
        return Err(FIRMWARE_MISSING);
    };
    file.contents(limit).ok_or_else(|| {
        crate::serial_println!("AMD: invalid size or read error for {}", path);
        FAULT
    })
}

impl Images {
    fn load() -> Result<Self, u32> {
        let vcn = read(firmware::PATH, firmware::MAX_BYTES)?;
        let img = boot::image(&vcn, sha256).map_err(|e| {
            crate::serial_println!("AMD: rejected VCN header, CRC or SHA256 ({:?})", e);
            FAULT
        })?;
        crate::serial_println!(
            "AMD: VCN headers OK, version={:08x}, ucode={} bytes, CRC32={:08x}, cache={} bytes",
            img.version,
            img.ucode.len(),
            img.crc32,
            img.cache_bytes
        );
        let toc = read(boot::TOC_PATH, boot::TOC_BYTES)?;
        boot::toc(&toc, sha256).map_err(|_| {
            crate::serial_println!("AMD: rejected PSP 13.0.5 TOC header or SHA256");
            FAULT
        })?;
        Ok(Self { vcn, toc })
    }

    fn stage(&self) -> Result<Stage, u32> {
        let img = firmware::parse(&self.vcn).map_err(|_| FAULT)?;
        let toc = boot::toc(&self.toc, sha256).map_err(|_| FAULT)?;
        let allocate = |n: usize| Pages::new(n.div_ceil(PAGE), 48).ok_or(ALLOC_FAILED);
        let mut stage = Stage {
            toc: allocate(toc.len())?,
            code: allocate(img.staging_bytes())?,
            cmd: allocate(PAGE)?,
            runtime: allocate(firmware::RUNTIME_BYTES)?,
        };
        stage.toc.bytes_mut()[..toc.len()].copy_from_slice(toc);
        stage.code.bytes_mut()[..img.ucode.len()].copy_from_slice(img.ucode);
        if &stage.toc.bytes()[..toc.len()] != toc
            || &stage.code.bytes()[..img.ucode.len()] != img.ucode
            || stage.code.bytes()[img.ucode.len()..]
                .iter()
                .any(|b| *b != 0)
            || stage.runtime.bytes().iter().any(|b| *b != 0)
            || stage.cmd.bytes().iter().any(|b| *b != 0)
        {
            return Err(FAULT);
        }
        crate::serial_println!(
            "AMD: staged PSP TOC={} VCN={} runtime={} bytes in private RAM",
            toc.len(),
            img.ucode.len(),
            firmware::RUNTIME_BYTES
        );
        Ok(stage)
    }
}

/// Same firmware and RAM path as an opt-in device boot. Drops all pages
/// before returning. Does not touch PCI, MMIO or a hardware ring.
pub(crate) fn stage_vcn() -> u32 {
    let files = match Images::load() {
        Ok(f) => f,
        Err(flags) => return flags,
    };
    IMAGE_OK
        | match files.stage() {
            Ok(_) => DMA_STAGED,
            Err(flags) => flags,
        }
}

/// Only one integrated Granite Ridge GPU can own this reservation. A live
/// ring or failed operation leaves it reserved for the rest of the boot.
struct Reservation {
    area: boot::Candidate,
    ready: Option<(firmware::Windows, boot::VideoRings)>,
}
static CLAIMED: Spinlock<Option<Reservation>> = Spinlock::new(None);

#[derive(Clone, Copy)]
struct Registers(*mut u32);
impl Registers {
    fn new(p: &PciDevice, page: usize) -> Result<Self, u32> {
        probe::page(p, 5, page).map(Self).ok_or(MMIO_UNAVAILABLE)
    }
    fn read(self, dw: usize) -> u32 {
        assert!(dw < PAGE / 4);
        unsafe { self.0.add(dw).read_volatile() }
    }
    fn write(self, dw: usize, value: u32) {
        assert!(dw < PAGE / 4);
        unsafe { self.0.add(dw).write_volatile(value) }
    }
}

/// MM_INDEX and MM_INDEX_HI hold a byte offset within local video memory.
/// Restore both even after a timeout. No MM_DATA writes during discovery.
struct Aperture {
    regs: Registers,
    index: u32,
    high: u32,
    size: u64,
}
impl Aperture {
    fn new(regs: Registers, size: u64) -> Result<Self, u32> {
        let index = regs.read(0);
        let high = regs.read(6);
        if index == u32::MAX || high == u32::MAX {
            return Err(MMIO_UNAVAILABLE);
        }
        Ok(Self {
            regs,
            index,
            high,
            size,
        })
    }
    fn select(&mut self, offset: u64) {
        self.regs.write(0, offset as u32 | 0x80000000);
        self.regs.write(6, (offset >> 31) as u32);
    }
    fn read(&mut self, offset: u64, dst: &mut [u8]) -> Result<(), boot::Error> {
        if offset % 4 != 0
            || dst.len() % 4 != 0
            || !offset
                .checked_add(dst.len() as u64)
                .is_some_and(|end| end <= self.size)
        {
            return Err(boot::Error::Address);
        }
        for (i, b) in dst.chunks_exact_mut(4).enumerate() {
            self.select(offset + 4 * i as u64);
            b.copy_from_slice(&self.regs.read(1).to_le_bytes());
        }
        Ok(())
    }
}
impl Drop for Aperture {
    fn drop(&mut self) {
        self.regs.write(0, self.index);
        self.regs.write(6, self.high);
        let _ = self.regs.read(0);
    }
}

/// MP0 C2PMSG registers indexed from SOC15 segment 0, DWORD 0x16000.
const SOS_LIFE: usize = 0x91; // 81
const CTRL: usize = 0x80; // 64
const WPTR: usize = 0x83; // 67
const ADDR_LO: usize = 0x85;
const ADDR_HI: usize = 0x86;
const SIZE: usize = 0x87;

fn ring_available(mp: Registers) -> bool {
    !matches!(mp.read(SOS_LIFE), 0 | u32::MAX)
        && mp.read(CTRL) & 0x8000ffff == 0x80000000
        && [WPTR, ADDR_LO, ADDR_HI, SIZE]
            .iter()
            .all(|i| mp.read(*i) == 0)
}

/// NBIF segment 0. Only constructed after selection of one device and
/// exclusive claim of its memory, before secondary CPUs or other drivers.
struct Mp1(Registers);

// SAFETY: activate() validates both hubs, the PSP, the calibrated timer
// and the complete IP layout. CLAIMED is never relinquished after a probe.
// PCIE_INDEX2 and DATA2 occupy a separate pair on the same UC page.
unsafe impl smu::Port for Mp1 {
    fn read(&mut self, reg: smu::Register) -> u32 {
        self.0.read(reg as usize)
    }
    fn write(&mut self, reg: smu::Register, value: u32) {
        self.0.write(reg as usize, value)
    }
    fn ticks(&self) -> u64 {
        pit::rdtsc()
    }
    fn ticks_per_second(&self) -> u64 {
        pit::tsc_hz()
    }
}

/// The polling deadlines use the calibrated TSC because the BSP might
/// not yet receive scheduler or timer interrupts.
fn wait(mut ready: impl FnMut() -> bool) -> Result<(), boot::Error> {
    let start = pit::rdtsc();
    let budget = pit::tsc_hz() / 2;
    for _ in 0..2_000_000 {
        if ready() {
            return Ok(());
        }
        if pit::rdtsc().wrapping_sub(start) >= budget {
            break;
        }
        core::hint::spin_loop();
    }
    Err(boot::Error::Timeout)
}

struct Local<'a> {
    mp: Registers,
    vram: &'a mut Aperture,
    area: boot::Candidate,
}
impl Local<'_> {
    fn address(&self, offset: u64, len: usize) -> Result<u64, boot::Error> {
        // The lower 16 MiB are exclusively for the PSP-protected TMR.
        // Never access this memory through MM_DATA, even before SETUP_TMR.
        if offset < boot::TMR_LIMIT
            || offset % 4 != 0
            || len % 4 != 0
            || !offset
                .checked_add(len as u64)
                .is_some_and(|end| end <= boot::ARENA)
        {
            return Err(boot::Error::Address);
        }
        Ok(self.area.offset + offset)
    }
}

// SAFETY: constructed once on the BSP after both MC windows agree,
// the APU firmware, E820, PCI alias and ring-ownership checks pass,
// and the entire GPU-local allocation has been claimed.
unsafe impl boot::Transport for Local<'_> {
    fn upload(&mut self, off: u64, src: &[u8]) -> Result<(), boot::Error> {
        let base = self.address(off, src.len())?;
        let start = pit::rdtsc();
        let limit = pit::tsc_hz() * 2;
        for (i, b) in src.chunks_exact(4).enumerate() {
            if i % 1024 == 0 && pit::rdtsc().wrapping_sub(start) > limit {
                return Err(boot::Error::Timeout);
            }
            let addr = base + 4 * i as u64;
            let value = u32::from_le_bytes(b.try_into().unwrap());
            self.vram.select(addr);
            self.vram.regs.write(1, value);
            self.vram.select(addr);
            if self.vram.regs.read(1) != value {
                return Err(boot::Error::Transfer);
            }
        }
        Ok(())
    }
    fn download(&mut self, off: u64, dst: &mut [u8]) -> Result<(), boot::Error> {
        let base = self.address(off, dst.len())?;
        self.vram.read(base, dst)
    }
    fn create_ring(&mut self, mc: u64) -> Result<(), boot::Error> {
        let mp = self.mp;
        if !ring_available(mp) || mc != self.area.mc + 19 * 1024 * 1024 {
            return Err(boot::Error::Owner);
        }
        mp.write(ADDR_LO, mc as u32);
        mp.write(ADDR_HI, (mc >> 32) as u32);
        mp.write(SIZE, PAGE as u32);
        if mp.read(ADDR_LO) != mc as u32
            || mp.read(ADDR_HI) != (mc >> 32) as u32
            || mp.read(SIZE) != PAGE as u32
        {
            return Err(boot::Error::Transfer);
        }
        mp.write(CTRL, 0x20000); // INIT_GPCOM_RING
        let now = pit::rdtsc();
        let settle = pit::tsc_hz() / 50; // PSP v13 requires a 20 ms delay
        wait(|| pit::rdtsc().wrapping_sub(now) >= settle)?;
        wait(|| mp.read(CTRL) & 0x80000000 != 0)?;
        if mp.read(CTRL) & 0x8000ffff != 0x80000000 || mp.read(WPTR) != 0 {
            return Err(boot::Error::Reply);
        }
        Ok(())
    }
    fn submit(&mut self, old: u32, next: u32, fence: u64, seq: u32) -> Result<(), boot::Error> {
        let addr = self.address(fence, 4)?;
        self.vram.select(addr);
        if self.mp.read(WPTR) != old
            || next != old + 16
            || next >= 1024
            || self.vram.regs.read(1) != seq - 1
        {
            return Err(boot::Error::Owner);
        }
        // VRAM writes were read back above. Only now publish the frame.
        self.mp.write(WPTR, next);
        wait(|| {
            self.vram.select(addr);
            self.vram.regs.read(1) == seq
        })
    }
}

fn bytes(n: usize) -> Result<Vec<u8>, u32> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| ALLOC_FAILED)?;
    v.resize(n, 0);
    Ok(v)
}

fn memory(p: &PciDevice, mib: u32) -> Result<boot::Framebuffer, u32> {
    // GC 10.3.6 at 0x1260 and MMHUB 2.4.1 segment 1 at 0x1a000.
    let gfx = Registers::new(p, 0xa000)?;
    let mm = Registers::new(p, 0x6a000)?;
    let contexts = Registers::new(p, 0x69000)?;
    for i in 0..16 {
        if gfx.read(0x5c + i) & 1 != 0 || contexts.read(0x340 + i) & 1 != 0 {
            crate::serial_println!("AMD: existing GPUVM context {}, leaving device alone", i);
            return Err(IN_USE);
        }
    }
    let g = [gfx.read(0x15c), gfx.read(0x15d), gfx.read(0x147)];
    let m = [mm.read(0xec), mm.read(0xed), mm.read(0xd7)];
    boot::Framebuffer::from_registers(mib, g, m).map_err(|_| {
        crate::serial_println!(
            "AMD: framebuffer mapping mismatch GC={:x?} MMHUB={:x?}",
            g,
            m
        );
        UNSUPPORTED
    })
}

fn activate(
    p: &PciDevice,
    mib: u32,
    mp: Registers,
    vram: &mut Aperture,
    files: &Images,
    mut stage: Stage,
) -> Result<u32, u32> {
    if !ring_available(mp) {
        crate::serial_println!("AMD: no free PSP 13.0.5 kernel ring or SOS unavailable");
        return Err(IN_USE);
    }
    if !(1_000_000..=100_000_000_000).contains(&pit::tsc_hz()) {
        return Err(UNSUPPORTED);
    }
    let fb = memory(p, mib)?;
    let acpi_rom = probe::vfct(p)?;
    let mut rom = bytes(boot::ROM_BYTES)?;
    vram.read(0, &mut rom).map_err(|_| FAULT)?;
    let area = boot::candidate_with_vfct(fb, &rom, acpi_rom.as_deref()).map_err(|e| {
        crate::serial_println!(
            "AMD: no verified VRAM allocation from ATOM ROM (VFCT={}, {:?})",
            acpi_rom.is_some(),
            e
        );
        if e == boot::Error::Conflict {
            IN_USE
        } else {
            UNSUPPORTED
        }
    })?;
    if !probe::reserved_vram(p, area.pa, boot::ARENA)
        || !probe::outside_scanout(p, area.offset, boot::ARENA)
    {
        crate::serial_println!("AMD: UMA allocation not exclusively reserved outside the scanout");
        return Err(IN_USE);
    }
    crate::serial_println!(
        "AMD: ATOM VFCT={}, VRAM allocation at offset {:#x} size {:#x}",
        acpi_rom.is_some(),
        area.offset,
        boot::ARENA
    );
    let img = firmware::parse(&files.vcn).map_err(|_| FAULT)?;
    // mmGB_ADDR_CONFIG = GC base 0x1260 + 0x13de, in dwords.
    let tiling = Registers::new(p, 0x9000)?.read(0x23e);
    if matches!(tiling, 0 | u32::MAX) {
        return Err(UNSUPPORTED);
    }
    if memory(p, mib)? != fb || !ring_available(mp) {
        return Err(IN_USE);
    }
    {
        let mut guard = CLAIMED.lock();
        if guard.is_some() {
            return Err(IN_USE);
        }
        *guard = Some(Reservation { area, ready: None });
    }
    // SMU queries write only the mailbox. Do not enable the power domain
    // until interrupt delivery, GPUVM and VCPU startup can be completed.
    let info = smu::probe(&mut Mp1(vram.regs)).map_err(|e| {
        crate::serial_println!("AMD: MP1 13.0.5 probe stopped ({:?}), retaining claim", e);
        use smu::Error::*;
        QUARANTINED
            | match e {
                Timeout => TIMEOUT,
                Busy | Owner => IN_USE,
                Clock | Interface(_) | UnknownCommand | Prerequisite | DpmDisabled => UNSUPPORTED,
                _ => FAULT,
            }
    })?;
    crate::serial_println!(
        "AMD: MP1 13.0.5 firmware={:08x} interface={} VCN DPM enabled={}",
        info.firmware,
        info.interface,
        info.vcn_dpm
    );
    if !info.vcn_dpm {
        return Err(UNSUPPORTED);
    }
    if memory(p, mib)? != fb || !ring_available(mp) {
        return Err(IN_USE);
    }
    let mut hw = Local { mp, vram, area };
    let mut state = boot::Progress::default();
    let scratch = boot::Scratch {
        toc: stage.toc.bytes(),
        code: stage.code.bytes_mut(),
        command: stage.cmd.bytes_mut(),
        runtime: stage.runtime.bytes_mut(),
    };
    let setup = boot::load(&mut hw, area, &img, scratch, &mut state).and_then(|windows| {
        let rings = boot::stage_rings(&mut hw, area, &windows, tiling, stage.cmd.bytes_mut())?;
        Ok((windows, rings))
    });
    match setup {
        Ok((windows, rings)) => {
            crate::serial_println!("AMD: PSP authenticated VCN, {} byte cache, three rings staged. VCPU pending GPUVM, IRQ routing and PowerUpVcn",
                windows.cache[0].bytes);
            if let Some(reservation) = CLAIMED.lock().as_mut() {
                if reservation.area.mc == area.mc {
                    reservation.ready = Some((windows, rings));
                }
            }
            Ok(PSP_READY)
        }
        Err(e) => {
            crate::serial_println!("AMD: PSP stopped at {:?} ({:?}), retaining VRAM", state, e);
            let reason = match e {
                boot::Error::Timeout => TIMEOUT,
                boot::Error::Owner => IN_USE,
                _ => FAULT,
            };
            Err(reason | QUARANTINED | if state.toc { PSP_READY } else { 0 })
        }
    }
}

/// Use only the IP table already read by the adapter owner. A successful
/// firmware preflight does not set video flags or expose a shader queue.
fn check_compute(p: &PciDevice, table: &[u8]) {
    use super::compute::gfx1036::{mec, MEC_BYTES, MEC_PATH};
    use crate::crypto::sha256::sha256_hex;
    let owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
    let primary = owner.map(|bdf| bdf == (p.bus, p.device, p.function));
    crate::serial_println!(
        "AMD AQL {:02x}:{:02x}.{} GOP owner={:?}, queue unavailable",
        p.bus,
        p.device,
        p.function,
        primary
    );
    if discovery::granite_ridge(table).is_err() {
        crate::serial_println!("AMD AQL: unverified GC 10.3.6 layout");
        return;
    }
    let Ok(bytes) = read(MEC_PATH, MEC_BYTES) else {
        return;
    };
    match mec(&bytes, sha256_hex) {
        Ok(fw) => crate::serial_println!(
            "AMD AQL: GC 10.3.6 MEC v{} feature={} code={} jump={} bytes, PSP load pending",
            fw.version,
            fw.feature,
            fw.instructions.len(),
            fw.jump_table.len()
        ),
        Err(e) => crate::serial_println!("AMD AQL: rejected MEC ({:?})", e),
    }
}

fn probe_chip(
    p: &PciDevice,
    active: bool,
    files: Option<&Images>,
    flags: &mut u32,
) -> Result<(), u32> {
    let mp = Registers::new(p, 0x58000)?;
    let msg = mp.read(0x61);
    if msg == u32::MAX || msg >> 31 == 0 {
        crate::serial_println!("AMD: MP0 discovery mailbox unavailable");
        return Err(UNSUPPORTED);
    }
    let mib = Registers::new(p, 0x3000)?.read(0x1e3);
    if !(1..=65536).contains(&mib) {
        return Err(UNSUPPORTED);
    }
    let size = u64::from(mib) << 20;
    let mut vram = Aperture::new(Registers::new(p, 0)?, size)?;
    let mut table = bytes(discovery::TMR_BYTES)?;
    vram.read(size - discovery::TMR_OFFSET as u64, &mut table)
        .map_err(|_| FAULT)?;
    let chip = discovery::parse(&table).map_err(|e| {
        crate::serial_println!("AMD: VCN IP discovery rejected ({:?})", e);
        UNSUPPORTED
    })?;
    crate::serial_println!(
        "AMD: {} MiB VCN {:?} IP bases {:x?} decode disabled={}",
        mib,
        chip.ip,
        chip.base_dw,
        chip.decode_disabled
    );
    check_compute(p, &table);
    *flags |= CHIP_OK;
    if !active {
        return Ok(());
    }
    let Some(files) = files else { return Ok(()) };
    discovery::granite_ridge(&table).map_err(|e| {
        crate::serial_println!("AMD: incompatible MP0/MP1/GC/MMHUB/NBIF layout ({:?})", e);
        UNSUPPORTED
    })?;
    let stage = files.stage()?;
    *flags |= DMA_STAGED;
    *flags |= activate(p, mib, mp, &mut vram, files, stage)?;
    Ok(())
}

pub(crate) fn boot_video(p: &PciDevice, active: bool) -> u32 {
    if p.vendor_id != 0x1002 || !vcn::supports(p.device_id) || p.class_code != 3 {
        return UNSUPPORTED;
    }
    let files = Images::load();
    let mut flags = match &files {
        Ok(_) => IMAGE_OK,
        Err(status) => *status,
    };
    if let Err(e) = probe_chip(p, active, files.as_ref().ok(), &mut flags) {
        flags |= e;
    }
    flags
}
