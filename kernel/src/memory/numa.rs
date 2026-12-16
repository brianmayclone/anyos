//! x86 NUMA discovery. Topology is written once by the boot CPU after
//! the ACPI mappings have been copied, before secondary CPUs are started.

pub(crate) mod topology;

use alloc::boxed::Box;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use topology::Topology;

struct Published {
    topology: Topology,
    by_lapic: [u8; 256],
}

static INFO: AtomicPtr<Published> = AtomicPtr::new(ptr::null_mut());

fn info() -> Option<&'static Published> {
    // Committed tables remain immutable for the lifetime of the kernel.
    unsafe { INFO.load(Ordering::Acquire).as_ref() }
}

pub(crate) fn init(srat: &[u8], slit: &[u8]) {
    let Some(mut topology) = Topology::from_srat(srat) else {
        if !srat.is_empty() {
            crate::serial_println!("[numa] invalid SRAT, using UMA");
        }
        return;
    };
    let distances = topology.set_slit(slit).is_some();
    let by_lapic = core::array::from_fn(|id| topology.cpu_node(id as u32).unwrap_or(0) as u8);
    let count = topology.count();
    let raw = Box::into_raw(Box::new(Published { topology, by_lapic }));
    if INFO
        .compare_exchange(ptr::null_mut(), raw, Ordering::Release, Ordering::Relaxed)
        .is_err()
    {
        unsafe { drop(Box::from_raw(raw)) };
        return;
    }
    crate::serial_println!("[numa] {} nodes, SLIT={}", count, distances);
    super::physical::configure_numa();
}

pub fn node_count() -> usize {
    info().map_or(1, |i| i.topology.count())
}

pub fn cpu_node(cpu: usize) -> usize {
    let Some(i) = info() else {
        return 0;
    };
    crate::arch::x86::smp::lapic_id_for_cpu(cpu).map_or(0, |id| i.by_lapic[id as usize] as usize)
}

pub fn memory_node(phys: u64) -> Option<usize> {
    info()?.topology.memory_node(phys)
}

pub fn distance(src: usize, dst: usize) -> u8 {
    info().map_or(if src == dst { 10 } else { 20 }, |i| {
        i.topology.distance(src, dst)
    })
}

pub(super) fn section_node(start: u64, end: u64) -> Option<usize> {
    info()?.topology.section_node(start, end)
}
