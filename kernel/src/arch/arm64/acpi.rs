//! ACPI 2+ from the UEFI handoff. Only mapped ACPI reclaim/NVS pages
//! outside the allocator are readable. Tables never become MMIO pointers.
use alloc::vec::Vec;
use crate::serial_println;

mod tables;
pub(super) use tables::Facts;

include!("../acpi_tables.rs");

use super::uefi;

fn read_physical(phys: u64, out: &mut [u8]) -> Option<()> {
    if !uefi::read()?.acpi(phys, out.len()) { return None; }
    unsafe { core::ptr::copy_nonoverlapping(phys as *const u8, out.as_mut_ptr(), out.len()); }
    Some(())
}

fn find_root_table(_: u32) -> Option<(u64, u64, usize)> {
    let root = root_at(u64::from(uefi::read()?.info.rsdp_addr))?;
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
