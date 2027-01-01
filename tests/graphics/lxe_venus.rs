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

mod linux {
    pub mod vulkan_service {
        pub fn show(pages: &'static str, bytes: u64) -> Option<u64> {
            assert_eq!((pages, bytes), ("pages", 4096));
            Some(0x2_0000_0000)
        }
        pub fn hide_window(at: u64, phys: u64, bytes: u64) -> bool {
            assert_eq!((at, phys, bytes), (4096, 0xe000_0000, 8192));
            crate::GONE.get()
        }
        pub fn hide(at: u64, bytes: u64) -> bool { (at, bytes) == (0x2_0000_0000, 4096) }
        pub fn show_board(_: &crate::drivers::gpu::service_fences::Board) -> Option<u64> { Some(0x2_0000_0000) }
    }
}

thread_local! {
    /// Whether a virtual card brings its own renderer.
    static CARD: Cell<bool> = const { Cell::new(true) };
    /// Whether the graphics service can be started.
    static STARTS: Cell<bool> = const { Cell::new(true) };
    /// Whether the Windows driver reports a CPU.
    static CPU_DRIVER: Cell<bool> = const { Cell::new(false) };
    /// Whether a Windows service started.
    static WINDOWS: Cell<bool> = const { Cell::new(false) };
    /// Whether there is memory for one more worker.
    static ROOM: Cell<bool> = const { Cell::new(true) };
    static GRANT: Cell<bool> = const { Cell::new(true) };
    static ABI: Cell<task::abi::AbiPersonality> = const { Cell::new(task::abi::AbiPersonality::LinuxX86_64) };
    static OWNER: Cell<u64> = const { Cell::new(0x1000) };
    static CALLS: Cell<u32> = const { Cell::new(0) };
    /// How often the service was asked for.
    static READY: Cell<u32> = const { Cell::new(0) };
    /// Whether all pages of returned memory were found.
    static GONE: Cell<bool> = const { Cell::new(true) };
    static DROPPED: Cell<Option<(u32, bool)>> = const { Cell::new(None) };
}
mod task {
    pub mod abi {
        #[derive(Copy, Clone, PartialEq)]
        pub enum AbiPersonality {
            AnyOs,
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
        pub mod device_pages {
            pub fn exchange_window(at: u64, memory: u64, phys: u64, bytes: u64, of_file: bool) -> bool {
                assert_eq!((at, memory, phys, bytes), (4096, 4096, 0xe000_0000, 4));
                !of_file
            }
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
        /// Answers are cheap and must not count as use of the card.
        pub fn probe_renderer<T>(f: impl FnOnce(&mut Renderer) -> T) -> Option<T> {
            Some(f(&mut Renderer))
        }
        pub mod service_start {
            /// The service must never be started if a card does the work.
            pub fn ready() -> Option<Option<u32>> {
                assert!(!crate::CARD.get());
                crate::READY.set(crate::READY.get() + 1);
                crate::STARTS.get().then_some(super::service::PROGRAM)
            }
            /// The service that has answered the caller before
            pub fn told() -> Option<Option<u32>> { ready() }
            pub fn generation() -> u64 { super::service::card_generation(super::service::PROGRAM) }
            pub fn room() -> bool { crate::ROOM.get() }
            pub fn on_a_card() -> Option<Option<u32>> { crate::WINDOWS.get().then(ready).flatten() }
        }
        pub mod service_fences {
            pub const BOARD_BYTES: u64 = 4096;
            pub struct Board;
            impl Board { pub fn new() -> Option<Self> { Some(Self) } }
        }
        pub mod service {
            pub const MARK: u32 = 1 << 31;
            pub const CAPS_BYTES: usize = 256;
            /// The service of the caller's card, which every call has to name
            pub const PROGRAM: Option<u32> = Some(9);
            pub fn card_generation(program: Option<u32>) -> u64 {
                assert_eq!(program, PROGRAM);
                if crate::WINDOWS.get() { 0x1_0000_0007 } else { 0 }
            }
            pub fn caps(program: Option<u32>) -> Option<[u8; 256]> {
                assert_eq!(program, PROGRAM);
                let mut caps = [7; 256];
                caps[164..168].copy_from_slice(&u32::from(crate::CPU_DRIVER.get()).to_le_bytes());
                Some(caps)
            }
            pub fn open(program: Option<u32>) -> Option<u32> { (program == PROGRAM).then_some(MARK | 5) }
            pub fn close(instance: u32) -> bool { instance == MARK | 5 }
            pub fn memory(instance: u32, bytes: u64, object: u64, wanted: Option<std::num::NonZeroU32>) -> Option<(&'static str, u32)> {
                assert!(matches!((bytes, object), (4096, 0 | 9)));
                (instance == MARK | 5).then_some(("pages", wanted.map_or(0x1234, |n| n.get())))
            }
            pub fn placed(instance: u32, _: u32, at: u64) { assert_eq!((instance, at), (MARK | 5, 0x2_0000_0000)); }
            pub fn free(instance: u32, resource: u32, at: u64) -> Option<u64> {
                ((instance, resource, at) == (MARK | 5, 0x1234, 0x2_0000_0000)).then_some(4096)
            }
            pub const COMMANDS: usize = 64 << 10;
            pub fn watch(instance: u32, channel: u32, _: super::service_fences::Board) -> bool {
                (instance, channel) == (MARK | 5, 3)
            }
            pub fn fence(instance: u32, timeline: u32, number: u64) -> bool {
                (instance, timeline, number) == (MARK | 5, 63, 1 << 40)
            }
            pub fn commands(instance: u32, data: Vec<u8>) -> bool { instance == MARK | 5 && data.len() == COMMANDS }
            pub fn control(instance: u32, words: &[u32]) -> bool {
                instance == MARK | 5 && words[0] == 189 && words.len() == 4
            }
        }
        impl Renderer {
            pub fn venus_version(&mut self) -> u32 {
                crate::CARD.get() as u32
            }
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
            pub fn venus_leave(&mut self, slot: u32, id: u32, at: u64) -> Option<(u64, u64)> {
                ((slot, id, at) == (42, 0x1234, 4096)).then_some((0xe000_0000, 8192))
            }
            pub fn venus_place(&mut self, at: u64) -> Option<(u64, u64)> { (at == 4096).then_some((0xe000_0000, 8192)) }
            pub fn venus_drop(&mut self, id: u32, gone: bool) -> bool {
                crate::DROPPED.set(Some((id, gone)));
                gone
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
            if limit == 256 {
                assert_eq!(b, crate::drivers::gpu::service::caps(crate::drivers::gpu::service::PROGRAM).unwrap());
                return at == 4096;
            }
            assert_eq!(b, 0x1234u32.to_le_bytes());
            at == 4096 && limit == 4
        }
        pub fn copy_user_bytes(at: u64, n: usize, limit: usize) -> Option<Vec<u8>> {
            assert!(matches!(limit, 140 | 65536) && n <= limit);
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
    assert_eq!(dispatch([4096, 256, 1, 0, 7, 0]), 156);
    assert_eq!(dispatch([0; 6]), 42);
    assert_eq!(dispatch([4194304, 4096, 0, 42, 2, 0]), 1 << 32);
    assert_eq!(
        dispatch([268435456, 4096, 0x1_0000_0002, 42, 4, 0]),
        1 << 32
    );
    assert_eq!(dispatch([189, 16, 0, 42, 3, 0]), 1);
    assert_eq!(dispatch([0, 0, 0, 42, 1, 0]), 1);
    ABI.set(task::abi::AbiPersonality::LinuxI386);
    assert_eq!(dispatch([0; 6]), 42);
}

#[test]
fn deny_before_renderer_access() {
    GRANT.set(false);
    assert_eq!(dispatch([0; 6]), 0);
    GRANT.set(true);
    for abi in [
        task::abi::AbiPersonality::AnyOs,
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
        [4096, 77, 0, 42, 9, 0],
        [4097, 0x1234, 0, 42, 8, 0],
        [0, 0x1234, 0, 42, 8, 0],
        [4096, 0x1234, 1, 42, 8, 0],
        [4096, 1 << 32 | 0x1234, 0, 42, 8, 0],
        [4096, 0x1234, 0, 0, 8, 0],
        [4096, 255, 0, 0, 7, 0],
        [4096, 256, 2, 0, 7, 0],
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
fn registration_number_only_observes_an_existing_card_service() {
    let query = [0, 0, 2, 0, 7, 0];
    CARD.set(false);
    assert_eq!(dispatch(query), 0);
    WINDOWS.set(true);
    assert_eq!(dispatch(query), 0x1_0000_0007);
    assert_eq!(dispatch([4096, 0, 2, 0, 7, 0]), 0);
    assert_eq!(dispatch([0, 256, 2, 0, 7, 0]), 0);
    CARD.set(true);
    assert_eq!(dispatch(query), 0);
    assert_eq!(READY.get(), 0);
}

#[test]
fn asking_for_a_card_starts_no_service() {
    CARD.set(false);
    assert_eq!(dispatch([4096, 256, 1, 0, 7, 0]), 0);
    assert_eq!(READY.get(), 0);
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 256);
    assert_eq!(READY.get(), 1);
    // The service with the Windows driver of a card is a card.
    WINDOWS.set(true);
    assert_eq!(dispatch([4096, 256, 1, 0, 7, 0]), 256);
}

#[test]
fn windows_processor_stays_available_for_general_queries_only() {
    CARD.set(false);
    WINDOWS.set(true);
    CPU_DRIVER.set(true);
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 256);
    assert_eq!(dispatch([4096, 256, 1, 0, 7, 0]), 0);
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 256);
}

#[test]
fn memory_of_a_card_goes_back_in_two_halves() {
    assert_eq!(dispatch([4096, 0x1234, 0, 42, 8, 0]), 1);
    assert_eq!(DROPPED.get(), Some((0x1234, true)));
    // The driver knows no such memory: nothing is unmapped or dropped.
    DROPPED.set(None);
    assert_eq!(dispatch([8192, 0x1234, 0, 42, 8, 0]), 0);
    assert_eq!(dispatch([4096, 0x1235, 0, 42, 8, 0]), 0);
    assert_eq!(DROPPED.get(), None);
    // Pages elsewhere: the driver hears of it and keeps the place.
    GONE.set(false);
    assert_eq!(dispatch([4096, 0x1234, 0, 42, 8, 0]), 0);
    assert_eq!(DROPPED.get(), Some((0x1234, false)));
}

#[test]
fn exchange_stays_inside_the_memory_of_the_card() {
    const EXCHANGE: u64 = 13;
    assert_eq!(dispatch([4096, 4096, 4, 0, EXCHANGE, 0]), 1);
    // The answer of the page tables counts.
    assert_eq!(dispatch([4096, 4096, 4 | 1, 0, EXCHANGE, 0]), 0);
    // More than the card gave, memory of others, nothing at all, an instance
    for bad in [[4096, 4096, 8194, 0], [8192, 4096, 4, 0], [4096, 8192, 4, 0], [4096, 4096, 0, 0], [4096, 4096, 4, 42]] {
        assert_eq!(dispatch([bad[0], bad[1], bad[2], bad[3], EXCHANGE, 0]), 0, "{bad:?}");
    }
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

#[test]
fn service_instead_of_a_card() {
    CARD.set(false);
    const OURS: u64 = 1 << 31 | 5;
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 256);
    assert_eq!(dispatch([0; 6]), OURS);
    // Whole pages are mapped.
    assert_eq!(dispatch([100, 4096, 0, OURS, 2, 0]), 2 << 32);
    assert_eq!(dispatch([4096, 4096, 9, OURS, 4, 0]), 2 << 32);
    // The caller's own number: nothing is written back.
    assert_eq!(dispatch([4096, 77, 0, OURS, 9, 0]), 2 << 32);
    assert_eq!(dispatch([4096, 77, 9, OURS, 9, 0]), 2 << 32);
    for bad in [[0, 77, 0], [4096, 0, 0], [4096, 1 << 32 | 77, 0], [(64 << 20) + 1, 77, 0], [(256 << 20) + 1, 77, 9]] {
        assert_eq!(dispatch([bad[0], bad[1], bad[2], OURS, 9, 0]), 0, "{bad:?}");
    }
    assert_eq!(dispatch([189, 16, 0, OURS, 3, 0]), 1);
    assert_eq!(dispatch([189, 16, 0, OURS + 1, 3, 0]), 0);
    assert_eq!(dispatch([2 << 32, 0x1234, 0, OURS, 8, 0]), 1);
    for bad in [[0, 0x1234, 0], [2 << 32 | 1, 0x1234, 0], [2 << 32, 0x1235, 0], [2 << 32, 1 << 32 | 0x1234, 0], [2 << 32, 0x1234, 1]] {
        assert_eq!(dispatch([bad[0], bad[1], bad[2], OURS, 8, 0]), 0, "{bad:?}");
    }
    assert_eq!(CALLS.get(), 0);
    ROOM.set(false);
    assert_eq!(dispatch([0; 6]), 0);
    ROOM.set(true);
    STARTS.set(false);
    assert_eq!(dispatch([4096, 256, 0, 0, 7, 0]), 0);
    assert_eq!(dispatch([0; 6]), 0);
    // An instance stays with its renderer, even if a card appears.
    CARD.set(true);
    assert_eq!(dispatch([0, 0, 0, OURS, 1, 0]), 1);
    assert_eq!(CALLS.get(), 0);
}

#[test]
fn guests_of_a_virtual_machine() {
    const OURS: u64 = 1 << 31 | 5;
    // On a virtual card there is no worker that could report.
    for op in 10..=12 {
        assert_eq!(dispatch([3, 4, 0, 42, op, 0]), 0);
    }
    CARD.set(false);
    let native = |a, b, c, instance, op| {
        ABI.set(task::abi::AbiPersonality::AnyOs);
        let result = calls::call([a, b, c, instance, op, 0]);
        ABI.set(task::abi::AbiPersonality::LinuxX86_64);
        result
    };
    assert_eq!(native(3, 0, 0, OURS, 10), 2 << 32);
    assert_eq!(native(2 << 32, 0, 0, OURS, 8), 1, "the page goes back without a number");
    assert_eq!(native(4096, 0, 0, OURS, 8), 0);
    for bad in [[4, 0, 0, OURS], [1 << 32 | 3, 0, 0, OURS], [3, 1, 0, OURS], [3, 0, 1, OURS], [3, 0, 0, 0], [3, 0, 0, OURS + 1]] {
        assert_eq!(native(bad[0], bad[1], bad[2], bad[3], 10), 0, "{bad:?}");
    }
    // Event channels belong to native programs.
    assert_eq!(dispatch([3, 0, 0, OURS, 10, 0]), 0);
    assert_eq!(native(63, 1 << 40, 0, OURS, 11), 1);
    assert_eq!(native(1 << 32 | 63, 1 << 40, 0, OURS, 11), 0);
    assert_eq!(native(63, 1 << 40, 1, OURS, 11), 0);
    assert_eq!(native(4096, 65536, 0, OURS, 12), 1);
    assert_eq!(native(4096, 65540, 0, OURS, 12), 2, "too long has its own answer");
    assert_eq!(native(4096, u64::MAX, 0, OURS, 12), 2);
    assert_eq!(native(0, 65536, 0, OURS, 12), 0);
    assert_eq!(native(4096, 65536, 1, OURS, 12), 0);
    assert_eq!(CALLS.get(), 0);
}
