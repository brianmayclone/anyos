// SPDX-License-Identifier: MIT
//! Use the actual capability table and RPC transport with a synthetic
//! scheduler identity. All buffers are private to the test process.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../kernel/src/task/capabilities.rs"]
mod caps;
/// No sandbox limits this process.
mod restriction {
    #[derive(Clone, Copy)]
    pub struct Restriction;
    impl Restriction {
        pub fn is_none(self) -> bool {
            true
        }
        pub fn is_locked(self) -> bool {
            false
        }
    }
}
#[path = "../../kernel/src/syscall/handlers/print.rs"]
mod print;
#[allow(unused_imports)]
#[path = "../../kernel/src/syscall/defs.rs"]
mod syscall;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self {
                Self(std::sync::Mutex::new(v))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod task {
    pub mod scheduler {
        use std::cell::Cell;
        thread_local!(static ID:Cell<(u32,u16,u32)>=const {Cell::new((1,1000,0))});
        pub fn identity(tid: u32, uid: u16, image: u32) {
            ID.set((tid, uid, image));
        }
        pub fn current_tid() -> u32 {
            ID.get().0
        }
        pub fn has_ended(_tid: u32) -> bool {
            false
        }
        pub fn current_thread_uid() -> u16 {
            ID.get().1
        }
        pub fn current_system_image() -> u32 {
            ID.get().2
        }
    }
}
mod authorization {
    pub fn monotonic_ms() -> u64 {
        0
    }
}
mod helpers {
    pub fn copy_user_bytes(ptr: u64, len: usize, max: usize) -> Option<Vec<u8>> {
        if len == 0 || len > max || ptr == 0 {
            return None;
        }
        Some(unsafe { std::slice::from_raw_parts(ptr as *const u8, len) }.to_vec())
    }
    pub fn copy_to_user_bytes(ptr: u64, src: &[u8], len: usize) -> bool {
        if src.len() > len || ptr == 0 {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), ptr as *mut u8, src.len());
        }
        true
    }
}
#[test]
fn print_requires_user_consent() {
    assert_eq!(caps::parse_capabilities("print"), caps::CAP_PRINT);
    assert_eq!(caps::required_cap(syscall::SYS_PRINT_RPC), caps::CAP_PRINT);
    assert_eq!(caps::CAP_PRINT & caps::CAP_AUTO_GRANTED, 0);
    assert_eq!(caps::CAP_PRINT & caps::CAP_SENSITIVE, caps::CAP_PRINT);
}

#[test]
fn kernel_attaches_the_owner_and_limits_the_server() {
    use task::scheduler::identity;
    const FAIL: u32 = u32::MAX;
    let mut msg = [0u8; 128];
    let ptr = msg.as_mut_ptr() as u64;
    identity(100, 1000, 0);
    let id = print::rpc(1, 0, ptr, 7);
    assert!(!matches!(id, 0 | FAIL));
    assert_eq!(print::rpc(1, 0, ptr, 7), FAIL);
    for (uid, image) in [(0, 0), (0, 11), (1000, 12)] {
        identity(200, uid, image);
        assert_eq!(print::rpc(3, 0, ptr, msg.len()), FAIL);
    }
    identity(200, 0, 12);
    assert_eq!(print::rpc(3, 0, ptr, msg.len()), 13);
    assert_eq!(&msg[..4], &id.to_le_bytes());
    assert_eq!(&msg[4..6], &1000u16.to_le_bytes());
    identity(201, 0, 12);
    assert_eq!(print::rpc(6, id, ptr, 3), FAIL);
    identity(200, 0, 12);
    msg[..3].copy_from_slice(b"ack");
    assert_eq!(print::rpc(6, id, ptr, 3), 1);
    msg.fill(0);
    for (tid, uid) in [(101, 1000), (100, 1001)] {
        identity(tid, uid, 0);
        assert_eq!(print::rpc(4, id, ptr, msg.len()), FAIL);
        assert_eq!(print::rpc(5, id, ptr, msg.len()), FAIL);
    }
    identity(100, 1000, 0);
    assert_eq!(print::rpc(4, id, ptr, msg.len()), 3);
    assert_eq!(&msg[..3], b"ack");
    assert_eq!(print::rpc(4, id, ptr, msg.len()), FAIL);
}
// Feed synthetic descriptors into the kernel's real USB printer-class code.
#[cfg(target_arch = "x86_64")]
mod drivers {
    pub mod usb {
        use std::sync::Mutex;
        pub static DEVICES: Mutex<Vec<UsbDevice>> = Mutex::new(Vec::new());
        /// As in the kernel, where the last one had no place for its printers
        #[derive(Clone, Copy)]
        pub enum ControllerType {
            Uhci,
            Ohci,
            Ehci,
            Xhci,
        }
        #[derive(Clone, Copy)]
        pub struct UsbEndpoint {
            pub address: u8,
            pub attributes: u8,
            pub max_packet_size: u16,
        }
        #[derive(Clone)]
        pub struct Interface {
            pub alternate: u8,
            pub class: u8,
            pub subclass: u8,
            pub protocol: u8,
            pub endpoints: Vec<UsbEndpoint>,
        }
        #[derive(Clone)]
        pub struct UsbDevice {
            pub address: u8,
            pub vendor_id: u16,
            pub product_id: u16,
            pub controller: ControllerType,
            pub speed: u8,
            pub interfaces: Vec<Interface>,
        }
        pub fn devices() -> Vec<UsbDevice> {
            DEVICES.lock().unwrap().clone()
        }
        pub fn bulk_transfer(
            addr: u8,
            _controller: ControllerType,
            _speed: u8,
            ep: u8,
            packet: u16,
            _toggle: &mut u8,
            phys: u64,
            len: usize,
        ) -> Result<usize, ()> {
            assert_eq!((addr, ep, packet), (4, 2, 64));
            assert_eq!(
                unsafe { std::slice::from_raw_parts(phys as *const u8, len) },
                b"test"
            );
            Ok(len)
        }
    }
}
#[cfg(target_arch = "x86_64")]
mod memory {
    pub mod address {
        pub struct PhysAddr(pub u64);
        impl PhysAddr {
            pub fn as_u64(&self) -> u64 {
                self.0
            }
            pub fn new(v: u64) -> Self {
                Self(v)
            }
        }
    }
    pub mod physical {
        pub fn alloc_frame_low() -> Option<super::address::PhysAddr> {
            Some(super::address::PhysAddr(
                Box::into_raw(Box::new([0u8; 4096])) as u64,
            ))
        }
    }
    pub mod physmap {
        pub fn phys_to_virt_or_identity(addr: super::address::PhysAddr) -> *mut u8 {
            addr.0 as *mut u8
        }
    }
}
#[cfg(target_arch = "x86_64")]
#[test]
fn usb_output_is_reserved_to_spoold() {
    use drivers::usb::*;
    let mut buf = [0u8; 16];
    let p = buf.as_mut_ptr() as u64;
    let id = 0xabcd1234;
    let mut d = UsbDevice {
        address: 4,
        vendor_id: 0xabcd,
        product_id: 0x1234,
        controller: ControllerType::Ohci,
        speed: 1,
        interfaces: vec![Interface {
            alternate: 0,
            class: 7,
            subclass: 1,
            protocol: 2,
            endpoints: vec![UsbEndpoint {
                address: 0x82,
                attributes: 2,
                max_packet_size: 64,
            }],
        }],
    };
    *DEVICES.lock().unwrap() = vec![d.clone()];
    assert_eq!(print::rpc(7, 0, p, 16), 0);
    d.interfaces[0].endpoints.push(UsbEndpoint {
        address: 2,
        attributes: 2,
        max_packet_size: 64,
    });
    *DEVICES.lock().unwrap() = vec![d.clone()];
    for (uid, image) in [(0, 0), (1000, 12), (1000, 0)] {
        task::scheduler::identity(410, uid, image);
        assert_eq!(print::rpc(8, id, p, 4), u32::MAX);
    }
    task::scheduler::identity(410, 0, 12);
    assert_eq!(print::rpc(7, 0, p, 16), 4);
    assert_eq!(&buf[..4], &id.to_le_bytes());
    buf[..4].copy_from_slice(b"test");
    for controller in [ControllerType::Uhci, ControllerType::Ohci, ControllerType::Ehci, ControllerType::Xhci] {
        DEVICES.lock().unwrap()[0].controller = controller;
        assert_eq!(print::rpc(8, id, p, 4), 4);
    }
    assert_eq!(print::rpc(8, id, p, 4097), u32::MAX);
    DEVICES.lock().unwrap().push(d);
    assert_eq!(print::rpc(8, id, p, 4), u32::MAX);
}
