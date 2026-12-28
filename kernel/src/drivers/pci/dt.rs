//! Discovery of a generic ECAM host and its direct GIC routes.
//! The caller supplies a mapped, bounded FDT slice. No references to boot
//! memory survive discovery. Addresses here are physical, not kernel VAs.
#[path = "dt/fdt.rs"]
pub(crate) mod fdt;
use alloc::vec::Vec;
use fdt::{cell, number, take, Node, Tree};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Range {
    pub pci: u64,
    pub cpu: u64,
    pub size: u64,
    pub io: bool,
    pub prefetch: bool,
    pub wide: bool,
}

#[derive(Debug)]
struct Interrupt {
    key: [u32; 4],
    intid: u32,
}

#[derive(Debug)]
struct Msi {
    first: u32,
    end: u32,
    its: u64,
    device: u32,
}

#[derive(Debug)]
pub(crate) struct Host {
    pub ecam: u64,
    pub first: u8,
    pub last: u8,
    pub coherent: bool,
    pub dma_supported: bool,
    /// Firmware has relinquished the storage controller to the kernel.
    pub take_storage: bool,
    pub ranges: Vec<Range>,
    mask: [u32; 4],
    interrupts: Vec<Interrupt>,
    msi_mask: u32,
    msi_map: Vec<Msi>,
}

impl Host {
    /// Pin numbers are PCI's 1..=4. The interrupt map describes the
    /// host-facing slot and pin, after any downstream bridge swizzling.
    pub(crate) fn irq(&self, bus: u8, device: u8, function: u8, pin: u8) -> Option<u32> {
        if !(self.first..=self.last).contains(&bus) || device >= 32 || function >= 8
            || !(1..=4).contains(&pin)
        {
            return None;
        }
        let hi = (u32::from(bus) << 16) | (u32::from(device) << 11) | (u32::from(function) << 8);
        let key = [hi & self.mask[0], 0, 0, u32::from(pin) & self.mask[3]];
        self.interrupts.iter().find(|irq| irq.key == key).map(|irq| irq.intid)
    }

    /// The requester ID is bus:device.function packed into sixteen bits.
    pub(crate) fn msi(&self, rid: u16) -> Option<(u64, u32)> {
        if !(self.first..=self.last).contains(&((rid >> 8) as u8)) {
            return None;
        }
        let id = u32::from(rid) & self.msi_mask;
        let map = self.msi_map.iter().find(|m| (m.first..m.end).contains(&id))?;
        Some((map.its, map.device + (id - map.first)))
    }
}

fn reg(bus: &Node, node: &Node) -> Option<(u64, u64)> {
    let mut bytes = node.get(b"reg")?;
    let base = number(&mut bytes, bus.address_cells()?)?;
    let size = number(&mut bytes, bus.size_cells()?)?;
    base.checked_add(size)?;
    bytes.is_empty().then_some((base, size))
}

fn windows(node: &Node, parent: &Node, ecam: u64, bytes: u64) -> Option<Vec<Range>> {
    let mut data = node.get(b"ranges")?;
    let mut result = Vec::<Range>::new();
    while !data.is_empty() {
        let flags = cell(&mut data)?;
        let space = (flags >> 24) & 3;
        let pci = number(&mut data, 2)?;
        let cpu = number(&mut data, parent.address_cells()?)?;
        let size = number(&mut data, 2)?;
        let io = space == 1;
        let wide = space == 3;
        let prefetch = flags & (1 << 30) != 0;
        let top = pci.checked_add(size)?;
        let end = cpu.checked_add(size)?;
        if result.len() >= 32 || size == 0 || space == 0 || (!wide && top > 1 << 32)
            || (cpu < ecam + bytes && ecam < end)
            || result.iter().any(|r| {
                (r.cpu < end && cpu < r.cpu + r.size)
                    || (io == r.io && r.pci < top && pci < r.pci + r.size)
            })
        {
            return None;
        }
        result.push(Range { pci, cpu, size, io, prefetch, wide });
    }
    Some(result)
}

fn gic(node: &Node) -> bool {
    node.flag(b"interrupt-controller") && (node.compatible(b"arm,gic-v3")
        || node.compatible(b"arm,cortex-a15-gic") || node.compatible(b"arm,gic-400"))
}

fn interrupts(tree: &Tree, node: &Node, host: &mut Host) -> Option<()> {
    let Some(mut map) = node.get(b"interrupt-map") else { return Some(()) };
    if node.word(b"#interrupt-cells", 1)? != 1 { return None; }
    if let Some(mut mask) = node.get(b"interrupt-map-mask") {
        for entry in &mut host.mask {
            *entry = cell(&mut mask)?;
        }
        if !mask.is_empty() { return None; }
    }
    while !map.is_empty() {
        let mut key = [0; 4];
        for (value, mask) in key.iter_mut().zip(host.mask) {
            *value = cell(&mut map)? & mask;
        }
        let parent = tree.resolve(cell(&mut map)?)?;
        let address = parent.word(b"#address-cells", 0)?;
        let count = parent.word(b"#interrupt-cells", 0)?;
        if !gic(parent) || address > 2 || !matches!(count, 3 | 4) { return None; }
        take(&mut map, address as usize * 4)?;
        let kind = cell(&mut map)?;
        let spi = cell(&mut map)?;
        let flags = cell(&mut map)?;
        if count == 4 && cell(&mut map)? != 0 { return None; }
        // PCI INTx is level-triggered. GIC SPI 0 has architectural INTID 32.
        if kind != 0 || spi >= 988 || flags != 4 || host.interrupts.len() >= 1024
            || host.interrupts.iter().any(|r| r.key == key)
        {
            return None;
        }
        host.interrupts.push(Interrupt { key, intid: spi + 32 });
    }
    Some(())
}

fn msi_map(tree: &Tree, node: &Node, host: &mut Host) -> Option<()> {
    let Some(mut map) = node.get(b"msi-map") else { return Some(()) };
    host.msi_mask = node.word(b"msi-map-mask", 0xffff)?;
    if map.len() > 256 * 16 { return None; }
    while !map.is_empty() {
        let first = cell(&mut map)?;
        let controller = tree.resolve(cell(&mut map)?)?;
        let device = cell(&mut map)?;
        let count = cell(&mut map)?;
        let end = first.checked_add(count)?;
        if first & !host.msi_mask != 0 || count == 0 || end > 65536
            || device.checked_add(count - 1).is_none()
        {
            return None;
        }
        // GICv2m also appears in virt device trees. Its frame is not an ITS.
        if !controller.compatible(b"arm,gic-v3-its") { continue; }
        let parent = tree.bus(controller)?;
        let (its, size) = reg(parent, controller)?;
        if !parent.compatible(b"arm,gic-v3") || !gic(parent)
            || !controller.flag(b"msi-controller") || controller.word(b"#msi-cells", 0)? != 1
            || its % 65536 != 0 || size < 0x20000
            || host.msi_map.iter().any(|m| m.first < end && first < m.end)
        {
            return None;
        }
        host.msi_map.push(Msi { first, end, its, device });
    }
    Some(())
}

pub(crate) fn parse(blob: &[u8]) -> Option<Host> {
    parse_tree(&Tree::read(blob)?)
}

fn parse_tree(tree: &Tree) -> Option<Host> {
    let mut hosts = tree.nodes.iter().filter(|n| {
        n.compatible(b"pci-host-ecam-generic") && tree.enabled(n)
    });
    let node = hosts.next()?;
    // The configuration API has no PCI domain argument.
    if hosts.next().is_some() || node.address_cells()? != 3 || node.size_cells()? != 2 {
        return None;
    }
    let parent = tree.bus(node)?;
    let (ecam, bytes) = reg(parent, node)?;
    let (first, last) = match node.get(b"bus-range") {
        Some(mut buses) if buses.len() == 8 => (
            u8::try_from(cell(&mut buses)?).ok()?, u8::try_from(cell(&mut buses)?).ok()?,
        ),
        Some(_) => return None,
        None => (0, 255),
    };
    if first > last || ecam % (1 << 20) != 0 || bytes < (u64::from(last - first) + 1) << 20 {
        return None;
    }
    let mut coherent = None;
    let mut dma_supported = true;
    let mut current = node;
    loop {
        if coherent.is_none() {
            if current.flag(b"dma-noncoherent") {
                coherent = Some(false);
            } else if current.flag(b"dma-coherent") {
                coherent = Some(true);
            }
        }
        // Even an identity mapping with a limited aperture needs bounds
        // checks from a DMA allocator before it can be used safely.
        if current.get(b"iommu-map").is_some() || current.get(b"iommus").is_some()
            || current.get(b"dma-ranges").is_some_and(|r| !r.is_empty())
        {
            dma_supported = false;
        }
        let Some(i) = current.parent else { break };
        current = &tree.nodes[i];
    }
    let mut host = Host {
        ecam, first, last, coherent: coherent.unwrap_or(false), dma_supported,
        take_storage: false,
        ranges: windows(node, parent, ecam, bytes)?,
        mask: [u32::MAX; 4],
        interrupts: Vec::new(),
        msi_mask: 0xffff,
        msi_map: Vec::new(),
    };
    interrupts(tree, node, &mut host)?;
    msi_map(tree, node, &mut host)?;
    Some(host)
}

#[cfg(feature = "kunit")]
#[path = "dt/tests.rs"]
mod tests;
#[cfg(feature = "kunit")]
pub(crate) use tests::{test_interrupt_map, test_ranges};

impl Host {
    /// QEMU virt's fixed root apertures. The ACPI description is restricted
    /// to this board until generic AML _CRS and _PRT evaluation is available.
    pub(crate) fn virt(ecam: u64, last: u8, coherent: bool, dma_supported: bool) -> Option<Self> {
        let window = |cpu, size, wide| Range { pci: cpu, cpu, size, wide, io: false, prefetch: false };
        let mut ranges = alloc::vec![window(0x1000_0000, 0x2eff_0000, false)];
        match (ecam, last) {
            (0x40_1000_0000, 255) => ranges.push(window(0x80_0000_0000, 0x80_0000_0000, true)),
            // A processor or hypervisor with few address bits has no upper part.
            (0x3f00_0000, 15) => {}
            _ => return None,
        }
        let mut interrupts = Vec::new();
        for slot in 0..4 {
            for pin in 1..=4 {
                interrupts.push(Interrupt {
                    key: [slot << 11, 0, 0, pin],
                    intid: 35 + (slot + pin - 1) % 4,
                });
            }
        }
        Some(Self {
            ecam, first: 0, last, coherent, dma_supported, take_storage: true, ranges,
            mask: [0x1800, 0, 0, 7], interrupts, msi_mask: 0xffff, msi_map: Vec::new(),
        })
    }

    pub(crate) fn add_msi(&mut self, first: u32, end: u32, its: u64, device: u32) {
        self.msi_map.push(Msi { first, end, its, device });
    }
}

/// `rng-seed` of the node `chosen`, the only place the bindings know for it
pub(crate) fn random_seed<const N: usize>(blob: &[u8]) -> Option<[u8; N]> {
    let tree = Tree::read(blob)?;
    let seed = tree.nodes.iter().filter(|n| n.parent == Some(0)).find_map(|n| n.get(b"rng-seed"))?;
    seed.get(..N)?.try_into().ok()
}

/// Read QEMU virt platform resources and the PCI host in a single walk.
pub(crate) fn hardware(blob: &[u8]) -> Option<crate::arch::arm64::boot::Hardware> {
    use crate::arch::arm64::boot::Hardware;
    let tree = Tree::read(blob)?;
    let find = |name: &[u8]| tree.nodes.iter().find(|n| n.compatible(name) && tree.enabled(n));
    let mut cpus = Vec::new();
    for n in &tree.nodes {
        if n.get(b"device_type") == Some(b"cpu\0") && tree.enabled(n) {
            let mut r = n.get(b"reg")?;
            cpus.push(number(&mut r, tree.nodes[n.parent?].address_cells()?)?);
        }
    }
    let psci_hvc = match find(b"arm,psci-0.2")?.get(b"method")? {
        b"hvc\0" => true,
        b"smc\0" => false,
        _ => return None,
    };
    let mut regs = find(b"arm,gic-v3")?.get(b"reg")?;
    let gicd = number(&mut regs, 2)?;
    let _dist_size = number(&mut regs, 2)?;
    let gicr = number(&mut regs, 2)?;
    let gicr_size = number(&mut regs, 2)?;
    let serial = find(b"arm,pl011")?;
    let (uart, _) = reg(tree.bus(serial)?, serial)?;
    let mut irq = serial.get(b"interrupts")?;
    if cell(&mut irq)? != 0 { return None; }
    let uart_irq = cell(&mut irq)?.checked_add(32)?;
    // Secure, physical, virtual: three cells each. The kernel uses the virtual one.
    let mut timer = find(b"arm,armv8-timer")?.get(b"interrupts")?.get(24..)?;
    if cell(&mut timer)? != 1 { return None; }
    let timer_irq = cell(&mut timer)?.checked_add(16)?;
    let smmu = find(b"arm,smmu-v3").is_some();
    let mut pci = parse_tree(&tree);
    if smmu {
        if let Some(h) = &mut pci { h.dma_supported = false; }
    }
    Some(Hardware { cpus, psci_hvc, gicd, gicr, gicr_size, timer_irq, uart, uart_irq, smmu, pci })
}
