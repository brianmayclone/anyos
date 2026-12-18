//! Test-only guest probe. Include from a private kernel build only, after
//! PCI scan and before drivers. Never run on hardware or with passthrough.
use super::*;

pub(crate) unsafe fn run(boot: &BootInfo, scope: &Scope) -> Result<()> {
    if cpuid(1, 0).2 & (1 << 31) == 0 {
        return Err("requires a disposable guest");
    }
    let dev = pci::devices()
        .into_iter()
        .find(|p| p.vendor_id == 0x1234 && p.device_id == 0x11e8)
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
    master(false);
    let unit = Controller::take(boot, scope)?;
    let mut d = unit.claim(&dev, 1 << 29, 47, 4096)?;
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
    let transfer = |src, dst, command| {
        master(true);
        edu.write(0x80, src);
        edu.write(0x88, dst);
        edu.write(0x90, 8);
        edu.write(0x98, command);
        let t = pit::rdtsc();
        while edu.read(0x98) & 1 != 0 {
            if pit::rdtsc().wrapping_sub(t) > pit::tsc_hz() {
                master(false);
                return Err("EDU timeout");
            }
        }
        master(false);
        Ok(())
    };
    transfer(d.base(), 0x40000, 1)?;
    transfer(0x40000, d.base() + 4096, 3)?;
    if ram.add(512).read_volatile() != marker || d.faulted() {
        return Err("DMA mismatch");
    }
    crate::serial_println!("[amd-vi] translated DMA round trip passed");
    if cfg!(feature = "amdvi-fault-test") {
        transfer(0x40000, d.base() + 8192, 3)?;
        if !d.faulted() || d.retire().is_ok() || !d.faulted() {
            return Err("fault not latched");
        }
        crate::serial_println!("[amd-vi] fault quarantine passed");
    } else {
        d.retire()?;
        physical::free_frame(p);
        physical::free_frame(PhysAddr::new(p.as_u64() + PAGE));
        crate::serial_println!("[amd-vi] retirement passed");
    }
    Ok(())
}
