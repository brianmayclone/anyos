// SPDX-License-Identifier: MIT
//! A synchronous PCI driver. No hardware or driver image is needed.
mod context {
    thread_local! { pub static LEVEL: std::cell::Cell<u8> = const { std::cell::Cell::new(0) }; }
    pub fn irql() -> u8 {
        LEVEL.get()
    }
}
mod storport {
    pub unsafe fn field<T: Copy>(p: *const u8, at: usize) -> T {
        p.add(at).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T>(p: *mut u8, at: usize, value: T) {
        p.add(at).cast::<T>().write_unaligned(value)
    }
}
use storport::{field, set};
mod pcilist {
    pub fn known_target(device: u64) -> bool {
        device == 42
    }
    pub unsafe fn firmware(device: u64, irp: *mut u8, stack: *const u8) -> Option<(u32, u64)> {
        assert_eq!(device, 42);
        assert!(!irp.is_null());
        (super::field::<u8>(stack, 0) == 14 && super::field::<u32>(stack, 0x18) >> 16 == 0x32)
            .then_some((0, 12))
    }
    pub unsafe fn request(device: u64, stack: *const u8) -> Option<(u32, u64)> {
        if device != 42 {
            return None;
        }
        assert_eq!(super::field::<u64>(stack, 0x28), device);
        assert_eq!(super::field::<u8>(stack, 3), 0);
        assert_eq!(super::field::<u64>(stack, 0x38), 0);
        assert_eq!(super::field::<u64>(stack, 0x40), 0);
        if super::field::<u16>(stack, 0) == 0x0f1b {
            assert_eq!(super::field::<u32>(stack, 8), 0);
            assert_eq!(super::field::<u32>(stack, 0x18), 0);
            assert_eq!(super::field::<u32>(stack, 0x20), 2);
            let out: *mut u16 = super::field(stack, 0x10);
            if out.is_null() {
                return Some((0xc000000d, 0));
            }
            out.write_unaligned(0x10de);
            return Some((0, 2));
        }
        if super::field::<u16>(stack, 0) != 0x091b {
            return Some((0xc00000bb, 0));
        }
        let answer: *mut u32 = super::field(stack, 8);
        *answer += 1;
        Some((0, 0))
    }
}
#[path = "../../../drivers/nt/wddm"]
mod wddm {
    use super::*;
    #[path = "forward.rs"]
    mod routing;
    use routing::forward;
    const TOP: usize = 0xd0 + 0x48;
    fn prepare(buf: &mut [u8]) -> *mut u8 {
        let p = buf.as_mut_ptr();
        unsafe {
            set(p, 0, 6u16);
            set(p, 2, buf.len() as u16);
            set(p, 0x42, 2u8);
            set(p, 0x43, 2u8);
            set(p, 0xb8, p.add(TOP) as u64);
        }
        p
    }
    #[test]
    fn lower_status_is_distinct_from_forwarding() {
        for (request, status, count) in [(0x091bu16, 0u32, 1), (0x7f1b, 0xc00000bb, 0)] {
            let mut buf = [0xcc; TOP + 0x48];
            let p = prepare(&mut buf);
            let mut answer = 0u32;
            unsafe {
                set(p, TOP, request);
                set(p, TOP + 8, &mut answer as *mut u32);
                let before = buf;
                assert_eq!(forward(42, p), 1);
                assert_eq!(answer, count);
                assert_eq!(field::<u32>(p, 0x30), status);
                assert_eq!(field::<u64>(p, 0x38), 0);
                assert_eq!(field::<u16>(p, 0xd0), request);
                assert_eq!(buf[TOP..], before[TOP..]);
                assert_eq!(buf[0x40..0xd0], before[0x40..0xd0]);
            }
        }
    }
    #[test]
    fn pci_read_reports_bytes_and_failure() {
        let mut buf = [0xcc; TOP + 0x48];
        let p = prepare(&mut buf);
        let mut vendor = 0u16;
        unsafe {
            set(p, TOP, 0x0f1bu16);
            set(p, TOP + 8, 0u32);
            set(p, TOP + 0x18, 0u32);
            set(p, TOP + 0x20, 2u32);
            set(p, TOP + 0x10, &mut vendor as *mut u16);
            assert_eq!(forward(42, p), 1);
            assert_eq!(field::<u32>(p, 0x30), 0);
            assert_eq!(field::<u64>(p, 0x38), 2);
            assert_eq!(vendor, 0x10de);
            set(p, TOP + 0x10, 0u64);
            assert_eq!(forward(42, p), 1);
            assert_eq!(field::<u32>(p, 0x30), 0xc000000d);
            assert_eq!(field::<u64>(p, 0x38), 0);
        }
    }
    #[test]
    fn firmware_only_for_known_targets() {
        let mut buf = [0xcc; TOP + 0x48];
        let p = prepare(&mut buf);
        unsafe {
            set(p, TOP, 14u16);
            set(p, TOP + 0x18, 0x0032_0000u32);
            let before = buf;
            assert_eq!(forward(7, p), 0);
            assert_eq!(buf, before);
            assert_eq!(forward(42, p), 1);
            assert_eq!(field::<u32>(p, 0x30), 0);
            assert_eq!(field::<u64>(p, 0x38), 12);
        }
    }

    #[test]
    fn middle_frame_and_irql() {
        let mut buf = [0xcc; TOP + 2 * 0x48];
        let p = prepare(&mut buf);
        unsafe {
            set(p, 0x42, 3u8);
            set(p, TOP, 0x7f1bu16);
            let before = buf;
            assert_eq!(forward(42, core::ptr::null_mut()), 0);
            assert_eq!(forward(0, p), 0);
            context::LEVEL.set(2);
            assert_eq!(forward(42, p), 0);
            assert_eq!(buf, before);
            context::LEVEL.set(1);
            assert_eq!(forward(42, p), 1);
            context::LEVEL.set(0);
            assert_eq!(buf[TOP..], before[TOP..]);
            assert_eq!(field::<u16>(p, 0xd0), 0x7f1b);
        }
    }

    #[test]
    fn rejected_packets_are_unchanged() {
        for case in 0..7 {
            let mut buf = [0xcc; TOP + 0x48];
            let p = prepare(&mut buf);
            unsafe {
                match case {
                    0 => set(p, 0x43, 1u8),
                    1 => set(p, 0x43, 3u8),
                    2 => set(p, 0xb8, 0u64),
                    3 => set(p, 2, 0xd0u16),
                    4 => set(p, 0, 0u16),
                    5 => set(p, 0x42, 255u8),
                    _ => (),
                }
                let before = buf;
                assert_eq!(forward(if case == 6 { 7 } else { 42 }, p), 0);
                assert_eq!(buf, before);
            }
        }
    }
}
