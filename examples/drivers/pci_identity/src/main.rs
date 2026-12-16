//! Reviewed, read-only identification of QEMU's pci-testdev.
//! No bus mastering, port writes, MMIO mappings or interrupts.
#![no_std]
#![no_main]

#[path = "../../../../kernel/src/drivers/kdrv/abi.rs"]
mod abi;
use abi::{DriverExports, KernelDriverApi, PciDeviceC, KDRV_ABI_VERSION};
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

// The loader gives each device a private image, including these BSS fields.
static API: AtomicPtr<KernelDriverApi> = AtomicPtr::new(core::ptr::null_mut());
static BDF: AtomicU32 = AtomicU32::new(0);
const ID: u32 = 0x0005_1b36;

extern "C" fn init(api: *const KernelDriverApi, pci: *const PciDeviceC) -> i32 {
    // SAFETY: ABI 1 provides both pointers for the duration of init, and
    // the kernel function table remains valid for the module's lifetime.
    let (Some(k), Some(dev)) = (unsafe { api.as_ref() }, unsafe { pci.as_ref() }) else {
        return -1;
    };
    if k.api_version != KDRV_ABI_VERSION
        || dev.vendor_id != 0x1b36
        || dev.device_id != 5
        || dev.class_code != 0
        || dev.subclass != 0xff
        || (k.pci_config_read32)(dev.bus, dev.device, dev.function, 0) != ID
    {
        return -1;
    }
    if cfg!(feature = "decline") {
        return -2;
    }
    BDF.store(
        u32::from_le_bytes([dev.bus, dev.device, dev.function, 0]),
        Ordering::Relaxed,
    );
    API.store(api.cast_mut(), Ordering::Release);
    let msg = b"pci_identity: config ID verified";
    (k.log)(msg.as_ptr(), msg.len() as u32);
    0
}

/// Return one eight-byte record. Read the device again for every call.
extern "C" fn read(offset: u64, buf: *mut u8, len: u64) -> i64 {
    let Some(k) = (unsafe { API.load(Ordering::Acquire).as_ref() }) else {
        return -1;
    };
    let bdf = BDF.load(Ordering::Relaxed);
    let [bus, slot, function, _] = bdf.to_le_bytes();
    let id = (k.pci_config_read32)(bus, slot, function, 0);
    if id != ID || buf.is_null() {
        return -1;
    }
    if offset >= 8 {
        return 0;
    }
    let record = (u64::from(id) | (u64::from(bdf) << 32)).to_le_bytes();
    let n = len.min(8 - offset) as usize;
    // SAFETY: the HAL supplies a writable buffer of at least len bytes.
    unsafe { core::ptr::copy_nonoverlapping(record.as_ptr().add(offset as usize), buf, n) };
    n as i64
}

extern "C" fn write(_: u64, _: *const u8, _: u64) -> i64 {
    -1
}
extern "C" fn ioctl(_: u32, _: u32) -> i32 {
    -1
}
extern "C" fn shutdown() {
    API.store(core::ptr::null_mut(), Ordering::Release);
}

#[no_mangle]
pub static DRIVER_EXPORTS: DriverExports = DriverExports {
    name: b"QEMU PCI Identity\0".as_ptr(),
    driver_type: 7, // DriverType::Sensor
    init,
    read,
    write,
    ioctl,
    shutdown,
};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}
