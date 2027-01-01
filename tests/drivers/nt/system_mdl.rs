// SPDX-License-Identifier: MIT
//! Host-only MDL shapes from the NT producers. No physical memory or DMA.
use super::field;

#[path = "../../../drivers/nt/system/mdl.rs"]
mod mdl;

#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct List {
    next: u64,
    size: u16,
    flags: u16,
    padding: u32,
    process: u64,
    mapped: u64,
    start: u64,
    bytes: u32,
    offset: u32,
    pages: [u64; 2],
}

#[test]
fn neither_map_call_owns_the_pages_or_creates_a_second_view() {
    // ndis::describe (also the probe, partial and allocation paths),
    // wddm::guards::registers, and wddm::engine::memory::list_for.
    for (flags, mapped) in [(5, 0xffff_8000_0010_0013), (0x803, 0xffff_8000_0000_1000), (2, 0)] {
        let original = List {
            next: 0,
            size: 64,
            flags,
            padding: 0,
            process: 0,
            mapped,
            start: mapped & !4095,
            bytes: 8192 - (mapped & 4095) as u32,
            offset: (mapped & 4095) as u32,
            pages: [0x1234, 0x1235],
        };
        let mut list = original;
        let p = std::ptr::from_mut(&mut list).cast();
        assert_eq!(unsafe { mdl::mapped_address(p, 1) }, 0);
        for _ in 0..1024 {
            let first = unsafe { mdl::mapped_address(p, 0) };
            let second = unsafe { mdl::range_map(0x7000, 3, p, 1) };
            assert_eq!(first, mapped);
            assert_eq!(second, mapped);
            mdl::unmap(first, p);
            mdl::unlock(p);
            assert_eq!(list, original);
        }
    }
}
