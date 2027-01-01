//! Exercise the AMD, Intel and NVIDIA probes without any I/O ports, PCI configuration
//! writes or GPU registers. The only input is the firmware framebuffer.
extern crate alloc;
use std::cell::{Cell, RefCell};
extern crate self as libgpu_abi;
#[path = "../../libs/libgpu_abi/src/lib.rs"]
#[allow(unused_attributes)]
mod abi;
pub use abi::*;
#[path = "../../kernel/src/drivers/gpu/firmware.rs"]
mod firmware;
#[path = "../../kernel/src/drivers/gpu/fill.rs"]
mod fill;
#[path = "../../kernel/src/drivers/gpu/native.rs"]
mod native;
#[path = "../../kernel/src/drivers/gpu/nvidia_fb.rs"]
#[allow(dead_code)]
mod nvidia;
#[path = "../../drivers/gpu/displayport.rs"]
#[allow(dead_code)]
mod displayport;
#[path = "../../drivers/gpu/intel/aux.rs"]
#[allow(dead_code)]
mod intel_aux;
#[path = "../../drivers/gpu/intel/port.rs"]
#[allow(dead_code)]
mod intel_port;

pub mod arch {
    pub mod x86 {
        pub mod pit {
            pub fn elapsed_100ns() -> u64 { panic!("Unexpected AUX access") }
        }
    }
}

thread_local! { static CR3: Cell<u64> = const { Cell::new(0x1000) }; }
fn register_3d_owner(owner: u64) {
    assert_eq!(owner, CR3.get() & !0xfff);
}

pub mod memory {
    pub mod address {
        pub struct PhysAddr(pub u64);
        pub type VirtAddr = PhysAddr;
        impl PhysAddr {
            pub fn new(addr: u64) -> Self {
                Self(addr)
            }
            pub fn as_u64(&self) -> u64 {
                self.0
            }
        }
    }
    pub mod virtual_mem {
        pub fn virt_to_phys(_: super::address::VirtAddr) -> Option<u64> {
            panic!("Unexpected mapping check")
        }
        pub fn map_mmio(_: super::address::PhysAddr, _: usize) -> Option<super::address::PhysAddr> {
            panic!("Unexpected MMIO mapping")
        }
        pub fn current_cr3() -> u64 {
            crate::CR3.get()
        }
    }
    pub const FRAME_SIZE: usize = 4096;
}

pub mod drivers {
    pub mod hal {
        pub trait Driver {}
    }
    pub mod pci {
        pub fn pci_config_read16(_: u8, _: u8, _: u8, _: u8) -> u16 {
            panic!("Unexpected PCI access")
        }
        pub fn devices() -> Vec<PciDevice> {
            let mut list = vec![crate::CARD];
            if crate::MULTI_GPU.get() {
                list.push(crate::SECONDARY);
            }
            list
        }
        pub fn pci_config_read32(_: u8, _: u8, _: u8, _: u8) -> u32 {
            panic!("Unexpected PCI access")
        }
        #[derive(Clone, Copy)]
        pub struct PciDevice {
            pub class_code: u8,
            pub subclass: u8,
            pub bus: u8,
            pub device: u8,
            pub function: u8,
            pub revision_id: u8,
            pub vendor_id: u16,
            pub device_id: u16,
            pub bars: [u32; 6],
        }
    }
    pub mod framebuffer {
        #[derive(Clone, Copy)]
        pub struct FramebufferInfo {
            pub gop_owner: Option<(u8, u8, u8)>,
            pub addr: u64,
            pub width: u32,
            pub height: u32,
            pub pitch: u32,
            pub bpp: u8,
        }
        pub fn info() -> Option<&'static FramebufferInfo> {
            crate::BOOT_FB.get()
        }
    }
}

use drivers::{framebuffer::FramebufferInfo, pci::PciDevice};

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { println!($($arg)*) };
}

#[path = "../../kernel/src/drivers/gpu/amd_fb.rs"]
#[allow(dead_code)]
mod amd;

#[allow(dead_code)]
#[path = "../../drivers/gpu/routing.rs"]
mod routing;
mod adapters {
    pub fn id(pci: &super::PciDevice) -> u16 {
        super::routing::bdf(pci.bus, pci.device, pci.function)
    }
}

struct GpuHalDriver {
    name: &'static str,
    render_only: bool,
}
impl drivers::hal::Driver for GpuHalDriver {}
trait GpuDriver {
    fn stats(&self) -> libgpu_abi::adapter::Stats;
    fn displayport_aux(&mut self, _: u32) -> Option<Box<dyn displayport::Aux>> { None }
    fn name(&self) -> &str;
    fn driver_type_name(&self) -> &str;
    fn set_mode(&mut self, w: u32, h: u32, bpp: u32) -> Option<(u32, u32, u32, u32)>;
    fn get_mode(&self) -> (u32, u32, u32, u32);
    fn framebuffer_kernel_addr(&self) -> u64;
    fn framebuffer_pages(&self) -> Vec<u64>;
    fn supported_modes(&self) -> &[(u32, u32)];
    fn live_scanout(&self) -> bool;
    fn has_accel(&self) -> bool;
    fn accel_fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) -> bool;
    fn accel_copy_rect(&mut self, sx: u32, sy: u32, dx: u32, dy: u32, w: u32, h: u32) -> bool;
    fn compute_caps(&self) -> u32;
    fn compute_info(&self) -> ComputeInfo;
    fn attach_blitter(&mut self, blitter: Box<dyn firmware::Blitter>) -> bool;
    fn attach_pointer(&mut self, pointer: Box<dyn firmware::Pointer>) -> bool;
    fn has_hw_cursor(&self) -> bool;
    fn define_cursor(&mut self, w: u32, h: u32, hotx: u32, hoty: u32, pixels: &[u32]);
    fn move_cursor(&mut self, x: u32, y: u32);
    fn show_cursor(&mut self, visible: bool);
    fn attach_glass(&mut self, _engine: Box<dyn native::GlassEngine>) -> bool { false }

    fn render_glass(&mut self, _job: &libgpu_abi::glass::Job, _scene: &[u32], _frost: &mut [u32]) -> bool {
        false
    }

    fn attach_compute(&mut self, engine: Box<dyn native::Engine>) -> bool;
    fn create_3d_resource(
        &mut self,
        t: u32,
        f: u32,
        b: u32,
        w: u32,
        h: u32,
        d: u32,
        a: u32,
        l: u32,
        n: u32,
        flags: u32,
    ) -> Option<u32>;
    fn dma_surface_upload(&mut self, id: u32, data: &[u8], w: u32, h: u32) -> bool;
    fn dma_texel_bytes(&mut self, id: u32) -> Option<usize>;
    fn compute_gemv(&mut self, job: Gemv, x: &[u8], y: &mut [u8]) -> bool;
    fn compute_grid(&mut self, job: Grid<'_>, data: &mut [u8]) -> bool;
    fn destroy_3d_resource(&mut self, id: u32) -> bool;
    fn release_3d_context(&mut self, owner: u64);
}

thread_local! {
    static MULTI_GPU: Cell<bool> = const { Cell::new(false) };
    static BOOT_FB: Cell<Option<&'static FramebufferInfo>> = const { Cell::new(None) };
    static ACTIVE: RefCell<Option<Box<dyn GpuDriver>>> = const { RefCell::new(None) };
}

fn is_available() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}
fn register(driver: Box<dyn GpuDriver>, display_id: Option<u16>) {
    if let Some((b, d, f)) = drivers::framebuffer::info().unwrap().gop_owner {
        assert_eq!(display_id, Some(routing::bdf(b, d, f)));
    }
    assert!(display_id.is_some());
    assert!(!is_available());
    ACTIVE.set(Some(driver));
}
fn create_hal_driver(_: &str) -> Option<Box<dyn drivers::hal::Driver>> {
    None
}

const CARD: PciDevice = PciDevice {
    class_code: 3,
    subclass: 0,
    bus: 7,
    device: 3,
    function: 1,
    revision_id: 6,
    vendor_id: 0x1002,
    device_id: 0x5159,
    bars: [0; 6],
};
const SCREEN: FramebufferInfo = FramebufferInfo {
    gop_owner: None,
    addr: 0x13_4f00_0000,
    width: 1919,
    height: 1081,
    pitch: 7680,
    bpp: 32,
};

#[test]
fn high_aperture_maps_every_padded_row_and_last_partial_page() {
    BOOT_FB.set(Some(&SCREEN));
    assert!(amd::init_and_register(&CARD));
    assert!(!amd::init_and_register(&CARD));
    ACTIVE.with_borrow_mut(|g| {
        let d = g.as_mut().unwrap();
        assert_eq!(d.driver_type_name(), "amd");
        assert!(d.name().contains("firmware"));
        assert!(d.live_scanout());
        assert!(!d.has_accel());
        assert_eq!(d.stats().submissions, libgpu_abi::adapter::UNKNOWN);
        assert_eq!(d.stats().graphics_pct, libgpu_abi::adapter::UNKNOWN);
        assert!(!d.accel_fill_rect(1, 1, 1, 1, 0));
        assert!(!d.accel_copy_rect(1, 1, 2, 2, 1, 1));
        assert_eq!(d.framebuffer_kernel_addr(), SCREEN.addr);
        assert_eq!(d.get_mode(), (1919, 1081, 7680, 0));
        assert_eq!(d.supported_modes(), &[(1919, 1081)]);
        assert_eq!(d.set_mode(1024, 768, 32), None);
        assert_eq!(d.set_mode(1919, 1081, 24), None);
        assert_eq!(d.set_mode(1919, 1081, 32), Some(d.get_mode()));
        let pages = d.framebuffer_pages();
        assert_eq!(pages.len(), (1081usize * 7680).div_ceil(4096));
        for (i, p) in pages.iter().enumerate() {
            assert_eq!(*p, SCREEN.addr + i as u64 * 4096);
        }
    });
}

#[test]
fn low_address_is_preserved_in_legacy_mode_tuple() {
    static VESA: FramebufferInfo = FramebufferInfo {
        addr: 0xfd000000,
        ..SCREEN
    };
    BOOT_FB.set(Some(&VESA));
    assert!(amd::init_and_register(&CARD));
    ACTIVE.with_borrow(|g| assert_eq!(g.as_ref().unwrap().get_mode().3, 0xfd000000));
}

#[test]
fn unsupported_geometry_does_not_register_a_driver() {
    assert!(!amd::init_and_register(&CARD));
    for bad in [
        FramebufferInfo { bpp: 24, ..SCREEN },
        FramebufferInfo { addr: 0, ..SCREEN },
        FramebufferInfo {
            addr: 0xff10,
            ..SCREEN
        },
        FramebufferInfo {
            addr: u64::MAX - 4095,
            ..SCREEN
        },
        FramebufferInfo {
            height: 0,
            ..SCREEN
        },
        FramebufferInfo {
            width: u32::MAX,
            ..SCREEN
        },
        FramebufferInfo {
            height: u32::MAX,
            ..SCREEN
        },
        FramebufferInfo {
            pitch: 7672,
            ..SCREEN
        },
        FramebufferInfo {
            pitch: 7681,
            ..SCREEN
        },
        FramebufferInfo {
            height: 10000,
            ..SCREEN
        },
    ] {
        BOOT_FB.set(Some(Box::leak(Box::new(bad))));
        assert!(!amd::init_and_register(&CARD));
        assert!(!is_available());
    }
}

const NV: PciDevice = PciDevice {
    vendor_id: 0x10de,
    device_id: 0x2684,
    ..CARD
};

const SECONDARY: PciDevice = PciDevice { bus: 12, ..NV };

#[test]
#[cfg(target_arch = "x86_64")]
fn only_the_gop_owner_can_claim_a_multi_gpu_screen() {
    static GOP: FramebufferInfo = FramebufferInfo {
        gop_owner: Some((12, 3, 1)),
        ..SCREEN
    };
    MULTI_GPU.set(true);
    BOOT_FB.set(Some(&SCREEN));
    assert!(!amd::init_and_register(&CARD));
    assert!(!nvidia::init_and_register(&SECONDARY));
    BOOT_FB.set(Some(&GOP));
    assert!(!amd::init_and_register(&CARD));
    assert!(!nvidia::init_and_register(&NV));
    assert!(nvidia::init_and_register(&SECONDARY));
    ACTIVE.with_borrow(|gpu| {
        assert_eq!(gpu.as_ref().unwrap().compute_info().location, 0x0601030c);
    });
}

#[test]
fn discovery_reports_scanout_only_and_does_not_replace_an_existing_display() {
    BOOT_FB.set(Some(&SCREEN));
    assert!(!nvidia::init_and_register(&CARD));
    assert!(!amd::init_and_register(&NV));
    assert!(nvidia::init_and_register(&NV));
    assert!(!amd::init_and_register(&CARD));
    ACTIVE.with_borrow_mut(|g| {
        let gpu = g.as_mut().unwrap();
        assert_eq!(gpu.driver_type_name(), "nvidia");
        assert_eq!(gpu.get_mode().3, 0);
        assert_eq!(gpu.framebuffer_pages()[0], SCREEN.addr);
        assert!(gpu.live_scanout());
        assert_eq!(gpu.compute_caps(), 0);
        let info = gpu.compute_info();
        assert_eq!(info.pci_id, 0x268410de);
        assert_eq!(info.location, 0x06010307);
        assert_eq!(info.flags, INFO_FIRMWARE_SCANOUT | INFO_PCI);
        assert_eq!(info.max_upload_bytes, 0);
        assert_eq!(info.process_budget_bytes, 0);
        let mut bytes = info.encode();
        assert_eq!(ComputeInfo::decode(&bytes), Some(info));
        assert_eq!(ComputeInfo::decode(&bytes[..31]), None);
        bytes[0] += 1;
        assert_eq!(ComputeInfo::decode(&bytes), None);
        assert!(buffer(gpu.as_mut(), 4).is_none());
    });
}

fn buffer(gpu: &mut dyn GpuDriver, size: u32) -> Option<u32> {
    gpu.create_3d_resource(0, 64, 1 << 14, size, 1, 1, 1, 0, 0, 0)
}

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
struct TestEngine(native::Adapter, Arc<AtomicUsize>);
struct Allocation(Arc<AtomicUsize>);
impl native::Engine for TestEngine {
    fn adapter(&self) -> native::Adapter {
        self.0
    }
    fn caps(&self) -> u32 {
        GPU_COMPUTE_GEMV_Q8_0 | GPU_COMPUTE_FRAGMENT
    }
    fn upload(&mut self, data: &[u8]) -> Option<Box<dyn native::Resident>> {
        if data[0] == 0 {
            return None;
        }
        self.1.fetch_add(1, Ordering::Relaxed);
        Some(Box::new(Allocation(self.1.clone())))
    }
}
impl native::Resident for Allocation {
    fn gemv(&mut self, _job: Gemv, _x: &[u8], out: &mut [u8]) -> bool {
        out.fill(42);
        true
    }
}
impl Drop for Allocation {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[test]
fn native_queue_enforces_device_owner_limits_and_lifetime() {
    BOOT_FB.set(Some(&SCREEN));
    assert!(amd::init_and_register(&CARD));
    ACTIVE.with_borrow_mut(|g| {
        let d = g.as_mut().unwrap().as_mut();
        let live = Arc::new(AtomicUsize::new(0));
        let engine = |location| {
            Box::new(TestEngine(
                native::Adapter {
                    pci_id: 0x51591002,
                    location,
                },
                live.clone(),
            ))
        };
        assert!(!d.attach_compute(engine(0)));
        assert!(d.attach_compute(engine(0x06010307)));
        assert!(!d.attach_compute(engine(0x06010307)));
        assert_eq!(d.compute_caps(), GPU_COMPUTE_GEMV_Q8_0);
        assert_eq!(d.compute_info().max_upload_bytes, MAX_COMPUTE_UPLOAD);
        assert!(buffer(d, 0).is_none());
        assert!(buffer(d, MAX_COMPUTE_UPLOAD + 1).is_none());
        assert!(d
            .create_3d_resource(2, 64, 1 << 14, 34, 1, 1, 1, 0, 0, 0)
            .is_none());
        let id = buffer(d, 34).unwrap();
        let job = Gemv::new(GPU_COMPUTE_GEMV_Q8_0, id, 32, 1).unwrap();
        let x = [0; 128];
        let mut y = [0; 4];
        assert!(!d.compute_gemv(job, &x, &mut y));
        assert_eq!(d.dma_texel_bytes(id), None);
        assert!(!d.dma_surface_upload(id, &[1; 33], 33, 1));
        assert!(!d.dma_surface_upload(id, &[0; 34], 34, 1));
        assert!(d.dma_surface_upload(id, &[1; 34], 34, 1));
        assert!(!d.dma_surface_upload(id, &[1; 34], 34, 1));
        assert!(!d.compute_gemv(job, &x[..127], &mut y));
        assert!(!d.compute_gemv(job, &x, &mut y[..3]));
        assert!(!d.compute_gemv(
            Gemv {
                weight_bytes: 32,
                ..job
            },
            &x,
            &mut y
        ));
        CR3.set(0x1_0000_1000);
        assert!(!d.compute_gemv(job, &x, &mut y));
        assert!(!d.destroy_3d_resource(id));
        let second = buffer(d, 34).unwrap();
        assert!(d.dma_surface_upload(second, &[2; 34], 34, 1));
        assert_eq!(live.load(Ordering::Relaxed), 2);
        d.release_3d_context(CR3.get());
        assert_eq!(live.load(Ordering::Relaxed), 1);
        assert!(!d.destroy_3d_resource(second));
        assert_eq!(y, [0; 4]);
        CR3.set(0x1005); // same page directory with a different PCID
        assert!(d.compute_gemv(job, &x, &mut y));
        assert_eq!(y, [42; 4]);
        assert!(d.destroy_3d_resource(id));
        assert_eq!(live.load(Ordering::Relaxed), 0);
        assert!(!d.destroy_3d_resource(id));
        for _ in 0..d.compute_info().process_budget_bytes / MAX_COMPUTE_UPLOAD {
            assert!(buffer(d, MAX_COMPUTE_UPLOAD).is_some());
        }
        assert!(buffer(d, MAX_COMPUTE_UPLOAD).is_none());
        d.release_3d_context(0x1000);
        assert_ne!(buffer(d, 34).unwrap(), id);
    });
}

#[path = "amd_aql.rs"]
mod aql;

#[path = "../../drivers/gpu/intel/display.rs"]
#[allow(dead_code)]
mod intel;

#[test]
#[cfg(target_arch = "x86_64")]
fn intel_preserves_the_panel_owner_and_padded_high_aperture() {
    const INTEL: PciDevice = PciDevice {
        vendor_id: 0x8086,
        ..CARD
    };
    static GOP: FramebufferInfo = FramebufferInfo {
        gop_owner: Some((7, 3, 1)),
        ..SCREEN
    };
    MULTI_GPU.set(true);
    BOOT_FB.set(Some(&SCREEN));
    assert!(!intel::init_and_register(&INTEL));
    BOOT_FB.set(Some(&GOP));
    assert!(!intel::init_and_register(&CARD));
    assert!(!intel::init_and_register(&PciDevice { bus: 12, ..INTEL }));
    assert!(intel::init_and_register(&INTEL));
    ACTIVE.with_borrow_mut(|g| {
        let d = g.as_mut().unwrap();
        assert_eq!(d.driver_type_name(), "intel");
        assert!(!d.has_accel());
        assert_eq!(d.stats().submissions, libgpu_abi::adapter::UNKNOWN);
        assert_eq!(d.stats().graphics_pct, libgpu_abi::adapter::UNKNOWN);
        assert!(d.displayport_aux(0).is_none());
        assert!(d.live_scanout());
        assert_eq!(d.framebuffer_kernel_addr(), SCREEN.addr);
        assert_eq!(d.get_mode(), (1919, 1081, 7680, 0));
        assert_eq!(d.set_mode(1024, 768, 32), None);
    });
}

#[test]
#[cfg(target_arch = "x86_64")]
fn intel_non_vga_requires_an_explicit_gop_owner_even_with_one_adapter() {
    static GOP: FramebufferInfo = FramebufferInfo {
        gop_owner: Some((7, 3, 1)),
        ..SCREEN
    };
    for device_id in [0x1916, 0x5916, 0x9a49, 0x7d55, 0x64a0, 0xe20b] {
        for subclass in [0x02, 0x80] {
            let display = PciDevice {
                vendor_id: 0x8086,
                device_id,
                subclass,
                ..CARD
            };
            BOOT_FB.set(Some(&SCREEN));
            assert!(!intel::init_and_register(&display));
            BOOT_FB.set(Some(&GOP));
            assert!(!intel::init_and_register(&PciDevice { function: 0, ..display }));
            assert!(!intel::init_and_register(&PciDevice { subclass: 1, ..display }));
            assert!(!intel::owns_non_vga_display(&PciDevice { class_code: 2, ..display }));
            assert!(!intel::owns_non_vga_display(&PciDevice { vendor_id: 0x10de, ..display }));
            assert!(intel::init_and_register(&display));
            ACTIVE.with_borrow_mut(|g| *g = None);
        }
    }
}
