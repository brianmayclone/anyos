//! Run with rustc --edition 2021 --test tests/drivers/aml_pci.rs.
//! Any attempt to map physical memory or issue a write fails the test.
#![allow(dead_code)]
#[path = "../../kernel/src/drivers/pci_ecam.rs"]
pub mod ecam;
#[path = "../../kernel/src/arch/x86/pad_host.rs"]
mod pad_host;
extern crate alloc;
#[macro_export]
macro_rules! serial_verbose_println { ($($a:tt)*) => { println!($($a)*) }; }
mod boot_info {
    #[derive(Clone)]
    pub struct E820Entry {
        pub base_addr: u64,
        pub length: u64,
        pub entry_type: u32,
        pub acpi_extended: u32,
    }
    pub struct BootInfo;
    impl BootInfo {
        pub unsafe fn memory_map(&self) -> &[E820Entry] {
            &[]
        }
    }
    pub const E820_TYPE_ACPI_RECLAIMABLE: u32 = 3;
    pub const E820_TYPE_RESERVED: u32 = 2;
    pub const UEFI_MMIO: u32 = 3;
    pub const UEFI_RESERVED: u32 = 1;
}
mod memory {
    pub mod address {
        pub struct PhysAddr;
        impl PhysAddr {
            pub fn new(_: u64) -> Self {
                Self
            }
        }
        pub struct VirtAddr;
        impl VirtAddr {
            pub fn new(_: u64) -> Self {
                Self
            }
        }
    }
    pub mod virtual_mem {
        use super::address::*;
        pub fn map_page(_: VirtAddr, _: PhysAddr, _: u64) -> bool {
            panic!("unexpected physical map")
        }
        pub fn unmap_page(_: VirtAddr) {
            panic!("unexpected unmap")
        }
        pub fn page_nx_flag() -> u64 {
            0
        }
    }
}
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(t: T) -> Self {
                Self(std::sync::Mutex::new(t))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod drivers {
    pub mod pci_msi {
        pub use crate::ecam;
    }
    pub mod pci {
        pub fn config_access(b: u8, d: u8, f: u8, r: u8, w: u8, write: Option<u32>) -> Option<u32> {
            assert_eq!(write, None);
            Some(
                (b as u32) << 24 | (d as u32) << 19 | (f as u32) << 16 | (r as u32) << 8 | w as u32,
            )
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn sleep_until(_: u32) {}
        pub fn current_tid() -> u32 {
            0
        }
    }
}
mod x86 {
    pub mod pit {
        pub fn elapsed_100ns() -> u64 {
            0
        }
        pub fn get_ticks() -> u32 {
            0
        }
        pub const TICK_HZ: u32 = 1000;
    }
    pub mod acpi_pm {
        pub fn rsdp_phys() -> Option<u64> {
            None
        }
    }
    pub mod smp {
        pub fn tlb_shootdown_full() {
            panic!("unexpected shootdown")
        }
    }
}
use x86::{acpi_pm, pit, smp};
#[no_mangle]
extern "C" fn uacpi_system_memory_read(_: *mut u8, _: usize, _: u8, _: *mut u64) -> u32 {
    panic!("unexpected MMIO read")
}
#[no_mangle]
extern "C" fn uacpi_system_memory_write(_: *mut u8, _: usize, _: u8, _: u64) -> u32 {
    panic!("unexpected MMIO write")
}
extern "C" {
    fn anyos_aml_region_map(p: u64, l: usize) -> *mut u8;
    fn anyos_aml_memory_read(p: *mut u8, o: usize, w: u8, out: *mut u64) -> u32;
    fn anyos_aml_memory_write(p: *mut u8, o: usize, w: u8, v: u64) -> u32;
    fn uacpi_kernel_unmap(p: usize, l: usize);
}
#[test]
fn aml_pci_handles() {
    unsafe {
        use drivers::pci_msi::ecam::McfgSegment;
        pad_host::set_ecam(McfgSegment {
            base_address: 0xc0000000,
            segment_group: 0,
            start_bus: 0,
            end_bus: 255,
        });
        let fail = usize::MAX as *mut u8;
        assert_eq!(anyos_aml_region_map(0xcff000ff, 2), fail);
        assert_eq!(anyos_aml_region_map(0xbfffffff, 2), fail);
        assert_eq!(anyos_aml_region_map(0xc0000000, 0), fail);
        let p = anyos_aml_region_map(0xcffab060, 32);
        assert_ne!(p, fail);
        let mut v = 0;
        assert_eq!(anyos_aml_memory_read(p, 4, 4, &mut v), 0);
        assert_eq!(v, 0xffab6404);
        for (o, w) in [(2, 4), (31, 2), (0, 8), (usize::MAX, 1)] {
            assert_ne!(anyos_aml_memory_read(p, o, w, &mut v), 0);
        }
        assert_ne!(anyos_aml_memory_write(p, 4, 4, 0), 0);
        let q = anyos_aml_region_map(0xc00a3000, 256);
        assert_ne!(q, p);
        assert_eq!(anyos_aml_memory_read(q, 0, 4, &mut v), 0);
        assert_eq!(v, 0x00a30004);
        uacpi_kernel_unmap(p as usize, 32);
        assert_eq!(anyos_aml_region_map(0xcffab060, 32), p);
        uacpi_kernel_unmap(p as usize, 32);
        uacpi_kernel_unmap(q as usize, 256);
        let mut handles = Vec::new();
        for _ in 0..4096 {
            let x = anyos_aml_region_map(0xc0000000, 256);
            assert_ne!(x, fail);
            handles.push(x);
        }
        assert_eq!(anyos_aml_region_map(0xc0000000, 256), fail);
        for x in handles {
            uacpi_kernel_unmap(x as usize, 256);
        }
        assert_eq!(anyos_aml_region_map(0xcffab060, 32), p);
        uacpi_kernel_unmap(p as usize, 32);
    }
}
