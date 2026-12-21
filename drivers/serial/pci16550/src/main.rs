//! Polled PCI 16550A ports. One private KDRV image per PCI function.
//! Single ports use byte streams. Multiport functions multiplex [port, byte]
//! pairs because ABI 2 registers one character device per PCI function.
#![no_std]
#![no_main]

#[allow(dead_code)]
#[path = "../../../../kernel/src/drivers/kdrv/abi.rs"]
mod abi;
use abi::{DriverExports, KernelDriverApi, PciDeviceC, ABI_V2};
use core::sync::atomic::{AtomicPtr, AtomicU32, Ordering};

static API: AtomicPtr<KernelDriverApi> = AtomicPtr::new(core::ptr::null_mut());
static BDF: AtomicU32 = AtomicU32::new(0);
static RESOURCE: AtomicU32 = AtomicU32::new(0);
static CURSOR: AtomicU32 = AtomicU32::new(0);

/// HAL holds the device registry lock across read/write. Never wait on a FIFO.
const BURST: usize = 32;

struct Uart {
    k: &'static KernelDriverApi,
    base: u16,
    ports: u8,
}

impl Uart {
    fn from_resources(k: &'static KernelDriverApi, bdf: u32, resource: u32) -> Option<Self> {
        let [bus, slot, function, _] = bdf.to_le_bytes();
        let config = |reg| (k.pci_config_read32)(bus, slot, function, reg);
        let ports = match config(0) {
            0x0002_1b36 => 1,
            0x0003_1b36 => 2,
            0x0004_1b36 => 4,
            _ => return None,
        };
        let bar = config(0x10);
        if config(4) & 1 == 0
            || bar < 0x1000
            || bar > 0xffff
            || bar & (8 * ports - 1) != 1
            || resource != bar | (ports << 16)
        {
            return None;
        }
        Some(Self {
            k,
            base: (bar - 1) as u16,
            ports: ports as u8,
        })
    }

    fn live() -> Option<Self> {
        // The API is immutable and remains valid for this module's lifetime.
        let k = unsafe { API.load(Ordering::Acquire).as_ref()? };
        Self::from_resources(
            k,
            BDF.load(Ordering::Relaxed),
            RESOURCE.load(Ordering::Relaxed),
        )
    }

    fn port(&self, n: u8) -> u16 {
        self.base + 8 * n as u16
    }
}

extern "C" fn init(api: *const KernelDriverApi, pci: *const PciDeviceC) -> i32 {
    // HAL provides a permanent API and a PCI snapshot valid during init.
    let (Some(k), Some(dev)) = (unsafe { api.as_ref() }, unsafe { pci.as_ref() }) else {
        return -1;
    };
    if k.api_version != ABI_V2
        || dev.vendor_id != 0x1b36
        || !(2..=4).contains(&dev.device_id)
        || (dev.class_code, dev.subclass, dev.prog_if) != (7, 0, 2)
        || dev.bars[0] > 0xffff
    {
        return -1;
    }
    let bdf = u32::from_le_bytes([dev.bus, dev.device, dev.function, 0]);
    let resource = dev.bars[0] | (1 << (dev.device_id + 14));
    let Some(uart) = Uart::from_resources(k, bdf, resource) else {
        return -1;
    };
    for n in 0..uart.ports {
        if (k.inb)(uart.port(n) + 5) == 0xff {
            return -1;
        }
    }
    for n in 0..uart.ports {
        let base = uart.port(n);
        let write = |reg, value| (k.outb)(base + reg, value);
        write(3, 3); // Clear DLAB before disabling UART interrupts.
        write(1, 0);
        write(3, 0x83);
        write(0, 1); // 115200 baud, divisor 1
        write(1, 0);
        write(3, 3); // 8N1
        write(2, 7); // Enable and reset both FIFOs once.
        write(4, 3); // DTR + RTS, no IRQ gate
    }
    BDF.store(bdf, Ordering::Relaxed);
    RESOURCE.store(resource, Ordering::Relaxed);
    CURSOR.store(0, Ordering::Relaxed);
    API.store(api.cast_mut(), Ordering::Release);
    0
}

extern "C" fn read(_: u64, buf: *mut u8, len: u64) -> i64 {
    let Some(uart) = Uart::live() else { return -1 };
    if buf.is_null() || (uart.ports > 1 && len == 1) {
        return -1;
    }
    let mut cursor = CURSOR.load(Ordering::Relaxed) as u8;
    let width = if uart.ports > 1 { 2 } else { 1 };
    let limit = (len as usize / width).min(BURST);
    let mut used = 0;
    for _ in 0..limit {
        let mut found = false;
        for _ in 0..uart.ports {
            let n = cursor;
            cursor = (cursor + 1) & (uart.ports - 1);
            let base = uart.port(n);
            let status = (uart.k.inb)(base + 5);
            if status == 0xff {
                return if used == 0 { -1 } else { used as i64 };
            }
            if status & 1 == 0 {
                continue;
            }
            let byte = (uart.k.inb)(base);
            if status & 0x1e != 0 {
                return if used == 0 { -1 } else { used as i64 };
            }
            // The caller supplies len writable bytes. Each iteration writes
            // exactly one complete record, bounded by floor(len / width).
            unsafe {
                if width == 2 {
                    buf.add(used).write(n);
                }
                buf.add(used + width - 1).write(byte);
            }
            used += width;
            found = true;
            break;
        }
        if !found {
            break;
        }
    }
    CURSOR.store(cursor as u32, Ordering::Relaxed);
    used as i64
}

extern "C" fn write(_: u64, buf: *const u8, len: u64) -> i64 {
    let Some(uart) = Uart::live() else { return -1 };
    let width = if uart.ports > 1 { 2 } else { 1 };
    if buf.is_null() || len as usize % width != 0 {
        return -1;
    }
    // HAL supplies len readable bytes. Bound both validation and port accesses.
    let data = unsafe { core::slice::from_raw_parts(buf, (len as usize).min(width * BURST)) };
    if width == 2 && data.iter().step_by(2).any(|&port| port >= uart.ports) {
        return -1;
    }
    let mut used = 0;
    for record in data.chunks_exact(width) {
        let (port, byte) = match *record {
            [a, b] => (a, b),
            [b] => (0, b),
            _ => return -1,
        };
        let base = uart.port(port);
        let status = (uart.k.inb)(base + 5);
        if status == 0xff {
            return if used == 0 { -1 } else { used as i64 };
        }
        if status & 0x20 == 0 {
            break;
        }
        (uart.k.outb)(base, byte);
        used += width;
    }
    used as i64
}

extern "C" fn ioctl(_: u32, _: u32) -> i32 {
    -1
}
extern "C" fn shutdown() {
    API.store(core::ptr::null_mut(), Ordering::Release);
}

#[no_mangle]
pub static DRIVER_EXPORTS: DriverExports = DriverExports {
    name: b"PCI 16550A Serial\0".as_ptr(),
    driver_type: 1, // DriverType::Char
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
