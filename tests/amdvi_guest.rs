//! Test-only guest probe. Include from a private kernel build only, after
//! PCI scan and before drivers. Never run on hardware or with passthrough.
use super::*;
use crate::boot_info::pci::Function;

/// Each synthetic device has only one DMA engine. Before the test submits
/// the first request its RUN bit must already be clear.
struct EduOwner(Function, Registers);
impl stop::Owner for EduOwner {
    fn identity(&self) -> Function {
        self.0
    }
    fn read(&self, offset: u8) -> Option<u32> {
        Some(config(self.0.bdf, offset))
    }
    fn quiet(&self) -> bool {
        unsafe { self.1.read(0x98) & 1 == 0 }
    }
    fn stop(&mut self) -> Result<()> {
        if self.quiet() {
            Ok(())
        } else {
            Err("unexpected EDU DMA")
        }
    }
    fn command(&mut self, command: u16) {
        let id = self.0.bdf;
        pci::pci_config_write32(
            (id >> 8) as u8,
            (id >> 3) as u8 & 31,
            id as u8 & 7,
            4,
            u32::from(command),
        );
    }
}

pub(crate) unsafe fn run(boot: &BootInfo, scope: &Scope) -> Result<()> {
    if cpuid(1, 0).2 & (1 << 31) == 0 {
        return Err("requires a disposable guest");
    }
    let dev = pci::devices()
        .into_iter()
        .find(|p| p.vendor_id == 0x1234 && p.device_id == 0x11e8 && p.function == 0)
        .ok_or("no EDU device")?;
    let id = ((dev.bus as u16) << 8) | ((dev.device as u16) << 3) | dev.function as u16;
    let cmd = config(id, 4) & 0xffff;
    if cmd & 2 == 0 || dev.bars[0] & 0xfff != 0 || dev.bars[0] == 0 {
        return Err("EDU MMIO unavailable");
    }
    let edu = Registers(
        virtual_mem::map_mmio(PhysAddr::new(dev.bars[0] as u64), 1)
            .ok_or("EDU mapping failed")?
            .as_u64() as usize,
    );
    let master = |on: bool| {
        pci::pci_config_write32(
            dev.bus,
            dev.device,
            dev.function,
            4,
            if on { cmd | 4 } else { cmd & !4 },
        )
    };
    let peer = pci::devices().into_iter().find(|p| {
        p.vendor_id == 0x1234
            && p.device_id == 0x11e8
            && p.bus == dev.bus
            && p.device == dev.device
            && p.function == 1
    });
    let mut group = alloc::vec::Vec::new();
    for p in core::iter::once(&dev).chain(peer.as_ref()) {
        let bdf = id | p.function as u16;
        let f = Function::sample(bdf, false, |off| Some(config(bdf, off)))?;
        if !scope.covers(bdf)
            || f.id != 0x11e81234
            || config(bdf, 4) & 2 == 0
            || p.bars[0] == 0
            || p.bars[0] & 4095 != 0
        {
            return Err("unavailable EDU endpoint");
        }
        let regs = if p.function == 0 {
            Registers(edu.0)
        } else {
            Registers(
                virtual_mem::map_mmio(PhysAddr::new(p.bars[0] as u64), 1)
                    .ok_or("EDU peer mapping failed")?
                    .as_u64() as usize,
            )
        };
        group.push(EduOwner(f, regs));
    }
    let n = group.len();
    let t = pit::rdtsc();
    let stopped = stop::group(&mut group, || pit::rdtsc().wrapping_sub(t) > pit::tsc_hz())?;
    let unit = Controller::take(boot, scope)?;
    let mut d = unit.claim(&dev, 1 << 29, 47, 4096)?;
    stopped.verify()?;
    crate::serial_println!("[amd-vi] {} EDU owners stopped before handoff", n);
    if peer.is_some() {
        d.block_peers(2)?;
        crate::serial_println!("[amd-vi] isolated EDU sibling");
    }
    d.handoff()?;
    stopped.verify()?;
    if !d.blocked() || d.commit().is_ok() {
        return Err("empty domain admitted");
    }
    crate::serial_println!("[amd-vi] blocked controller handoff passed");
    let p = physical::alloc_contiguous(2).ok_or("no DMA pages")?;
    let ram = physmap::phys_to_virt(p)
        .ok_or("unmapped payload")?
        .cast::<u64>();
    let marker = 0x1234abcdaabbccdd;
    ram.write_volatile(marker);
    ram.add(512).write_volatile(0);
    d.map_at(p.as_u64(), d.base(), 4096, false)?;
    d.map_at(p.as_u64() + 4096, d.base() + 4096, 4096, true)?;
    d.commit()?;
    let transfer = |edu: &Registers, src, dst, command| {
        edu.write(0x80, src);
        edu.write(0x88, dst);
        edu.write(0x90, 8);
        edu.write(0x98, command);
        let t = pit::rdtsc();
        while edu.read(0x98) & 1 != 0 {
            if pit::rdtsc().wrapping_sub(t) > pit::tsc_hz() {
                return Err("EDU timeout");
            }
        }
        Ok(())
    };
    let primary = |src, dst, command| {
        master(true);
        let result = transfer(&edu, src, dst, command);
        master(false);
        result
    };
    primary(d.base(), 0x40000, 1)?;
    primary(0x40000, d.base() + 4096, 3)?;
    if ram.add(512).read_volatile() != marker || d.faulted() {
        return Err("DMA mismatch");
    }
    crate::serial_println!("[amd-vi] translated DMA round trip passed");
    if cfg!(feature = "amdvi-fault-test") {
        primary(0x40000, d.base() + 8192, 3)?;
        if !d.faulted() || d.retire().is_ok() || !d.faulted() {
            return Err("fault not latched");
        }
        crate::serial_println!("[amd-vi] fault quarantine passed");
        // Exercise the companion DTE using only a test-owned low page.
        // Its zero-filled EDU buffer would overwrite the marker under
        // identity DMA. The first page fault above keeps both pages pinned.
        if let Some(peer) = peer {
            let cmd = config(id | 1, 4) & 0xfffb;
            let bar = peer.bars[0] as u64;
            let scratch = p.as_u64() + PAGE;
            if cmd & 2 == 0 || bar == 0 || bar & 4095 != 0 || scratch > u32::MAX as u64 {
                return Err("EDU peer test unavailable");
            }
            let regs = Registers(
                virtual_mem::map_mmio(PhysAddr::new(bar), 1)
                    .ok_or("EDU peer mapping failed")?
                    .as_u64() as usize,
            );
            pci::pci_config_write32(peer.bus, peer.device, 1, 4, cmd | 4);
            let result = transfer(&regs, 0x40000, scratch, 3);
            pci::pci_config_write32(peer.bus, peer.device, 1, 4, cmd);
            result?;
            if ram.add(512).read_volatile() != marker {
                return Err("EDU peer DMA was allowed");
            }
            crate::serial_println!("[amd-vi] sibling DMA denied");
        }
    } else {
        d.retire()?;
        physical::free_frame(p);
        physical::free_frame(PhysAddr::new(p.as_u64() + PAGE));
        crate::serial_println!("[amd-vi] retirement passed");
    }
    Ok(())
}
