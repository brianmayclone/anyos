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
    let fs = esp.reader(path).unwrap();
    let (inode, _, size) = fs.lookup(path).unwrap();
    fs.read_file_all(inode, size).unwrap()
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
    let mut esp = load().unwrap().for_upgrade(7).unwrap();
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
}

/// One slot of a directory: where, name, attributes, first cluster, size
fn slot(at: usize, name: &[u8; 11], kind: u8, cluster: u16, size: u32) {
    DISK.with_borrow_mut(|d| {
        d[at..at + 11].copy_from_slice(name);
        d[at + 11] = kind;
        d[at + 26..at + 28].copy_from_slice(&cluster.to_le_bytes());
        d[at + 28..at + 32].copy_from_slice(&size.to_le_bytes());
    });
}
fn link(cluster: usize, next: u16) {
    DISK.with_borrow_mut(|d| {
        for fat in [1, 257] {
            d[fat * 512 + cluster * 2..][..2].copy_from_slice(&next.to_le_bytes());
        }
    });
}
const ROOT: usize = 513 * 512;
const EFI_DIR: usize = 545 * 512;
const BOOT_DIR: usize = 546 * 512;
const SYSTEM_DIR: usize = 547 * 512;

/// What Windows and the firmware of a notebook leave on the volume
fn foreign_files() {
    fixture();
    slot(ROOT + 64, b"VENDOR  LOG", 0x20, 40, 1000); // clusters 40 and 41
    link(40, 41);
    link(41, 0xffff);
    slot(ROOT + 96, b"SYSTEM~1   ", 0x16, 42, 0);
    link(42, 0xffff);
    slot(EFI_DIR + 32, b"MICROSOF   ", 0x10, 43, 0);
    link(43, 0xffff);
    slot(BOOT_DIR + 32, b"FBX64   EFI", 0x20, 44, 512);
    link(44, 0xffff);
    DISK.with_borrow_mut(|d| (40..45).for_each(|c| d[(543 + c) * 512..][..512].fill(c as u8)));
}

#[test]
fn foreign_files_stay_untouched_and_out_of_sight() {
    foreign_files();
    let used = load().unwrap().stats().used_bytes;
    // Every sector of the volume but those of the two FATs, our directories
    // and free clusters
    let watched = || DISK.with_borrow(|d| [
        d[..512].to_vec(), d[ROOT..EFI_DIR + 512].to_vec(), d[583 * 512..588 * 512].to_vec(),
        [1, 257].iter().flat_map(|fat| d[fat * 512 + 80..fat * 512 + 90].to_vec()).collect(),
        d[BOOT_DIR + 32..BOOT_DIR + 64].to_vec(),
    ].concat());
    let before = watched();
    exercise();
    assert_eq!(watched(), before);
    let mut esp = load().unwrap().for_upgrade(7).unwrap();
    assert_eq!(esp.stats().used_bytes, used);
    let names = |path: &str| esp.read_dir(path).unwrap().into_iter().map(|e| e.name.to_uppercase()).collect::<Vec<_>>();
    assert_eq!(names("/"), ["EFI", "SYSTEM"]);
    assert_eq!(names("/EFI"), ["BOOT"]);
    assert_eq!(names("/EFI/BOOT/"), ["BOOTX64.EFI"]);
    WRITES.set(0);
    for path in ["/VENDOR.LOG", "/EFI/MICROSOF", "/EFI/BOOT/FBX64.EFI", "/EFI/BOOT/../../VENDOR.LOG", "/System/../VENDOR.LOG"] {
        assert!(esp.open(path, FileFlags::READ_ONLY).is_err() && esp.reader(path).is_err() && esp.read_dir(path).is_err(), "{path}");
        assert!(esp.open(path, WRITE).is_err() && esp.delete(path).is_err() && esp.rename(path, KERNEL.0).is_err(), "{path}");
    }
    assert!(esp.open("/efi/boot/bootx64.efi", FileFlags::READ_ONLY).is_ok());
    assert_eq!(WRITES.get(), 0);
}

#[test]
fn a_directory_that_the_firmware_extended_is_read_to_its_end() {
    foreign_files();
    // The second sector of /EFI/BOOT is cluster 50.
    link(3, 50);
    link(50, 0xffff);
    for i in 2..16 {
        slot(BOOT_DIR + i * 32, format!("VENDOR{i:02}EFI").as_bytes().try_into().unwrap(), 0x20, 0, 0);
    }
    slot(593 * 512, b"GRUBX64 EFI", 0x20, 0, 0);
    let mut online = load().unwrap();
    online.open(KERNEL.1, WRITE).unwrap();
    // No room for a second loader in the sector that one write replaces
    let mut offline = load().unwrap().for_upgrade(7).unwrap();
    WRITES.set(0);
    assert!(matches!(offline.open(EFI.1, WRITE), Err(vfs::FsError::NoSpace)));
    assert_eq!(WRITES.get(), 0);
    // One of ours that is out of reach there, and a loop
    slot(593 * 512, b"BOOTX64 NEW", 0x20, 0, 0);
    assert!(load().is_err());
    foreign_files();
    link(3, 3);
    assert!(load().is_err());
}

#[test]
fn an_unused_slot_does_not_bring_old_entries_back() {
    foreign_files();
    // Behind the end of a directory there may be anything.
    slot(SYSTEM_DIR + 64, b"KERNEL  BAK", 0x20, 40, 1000);
    let mut esp = load().unwrap();
    esp.open(KERNEL.1, WRITE).unwrap();
    let again = load().unwrap();
    assert!(again.reader(KERNEL.2).unwrap().lookup(KERNEL.2).is_err());
}

#[test]
fn ambiguous_or_shared_files_of_ours_are_refused() {
    let cases: [(&str, fn()); 9] = [
        ("second folder", || slot(ROOT + 128, b"SYSTEM     ", 0x10, 60, 0)),
        ("lower case", || slot(ROOT + 128, b"efi        ", 0x20, 0, 0)),
        ("second kernel", || slot(SYSTEM_DIR + 32, b"KERNEL  BIN", 0x20, 0, 0)),
        ("kernel is a folder", || slot(SYSTEM_DIR, b"KERNEL  BIN", 0x10, 6, 0)),
        ("folder is a file", || slot(EFI_DIR, b"BOOT       ", 0x20, 3, 3)),
        ("foreign file starts in the kernel", || slot(ROOT + 128, b"OTHER   BIN", 0x20, 6, 3)),
        ("foreign file runs into the kernel", || link(41, 6)),
        ("foreign folder is our folder", || slot(EFI_DIR + 64, b"OTHER      ", 0x10, 4, 0)),
        ("kernel runs into a foreign file", || link(6, 41)),
    ];
    for (name, damage) in cases {
        foreign_files();
        load().unwrap();
        damage();
        assert!(load().is_err(), "{name}");
    }
}
#[test]
#[ignore = "set ANYOS_ESP_TEST_IMAGE to the raw disk of an image or an installed system"]
fn real_image_in_memory() {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(std::env::var("ANYOS_ESP_TEST_IMAGE").unwrap()).unwrap();
    f.seek(SeekFrom::Start(2048 * 512)).unwrap();
    let mut d = vec![0; 32 * 1024 * 1024];
    f.read_exact(&mut d).unwrap();
    // The boot volume of an installed system is smaller than that of an image.
    d.truncate(u32::from_le_bytes(d[32..36].try_into().unwrap()) as usize * 512);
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
}

#[test]
fn the_running_system_exchanges_its_loader_in_one_step() {
    foreign_files();
    let mut online = load().unwrap();
    let old = contents(&online, EFI.0);
    online.open(EFI.1, WRITE).unwrap();
    online.append(EFI.1, 0, 0, b"next").unwrap();
    // The name that the firmware starts is never free.
    assert!(online.rename(EFI.0, EFI.2).is_err() && online.delete(EFI.0).is_err() && online.open(EFI.0, WRITE).is_err());
    assert!(online.rename(EFI.1, KERNEL.0).is_err() && online.rename(KERNEL.0, EFI.0).is_err());
    UID.set(42);
    assert!(online.rename(EFI.1, EFI.0).is_err() && online.delete(EFI.1).is_err());
    UID.set(0);
    WRITES.set(0);
    online.rename(EFI.1, EFI.0).unwrap();
    assert_eq!(WRITES.get(), 1);
    let again = load().unwrap();
    assert_eq!(contents(&again, EFI.0), b"next");
    assert_eq!(contents(&again, EFI.2), old);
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
    assert!(recovered.reader(EFI.2).unwrap().lookup(EFI.2).is_err());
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

/// Entries of one long name: (number with the mark of the last one, text)
fn long_name(at: usize, parts: &[(u8, &[u8; 13])], short: &[u8; 11]) {
    let sum = short.iter().fold(0u8, |sum, c| sum.rotate_right(1).wrapping_add(*c));
    DISK.with_borrow_mut(|d| {
        for (i, (seq, text)) in parts.iter().enumerate() {
            let e = &mut d[at + i * 32..][..32];
            e.fill(0);
            (e[0], e[11], e[13]) = (*seq, 0x0f, sum);
            for (c, o) in text.iter().zip([1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30]) {
                e[o] = *c;
            }
        }
    });
    slot(at + parts.len() * 32, short, 0x20, 0, 0);
}

#[test]
fn damaged_long_names_fall_back_to_the_short_name() {
    const X: &[u8; 13] = b"xxxxxxxxxxxxx";
    let short = b"SHORT   TXT";
    let at = SYSTEM_DIR + 32;
    let shown = || {
        let esp = load().unwrap();
        let fs = esp.reader("/System").unwrap();
        // Both ways to read a name
        assert!(fs.lookup("/System/short.txt").is_ok());
        let _ = fs.lookup("/System/not-there");
        let dir = fs.lookup("/System").unwrap().0;
        fs.read_dir(dir).unwrap().into_iter().map(|e| e.name).collect::<Vec<_>>()
    };
    let bad: [&[(u8, &[u8; 13])]; 7] = [
        &[(0x7f, X)],                           // 63 parts
        &[(0x55, X)],                           // 21 parts, one more than possible
        &[(0x40, X)],                           // number 0
        &[(0x43, X), (1, X)],                   // one is missing
        &[(0x42, X), (2, X)],                   // twice the same
        &[(0x42, X)],                           // ends too early
        &[(0x42, X), (1, X), (1, X)],           // one too many
    ];
    for parts in bad {
        fixture();
        long_name(at, parts, short);
        let names = shown();
        assert!(names.iter().any(|n| n.eq_ignore_ascii_case("short.txt")), "{names:?}");
        assert!(!names.iter().any(|n| n.contains("xxx")), "{names:?}");
    }
    // 63 parts are announced and the last 20 are there. The root has room for them.
    fixture();
    let mut parts = vec![(0x7f, X)];
    parts.extend((1..21).rev().map(|seq| (seq, X)));
    long_name(ROOT + 64, &parts, short);
    let esp = load().unwrap();
    let fs = esp.reader("/").unwrap();
    assert!(fs.lookup("/short.txt").is_ok());
    assert!(fs.read_dir(0).unwrap().iter().any(|e| e.name.eq_ignore_ascii_case("short.txt")));
    // The longest one that is valid: 20 parts, 255 letters
    fixture();
    let end = b"xxxxxxxx\0\xff\xff\xff\xff";
    let mut parts = vec![(0x54, end)];
    parts.extend((1..20).rev().map(|seq| (seq, X)));
    long_name(ROOT + 64, &parts, short);
    let esp = load().unwrap();
    let names = esp.reader("/").unwrap().read_dir(0).unwrap();
    assert!(names.iter().any(|e| e.name == "x".repeat(255)));
}

#[test]
fn a_folder_in_a_circle_ends() {
    fixture();
    link(4, 4);
    let fs = fat::FatFs::new(1, 2048).unwrap();
    let dir = fs.lookup("/System").unwrap().0;
    assert!(fs.read_dir(dir).is_err());
}
