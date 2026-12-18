//! Post-mount GB202 initialization before driver threads start. Boot firmware
//! owns scanout. Never change clocks, claim VRAM or write a DMA address here.
use super::super::video::{boot_layout, dma::Pages, file::File, probe::page};
use super::{fsp, gsp, stage, PciDevice};
use crate::arch::x86::pit;
use libgpu_abi::encode::{
    ALLOC_FAILED, DMA_STAGED, FAULT, FIRMWARE_MISSING, FSP_READY, IMAGE_OK, IN_USE, TIMEOUT,
    UNSUPPORTED,
};

#[path = "runtime.rs"]
pub(crate) mod runtime;

impl gsp::File for File {
    fn size(&self) -> usize {
        self.size
    }
    fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<(), gsp::Error> {
        self.read_exact(offset, dst).ok_or(gsp::Error::Read)
    }
}

// SAFETY: Pages owns physical frames with a stable direct mapping.
unsafe impl stage::boot::PinnedMemory for Pages {}

impl stage::Memory for Pages {
    fn new(count: usize) -> Option<Self> {
        Pages::new(count, 47)
    }
    fn addr(&self) -> u64 {
        Pages::addr(self)
    }
    fn bytes(&self) -> &[u8] {
        Pages::bytes(self)
    }
    fn bytes_mut(&mut self) -> &mut [u8] {
        Pages::bytes_mut(self)
    }
}

fn files() -> Option<(File, File, File)> {
    Some((
        File::open("/System/Drivers/nvidia/gb202/gsp/fmc-570.144.bin")?,
        File::open("/System/Drivers/nvidia/gb202/gsp/bootloader-570.144.bin")?,
        File::open("/System/Drivers/nvidia/gb202/gsp/gsp-570.144.bin")?,
    ))
}

fn firmware(stage: bool, fb_mib: Option<u32>, boot_device: Option<stage::BootDevice>) -> u32 {
    let Some((fmc, boot, rm)) = files() else {
        return FIRMWARE_MISSING;
    };
    let bundle = match gsp::inspect(&fmc, &boot, &rm) {
        Ok(bundle) => bundle,
        Err(e) => {
            crate::serial_println!("NVIDIA: rejected GB202 570.144 headers ({:?})", e);
            return FAULT;
        }
    };
    crate::serial_println!(
        "NVIDIA: GB202 570.144 headers OK, GSP={} bytes, radix3={} pages",
        bundle.image.len,
        bundle.table_pages()
    );
    if !stage {
        return IMAGE_OK;
    }
    // Unpublished 32-GiB plan for the optional offline test if FB size
    // cannot be read. Never use a default value to authorize hardware.
    match stage::Stage::<Pages>::prepare(&bundle, &fmc, &boot, &rm, fb_mib.unwrap_or(32768)) {
        Ok(mut s) => {
            let mut result = IMAGE_OK | DMA_STAGED;
            if let Some(device) = boot_device {
                match s.queue_boot(device) {
                    Ok(counters) => crate::serial_println!(
                        "NVIDIA: staged GSP_SET_SYSTEM_INFO + SET_REGISTRY, tx={}, rx={}, no DMA",
                        counters.tx,
                        counters.rx
                    ),
                    Err(e) => {
                        crate::serial_println!("NVIDIA: rejected boot RPC inputs ({:?})", e);
                        result |= FAULT;
                    }
                }
            }
            crate::serial_println!(
                "NVIDIA: GB202 DMA staged, {} pages, {} image chunks, COT={} bytes, no DMA published, releasing buffers",
                s.pages(),s.image.len(),s.cot.len());
            crate::serial_println!("NVIDIA: 3 SHA-256 digests OK, minimum FB footprint={} bytes, ACR placement unknown, no approved WPR2/scanout reservation",s.minimum_fb_bytes);
            // Exercise the same physical-to-IOVA conversion on the offline
            // stage. No translation unit is activated by a dry run.
            match s.relocate(stage::address::Span {
                start: 1 << 32,
                bytes: 256 << 20,
            }) {
                Ok(plan) => {
                    crate::serial_println!(
                        "NVIDIA: IOVA layout {} runs, {} bytes, {} pages, unpublished",
                        plan.runs.len(),
                        plan.extent.bytes,
                        plan.stage.pages()
                    );
                    result
                }
                Err(e) => {
                    crate::serial_println!("NVIDIA: invalid GSP DMA layout ({:?})", e);
                    (result & !DMA_STAGED) | FAULT
                }
            }
        }
        Err(e) => {
            crate::serial_println!("NVIDIA: GB202 staging failed ({:?})", e);
            if e == gsp::Error::Digest {
                return FAULT;
            }
            IMAGE_OK
                | if e == gsp::Error::Memory {
                    ALLOC_FAILED
                } else {
                    FAULT
                }
        }
    }
}

/// Explicit offline staging test. Does not require a PCI device.
pub(crate) fn stage_gsp() -> u32 {
    firmware(true, None, None)
}

/// Never infer the primary adapter from display class or PCI enumeration
/// order. Read only the function identified by both GOP and the boot probe.
fn boot_device(p: &PciDevice, clock_boost: bool) -> Option<stage::BootDevice> {
    let bdf = (p.bus, p.device, p.function);
    let gop_owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
    if gop_owner != Some(bdf) {
        crate::serial_println!(
            "NVIDIA: no boot RPCs, GOP owner {:?} differs from {:?}",
            gop_owner,
            bdf
        );
        return None;
    }
    let read = |reg| crate::drivers::pci::pci_config_read32(p.bus, p.device, p.function, reg);
    let mut apertures = [0; 3];
    let mut bar = 0;
    for base in &mut apertures {
        if !boot_layout::live_bar(p.vendor_id, p.device_id, &p.bars, bar, read) {
            crate::serial_println!("NVIDIA: no boot RPCs, unavailable or changed BAR{}", bar);
            return None;
        }
        *base = boot_layout::memory_bar(&p.bars, bar)?;
        bar += if p.bars[bar] & 7 == 4 { 2 } else { 1 };
    }
    if read(8) as u8 != p.revision_id {
        crate::serial_println!("NVIDIA: no boot RPCs, PCI revision changed");
        return None;
    }
    Some(stage::BootDevice {
        bdf,
        gop_owner,
        subsystem: read(0x2c),
        revision: p.revision_id,
        apertures,
        wide_bar0: p.bars[0] & 7 == 4,
        clock_boost,
    })
}

struct Port {
    boot: *mut u32,
    pf: *mut u32,
    gsp: *mut u32,
    riscv: *mut u32,
    fb: *mut u32,
    emem: *mut u32,
    cycles_per_ms: u64,
}

impl fsp::Registers for Port {
    fn read(&mut self, offset: usize) -> u32 {
        // These pages are register BAR mappings, checked by video::probe.
        let base = match offset {
            fsp::BOOT => self.boot,
            fsp::FB_MIB => self.fb,
            fsp::GSP_HWCFG2 | fsp::GSP_ENGINE | fsp::GSP_MAILBOX0 | fsp::GSP_MAILBOX1 => self.gsp,
            fsp::GSP_CPUCTL => self.riscv,
            fsp::WPR2_LO | fsp::WPR2_HI => self.pf,
            fsp::EMEMC
            | fsp::EMEMD
            | fsp::CMD_HEAD
            | fsp::CMD_TAIL
            | fsp::MSG_HEAD
            | fsp::MSG_TAIL => self.emem,
            _ => return u32::MAX,
        };
        unsafe { base.add((offset & 4095) / 4).read_volatile() }
    }
    fn write(&mut self, offset: usize, value: u32) {
        if matches!(
            offset,
            fsp::EMEMC | fsp::EMEMD | fsp::CMD_HEAD | fsp::CMD_TAIL | fsp::MSG_HEAD | fsp::MSG_TAIL
        ) {
            unsafe { self.emem.add((offset & 4095) / 4).write_volatile(value) }
        }
    }
    fn wait_ms(&mut self) {
        // Bounded even if PIT interrupts are still masked at boot.
        let start = pit::rdtsc();
        for _ in 0..100_000 {
            if pit::rdtsc().wrapping_sub(start) >= self.cycles_per_ms {
                break;
            }
            core::hint::spin_loop();
        }
    }
}

fn map_port(device: &PciDevice) -> Option<Port> {
    let cycles_per_ms = pit::tsc_hz() / 1000;
    if cycles_per_ms == 0 {
        return None;
    }
    let (Some(boot), Some(emem), Some(pf), Some(gsp), Some(riscv), Some(fb)) = (
        page(device, 0, fsp::BOOT & !4095),
        page(device, 0, fsp::EMEMC & !4095),
        page(device, 0, fsp::WPR2_HI & !4095),
        page(device, 0, fsp::GSP_HWCFG2 & !4095),
        page(device, 0, fsp::GSP_CPUCTL & !4095),
        page(device, 0, fsp::FB_MIB & !4095),
    ) else {
        crate::serial_println!("NVIDIA: GB202 BAR0 register window unavailable");
        return None;
    };
    Some(Port {
        pf,
        gsp,
        riscv,
        fb,
        boot,
        emem,
        cycles_per_ms,
    })
}

/// Check the secure boot performed by the GPU itself. The opt-in permits
/// only the synchronous EMEM capabilities exchange on the RM port.
fn handshake(
    device: &PciDevice,
    fb_mib: &mut Option<u32>,
    pci: &mut Option<stage::BootDevice>,
) -> u32 {
    let Some(mut regs) = map_port(device) else {
        return libgpu_abi::encode::MMIO_UNAVAILABLE;
    };
    let status = |err| match err {
        fsp::Error::Timeout => TIMEOUT,
        fsp::Error::Busy => IN_USE,
        _ => FAULT,
    };
    if let Err(e) = fsp::wait_secure_boot(&mut regs) {
        crate::serial_println!("NVIDIA: GB202 FSP secure boot check failed ({:?})", e);
        return status(e);
    }
    *fb_mib = fsp::fb_mib(&mut regs).ok();
    let state = fsp::state(&mut regs);
    crate::serial_println!(
        "NVIDIA: GB202 FB MiB={:?}, WPR2/GSP state={:?}",
        fb_mib,
        state
    );
    match state {
        Ok(fsp::State::Wpr2 { .. } | fsp::State::Active | fsp::State::Scrubbing) => {
            crate::serial_println!(
                "NVIDIA: GB202 in use, leaving firmware and command queues untouched"
            );
            return IN_USE;
        }
        Ok(fsp::State::Locked) => {
            crate::serial_println!(
                "NVIDIA: GSP access locked, no RISC-V register reads or GSP start"
            );
        }
        Ok(fsp::State::Reset | fsp::State::Inactive) => {}
        Err(e) => return status(e),
    }
    match fsp::query_clock_capability(&mut regs) {
        Ok(supported) => {
            *pci = boot_device(device, supported);
            crate::serial_println!("NVIDIA: GB202 FSP boot complete, CAPS_QUERY clock-boost={} (unchanged), GSP not started",supported);
            FSP_READY
        }
        Err(e) => {
            crate::serial_println!(
                "NVIDIA: GB202 FSP boot complete, CAPS_QUERY failed ({:?})",
                e
            );
            status(e)
        }
    }
}

pub(crate) fn probe_gsp(device: &PciDevice, chip_verified: bool, active: bool) -> u32 {
    if device.vendor_id != 0x10de
        || device.device_id != 0x2b85
        || device.class_code != 3
        || !chip_verified
    {
        return UNSUPPORTED;
    }
    let owner = crate::drivers::framebuffer::info().and_then(|fb| fb.gop_owner);
    let primary = owner == Some((device.bus, device.device, device.function));
    crate::serial_println!(
        "NVIDIA: GB202 {:02x}:{:02x}.{} GOP owner={:?}, primary={}, Glassy needs private C96F/CEC0, {} bytes workspace, no channel",
        device.bus, device.device, device.function, owner, primary,
        super::compute::glass::GLASS_WORKSPACE_SIZE
    );
    if !active || !primary {
        if active {
            crate::serial_println!("NVIDIA: no FSP commands, unconfirmed primary GPU");
        }
        return firmware(active, None, None) | if active { UNSUPPORTED } else { 0 };
    }
    // The FSP query needs neither driver blobs nor bus mastering.
    let mut size = None;
    let mut pci = None;
    let flags = handshake(device, &mut size, &mut pci);
    let staged = firmware(true, size, pci);
    if flags == FSP_READY && staged & DMA_STAGED != 0 {
        crate::serial_println!(
            "NVIDIA: no COT handoff, VRAM ownership and IOMMU device mappings not established"
        );
        return flags | staged | UNSUPPORTED;
    }
    flags | staged
}
