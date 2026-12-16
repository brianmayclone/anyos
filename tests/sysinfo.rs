//! ANYOS_VERSION=test rustc --edition=2021 --test tests/sysinfo.rs -o /tmp/sysinfo-test && /tmp/sysinfo-test
//! Run the actual CLI entry points and library queries with a simulated SYS_SYSINFO ABI.
#![allow(dead_code, unused_attributes, static_mut_refs)]

extern crate alloc;
extern crate self as anyos_std;
use std::cell::{Cell, RefCell};
use std::{format, string::String, vec::Vec};

#[path = "../libs/stdlib/src/raw.rs"]
mod abi;
#[path = "../apps/installer/src/helpers.rs"]
mod installer;
#[path = "../bin/neofetch/src/main.rs"]
mod neofetch;
#[path = "../libs/stdlib/src/sys.rs"]
mod sys;
#[path = "../bin/sysinfo/src/main.rs"]
mod sysinfo;
#[path = "../libs/libstd/src/thread.rs"]
mod thread;
#[path = "../bin/uname/src/main.rs"]
mod uname;

thread_local! {
    static OUTPUT: RefCell<String> = RefCell::default();
    static CPUS: Cell<u32> = const { Cell::new(4) };
    static HARDWARE: Cell<(u32, u32)> = const { Cell::new((0, 96)) };
}

mod raw {
    pub(crate) use super::abi::*;

    pub fn syscall0(n: u32) -> u32 {
        match n {
            SYS_UPTIME => 42,
            SYS_TICK_HZ => 100,
            _ => panic!("unexpected syscall {n}"),
        }
    }

    pub fn syscall1(n: u32, _: u64) -> u32 {
        assert_eq!(n, SYS_TIME);
        u32::MAX
    }

    pub fn syscall2(n: u32, _: u64, _: u64) -> u32 {
        panic!("unexpected syscall {n}")
    }

    pub fn syscall5(n: u32, _: u64, _: u64, _: u64, _: u64, _: u64) -> u32 {
        panic!("unexpected syscall {n}")
    }

    pub fn syscall3(n: u32, cmd: u64, ptr: u64, size: u64) -> u32 {
        assert_eq!(n, SYS_SYSINFO);
        match cmd {
            0 => 0,
            1 => 79,                // The total exceeds the 64 records that fit in sysinfo.
            2 => super::CPUS.get(), // No write to the buffer.
            4 => {
                assert_eq!(size, 96);
                let (mode, len) = super::HARDWARE.get();
                let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, 96) };
                buf[68..72].copy_from_slice(&super::CPUS.get().to_le_bytes());
                buf[72..76].copy_from_slice(&mode.to_le_bytes());
                len
            }
            6 => {
                let cpus = super::CPUS.get() as usize;
                let len = 8 + cpus;
                assert!(len * 4 <= size as usize);
                let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u32, len) };
                buf[0] = cpus as u32;
                for i in 0..cpus {
                    buf[8 + i] = 2400 + i as u32;
                }
                (len * 4) as u32
            }
            _ => panic!("unexpected sysinfo command {cmd}"),
        }
    }
}

#[macro_export]
macro_rules! entry {
    ($main:ident) => {
        pub fn run() -> String {
            $main();
            $crate::OUTPUT.take()
        }
    };
}

#[macro_export]
macro_rules! println {
    ($($arg:tt)*) => { $crate::fs::write(1, format!("{}\n", format_args!($($arg)*)).as_bytes()) };
}

#[test]
fn uname_and_std_use_the_return_value() {
    for cpus in [1, 4, 16, 33, 64] {
        CPUS.set(cpus);
        assert_eq!(
            uname::run(),
            format!(".anyOS {} x86_64 {cpus} CPU(s)\n", env!("ANYOS_VERSION"))
        );
        assert_eq!(
            thread::available_parallelism().unwrap().get(),
            cpus as usize
        );
    }
}

#[test]
fn neofetch_uses_the_return_value() {
    for cpus in [1, 4, 16, 33, 64] {
        CPUS.set(cpus);
        assert!(neofetch::run().contains(&format!("{cpus} x x86_64 (79 threads)")));
    }
}

#[test]
fn sysinfo_shows_cpus_and_limits_threads_to_the_buffer() {
    for cpus in [1, 4, 16, 33, 64] {
        CPUS.set(cpus);
        let info = sysinfo::run();
        assert!(info.contains(&format!("{:<11}: {cpus}\n", "CPUs")));
        assert!(info.contains("Threads (79)"));
        assert!(info.contains("... (+15)"));
    }
}

#[test]
fn frequency_includes_the_last_logical_cpu() {
    for cpus in [1, 16, 33, 64] {
        CPUS.set(cpus);
        let sample = sys::cpu_frequency_info().unwrap();
        assert_eq!(sample.num_cpus, cpus);
        assert_eq!(sample.per_core_mhz[cpus as usize - 1], 2400 + cpus - 1);
        assert!(sample.per_core_mhz[cpus as usize..].iter().all(|mhz| *mhz == 0));
    }
}

#[test]
fn invalid_counts_never_create_huge_worker_pools() {
    for cpus in [0, u32::MAX] {
        CPUS.set(cpus);
        assert_eq!(thread::available_parallelism().unwrap().get(), 1);
    }
}

#[test]
fn installer_checks_the_complete_hardware_record() {
    for (mode, len, uefi) in [
        (0, 96, false),
        (1, 96, true),
        (257, 96, false),
        (1, 76, false),
        (1, u32::MAX, false),
    ] {
        HARDWARE.set((mode, len));
        assert_eq!(installer::is_uefi_boot(), uefi);
    }
}

// Dependencies of the CLI, installer helpers and std::thread, unused except for output/args.
mod fs {
    pub fn prepare_path(_: &str, _: &mut [u8]) {
        unreachable!()
    }
    pub fn write(_: u32, bytes: &[u8]) {
        super::OUTPUT.with_borrow_mut(|out| out.push_str(std::str::from_utf8(bytes).unwrap()));
    }
}
mod i18n {
    pub fn init() {}
    pub fn t(s: &str) -> &str {
        s
    }
}
mod env {
    pub fn get(_: &str, _: &mut [u8]) -> u32 {
        0
    }
}
mod net {
    pub fn get_config(_: &mut [u8]) -> u32 {
        u32::MAX
    }
}
mod ui {
    pub mod window {
        pub fn list_resolutions() -> Vec<(u32, u32)> {
            vec![]
        }
        pub fn gpu_name() -> String {
            String::new()
        }
    }
}
mod io {
    pub type Result<T> = std::result::Result<T, Error>;
    #[derive(Debug)]
    pub struct Error;
    impl Error {
        pub fn from_anyos(_: ()) -> Self {
            unreachable!()
        }
    }
}
mod process {
    pub fn args(_: &mut [u8]) -> &str {
        "-a"
    }
    pub fn getpid() -> u32 {
        1
    }
    pub fn try_waitpid(_: u32) -> u32 {
        unreachable!()
    }
    pub fn sleep(_: u32) {
        unreachable!()
    }
    pub fn yield_cpu() {
        unreachable!()
    }
    pub const STILL_RUNNING: u32 = u32::MAX;
    pub struct Thread;
    impl Thread {
        pub fn join(self) {
            unreachable!()
        }
        pub fn tid(&self) -> u32 {
            unreachable!()
        }
        pub fn spawn_with_stack(_: fn(), _: usize, _: &str) -> Result<Self, ()> {
            unreachable!()
        }
    }
}
mod state {
    pub struct DiskEntry {
        pub device_id: u8,
        pub disk_id: u8,
        pub partition_index: Option<u8>,
        pub size_sectors: u64,
        pub partition_count: u32,
        pub label: String,
        pub part_type_id: u8,
        pub existing_os: Option<String>,
        pub upgrade_candidate: bool,
    }
}
