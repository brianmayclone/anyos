"""Host regression for ARM64 disk routing with a counted VirtIO boot device."""
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]

with tempfile.TemporaryDirectory() as tmp:
    work = Path(tmp)
    shutil.copyfile(ROOT / "kernel/src/drivers/storage_arm64.rs", work / "storage.rs")
    (work / "storage").mkdir()
    (work / "storage/blockdev.rs").touch()
    (work / "main.rs").write_text("""
extern crate alloc;
mod storage;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self { Self(std::sync::Mutex::new(v)) }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.try_lock().expect("registry held during transport callback")
            }
        }
    }
}
mod drivers {
    pub mod arm {
        pub mod storage {
            use std::sync::atomic::{AtomicUsize, Ordering};
            pub static CALLS: AtomicUsize = AtomicUsize::new(0);
            pub fn read_sectors(_: u32, _: u32, _: &mut [u8]) -> bool {
                CALLS.fetch_add(1, Ordering::Relaxed);
                true
            }
            pub fn write_sectors(_: u32, _: u32, _: &[u8]) -> bool {
                CALLS.fetch_add(1, Ordering::Relaxed);
                true
            }
        }
    }
}
fn main() {
    use storage::*;
    let mut buf = [0; 512];
    assert!(read_sectors(0, 1, &mut buf));
    assert!(write_sectors(0, 1, &buf));
    register_device_io(2, |d, _, _, _| has_io_override(d), |d, _, _, _| has_io_override(d));
    assert!(read_sectors_on_disk(2, 0, 1, &mut buf));
    assert!(write_sectors_direct_on_disk(2, 0, 1, &buf));
    unregister_device_io(2);
    assert!(!read_sectors_on_disk(2, 0, 1, &mut buf));
    assert!(!write_sectors_direct_on_disk(2, 0, 1, &buf));
    assert_eq!(drivers::arm::storage::CALLS.load(std::sync::atomic::Ordering::Relaxed), 2);
}
""")
    subprocess.run(["rustc", "--edition=2021", "-Adead_code", "main.rs"], cwd=work, check=True)
    subprocess.run([work / "main"], cwd=work, check=True)
    print("PASS secondary disk removal leaves the boot device untouched")
