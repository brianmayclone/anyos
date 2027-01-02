//! ANYOS_VERSION=test rustc --edition=2021 --test tests/sysinfo.rs -o /tmp/sysinfo-test && /tmp/sysinfo-test
//! Run the actual CLI entry points and library queries with a simulated SYS_SYSINFO ABI.
#![allow(dead_code, unused_attributes, static_mut_refs)]

extern crate alloc;
extern crate self as anyos_std;
use std::cell::{Cell, RefCell};
use std::{format, string::String, vec, vec::Vec};

#[path = "../libs/stdlib/src/raw.rs"]
mod abi;
#[path = "../apps/installer/src/helpers.rs"]
mod installer;
#[path = "../apps/installer/src/target.rs"]
mod target;
#[path = "../bin/neofetch/src/main.rs"]
mod neofetch;
#[path = "../libs/stdlib/src/pci_roles.rs"]
mod pci_roles;
#[path = "../libs/stdlib/src/sys.rs"]
mod sys;
#[path = "../bin/sysinfo/src/main.rs"]
mod sysinfo;
#[path = "../libs/libstd/src/thread.rs"]
mod thread;
#[path = "../bin/uname/src/main.rs"]
mod uname;
#[path = "../libs/stdlib/src/wakeups.rs"]
mod wakeups;

thread_local! {
    static ARGS: Cell<&'static str> = const { Cell::new("-a") };
    static POWER: Cell<([u32; 10], u32)> = const { Cell::new(([0; 10], 0)) };
    static FAN_ERROR: Cell<bool> = const { Cell::new(false) };
    static SENSORS: Cell<(&'static [(u8, u8, i32)], &'static [u32])> = const { Cell::new((&[], &[])) };
    static OUTPUT: RefCell<String> = RefCell::default();
    static CPUS: Cell<u32> = const { Cell::new(4) };
    static HARDWARE: Cell<(u32, u32)> = const { Cell::new((0, 96)) };
    static MOUNTS: Cell<Option<&'static [u8]>> = const { Cell::new(None) };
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

    pub fn syscall2(n: u32, ptr: u64, size: u64) -> u32 {
        if n == SYS_THERMAL_READ {
            let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, size as usize * 8) };
            let sensors = super::SENSORS.get().0;
            for (row, (kind, id, value)) in buf.chunks_exact_mut(8).zip(sensors) {
                row[..2].copy_from_slice(&[*kind, *id]);
                row[4..].copy_from_slice(&value.to_le_bytes());
            }
            return sensors.len() as u32;
        }
        assert_eq!(n, SYS_DISK_LIST);
        assert_eq!(size, 256 * 64);
        let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, size as usize) };
        // A blank disk and two sibling partitions of a different disk.
        for (row, id) in buf.chunks_exact_mut(64).zip([[0, 0, 255], [6, 3, 0], [7, 3, 1]]) {
            row[..3].copy_from_slice(&id);
            row[16..24].copy_from_slice(&8_388_608u64.to_le_bytes());
        }
        3
    }

    pub fn syscall5(n: u32, device: u64, lba: u64, count: u64, ptr: u64, size: u64) -> u32 {
        assert_eq!(n, SYS_DISK_READ);
        assert_eq!((device, lba, count, size), (0, 0, 1, 512));
        unsafe { (ptr as *mut u8).write_bytes(0, 512) };
        1
    }

    pub fn syscall3(n: u32, cmd: u64, ptr: u64, size: u64) -> u32 {
        assert_eq!(n, SYS_SYSINFO);
        match cmd {
            0 => 0,
            1 => 200,               // More than fit in the first buffer of sys::threads.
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
            16 => {
                if super::FAN_ERROR.get() {
                    return u32::MAX;
                }
                let fans = super::SENSORS.get().1;
                let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, size as usize) };
                assert!(fans.len() * 4 <= buf.len());
                for (row, rpm) in buf.chunks_exact_mut(4).zip(fans) {
                    row.copy_from_slice(&rpm.to_le_bytes());
                }
                fans.len() as u32
            }
            25 => {
                assert_eq!(size, 40);
                let (words, len) = super::POWER.get();
                let buf = unsafe { std::slice::from_raw_parts_mut(ptr as *mut u8, 40) };
                for (bytes, word) in buf.chunks_exact_mut(4).zip(words) {
                    bytes.copy_from_slice(&word.to_le_bytes());
                }
                len
            }
            27 => u32::MAX, // Without the device capability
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
        assert!(neofetch::run().contains(&format!("{cpus} x x86_64 (200 threads)")));
    }
}

#[test]
fn sysinfo_shows_cpus_and_all_threads() {
    for cpus in [1, 4, 16, 33, 64] {
        CPUS.set(cpus);
        let info = sysinfo::run();
        assert!(info.contains(&format!("{:<11}: {cpus}\n", "CPUs")));
        assert!(info.contains("Threads (200)"));
        assert_eq!(info.matches("Ready").count(), 200);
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

#[test]
fn installer_excludes_mounted_disks_and_rejects_incomplete_mount_lists() {
    // A pseudo-mount with dev_id=0 does not make the first disk busy.
    // A single real mount excludes both partitions of its parent disk.
    MOUNTS.set(Some(b"/dev\tdevfs\t0\n/\texfat\t6\n"));
    let targets = installer::detect_disks();
    assert_eq!(targets.len(), 1);
    assert_eq!(targets[0].device_id, 0);
    assert_eq!(target::default_target(&targets, false), Some(0));
    for incomplete in [None, Some(&[b'x'; 4096][..]), Some(&[0xff][..])] {
        MOUNTS.set(incomplete);
        assert!(installer::detect_disks().is_empty());
    }
}

// Dependencies of the CLI, installer helpers and std::thread.
/// The library re-exports its keyboard helpers. No program here reads keys.
mod keys {}
/// The simulated system runs in UTC.
mod timezone {
    pub fn local_time(buf: &mut [u8; 8]) -> u32 {
        crate::sys::time(buf)
    }
}
mod fs {
    pub const PATH_MAX: usize = 1023;
    pub fn list_mounts(buf: &mut [u8]) -> u32 {
        let Some(mounts) = super::MOUNTS.get() else {
            return u32::MAX;
        };
        let n = mounts.len().min(buf.len() - 1);
        buf[..n].copy_from_slice(&mounts[..n]);
        buf[n] = 0;
        n as u32
    }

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
    pub const ARGS_MAX: usize = 4096;
    pub fn args(_: &mut [u8]) -> &str {
        super::ARGS.get()
    }
    pub fn exit(code: u32) -> ! {
        std::panic::panic_any(code)
    }
    pub fn getpid() -> u32 {
        1
    }
    pub fn try_waitpid(_: u32) -> u32 {
        unreachable!()
    }
    pub fn sleep(_: u32) {}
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

#[test]
fn power_distinguishes_requests_measurements_and_unavailable_inputs() {
    ARGS.set("--power");
    POWER.set(([1, 5, 0, 2, 87, 906, 1, 2, 2085, 6], 40));
    let out = sysinfo::run();
    for field in ["AMD CPPC", "source=battery", "requested profile=saver", "load=87%",
                  "temperature=90.6 C", "thermal limit=true", "interval=2085 MHz"] {
        assert!(out.contains(field), "{field}: {out}");
    }
    for (word, text) in [(0, "lowest clock"), (1, "clock without turbo"), (2, "highest clock")] {
        POWER.set(([1, 2, word, 2, 0, 450, 0, 1, 1200, 0], 40));
        assert!(sysinfo::run().contains(&format!("User profile=balanced requested speed={text}\n")));
    }
    for (word, text) in [(0, "low"), (1, "normal"), (2, "high")] {
        POWER.set(([1, 3, word, 2, 0, 450, 0, 1, 1200, 0], 40));
        assert!(sysinfo::run().contains(&format!("User profile=balanced requested policy={text}\n")));
    }
    POWER.set(([1, 4, u32::MAX, 0, u32::MAX, i32::MIN as u32, 0, 0, 0, 8], 40));
    let out = sysinfo::run();
    assert!(out.contains("requested profile=none"));
    assert_eq!(out.matches("unavailable").count(), 3);
    for size in [0, 39, 41, u32::MAX] {
        POWER.set(([0; 10], size));
        let error = std::panic::catch_unwind(sysinfo::run).unwrap_err();
        assert_eq!(error.downcast_ref::<u32>(), Some(&1));
        assert!(OUTPUT.take().contains("CPU power information unavailable"));
    }
    ARGS.set("-a");
}

#[test]
fn sensors_name_what_was_measured_and_what_is_missing() {
    ARGS.set("--sensors");
    assert_eq!(sysinfo::run(), "No temperature sensor found\nNo fan reported by the firmware\n");
    SENSORS.set((&[(1, 0, 453), (4, 0, 610), (6, 2, -5), (2, 0x48, 300), (7, 1, 278), (8, 0, 520)], &[2400, u32::MAX]));
    assert_eq!(
        sysinfo::run(),
        "Processor: 45.3 C\nChipset: 61.0 C\nNVMe disk 2: -0.5 C\nBoard sensor 72: 30.0 C\nFirmware sensor 2: 27.8 C\nGraphics card 1: 52.0 C\n\
         Fan 1: 2400 rpm\nFan 2: speed unavailable\n"
    );
    ARGS.set("-a");
}

#[test]
fn sensors_distinguish_failed_fan_query_from_empty_inventory() {
    ARGS.set("--sensors");
    SENSORS.set((&[(1, 0, 453)], &[0, u32::MAX]));
    FAN_ERROR.set(true);
    assert_eq!(sysinfo::run(), "Processor: 45.3 C\nFan information unavailable\n");
    FAN_ERROR.set(false);
    assert_eq!(sysinfo::run(), "Processor: 45.3 C\nFan 1: 0 rpm\nFan 2: speed unavailable\n");
    SENSORS.set((&[], &[]));
    assert_eq!(sysinfo::run(), "No temperature sensor found\nNo fan reported by the firmware\n");
    ARGS.set("-a");
}
