//! Stable C interface shared by the x86-64 kernel and external KDRV modules.
//! Keep binary layout changes behind a new ABI version.

pub const KDRV_ABI_VERSION: u32 = 1;

/// PCI device info passed to driver init (C ABI).
#[repr(C)]
pub struct PciDeviceC {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub _pad: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision_id: u8,
    pub interrupt_line: u8,
    pub interrupt_pin: u8,
    pub _pad2: [u8; 2],
    pub bars: [u32; 6],
}

/// Function table provided by the kernel to external drivers.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct KernelDriverApi {
    pub api_version: u32,
    // PCI config space
    pub pci_config_read32: extern "C" fn(bus: u8, dev: u8, func: u8, off: u8) -> u32,
    pub pci_config_write32: extern "C" fn(bus: u8, dev: u8, func: u8, off: u8, val: u32),
    pub pci_enable_bus_master: extern "C" fn(bus: u8, dev: u8, func: u8),
    // Physical memory
    pub alloc_frame: extern "C" fn() -> u64,
    pub free_frame: extern "C" fn(phys: u64),
    pub map_mmio: extern "C" fn(phys: u64, pages: u32) -> u64,
    // I/O ports
    pub inb: extern "C" fn(port: u16) -> u8,
    pub outb: extern "C" fn(port: u16, val: u8),
    pub inw: extern "C" fn(port: u16) -> u16,
    pub outw: extern "C" fn(port: u16, val: u16),
    pub inl: extern "C" fn(port: u16) -> u32,
    pub outl: extern "C" fn(port: u16, val: u32),
    // Logging + timing
    pub log: extern "C" fn(msg: *const u8, len: u32),
    pub delay_ms: extern "C" fn(ms: u32),
}

/// Export struct that each KDRV binary must provide.
/// Located at `exports_offset` bytes from the load base.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct DriverExports {
    pub name: *const u8,  // Null-terminated driver name
    pub driver_type: u32, // DriverType discriminant
    pub init: extern "C" fn(api: *const KernelDriverApi, pci: *const PciDeviceC) -> i32,
    pub read: extern "C" fn(offset: u64, buf: *mut u8, len: u64) -> i64,
    pub write: extern "C" fn(offset: u64, buf: *const u8, len: u64) -> i64,
    pub ioctl: extern "C" fn(cmd: u32, arg: u32) -> i32,
    pub shutdown: extern "C" fn(),
}

// The kernel only reads the static exports. The driver owns the lifetime
// of the name string, which must be immutable and NUL-terminated.
unsafe impl Sync for DriverExports {}

const _: () = {
    assert!(core::mem::size_of::<PciDeviceC>() == 40);
    assert!(core::mem::size_of::<KernelDriverApi>() == 120);
    assert!(core::mem::size_of::<DriverExports>() == 56);
};

/// ABI 2 requires a relative-export image. Read api_version before casting
/// the init argument. All callbacks remain valid for the module lifetime.
pub const ABI_V2: u32 = 2;
pub const CAP_CLOCK: u64 = 1;
pub const CAP_DMA32_PAGE: u64 = 2;
#[repr(C)]
pub struct KernelDriverApiV2 {
    pub base: KernelDriverApi,
    pub size: u32,
    pub minor: u32,
    pub capabilities: u64,
    pub monotonic_ms: extern "C" fn() -> u64,
    /// One zeroed page below 4 GiB. Returns its physical address or zero.
    /// The kernel mapping is valid until base.free_frame(physical).
    /// Caller must stop all device access before release.
    pub alloc_dma32: unsafe extern "C" fn(virtual_address: *mut *mut u8) -> u64,
}
const _: () = {
    assert!(core::mem::offset_of!(KernelDriverApiV2, base) == 0);
    assert!(core::mem::size_of::<KernelDriverApiV2>() == 152);
};
