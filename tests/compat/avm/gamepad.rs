//! Exercise the real gamepad registry without opening a physical USB device.
//! Run with rustc --edition 2021 --test tests/compat/avm/gamepad.rs.
extern crate alloc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

#[path = "../../../drivers/usb/gamepad/mod.rs"]
mod gamepad;

mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}

mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            crate::WORKER.load(crate::Relaxed)
        }
    }
}

mod syscall {
    pub mod handlers {
        pub mod helpers {
            pub fn copy_to_user_bytes(ptr: u64, data: &[u8], limit: usize) -> bool {
                if ptr != 1 || data.len() > limit {
                    return false;
                }
                crate::READBACK.lock().unwrap()[..data.len()].copy_from_slice(data);
                true
            }
        }
    }
}

static WORKER: AtomicU32 = AtomicU32::new(1);
static TRANSFERS: AtomicU32 = AtomicU32::new(0);
static READBACK: std::sync::Mutex<[u8; 520]> = std::sync::Mutex::new([0; 520]);

#[derive(Clone, Copy, PartialEq)]
enum ControllerType {
    Ehci,
    Xhci,
}
#[derive(Clone, Copy, PartialEq)]
enum UsbSpeed {
    Low,
    Full,
}
struct Endpoint {
    attributes: u8,
    address: u8,
    max_packet_size: u16,
    interval: u8,
}
struct UsbInterface {
    class: u8,
    subclass: u8,
    protocol: u8,
    alternate: u8,
    endpoints: Vec<Endpoint>,
}
struct UsbDevice {
    address: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    num_configs: u8,
    interfaces: Vec<UsbInterface>,
    vendor_id: u16,
    product_id: u16,
}
fn interrupt_in_transfer(
    _addr: u8,
    _controller: ControllerType,
    _speed: UsbSpeed,
    ep: u8,
    _size: u16,
    _toggle: &mut u8,
    bytes: &mut [u8],
) -> Result<usize, &'static str> {
    assert_eq!(ep, 0x81);
    TRANSFERS.fetch_add(1, Relaxed);
    bytes[..2].copy_from_slice(&[42, 60]);
    Ok(2)
}

#[test]
fn explicit_attach_exit_replug_and_failed_usercopy() {
    use gamepad::{cleanup_for_thread, disconnect, poll, probe, syscall};
    let dev = UsbDevice {
        address: 2,
        controller: ControllerType::Xhci,
        speed: UsbSpeed::Full,
        num_configs: 1,
        vendor_id: 0xcafe,
        product_id: 5,
        interfaces: vec![UsbInterface {
            class: 3,
            subclass: 0,
            protocol: 0,
            alternate: 0,
            endpoints: vec![Endpoint {
                attributes: 3,
                address: 0x81,
                max_packet_size: 8,
                interval: 10,
            }],
        }],
    };
    let desc = vec![
        5, 1, 9, 5, 0xa1, 1, 9, 0x30, 9, 0x31, 0x75, 8, 0x95, 2, 0x81, 2, 0xc0,
    ];
    let register = || {
        assert!(probe(&dev, &dev.interfaces[0], desc.clone()));
        assert_eq!(syscall(0, 0, 1, 64), 8);
        let b = READBACK.lock().unwrap();
        assert_eq!(&b[4..8], &[0xfe, 0xca, 5, 0]);
        u32::from_le_bytes(b[..4].try_into().unwrap())
    };
    let token = register();
    assert_eq!(syscall(1, token, 0, 520), u32::MAX);
    poll();
    assert_eq!(TRANSFERS.load(Relaxed), 0);
    assert_eq!(syscall(1, token, 1, 520), 8 + desc.len() as u32);
    assert_eq!(syscall(0, 0, 1, 64), 0);
    poll();
    assert_eq!(TRANSFERS.load(Relaxed), 1);
    WORKER.store(2, Relaxed);
    assert_eq!(syscall(1, token, 1, 520), u32::MAX);
    assert_eq!(syscall(2, token, 1, 64), u32::MAX);
    assert_eq!(syscall(3, token, 0, 0), u32::MAX);
    WORKER.store(1, Relaxed);
    assert_eq!(syscall(2, token, 1, 64), 2);
    assert_eq!(&READBACK.lock().unwrap()[..2], &[42, 60]);
    cleanup_for_thread(1);
    poll();
    assert_eq!(TRANSFERS.load(Relaxed), 1);
    WORKER.store(2, Relaxed);
    assert_eq!(syscall(1, token, 1, 520), 8 + desc.len() as u32);
    assert_eq!(syscall(2, token, 1, 64), 0);
    disconnect(&dev);
    let next = register();
    assert_ne!(token, next);
    assert_eq!(syscall(2, token, 1, 64), u32::MAX);
    assert_eq!(syscall(1, token, 1, 520), u32::MAX);
    disconnect(&dev);
}
