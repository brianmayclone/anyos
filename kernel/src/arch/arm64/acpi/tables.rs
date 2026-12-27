//! Bounded decoders for the single-root QEMU virt ACPI profile. The root
//! reader has verified the SDT checksums. No address here is dereferenced.
use alloc::vec::Vec;
use crate::drivers::pci::ecam;

#[derive(Debug)]
pub(crate) struct Facts {
    pub(crate) cpus: Vec<u64>,
    pub(crate) gicd: u64,
    pub(crate) gicr: u64,
    pub(crate) gicr_size: u64,
    pub(crate) its: Option<u64>,
    pub(crate) timer_irq: u32,
    pub(crate) uart: u64,
    pub(crate) uart_irq: u32,
    pub(crate) psci_hvc: bool,
    pub(crate) coherent: bool,
    pub(crate) direct: bool,
    pub(crate) smmu: bool,
    /// CPU address of the first bus exposed by this segment.
    pub(crate) ecam: u64,
    pub(crate) first: u8,
    pub(crate) last: u8,
    pub(crate) msi_map: Vec<Msi>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Msi {
    pub(crate) first: u32,
    pub(crate) end: u32,
    pub(crate) device: u32,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..)?.get(..2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..)?.get(..4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..)?.get(..8)?.try_into().ok()?))
}

fn header(b: &[u8], signature: &[u8; 4], min: usize) -> Option<()> {
    (b.starts_with(signature) && (min..=256 * 1024).contains(&b.len())
        && u32_at(b, 4)? as usize == b.len()).then_some(())
}

fn mmio(base: u64, size: u64, alignment: u64) -> Option<u64> {
    (base != 0 && base % alignment == 0 && size != 0 && base.checked_add(size)? <= 1 << 48)
        .then_some(base)
}

struct Gic {
    cpus: Vec<u64>,
    dist: u64,
    redist: u64,
    size: u64,
    its: Option<(u32, u64)>,
}

fn interrupts(b: &[u8]) -> Option<Gic> {
    header(b, b"APIC", 44)?;
    if !(3..=6).contains(&b[8]) || u64_at(b, 36)? != 0 {
        return None;
    }
    let mut cpus = Vec::new();
    let mut ids = Vec::new();
    let (mut dist, mut redist, mut its) = (None, None, None);
    let mut rest = &b[44..];
    while !rest.is_empty() {
        let len = *rest.get(1)? as usize;
        let (entry, next) = rest.split_at_checked(len)?;
        if u16_at(entry, 2)? != 0 {
            return None;
        }
        match (entry[0], len) {
            (11, 76 | 80 | 82) => {
                let uid = u32_at(entry, 8)?;
                let mpidr = u64_at(entry, 68)?;
                if ids.len() >= 256 || mpidr & !0xff_00ff_ffff != 0
                    || ids.iter().any(|&(id, cpu)| id == uid || cpu == mpidr)
                {
                    return None;
                }
                ids.push((uid, mpidr));
                if u32_at(entry, 12)? & 1 != 0 {
                    cpus.push(mpidr);
                }
            }
            (12, 24) if dist.is_none() && entry[20] == 3 && u32_at(entry, 16)? == 0 => {
                dist = Some(mmio(u64_at(entry, 8)?, 65536, 65536)?);
            }
            (14, 16) if redist.is_none() => {
                let size = u64::from(u32_at(entry, 12)?);
                if size % 0x20000 != 0 {
                    return None;
                }
                redist = Some((mmio(u64_at(entry, 4)?, size, 65536)?, size));
            }
            (15, 20) if its.is_none() => {
                its = Some((u32_at(entry, 4)?, mmio(u64_at(entry, 8)?, 0x20000, 65536)?));
            }
            _ => return None,
        }
        rest = next;
    }
    let (redist, size) = redist?;
    let dist = dist?;
    if cpus.is_empty() || cpus.len() as u64 > size / 0x20000
        || (redist < dist + 65536 && dist < redist + size)
        || its.is_some_and(|(_, addr)| {
            (addr < redist + size && redist < addr + 0x20000)
                || (addr < dist + 65536 && dist < addr + 0x20000)
        })
    {
        return None;
    }
    Some(Gic { cpus, dist, redist, size, its })
}

fn timer(b: &[u8]) -> Option<u32> {
    header(b, b"GTDT", 96)?;
    let irq = u32_at(b, 56)?;
    // The physical non-secure timer is a level-sensitive, active-high PPI.
    // Bit 2 (always on) is independent of the interrupt polarity.
    (matches!((b[8], b.len()), (2, 96) | (3, 104)) && (16..32).contains(&irq)
        && u32_at(b, 60)? & !4 == 0 && u64_at(b, 88)? == 0).then_some(irq)
}

fn console(b: &[u8]) -> Option<(u64, u32)> {
    header(b, b"SPCR", 80)?;
    let irq = u32_at(b, 54)?;
    if b[8] != 2 || b.len() != 80 || b[36] != 3 || b[40..44] != [0, 32, 0, 3]
        || b[52] != 8 || !(32..1020).contains(&irq)
    {
        return None;
    }
    Some((mmio(u64_at(b, 44)?, 4096, 4096)?, irq))
}

fn psci(b: &[u8]) -> Option<bool> {
    header(b, b"FACP", 276)?;
    // ARM requires hardware-reduced ACPI and PSCI. Bit 1 selects HVC.
    if b[8] != 6 || u32_at(b, 112)? & (1 << 20) == 0 {
        return None;
    }
    match u16_at(b, 129)? {
        1 => Some(false),
        3 => Some(true),
        _ => None,
    }
}

#[path = "tables/iort.rs"]
mod iort;

pub(super) fn parse(
    madt: &[u8], gtdt: &[u8], spcr: &[u8], fadt: &[u8], iort: &[u8], mcfg: &[u8],
) -> Option<Facts> {
    let gic = interrupts(madt)?;
    let timer_irq = timer(gtdt)?;
    let (uart, uart_irq) = console(spcr)?;
    let psci_hvc = psci(fadt)?;
    header(mcfg, b"MCFG", 60)?;
    if mcfg.len() != 60 || mcfg[8] != 1 {
        return None;
    }
    let segment = ecam::parse(mcfg)?.first().copied()?;
    if segment.segment_group != 0 {
        return None;
    }
    let first = segment.start_bus;
    let last = segment.end_bus;
    let ecam = segment.base_address + u64::from(first) * ecam::BUS_BYTES;
    let routing = iort::parse(iort, gic.its.map(|(id, _)| id), first, last)?;
    Some(Facts {
        cpus: gic.cpus, gicd: gic.dist, gicr: gic.redist, gicr_size: gic.size,
        its: gic.its.map(|(_, addr)| addr), timer_irq, uart, uart_irq, psci_hvc,
        coherent: routing.coherent, direct: !routing.smmu, smmu: routing.smmu,
        ecam, first, last, msi_map: routing.maps,
    })
}
