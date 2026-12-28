//! QEMU virt firmware discovery. Only memory sizing runs before the heap.
//! Drivers receive the same validated resources on either entry path.
use super::{acpi, uefi};
use crate::drivers::pci::dt;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) struct Hardware {
    pub cpus: Vec<u64>,
    pub psci_hvc: bool,
    pub gicd: u64,
    pub gicr: u64,
    pub gicr_size: u64,
    pub timer_irq: u32,
    pub uart: u64,
    pub uart_irq: u32,
    pub smmu: bool,
    pub pci: Option<dt::Host>,
}

static TIMER: AtomicU32 = AtomicU32::new(30);
pub fn timer_irq() -> u32 { TIMER.load(Ordering::Acquire) }

fn dtb(addr: u64) -> Option<&'static [u8]> {
    // QEMU's direct ELF entry puts the blob at the beginning of RAM.
    let addr = if addr == 0 { RAM_START } else { addr };
    if !(RAM_START..=RAM_START + MAPPED_RAM - 40).contains(&addr) { return None; }
    let bytes = u32::from_be(unsafe { ((addr + 4) as *const u32).read_unaligned() }) as usize;
    if !(40..=0x40_0000).contains(&bytes) || addr + bytes as u64 > RAM_START + MAPPED_RAM {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(addr as *const u8, bytes) })
}

pub fn detect_memory(addr: u64) -> Option<(u64,u64)> {
    if addr == uefi::HANDOFF {
        return Some((RAM_START, uefi::read()?.ram_end.checked_sub(RAM_START)?));
    }
    let blob = dtb(addr)?;
    let (base, size) = parse_dtb_memory(blob)?;
    (base == RAM_START && size >= 64 << 20).then_some((base, size.min(MAPPED_RAM)))
}

/// Give the random numbers their first seed. Needs the heap.
pub(crate) fn seed_random(addr: u64) {
    super::entropy::init(if addr == uefi::HANDOFF { uefi::take_seed() }
                         else { dtb(addr).and_then(dt::random_seed) });
}

pub(crate) fn discover(addr: u64) -> Option<Hardware> {
    let hw = if addr == uefi::HANDOFF {
        let f = acpi::discover()?;
        // MCFG contains no BAR windows. Until AML _CRS is available,
        // support only the QEMU virt PCI host's known apertures.
        if f.ecam != 0x40_1000_0000 || f.first != 0 || f.last != 255
            || f.its.is_some_and(|pa| pa != 0x0808_0000) { return None; }
        let mut host = dt::Host::virt(f.ecam, f.coherent, f.direct && !f.smmu);
        if let Some(its) = f.its {
            for m in f.msi_map {
                host.add_msi(m.first, m.end, its, m.device);
            }
        }
        Hardware {
            cpus: f.cpus, psci_hvc: f.psci_hvc, gicd: f.gicd, gicr: f.gicr,
            gicr_size: f.gicr_size, timer_irq: f.timer_irq, uart: f.uart,
            uart_irq: f.uart_irq, smmu: f.smmu, pci: Some(host),
        }
    } else {
        dt::hardware(dtb(addr)?)?
    };
    // These MMIO bases are shared with boot.S and early serial output.
    // Reject a different board before enabling interrupts or DMA.
    if hw.gicd != 0x0800_0000 || hw.gicr != 0x080a_0000
        || hw.cpus.is_empty() || hw.gicr_size / 0x20000 < hw.cpus.len() as u64
        || hw.uart != 0x0900_0000 || hw.uart_irq != 33
        || !(16..32).contains(&hw.timer_irq) { return None; }
    crate::serial_println!("[ARM64] GICv3 CPUs={} timer={} PL011={:#x} IRQ={}",
        hw.cpus.len(), hw.timer_irq, hw.uart, hw.uart_irq);
    if hw.smmu { crate::serial_println!("[ARM64] SMMU detected, PCI DMA disabled"); }
    super::psci::configure(hw.psci_hvc, &hw.cpus);
    TIMER.store(hw.timer_irq, Ordering::Release);
    Some(hw)
}

const RAM_START: u64 = 0x4000_0000;
const MAPPED_RAM: u64 = 1 << 30;

/// QEMU virt has two address and two size cells. No heap yet.
fn parse_dtb_memory(blob: &[u8]) -> Option<(u64, u64)> {
    use dt::fdt::{cell, sections, string, take};
    let (mut data, strings) = sections(blob)?;
    let mut depth = 0usize;
    let mut memory = false;
    loop {
        match cell(&mut data)? {
            1 => {
                let name = string(data)?;
                take(&mut data, (name.len() + 1).next_multiple_of(4))?;
                depth += 1;
                memory = depth == 2 && name.starts_with(b"memory@");
            }
            2 => {
                depth = depth.checked_sub(1)?;
                memory = false;
            }
            3 => {
                let size = cell(&mut data)? as usize;
                let name = string(strings.get(cell(&mut data)? as usize..)?)?;
                let value = take(&mut data, size.next_multiple_of(4))?;
                if memory && name == b"reg" && size >= 16 {
                    return Some((u64::from_be_bytes(value[..8].try_into().ok()?),
                                 u64::from_be_bytes(value[8..16].try_into().ok()?)));
                }
            }
            4 => {}
            _ => return None,
        }
    }
}
