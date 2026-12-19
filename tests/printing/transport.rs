// SPDX-License-Identifier: MIT
//! Use the actual capability table and RPC transport with a synthetic
//! scheduler identity. All buffers are private to the test process.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../kernel/src/task/capabilities.rs"]
mod caps;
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
