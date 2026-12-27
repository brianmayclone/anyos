//! ACPI 2+ from the UEFI handoff. Only mapped ACPI reclaim/NVS pages
//! outside the allocator are readable. Tables never become MMIO pointers.
use alloc::vec::Vec;
use crate::serial_println;

mod tables;
pub(super) use tables::Facts;

include!("../acpi_tables.rs");

pub(super) const HANDOFF: u64 = 0x403f_f000;
const MAGIC: u64 = 0x4143_5049_414e_594f;

struct Handoff<'a> {
    ram_end: u64,
    rsdp: u64,
    ranges: &'a [u64],
}

impl<'a> Handoff<'a> {
    fn parse(words: &'a [u64]) -> Option<Self> {
        let &[MAGIC, ram_end, rsdp, count, ref rest @ ..] = words else { return None };
        if !(0x4400_0000..=0x8000_0000).contains(&ram_end) || ram_end & 4095 != 0
            || !(1..=254).contains(&count) { return None; }
        let ranges = rest.get(..count as usize * 2)?;
        let mut previous = ram_end;
        for r in ranges.chunks_exact(2) {
            if r[0] < previous || r[0] >= r[1] || r[1] > 0x8000_0000
                || (r[0] | r[1]) & 4095 != 0 { return None; }
            previous = r[1];
        }
        let this = Self { ram_end, rsdp, ranges };
        this.contains(rsdp, 36).then_some(this)
    }

    fn contains(&self, addr: u64, len: usize) -> bool {
        addr.checked_add(len as u64).is_some_and(|end|
            self.ranges.chunks_exact(2).any(|r| r[0] <= addr && end <= r[1]))
    }
}

// Only called for the explicit EFI entry. boot.S identity maps the first
// GiB of RAM, and physical::init_arm64 reserves everything below _kernel_end.
fn handoff() -> Option<Handoff<'static>> {
    Handoff::parse(unsafe { core::slice::from_raw_parts(HANDOFF as *const u64, 512) })
}

pub(super) fn ram_end() -> Option<u64> {
    Some(handoff()?.ram_end)
}

fn read_physical(phys: u64, out: &mut [u8]) -> Option<()> {
    if !handoff()?.contains(phys, out.len()) { return None; }
    unsafe { core::ptr::copy_nonoverlapping(phys as *const u8, out.as_mut_ptr(), out.len()); }
    Some(())
}

fn find_root_table(_: u32) -> Option<(u64, u64, usize)> {
    let root = root_at(handoff()?.rsdp)?;
    (root.2 == 8).then_some(root)
}

pub(super) fn discover() -> Option<Facts> {
    let (_, entries) = root_entries(0)?;
    let names = [b"APIC", b"GTDT", b"SPCR", b"FACP", b"IORT", b"MCFG"];
    let mut found: [Option<Vec<u8>>; 6] = Default::default();
    for phys in entries {
        let header = read_sdt_header(phys)?;
        if let Some(i) = names.iter().position(|name| *name == &header[..4]) {
            if found[i].is_some() { return None; }
            found[i] = Some(read_sdt(phys, &header, 256 * 1024)?);
        }
    }
    let [a,b,c,d,e,f] = found;
    let facts = tables::parse(&a?, &b?, &c?, &d?, &e?, &f?)?;
    serial_println!("[ARM64] ACPI XSDT validated: MADT GTDT SPCR FADT IORT MCFG");
    Some(facts)
}
