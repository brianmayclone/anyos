//! Exercise the real FAT16 ESP probe, writes and one-sector promotions.
//! rustc --edition 2021 --test tests/storage/update_esp.rs -o /tmp/update-esp
//! The optional image test copies only the ESP into RAM, never writes the image.
#![allow(dead_code, unused_imports, unused_variables, private_interfaces)]
extern crate alloc;
extern crate self as fs;

#[path = "../../kernel/src/fs/fat/mod.rs"]
pub mod fat;
#[path = "../../kernel/src/fs/file.rs"]
pub mod file;
#[path = "../../kernel/src/fs/path.rs"]
pub mod path;
#[path = "../../kernel/src/fs/timestamps.rs"]
pub mod timestamps;
#[path = "../../kernel/src/fs/vfs/types.rs"]
mod types;
pub mod vfs {
    pub use crate::types::*;
    pub mod tmpfs {
        pub struct Handle;
    }
    pub mod shm {
        pub struct Anonymous;
    }
    pub mod ofd {
        pub struct Lock;
    }
    pub mod links {
        pub struct LinkName;
    }
}

#[macro_export]
macro_rules! serial_println {
    ($($t:tt)*) => {};
}
#[macro_export]
macro_rules! serial_verbose_println {
    ($($t:tt)*) => {};
}

mod sync {
    pub mod mutex {
        pub struct Mutex<T>(std::sync::Mutex<T>);
        pub use std::sync::MutexGuard;
        impl<T> Mutex<T> {
            pub fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod task {
    pub mod scheduler {
        pub fn current_thread_uid() -> u32 {
            crate::UID.get()
        }
        pub fn current_thread_is_root() -> bool {
            crate::UID.get() == 0
        }
    }
}
mod drivers {
    pub mod rtc {
        pub struct Time {
            pub year: u16,
            pub month: u8,
            pub day: u8,
            pub hours: u8,
            pub minutes: u8,
            pub seconds: u8,
        }
        pub fn recent_time() -> Time {
            unreachable!()
        }
    }
    pub mod storage {
        use crate::*;
        pub mod blockdev {
            pub struct Device {
                pub disk_id: u8,
                pub start_lba: u64,
                pub size_sectors: u64,
            }
            pub fn get_device(id: u8) -> Option<Device> {
                (id == 7 && crate::PRESENT.get()).then(|| Device {
                    disk_id: 1,
                    start_lba: 2048,
                    size_sectors: crate::DISK.with_borrow(|d| d.len() as u64 / 512),
                })
            }
        }
        pub fn read_sectors_on_disk(disk: u8, lba: u32, count: u32, buf: &mut [u8]) -> bool {
            assert_eq!(disk, 1);
            let start = (lba - 2048) as usize * 512;
            let n = count as usize * 512;
            DISK.with_borrow(|d| buf[..n].copy_from_slice(&d[start..start + n]));
            true
        }
        pub fn write_sectors_on_disk(_: u8, _: u32, _: u32, _: &[u8]) -> bool {
            panic!("unguarded FAT write")
        }
        pub fn write_esp_sectors(esp: &Esp, lba: u32, data: &[u8]) -> bool {
            if !esp.permits(lba, data.len() as u32 / 512) {
                return false;
            }
            WRITES.set(WRITES.get() + 1);
            let start = (lba - 2048) as usize * 512;
            DISK.with_borrow_mut(|d| d[start..start + data.len()].copy_from_slice(data));
            true
        }
        pub fn flush_disk_checked(_: u8) -> bool {
            true
        }
    }
}
use fat::esp::Esp;
use file::FileFlags;
use std::cell::{Cell, RefCell};
thread_local! {
    static DISK: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static PRESENT: Cell<bool> = const {Cell::new(true)};
    static UID: Cell<u32> = const {Cell::new(0)};
    static WRITES: Cell<u32> = const {Cell::new(0)};
}

fn load() -> Result<Esp, vfs::FsError> {
    Esp::probe(1, 2048, DISK.with_borrow(|d| d.len() as u32 / 512))
}
fn contents(esp: &Esp, path: &str) -> Vec<u8> {
    let (inode, _, size) = esp.reader().lookup(path).unwrap();
    esp.reader().read_file_all(inode, size).unwrap()
}

fn fixture() {
    let mut d = vec![0u8; 31 * 1024 * 1024];
    d[3..11].copy_from_slice(b"ANYOS   ");
    d[11..19].copy_from_slice(&[0, 2, 1, 1, 0, 2, 0, 2]);
    d[22..24].copy_from_slice(&256u16.to_le_bytes());
    d[28..32].copy_from_slice(&2048u32.to_le_bytes());
    d[32..36].copy_from_slice(&63488u32.to_le_bytes());
    d[43..62].copy_from_slice(b"ANYOS      FAT16   ");
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    for fat in [1, 257] {
        d[fat * 512..fat * 512 + 14].fill(0xff);
    }
    fn entry(dir: &mut [u8], name: &[u8; 11], cluster: u8, kind: u8) {
        dir[..11].copy_from_slice(name);
        dir[11] = kind;
        dir[26] = cluster;
        if kind == 32 {
            dir[28] = 3;
        }
    }
    entry(&mut d[513 * 512..], b"EFI        ", 2, 16);
    entry(&mut d[513 * 512 + 32..], b"SYSTEM     ", 4, 16);
    entry(&mut d[545 * 512..], b"BOOT       ", 3, 16);
    entry(&mut d[546 * 512..], b"BOOTX64 EFI", 5, 32);
    entry(&mut d[547 * 512..], b"KERNEL  BIN", 6, 32);
    DISK.replace(d);
}
const EFI: (&str, &str, &str) = (
    "/EFI/BOOT/BOOTX64.EFI",
    "/EFI/BOOT/bootx64.new",
    "/EFI/BOOT/bootx64.bak",
);
const KERNEL: (&str, &str, &str) = (
    "/System/kernel.bin",
    "/System/kernel.new",
    "/System/kernel.bak",
);
const WRITE: FileFlags = FileFlags {
    create: true,
    truncate: true,
    ..FileFlags::READ_WRITE
};

fn exercise() {
    let mut online = load().unwrap();
    assert!(online.open(EFI.1, WRITE).is_err());
    let mut esp = online.for_upgrade(7).unwrap();
    for (active, new, bak) in [EFI, KERNEL] {
        let old = contents(&esp, active);
        let free = esp.stats().free_bytes;
        assert!(esp.open(active, WRITE).is_err());
        assert!(esp.delete(active).is_err());
        assert!(esp.rename(active, bak).is_err());
        esp.open(new, WRITE).unwrap();
        assert!(esp.rename(new, active).is_err());
        let index = esp.append(new, 0, 0, &[1; 317]).unwrap();
        esp.append(new, index, 317, &[2; 981]).unwrap();
        let data = [&[1; 317][..], &[2; 981][..]].concat();
        assert_eq!(contents(&esp, new), data);
        assert!(esp
            .rename(new, if active == EFI.0 { KERNEL.0 } else { EFI.0 })
            .is_err());
        WRITES.set(0);
        esp.rename(new, active).unwrap();
        assert_eq!(WRITES.get(), 1);
        esp = load().unwrap().for_upgrade(7).unwrap();
        assert_eq!(contents(&esp, active), data);
        assert_eq!(contents(&esp, bak), old);
        WRITES.set(0);
        esp.rename(bak, active).unwrap();
        assert_eq!(WRITES.get(), 1);
        assert_eq!(contents(&esp, active), old);
        esp.delete(bak).unwrap();
        assert_eq!(esp.stats().free_bytes, free);
    }
}

#[test]
fn offline_pair_promotes_and_recovers() {
    fixture();
    exercise();
}
#[test]
fn denies_non_root_and_removed_media() {
    fixture();
    let mut esp = load().unwrap().for_upgrade(7).unwrap();
    UID.set(42);
    assert!(esp.open(EFI.1, WRITE).is_err());
    UID.set(0);
    PRESENT.set(false);
    assert!(esp.open(KERNEL.1, WRITE).is_err());
    assert_eq!(WRITES.get(), 0);
}
#[test]
fn rejects_shared_or_inconsistent_boot_media() {
    fixture();
    DISK.with_borrow_mut(|d| d[257 * 512] ^= 1);
    assert!(load().unwrap().for_upgrade(7).is_err());
    fixture();
    DISK.with_borrow_mut(|d| d[545 * 512 + 32..545 * 512 + 43].copy_from_slice(b"MICROSOF   "));
    assert!(load().is_err());
}
#[test]
#[ignore = "set ANYOS_ESP_TEST_IMAGE to a 32 MiB ESP mkimage raw disk"]
fn real_image_in_memory() {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(std::env::var("ANYOS_ESP_TEST_IMAGE").unwrap()).unwrap();
    f.seek(SeekFrom::Start(2048 * 512)).unwrap();
    let mut d = vec![0; 32 * 1024 * 1024];
    f.read_exact(&mut d).unwrap();
    DISK.replace(d);
    exercise();
}

#[test]
fn online_kernel_update_keeps_existing_two_rename_protocol() {
    fixture();
    let mut online = load().unwrap();
    let old = contents(&online, KERNEL.0);
    online.open(KERNEL.1, WRITE).unwrap();
    online.append(KERNEL.1, 0, 0, b"next").unwrap();
    assert!(online.rename(KERNEL.1, KERNEL.0).is_err());
    online.rename(KERNEL.0, KERNEL.2).unwrap();
    let mut resumed = load().unwrap();
    resumed.rename(KERNEL.1, KERNEL.0).unwrap();
    assert_eq!(contents(&resumed, KERNEL.0), b"next");
    assert_eq!(contents(&resumed, KERNEL.2), old);
    assert!(resumed.open(EFI.1, WRITE).is_err());
}

#[test]
fn failed_promotion_keeps_the_old_boot_entry_and_revokes_writes() {
    fixture();
    let mut esp = load().unwrap().for_upgrade(7).unwrap();
    let old = contents(&esp, EFI.0);
    esp.open(EFI.1, WRITE).unwrap();
    esp.append(EFI.1, 0, 0, b"next").unwrap();
    PRESENT.set(false);
    assert!(esp.rename(EFI.1, EFI.0).is_err());
    PRESENT.set(true);
    assert!(esp.rename(EFI.1, EFI.0).is_err());
    let recovered = load().unwrap();
    assert_eq!(contents(&recovered, EFI.0), old);
    assert_eq!(contents(&recovered, EFI.1), b"next");
    assert!(recovered.reader().lookup(EFI.2).is_err());
}

#[test]
fn cross_linked_bootloader_backup_cannot_be_deleted() {
    fixture();
    DISK.with_borrow_mut(|d| {
        let start = 546 * 512;
        d.copy_within(start..start + 32, start + 32);
        d[start + 40..start + 43].copy_from_slice(b"BAK");
    });
    assert!(load().is_err());
    assert_eq!(WRITES.get(), 0);
}
