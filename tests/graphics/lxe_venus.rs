//! Exercise the real Vulkan calls of Linux programs with a recording renderer.
//! rustc --edition 2021 --test tests/graphics/lxe_venus.rs -o /tmp/lxe-venus
use std::cell::Cell;
#[path = "../../kernel/src/syscall/linux/venus.rs"]
mod entry;
#[path = "../../kernel/src/syscall/vulkan.rs"]
mod calls;
// Both are visible to their parent only, like in the kernel.
mod syscall {
    pub mod vulkan {
        pub fn call(args: [u64; 6]) -> u64 { crate::calls::call(args) }
    }
}

thread_local! {
    static GRANT: Cell<bool> = const { Cell::new(true) };
    static ABI: Cell<task::abi::AbiPersonality> = const { Cell::new(task::abi::AbiPersonality::LinuxX86_64) };
    static OWNER: Cell<u64> = const { Cell::new(0x1000) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
}
mod task {
    pub mod abi {
        #[derive(Copy, Clone, PartialEq)]
        pub enum AbiPersonality {
            LinuxX86_64,
            LinuxI386,
            AndroidX86_64,
            MacX86_64,
        }
    }
    pub mod capabilities {
        pub const CAP_DISPLAY: u32 = 8;
    }
    pub mod scheduler {
        pub struct Pd;
        impl Pd {
            pub fn as_u64(&self) -> u64 {
                crate::OWNER.get()
            }
        }
        pub fn current_thread_page_directory() -> Option<Pd> {
            Some(Pd)
        }
        pub fn current_thread_abi() -> super::abi::AbiPersonality {
            crate::ABI.get()
        }
        pub fn current_thread_capabilities() -> u32 {
            if crate::GRANT.get() {
                8
            } else {
                0
            }
        }
    }
}
mod memory {
    pub mod virtual_mem {
        pub fn current_cr3() -> u64 {
            0x1005
        }
    }
}
mod drivers {
    pub mod gpu {
        pub struct Renderer;
        pub fn with_renderer<T>(f: impl FnOnce(&mut Renderer) -> T) -> Option<T> {
            crate::CALLS.set(crate::CALLS.get() + 1);
            Some(f(&mut Renderer))
        }
        impl Renderer {
            pub fn venus_instance(&mut self, slot: u32) -> u32 {
                match slot {
                    0 => 42,
                    42 => 1,
                    _ => 0,
                }
            }
            pub fn venus_map(
                &mut self,
                slot: u32,
                n: u32,
                memory: u64,
                export: Option<bool>,
            ) -> Option<(u64, u32)> {
                assert!(export.is_none());
                assert!(matches!(
                    (n, memory),
                    (4194304, 0) | (268435456, 0x1_0000_0002)
                ));
                (slot == 42).then_some((0x1_0000_0000, 0x1234))
            }
            pub fn venus_control(&mut self, slot: u32, w: &[u32]) -> bool {
                assert!(matches!(w.len(), 4 | 6 | 35));
                slot == 42 && w[0] == 189 && w.len() == 4
            }
        }
    }
}
mod handlers {
    pub fn sys_gpu_3d_query(typ: u32, at: u64, n: u64) -> u32 {
        assert_eq!((typ, at, n), (6, 4096, 256));
        156
    }
    pub mod helpers {
        pub fn is_user_range_writable(at: u64, n: u64) -> bool {
            at == 4096 && n == 4
        }
        pub fn copy_to_user_bytes(at: u64, b: &[u8], limit: usize) -> bool {
            assert_eq!(b, 0x1234u32.to_le_bytes());
            at == 4096 && limit == 4
        }
        pub fn copy_user_bytes(at: u64, n: usize, limit: usize) -> Option<Vec<u8>> {
            assert_eq!(limit, 140);
            if at == 0 {
                return None;
            }
            let mut buf = vec![0; n];
            buf[..4].copy_from_slice(&(at as u32).to_le_bytes());
            Some(buf)
        }
    }
}
use entry::dispatch;

#[test]
fn allowed_api() {
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 156);
    assert_eq!(dispatch([0; 6]), 42);
    assert_eq!(dispatch([4194304, 4096, 0, 42, 2, 0]), 1 << 32);
    assert_eq!(
        dispatch([268435456, 4096, 0x1_0000_0002, 42, 4, 0]),
        1 << 32
    );
    assert_eq!(dispatch([189, 16, 0, 42, 3, 0]), 1);
    assert_eq!(dispatch([0, 0, 0, 42, 1, 0]), 1);
}

#[test]
fn deny_before_renderer_access() {
    GRANT.set(false);
    assert_eq!(dispatch([0; 6]), 0);
    GRANT.set(true);
    for abi in [
        task::abi::AbiPersonality::LinuxI386,
        task::abi::AbiPersonality::AndroidX86_64,
        task::abi::AbiPersonality::MacX86_64,
    ] {
        ABI.set(abi);
        assert_eq!(dispatch([0; 6]), 0);
    }
    ABI.set(task::abi::AbiPersonality::LinuxX86_64);
    for owner in [0, 0x2000] {
        OWNER.set(owner);
        assert_eq!(dispatch([0; 6]), 0);
    }
    OWNER.set(0x1000);
    for input in [
        [0, 0, 0, 0, 0, 1],
        [0, 0, 0, 42, 0, 0],
        [0, 0, 0, 0, 1, 0],
        [0, 0, 0, 0x1_0000_002a, 1, 0],
        [1, 4096, 0, 0, 2, 0],
        [1, 0, 0, 42, 2, 0],
        [0, 4096, 0, 42, 2, 0],
        [1, 4096, 2, 42, 2, 0],
        [4194305, 4096, 0, 42, 2, 0],
        [268435457, 4096, 2, 42, 4, 0],
        [1, 4096, 0, 42, 4, 0],
        [1, 4096, 2, 42, 5, 0],
        [1, 4096, 2, 42, 6, 0],
        [4096, 255, 0, 0, 7, 0],
        [189, 15, 0, 42, 3, 0],
        [189, 0x1_0000_0010, 0, 42, 3, 0],
        [0, 16, 0, 42, 3, 0],
        [189, 16, 1, 42, 3, 0],
        [0, 0, 0, 0, 1 << 32, 0],
    ] {
        assert_eq!(dispatch(input), 0, "{input:?}");
    }
    assert_eq!(CALLS.get(), 0);
}

#[test]
fn renderer_decision_is_final() {
    assert_eq!(dispatch([189, 16, 0, 43, 3, 0]), 0);
    assert_eq!(dispatch([188, 140, 0, 42, 3, 0]), 0);
    assert_eq!(dispatch([251, 24, 0, 42, 3, 0]), 0);
    assert_eq!(dispatch([4194304, 4096, 0, 43, 2, 0]), 0);
    assert_eq!(dispatch([0, 0, 0, 43, 1, 0]), 0);
    assert_eq!(CALLS.get(), 5);
}
