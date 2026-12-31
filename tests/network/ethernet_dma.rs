//! Exercise the real x86 driver initialization, RX, TX, and IRQ entry points
//! with a fake PCI bus. Device addresses have no CPU identity mapping.
#![allow(dead_code, unused_variables)]
extern crate alloc;

use memory::address::{PhysAddr, VirtAddr};
use std::sync::{Mutex, MutexGuard};

#[path = "../../kernel/src/memory/address.rs"]
pub mod address;
#[path = "../../kernel/src/drivers/network/dma.rs"]
mod dma;
#[path = "../../drivers/network/bus.rs"]
mod bus;
#[path = "../../drivers/network/pcie.rs"]
mod pcie;
#[path = "../../drivers/network/igc.rs"]
mod igc;
#[path = "../../drivers/network/watch.rs"]
mod watch;
#[path = "../../kernel/src/net/primary_rx.rs"]
mod primary_rx;
#[path = "../../drivers/network/rtl_ring.rs"]
mod rtl_ring;

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {{ let _ = format_args!($($arg)*); }};
}

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.try_lock().expect("recursive driver lock")
            }
            pub fn try_lock(&self) -> Option<std::sync::MutexGuard<'_, T>> {
                self.0.try_lock().ok()
            }
            pub fn is_locked(&self) -> bool {
                self.try_lock().is_none()
            }
        }
    }
}

const FIRST_FRAME: u64 = 0x2_0100_0000;
static PAGES: Mutex<Vec<Option<Box<[u64; 512]>>>> = Mutex::new(Vec::new());
static LIMIT: Mutex<usize> = Mutex::new(usize::MAX);
static MAP_FAILURE: Mutex<Option<u64>> = Mutex::new(None);
static MMIO: Mutex<usize> = Mutex::new(0);
static IRQ: Mutex<Option<fn(u8)>> = Mutex::new(None);
static DRIVER: Mutex<Option<Box<dyn NetworkDriver>>> = Mutex::new(None);
static RECEIVED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static BUS: Mutex<()> = Mutex::new(());

mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            1
        }
        pub fn try_wake_thread(_: u32) -> bool {
            true
        }
        pub fn deferred_wake(_: u32) {}
        pub fn prepare_to_block_until(_: u32) {}
        pub fn schedule() {}
    }
}

mod memory {
    pub use crate::address;
    pub const FRAME_SIZE: usize = 4096;
    pub mod physical {
        use super::super::*;
        #[derive(Copy, Clone)]
        pub enum FrameAllocPolicy {
            Any,
        }
        pub fn alloc_frame_with(_: FrameAllocPolicy) -> Option<PhysAddr> {
            let mut pages = PAGES.lock().unwrap();
            if pages.len() == *LIMIT.lock().unwrap() {
                return None;
            }
            let addr = FIRST_FRAME + pages.len() as u64 * 4096;
            pages.push(Some(Box::new([u64::MAX; 512])));
            Some(PhysAddr::new(addr))
        }
        /// No driver here takes pages in a row.
        pub fn alloc_contiguous_with(_: usize, _: FrameAllocPolicy) -> Option<PhysAddr> {
            None
        }
        pub fn free_frame(frame: PhysAddr) {
            let index = ((frame.as_u64() - FIRST_FRAME) / 4096) as usize;
            assert!(PAGES.lock().unwrap()[index].take().is_some(), "double free");
        }
    }
    pub mod physmap {
        use super::super::*;
        pub fn phys_to_virt(frame: PhysAddr) -> Option<*mut u8> {
            if Some(frame.as_u64()) == *MAP_FAILURE.lock().unwrap() {
                return None;
            }
            let index = ((frame.as_u64() - FIRST_FRAME) / 4096) as usize;
            Some(PAGES.lock().unwrap()[index].as_mut()?.as_mut_ptr().cast())
        }
    }
    pub mod virtual_mem {
        use super::super::*;
        pub fn map_mmio(_: PhysAddr, _: usize) -> Option<VirtAddr> {
            let base = *MMIO.lock().unwrap();
            (base != 0).then_some(VirtAddr::new(base as u64))
        }
    }
}

mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            0
        }
        pub fn interrupts_enabled() -> bool {
            true
        }
    }
    pub mod x86 {
        pub mod pit {
            pub fn delay_ms(_: u32) {}
            /// Each question takes a millisecond.
            pub fn elapsed_100ns() -> u64 {
                static NOW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                NOW.fetch_add(10_000, std::sync::atomic::Ordering::Relaxed)
            }
        }
        pub mod apic {
            pub fn is_initialized() -> bool {
                true
            }
        }
        pub mod ioapic {
            pub fn unmask_irq(_: u8) {}
        }
        pub mod pic {
            pub fn unmask(_: u8) {}
        }
        pub mod irq {
            pub fn register_irq(_: u8, handler: fn(u8)) {
                *crate::IRQ.lock().unwrap() = Some(handler);
            }
            pub fn unregister_handler(_: u8, _: fn(u8)) {}
        }
    }
}

mod drivers {
    pub mod hal {
        pub trait Driver {}
    }
    pub mod pci {
        #[derive(Clone)]
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub bars: [u32; 6],
            pub interrupt_line: u8,
            pub device_id: u16,
        }
        pub fn pci_config_read32(_: u8, _: u8, _: u8, _: u8) -> u32 {
            0
        }
        pub fn pci_config_write32(_: u8, _: u8, _: u8, _: u8, _: u32) {}
    }
    /// This computer has no messages, so the line is used.
    pub mod pci_msi {
        pub fn enable_msi(_: &super::pci::PciDevice) -> Option<u8> {
            None
        }
        pub fn disable_msi(_: &super::pci::PciDevice, _: u8) {}
        pub fn register_msi_handler(_: u8, _: fn(u8)) {}
    }
    pub mod network {
        pub fn refresh_primary_identity() {}
        pub fn poll_others(_: impl FnMut([u8; 6], &mut Vec<Vec<u8>>)) -> bool {
            true
        }
        pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) -> bool {
            crate::driver().as_mut().unwrap().poll_rx_into(out);
            true
        }
    }
}
mod net {
    pub(crate) use super::primary_rx::poll_primary_rx;
}
mod ethernet {
    pub fn handle_frame_at<T>(frame: &[u8], _: T) {
        // ACKs may re-enter the driver here. No RX lock may be held.
        let _ = crate::driver().as_ref().unwrap().get_mac();
        crate::RECEIVED.lock().unwrap().push(frame.to_vec());
    }
}

trait NetworkDriver: Send {
    fn place(&self) -> Option<(u8, u8, u8)>;
    fn name(&self) -> &str;
    fn transmit(&mut self, data: &[u8]) -> bool;
    fn get_mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>);
    fn retire(&mut self) -> bool;
    fn tend(&mut self, _now: u32) -> bool {
        false
    }
    fn restart(&mut self) {}
}
fn driver() -> MutexGuard<'static, Option<Box<dyn NetworkDriver>>> {
    DRIVER
        .try_lock()
        .expect("poll or completion took the registry lock recursively")
}
fn register(d: Box<dyn NetworkDriver>) {
    *driver() = Some(d);
}
fn serves(name: &str) -> bool {
    driver().as_ref().is_some_and(|d| d.name() == name)
}
fn create_hal_driver(_: &str) -> Option<Box<dyn drivers::hal::Driver>> {
    None
}

const PCI: drivers::pci::PciDevice = drivers::pci::PciDevice {
    bus: 0,
    device: 1,
    function: 0,
    bars: [0x1000, 0x2000, 0x3000, 0, 0, 0],
    interrupt_line: 11,
    device_id: 0x1533,
};

#[test]
fn partial_ring_or_mapping_failures_release_every_page() {
    let _bus = BUS.lock().unwrap();
    // Check unpublished DMA owners directly so test execution order doesn't
    // depend on the permanent per-controller driver singletons below.
    let baseline = PAGES.lock().unwrap().len();
    for count in [0, 1, 32, 65, 129] {
        let start = PAGES.lock().unwrap().len();
        *LIMIT.lock().unwrap() = start + count;
        assert!(rtl_ring::Rings::allocate().is_none());
        assert!(PAGES.lock().unwrap()[baseline..]
            .iter()
            .all(Option::is_none));
    }
    *LIMIT.lock().unwrap() = usize::MAX;
    let start = PAGES.lock().unwrap().len();
    *MAP_FAILURE.lock().unwrap() = Some(FIRST_FRAME + (start as u64 + 100) * 4096);
    assert!(rtl_ring::Rings::allocate().is_none());
    *MAP_FAILURE.lock().unwrap() = None;
    assert!(PAGES.lock().unwrap()[baseline..]
        .iter()
        .all(Option::is_none));
}

fn cpu(address: u64) -> *mut u8 {
    assert!(address >= FIRST_FRAME);
    let ptr = memory::physmap::phys_to_virt(PhysAddr::new(address)).unwrap();
    assert_ne!(ptr as u64, address);
    ptr
}

#[test]
fn mapped_rings_work_in_irqs_and_polling_across_wraparound() {
    let _bus = BUS.lock().unwrap();
    let probe = |p: &drivers::pci::PciDevice| {
        let _ = igc::probe(p);
        driver().is_some()
    };
    let start = PAGES.lock().unwrap().len();
    *LIMIT.lock().unwrap() = start + 410;
    assert!(!probe(&PCI));
    *LIMIT.lock().unwrap() = usize::MAX;
    assert!(PAGES.lock().unwrap()[start..].iter().all(Option::is_none));
    // MMIO storage lives as long as the driver singleton.
    let registers = Box::leak(vec![0u32; 32768].into_boxed_slice());
    registers[0x5400 / 4] = 0x12345678;
    registers[0x10 / 4] = 1 << 9;
    *MMIO.lock().unwrap() = registers.as_mut_ptr() as usize;
    assert!(probe(&PCI));
    let armed = PAGES.lock().unwrap().len();
    let _ = igc::probe(&PCI);
    assert_eq!(PAGES.lock().unwrap().len(), armed, "duplicate probe must not replace armed DMA rings");
    let base = |offset: usize| registers[offset / 4] as u64 | (registers[offset / 4 + 1] as u64) << 32;
    let (rx, tx) = (cpu(base(0x2800)), cpu(base(0x3800)));
    let irq = IRQ.lock().unwrap().unwrap();
    registers[0x1500 / 4] = 1 << 7;

    for seq in 0..258usize {
        let index = seq % 256;
        let data = [seq as u8; 64];
        unsafe {
            let desc = tx.add(index * 16);
            if seq >= 256 {
                assert!(!driver().as_mut().unwrap().transmit(&data));
                desc.add(12).cast::<u32>().write(1);
            }
            assert!(driver().as_mut().unwrap().transmit(&data));
            let buf = cpu(desc.cast::<u64>().read());
            assert_eq!(std::slice::from_raw_parts(buf, 64), data);
            assert_eq!(desc.add(8).cast::<[u32; 2]>().read(), [0x2b30_0040, 64 << 14]);
            let desc = rx.add(index * 16);
            let address = desc.cast::<u64>().read();
            cpu(address).copy_from_nonoverlapping(data.as_ptr(), data.len());
            let len = if seq == 7 { 2049u32 } else { 64 };
            // The report replaces the address.
            desc.cast::<[u32; 4]>().write([0x1234, 0x5678, 3, len]);
            if seq == 0 {
                let detached = driver().take();
                irq(11);
                assert!(RECEIVED.lock().unwrap().is_empty());
                *driver() = detached;
            }
            if seq % 2 == 0 {
                net::poll_primary_rx();
            } else {
                irq(11)
            }
            assert_eq!(registers[0x2818 / 4], index as u32);
            assert_eq!((desc.cast::<u64>().read(), desc.add(8).cast::<u64>().read()), (address, 0));
        }
        let packets = std::mem::take(&mut *RECEIVED.lock().unwrap());
        if seq == 7 {
            assert!(packets.is_empty())
        } else {
            assert_eq!(packets, [data])
        }
    }
}

#[test]
fn intel_family_is_a_bounded_list_of_operational_ids() {
    for id in [0x1533, 0x1539, 0x15f2, 0x15f3, 0x125b, 0x125c] {
        assert!(igc::PCI_IDS.contains(&id));
    }
    for id in [0x100e, 0x10d3, 0x125f, 0x15fd, 0x15ff, 0xffff] {
        assert!(!igc::PCI_IDS.contains(&id));
    }
    for (i, id) in igc::PCI_IDS.iter().enumerate() {
        assert!(!igc::PCI_IDS[..i].contains(id));
    }
}
