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
#[path = "../../drivers/network/igc.rs"]
mod igc;
#[path = "../../kernel/src/net/primary_rx.rs"]
mod primary_rx;
#[path = "../../kernel/src/drivers/network/rtl8125.rs"]
mod rtl8125;
#[path = "../../kernel/src/drivers/network/rtl8168.rs"]
mod rtl8168;
#[path = "../../drivers/network/rtl_ring.rs"]
mod rtl_ring;

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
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
    pub mod x86 {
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
        }
    }
}

mod drivers {
    pub mod hal {
        pub trait Driver {}
    }
    pub mod pci {
        pub struct PciDevice {
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub bars: [u32; 6],
            pub interrupt_line: u8,
        }
        pub fn pci_config_read32(_: u8, _: u8, _: u8, _: u8) -> u32 {
            0
        }
        pub fn pci_config_write32(_: u8, _: u8, _: u8, _: u8, _: u32) {}
    }
    pub mod network {
        pub fn refresh_primary_identity() {}
        pub fn poll_rx_into(out: &mut Vec<Vec<u8>>) {
            crate::driver().as_mut().unwrap().poll_rx_into(out)
        }
    }
}
mod net {
    pub(crate) use super::primary_rx::poll_primary_rx;
}
mod ethernet {
    pub fn handle_frame(frame: &[u8]) {
        // ACKs may re-enter the driver here. No RX lock may be held.
        let _ = crate::driver().as_ref().unwrap().get_mac();
        crate::RECEIVED.lock().unwrap().push(frame.to_vec());
    }
}

trait NetworkDriver: Send {
    fn name(&self) -> &str;
    fn transmit(&mut self, data: &[u8]) -> bool;
    fn get_mac(&self) -> [u8; 6];
    fn link_up(&self) -> bool;
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>);
}
fn driver() -> MutexGuard<'static, Option<Box<dyn NetworkDriver>>> {
    DRIVER
        .try_lock()
        .expect("poll or completion took the registry lock recursively")
}
fn register(d: Box<dyn NetworkDriver>) {
    *driver() = Some(d);
}
fn is_primary_driver(name: &str) -> bool {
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
};

#[test]
fn partial_ring_or_mapping_failures_release_every_page() {
    let _bus = BUS.lock().unwrap();
    // Check unpublished DMA owners directly so test execution order doesn't
    // depend on the permanent per-controller driver singletons below.
    let baseline = PAGES.lock().unwrap().len();
    for count in [0, 1, 128, 257, 513] {
        let start = PAGES.lock().unwrap().len();
        *LIMIT.lock().unwrap() = start + count;
        assert!(rtl_ring::Rings::allocate().is_none());
        assert!(PAGES.lock().unwrap()[baseline..]
            .iter()
            .all(Option::is_none));
    }
    *LIMIT.lock().unwrap() = usize::MAX;
    let start = PAGES.lock().unwrap().len();
    *MAP_FAILURE.lock().unwrap() = Some(FIRST_FRAME + (start as u64 + 500) * 4096);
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
    type Init = fn(&drivers::pci::PciDevice) -> bool;
    for (probe, intel) in [
        (igc::init_and_register as Init, true),
        (rtl8168::init_and_register as Init, false),
        (rtl8125::init_and_register as Init, false),
    ] {
        let start = PAGES.lock().unwrap().len();
        *LIMIT.lock().unwrap() = start + 410;
        assert!(!probe(&PCI));
        *LIMIT.lock().unwrap() = usize::MAX;
        assert!(PAGES.lock().unwrap()[start..].iter().all(Option::is_none));
        // MMIO storage lives as long as the driver singleton.
        let registers = Box::leak(vec![0u32; 32768].into_boxed_slice());
        registers[0x5400 / 4] = 0x12345678;
        *MMIO.lock().unwrap() = registers.as_mut_ptr() as usize;
        assert!(probe(&PCI));
        assert!(
            !probe(&PCI),
            "duplicate probe must not replace armed DMA rings"
        );
        let base =
            |offset: usize| registers[offset / 4] as u64 | (registers[offset / 4 + 1] as u64) << 32;
        let rx = cpu(base(if intel { 0x2800 } else { 0xe4 }));
        let tx = cpu(base(if intel { 0x3800 } else { 0x20 }));
        let irq = IRQ.lock().unwrap().unwrap();
        let address_offset = if intel { 0 } else { 8 };
        if intel {
            registers[0xc0 / 4] = 1 << 7;
        } else {
            registers[0x3c / 4] |= 1 << 16;
        }

        for seq in 0..258usize {
            let index = seq % 256;
            let data = [seq as u8; 64];
            unsafe {
                let desc = tx.add(index * 16);
                let buf = cpu(desc.add(address_offset).cast::<u64>().read());
                if seq >= 256 {
                    assert!(!driver().as_mut().unwrap().transmit(&data));
                    if intel {
                        desc.add(12).write(1);
                    } else {
                        desc.cast::<u32>().write(0);
                    }
                }
                assert!(driver().as_mut().unwrap().transmit(&data));
                assert_eq!(std::slice::from_raw_parts(buf, 64), data);
                let desc = rx.add(index * 16);
                let buf = cpu(desc.add(address_offset).cast::<u64>().read());
                buf.copy_from_nonoverlapping(data.as_ptr(), data.len());
                let len = if seq == 7 { 2049u16 } else { 64 };
                if intel {
                    desc.add(8).cast::<u16>().write(len);
                    desc.add(12).write(3);
                } else {
                    assert_ne!(desc.cast::<u32>().read() & (1 << 31), 0);
                    desc.cast::<u32>().write(len as u32);
                }
                if seq == 0 {
                    let detached = driver().take();
                    irq(11);
                    assert!(RECEIVED.lock().unwrap().is_empty());
                    *driver() = detached;
                }
                if seq % 2 == 0 {
                    net::poll_primary_rx()
                } else {
                    irq(11)
                }
                if intel {
                    assert_eq!(registers[0x2818 / 4], index as u32);
                    assert_eq!(desc.add(12).read(), 0);
                } else {
                    let opts = desc.cast::<u32>().read();
                    assert_ne!(opts & (1 << 31), 0);
                    assert_eq!(opts & (1 << 30) != 0, index == 255);
                }
            }
            let packets = std::mem::take(&mut *RECEIVED.lock().unwrap());
            if seq == 7 {
                assert!(packets.is_empty())
            } else {
                assert_eq!(packets, [data])
            }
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
