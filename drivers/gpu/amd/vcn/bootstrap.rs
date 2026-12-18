//! Granite Ridge (GC 10.3.6, MP0 13.0.5, MMHUB 2.4.1).
//! Address selection is independent of CPU pointers and PCI aperture sizes.
use super::{firmware, PAGE};
#[path = "gc.rs"]
pub mod gc;

pub const TOC_PATH: &str = "/System/Drivers/amdgpu/psp_13_0_5_toc.bin";
pub const TOC_BYTES: usize = 1792;
pub const ROM_BYTES: usize = 128 * 1024;
const MIB: u64 = 1 << 20;
pub const TMR_LIMIT: u64 = 16 * MIB;
pub const ARENA: u64 = 20 * MIB;
const TOC: u64 = TMR_LIMIT;
const STAGING: u64 = TOC + MIB;
const RUNTIME: u64 = STAGING + MIB;
const RING: u64 = RUNTIME + MIB;
const COMMAND: u64 = RING + 4096;
const FENCE: u64 = COMMAND + 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Image,
    Rom,
    Topology,
    Conflict,
    Address,
    Owner,
    Timeout,
    Reply,
    Status(u32),
    Transfer,
}

fn dw(bytes: &[u8], n: usize) -> u32 {
    u32::from_le_bytes(bytes[n..n + 4].try_into().unwrap())
}

// Keep both fingerprints in sync with scripts/stage-gpu-firmware.py.
// The boot tests check the two full digests against the packaging tool.
pub const TOC_DIGEST: [u8; 32] = [
    0x2d, 0xfc, 0xc2, 0xb4, 0xd6, 0xb7, 0xf0, 0x72, 0xa4, 0x71, 0xda, 0x38, 0x52, 0x16, 0x45, 0x60,
    0xae, 0x70, 0x9b, 0xb5, 0x63, 0x62, 0x69, 0x97, 0xc4, 0x1e, 0xf1, 0xef, 0x17, 0x58, 0x8b, 0xbe,
];
pub const VCN_DIGEST: [u8; 32] = [
    0x3d, 0x87, 0x36, 0x55, 0xb0, 0x3e, 0xbf, 0x72, 0x2d, 0x37, 0xc8, 0x31, 0xbb, 0x71, 0x8a, 0xc3,
    0x25, 0x67, 0x7e, 0xab, 0x4f, 0x2b, 0x17, 0x83, 0xb6, 0x67, 0xd7, 0x82, 0x3c, 0x04, 0x3a, 0x8c,
];

pub fn image(file: &[u8], sha256: fn(&[u8]) -> [u8; 32]) -> Result<firmware::Image<'_>, Error> {
    if file.len() != 572368 || sha256(file) != VCN_DIGEST {
        return Err(Error::Image);
    }
    firmware::parse(file).map_err(|_| Error::Image)
}

/// The distributed MP0 13.0.5 TOC v7 has a legacy header checksum that
/// differs from a CRC32 over its payload. Pin the complete known package
/// to its SHA-256 digest. The PSP must still authenticate the signature.
pub fn toc<'a>(file: &'a [u8], sha256: fn(&[u8]) -> [u8; 32]) -> Result<&'a [u8], Error> {
    if file.len() != TOC_BYTES
        || dw(file, 0) != 1792
        || dw(file, 4) != 68
        || dw(file, 8) != 1
        || dw(file, 12) != 13
        || dw(file, 16) != 7
        || dw(file, 20) != 1536
        || dw(file, 24) != 256
        || &file[272..276] != b"$PS1"
        || dw(file, 276) != 1024
        || dw(file, 364) != 1536
        || sha256(file) != TOC_DIGEST
    {
        return Err(Error::Image);
    }
    Ok(&file[256..])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framebuffer {
    /// Base in the GPU memory controller's address space.
    pub mc: u64,
    /// Host system address backing APU memory.
    pub pa: u64,
    pub size: u64,
}

impl Framebuffer {
    /// [FB_LOCATION_BASE, FB_LOCATION_TOP, FB_OFFSET], each in 16 MiB units.
    pub fn from_registers(mib: u32, gfx: [u32; 3], mm: [u32; 3]) -> Result<Self, Error> {
        if gfx != mm
            || !(1..=65536).contains(&mib)
            || gfx.iter().any(|v| *v >= 1 << 24)
            || gfx[0] > gfx[1]
            || gfx[2] == 0
            || (gfx[1] - gfx[0] + 1) * 16 != mib
        {
            return Err(Error::Topology);
        }
        let fb = Self {
            mc: u64::from(gfx[0]) << 24,
            pa: u64::from(gfx[2]) << 24,
            size: u64::from(mib) << 20,
        };
        if fb.pa + fb.size > 1 << 48 {
            return Err(Error::Address);
        }
        Ok(fb)
    }
}

fn half(data: &[u8], offset: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(offset..offset + 2)?.try_into().ok()?) as usize)
}
fn atom(rom: &[u8], offset: usize) -> Option<&[u8]> {
    let n = half(rom, offset)?;
    if offset < 0x4a || n < 4 {
        return None;
    }
    rom.get(offset..offset + n)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FirmwareReservation {
    start: u64,
    protected: u64,
    revision: u32,
    info_version: u8,
    usage_version: u8,
}

/// AMD fixes ATOM_ROM_DATA_PTR at header + 0x20 across these revisions.
/// Use only that common prefix and the versioned data tables. No commands
/// from the ROM are executed. A BDF-matched VFCT carries the original ROM,
/// whose Usage table may still be blank even after the GOP has posted.
fn reservation(bytes: &[u8], size: u64, has_vfct: bool) -> Result<FirmwareReservation, Error> {
    let lookup = || -> Option<(&[u8], &[u8])> {
        if bytes.get(..2)? != [0x55, 0xaa] {
            return None;
        }
        let rom = bytes.get(..usize::from(*bytes.get(2)?) * 512)?;
        if rom.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != 0 {
            return None;
        }
        let pci = half(rom, 0x18)?;
        if pci < 0x4a
            || rom.get(pci..pci + 4)? != b"PCIR"
            || half(rom, pci + 4)? != 0x1002
            || half(rom, pci + 6)? != 0x13c0
        {
            return None;
        }
        let head = half(rom, 0x48)?;
        let header = atom(rom, head)?;
        if !matches!(
            (header[2], header[3], header.len()),
            (2, 2, 40) | (2, 3, 44)
        ) || header.get(4..8)? != b"ATOM"
        {
            return None;
        }
        let master = half(header, 0x20)?;
        let tables = atom(rom, master)?;
        if tables[2..4] != [2, 1] || tables.len() < 74 {
            return None;
        }
        let fi = half(tables, 4 + 4 * 2)?;
        let vu = half(tables, 4 + 11 * 2)?;
        let info = atom(rom, fi)?;
        let usage = atom(rom, vu)?;
        if !matches!((info[2], info[3], info.len()), (3, 4, 108) | (3, 5, 172))
            || !matches!((usage[2], usage[3], usage.len()), (2, 1, 12) | (2, 2, 48))
        {
            return None;
        }
        let spans = [
            (pci, 8),
            (head, header.len()),
            (master, tables.len()),
            (fi, info.len()),
            (vu, usage.len()),
        ];
        for (i, &(a, n)) in spans.iter().enumerate() {
            if spans[..i].iter().any(|&(b, m)| a < b + m && b < a + n) {
                return None;
            }
        }
        Some((info, usage))
    };
    let (info, usage) = lookup().ok_or(Error::Rom)?;
    // FirmwareInfo 3.4/3.5 is the source of the top-of-framebuffer size
    // on these APUs. Never infer free space from zero usage fields.
    let firmware = u64::from(dw(info, 84)) << 10;
    let protected = if info[3] == 5 {
        u64::from(dw(info, 20)) << 10
    } else {
        0
    };
    let start = size.checked_sub(firmware).ok_or(Error::Rom)?;
    if firmware < 65536
        || firmware > (u16::MAX as u64) << 10
        || start % PAGE as u64 != 0
        || protected > firmware
    {
        return Err(Error::Rom);
    }
    if (usage[3] == 1 && half(usage, 10) != Some(0))
        || (usage[3] == 2 && (dw(usage, 12) != 0 || dw(usage, 16) != 0))
    {
        return Err(Error::Conflict);
    }
    let posted_start = u64::from(dw(usage, 4)) << 10;
    let posted_size = (half(usage, 8).ok_or(Error::Rom)? as u64) << 10;
    // Accept the untouched v2.1 record only with validated ACPI provenance.
    // A partial, flagged or inconsistent record always blocks allocation.
    let pristine = has_vfct && usage[3] == 1 && posted_start == 0 && posted_size == 0;
    if !pristine && (posted_start != start || posted_size != firmware) {
        return Err(Error::Conflict);
    }
    Ok(FirmwareReservation {
        start,
        protected,
        revision: dw(info, 4),
        info_version: info[3],
        usage_version: usage[3],
    })
}

/// A candidate still requires the boot owner's E820, PCI alias, VMID and
/// display checks. No direct writes are permitted by finding this address.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub offset: u64,
    pub mc: u64,
    pub pa: u64,
}

pub fn candidate(fb: Framebuffer, rom: &[u8]) -> Result<Candidate, Error> {
    candidate_with_vfct(fb, rom, None)
}

/// The caller verifies the ACPI checksum and unique VFCT BDF match. A ROM
/// copy at VRAM offset zero must agree with ACPI. Treat any recognizable
/// but broken ROM as a failure, even when the other source would suffice.
pub fn candidate_with_vfct(
    fb: Framebuffer,
    vram: &[u8],
    vfct: Option<&[u8]>,
) -> Result<Candidate, Error> {
    let top = if let Some(rom) = vfct {
        if rom.get(2).map(|&n| n as usize * 512) != Some(rom.len()) {
            return Err(Error::Rom);
        }
        let from_acpi = reservation(rom, fb.size, true)?;
        let marker = |at, offset, expected: &[u8]| {
            half(vram, at).and_then(|n| vram.get(n + offset..n + offset + expected.len()))
                == Some(expected)
        };
        if vram.starts_with(&[0x55, 0xaa]) || marker(0x18, 0, b"PCIR") || marker(0x48, 4, b"ATOM") {
            if reservation(vram, fb.size, true)? != from_acpi {
                return Err(Error::Conflict);
            }
        } else if !vram.is_empty() && (vram.len() < 0x4a || vram.iter().all(|&b| b == 0xff)) {
            return Err(Error::Rom);
        }
        from_acpi.start
    } else {
        reservation(vram, fb.size, false)?.start
    };
    // The top firmware allocation, one MiB of training space, and the
    // low 64 MiB containing the ROM and legacy display stay untouched.
    let offset = top.checked_sub(ARENA + MIB).ok_or(Error::Address)? & !(TMR_LIMIT - 1);
    if offset < 64 * MIB
        || fb.mc % TMR_LIMIT != 0
        || fb.pa % TMR_LIMIT != 0
        || !fb.mc.checked_add(fb.size).is_some_and(|n| n <= 1 << 48)
        || !fb.pa.checked_add(fb.size).is_some_and(|n| n <= 1 << 48)
    {
        return Err(Error::Address);
    }
    Ok(Candidate {
        offset,
        mc: fb.mc + offset,
        pa: fb.pa + offset,
    })
}

/// Transfer relative to the uniquely reserved VRAM arena. A device
/// implementation verifies each write by readback, orders posted writes,
/// and rejects accesses to the TMR once the PSP owns it.
///
/// # Safety
/// All accesses must target the verified aperture and the same exclusive
/// device throughout. No second PSP command producer may be active.
/// Once any command may be visible to the device the reservation must
/// remain in place, including after errors and timeouts.
pub unsafe trait Transport {
    fn upload(&mut self, offset: u64, src: &[u8]) -> Result<(), Error>;
    fn download(&mut self, offset: u64, dst: &mut [u8]) -> Result<(), Error>;
    fn create_ring(&mut self, mc: u64) -> Result<(), Error>;
    fn submit(
        &mut self,
        old_dw: u32,
        next_dw: u32,
        fence_offset: u64,
        sequence: u32,
    ) -> Result<(), Error>;
}

pub struct Scratch<'a> {
    pub toc: &'a [u8],
    pub code: &'a mut [u8],
    pub command: &'a mut [u8],
    pub runtime: &'a mut [u8],
}

#[derive(Default, Debug)]
pub struct Progress {
    pub ring: bool,
    pub toc: bool,
    pub protected: bool,
}

fn packet(cmd: &mut [u8], id: u32, payload: &[u32]) {
    cmd.fill(0);
    cmd[8..12].copy_from_slice(&id.to_le_bytes());
    for (dst, word) in cmd[28..].chunks_exact_mut(4).zip(payload) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
}

fn send(
    hw: &mut impl Transport,
    area: Candidate,
    cmd: &mut [u8],
    seq: u32,
    prepared: Option<&[u32; 16]>,
) -> Result<(), Error> {
    // All startup commands fit without wrapping the 4 KiB KM ring.
    let command = area.mc + COMMAND;
    let fence = area.mc + FENCE;
    let mut frame = [0u32; 16];
    frame[..6].copy_from_slice(&[
        command as u32,
        (command >> 32) as u32,
        0,
        fence as u32,
        (fence >> 32) as u32,
        seq,
    ]);
    if prepared.is_some_and(|p| *p != frame) {
        return Err(Error::Address);
    }
    let mut encoded = [0u8; 64];
    for (b, w) in encoded.chunks_exact_mut(4).zip(frame) {
        b.copy_from_slice(&w.to_le_bytes());
    }
    let id = dw(cmd, 8);
    let at = (seq - 1) * 16;
    hw.upload(COMMAND, cmd)?;
    hw.upload(RING + u64::from(at) * 4, &encoded)?;
    hw.submit(at, at + 16, FENCE, seq)?;
    hw.download(COMMAND, cmd)?;
    if dw(cmd, 8) != id {
        return Err(Error::Reply);
    }
    if dw(cmd, 864) != 0 {
        return Err(Error::Status(dw(cmd, 864)));
    }
    Ok(())
}

/// Common MP0 13.0.5 preamble. The caller must reserve a fresh arena
/// and retain it across all timeouts, including an incomplete ring setup.
pub fn begin(
    hw: &mut impl Transport,
    area: Candidate,
    toc: &[u8],
    command: &mut [u8],
    initial: Option<&[u8]>,
    minimum: u32,
    state: &mut Progress,
) -> Result<u32, Error> {
    if area.mc == 0
        || area.pa == 0
        || area.mc % TMR_LIMIT != 0
        || area.pa % TMR_LIMIT != 0
        || !area.mc.checked_add(ARENA).is_some_and(|n| n <= 1 << 48)
        || !area.pa.checked_add(ARENA).is_some_and(|n| n <= 1 << 48)
        || toc.len() != PAGE
        || command.len() != PAGE
        || minimum == 0
        || initial.is_some_and(|s| s.len() > MIB as usize)
        || state.ring
        || state.toc
        || state.protected
    {
        return Err(Error::Address);
    }
    command.fill(0);
    hw.upload(RING, command)?;
    hw.upload(FENCE, command)?;
    hw.upload(COMMAND, command)?;
    hw.upload(TOC, toc)?;
    if let Some(code) = initial {
        hw.upload(STAGING, code)?;
    }
    hw.create_ring(area.mc + RING)?;
    state.ring = true;
    let addr = area.mc + TOC;
    packet(
        command,
        0x20,
        &[addr as u32, (addr >> 32) as u32, (TOC_BYTES - 256) as u32],
    );
    send(hw, area, command, 1, None)?;
    let tmr_bytes = dw(command, 880);
    if tmr_bytes < minimum || tmr_bytes % PAGE as u32 != 0 || u64::from(tmr_bytes) > TMR_LIMIT {
        return Err(Error::Reply);
    }
    state.toc = true;
    // Setup TMR, virt_phy_addr set. No system-RAM DMA addresses.
    packet(
        command,
        5,
        &[
            area.mc as u32,
            (area.mc >> 32) as u32,
            tmr_bytes,
            2,
            area.pa as u32,
            (area.pa >> 32) as u32,
        ],
    );
    send(hw, area, command, 2, None)?;
    state.protected = true;
    Ok(tmr_bytes)
}

/// Set up a fresh PSP kernel ring, query the signed TOC, allocate the
/// PSP-requested protected region and authenticate the VCN image.
/// This function never starts a VCPU or reports a ready encoder.
pub fn load(
    hw: &mut impl Transport,
    area: Candidate,
    image: &firmware::Image<'_>,
    scratch: Scratch<'_>,
    state: &mut Progress,
) -> Result<firmware::Windows, Error> {
    let Scratch {
        toc,
        code,
        command,
        runtime,
    } = scratch;
    if code.len() != image.staging_bytes()
        || code.len() > MIB as usize
        || runtime.len() != firmware::RUNTIME_BYTES
        || code.get(..image.ucode.len()) != Some(image.ucode)
    {
        return Err(Error::Address);
    }
    let tmr_bytes = begin(hw, area, toc, command, Some(code), image.cache_bytes, state)?;
    let map = firmware::Mapping {
        staging: area.mc + STAGING,
        command: area.mc + COMMAND,
        fence: area.mc + FENCE,
        runtime: area.mc + RUNTIME,
        tmr: area.mc,
        tmr_bytes,
    };
    let device = super::Device {
        device: 0x13c0,
        ip: (3, 1, 2),
        firmware: image.version,
    };
    let pending = image
        .prepare(device, map, 3, code, command)
        .map_err(|_| Error::Image)?;
    send(hw, area, command, 3, Some(pending.frame()))?;
    let windows = pending
        .finish(3, command, runtime)
        .map_err(|_| Error::Reply)?;
    hw.upload(RUNTIME, runtime)?;
    Ok(windows)
}

const DPG: u64 = RING + 3 * 4096;
const DPG_CMD: u64 = RING + 4 * 4096;
const DECODE: u64 = RING + 8 * 4096;
const ENCODE: u64 = RING + 12 * 4096;
const LOW_LATENCY: u64 = RING + 16 * 4096;
pub const RING_BYTES: usize = 16 * 1024;
pub const DPG_BYTES: usize = 35 * 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoRings {
    pub decode: u64,
    pub encode: u64,
    pub low_latency: u64,
    pub sram_command: u64,
}

/// VCN 3.x indirect dynamic power gating SRAM image. Each pair is
/// (internal register DWORD offset, value). The PSP patches the protected
/// firmware and stack addresses, so their slots deliberately remain zero.
/// The AON register uses the 0xc000 range instead of the video segment.
fn sram(w: &firmware::Windows, tiling: u32) -> [u8; DPG_BYTES] {
    let ctx = w.cache[2];
    let shared = w.noncache;
    let vcpu = 0xff << 20 | 1 << 9; // PRB timeout, CLK_EN
    let mux = 1 << 6 | 2 << 12 | 3 << 18 | 4 << 24;
    let list = [
        (0x00a, 0x105),
        (0x008, 0),
        (0x00c, 1),
        (0x00e, 0), // CGC
        (0x0d6, vcpu | 1 << 28),
        (0x021, 0),          // hold VCPU, mask interrupt
        (0x428, 0x00307308), // LMI coherence and clean timer
        (0x24c, 2 << 3),
        (0x24e, mux),
        (0x250, mux),
        (0x252, 0x88), // MPC
        (0x3bc, 0),
        (0x3bd, 0),
        (0x0c0, 0),
        (0x0c1, 0),
        (0x3e8, 0),
        (0x3e9, 0),
        (0x0c2, 0),
        (0x0c3, w.cache[1].bytes),
        (0x3ec, ctx.base as u32),
        (0x3ed, (ctx.base >> 32) as u32),
        (0x0c4, 0),
        (0x0c5, ctx.bytes),
        (0x3b8, shared.base as u32),
        (0x3b9, (shared.base >> 32) as u32),
        (0x0d2, 0),
        (0x0d3, shared.bytes),
        (0xc04a, tiling), // GFX10_ADDR_CONFIG
        (0x1ec, 0x10),
        (0x1eb, 3), // IBS register checks
        (0x426, 0),
        (0x046, 0), // LMI_CTRL2, RB_ARB_CTRL
        (0x0d6, vcpu),
        (0x021, 2),
        (0x0d6, vcpu), // release, interrupt, size pad
    ];
    let mut bytes = [0; DPG_BYTES];
    for (dst, (reg, value)) in bytes.chunks_exact_mut(8).zip(list) {
        dst[..4].copy_from_slice(&u32::to_le_bytes(reg));
        dst[4..].copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// Prepare all three VCN rings and the VCN0_RAM GPCOM request outside
/// the live PSP command page. Do not ring the doorbell until SMU DPM and
/// interrupt routing are provisioned by the adapter owner.
pub fn stage_rings(
    hw: &mut impl Transport,
    area: Candidate,
    w: &firmware::Windows,
    tiling: u32,
    cmd: &mut [u8],
) -> Result<VideoRings, Error> {
    if matches!(tiling, 0 | u32::MAX)
        || cmd.len() != PAGE
        || area.mc % TMR_LIMIT != 0
        || !area.mc.checked_add(ARENA).is_some_and(|end| end <= 1 << 48)
        || w.cache[1].base != area.mc + RUNTIME
        || w.cache[1].bytes != 128 * 1024
        || w.cache[2].base != area.mc + RUNTIME + 128 * 1024
        || w.cache[2].bytes != 512 * 1024
        || w.noncache.base != area.mc + RUNTIME + 640 * 1024
        || w.noncache.bytes != 4096
    {
        return Err(Error::Address);
    }
    cmd.fill(0);
    for ring in [DECODE, ENCODE, LOW_LATENCY] {
        for off in (0..RING_BYTES).step_by(PAGE) {
            hw.upload(ring + off as u64, cmd)?;
        }
    }
    let bytes = sram(w, tiling);
    cmd[..bytes.len()].copy_from_slice(&bytes);
    hw.upload(DPG, cmd)?;
    let address = area.mc + DPG;
    packet(
        cmd,
        6,
        &[
            address as u32,
            (address >> 32) as u32,
            bytes.len() as u32,
            49,
        ],
    );
    hw.upload(DPG_CMD, cmd)?;
    Ok(VideoRings {
        decode: area.mc + DECODE,
        encode: area.mc + ENCODE,
        low_latency: area.mc + LOW_LATENCY,
        sram_command: area.mc + DPG_CMD,
    })
}
