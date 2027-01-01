//! Exercise the real DevFS registry with a changeable, in-memory HAL.
#![allow(dead_code)]
extern crate alloc;
#[path = "../../kernel/src/fs/devfs.rs"]
mod devfs;

mod drivers {
    pub mod serial {
        pub fn write_bytes(_: &[u8]) {}
    }
    pub mod hal {
        use std::sync::Mutex;
        pub static PATHS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
        pub fn list_devices() -> Vec<(String, String, ())> {
            PATHS
                .lock()
                .unwrap()
                .iter()
                .map(|p| (p.to_string(), String::new(), ()))
                .collect()
        }
        pub fn device_read(path: &str, _: usize, buf: &mut [u8]) -> Result<usize, ()> {
            assert!(PATHS.lock().unwrap().contains(&path));
            buf[0] = *path.as_bytes().last().unwrap();
            Ok(1)
        }
        pub fn device_write(_: &str, _: usize, _: &[u8]) -> Result<usize, ()> {
            unreachable!()
        }
    }
}
mod fs {
    pub mod file {
        pub enum FileType {
            Device,
        }
        pub struct DirEntry {
            pub name: String,
            pub file_type: FileType,
            pub dos_attrs: u8,
            pub size: u64,
            pub is_symlink: bool,
            pub uid: u16,
            pub gid: u16,
            pub mode: u16,
            pub mtime: u32,
            pub mtime_nsec: u32,
            pub atime: u32,
        }
    }
    pub mod fuse {
        pub fn devfs_read(_: &mut [u8]) -> Option<usize> {
            None
        }
        pub fn devfs_write(_: &[u8]) -> Option<usize> {
            None
        }
    }
}

#[test]
fn detached_tty_disappears_without_renumbering_its_sibling() {
    use drivers::hal::PATHS;
    let mut fs = devfs::DevFs::new();
    let console = fs.lookup("console").unwrap();
    *PATHS.lock().unwrap() = vec!["/dev/console", "/dev/ttyUSB0", "/dev/ttyUSB1"];
    fs.populate_from_hal();
    let first = fs.lookup("ttyUSB0").unwrap();
    let second = fs.lookup("ttyUSB1").unwrap();
    *PATHS.lock().unwrap() = vec!["/dev/ttyUSB1", "/dev/ttyUSB2"];
    fs.populate_from_hal();
    fs.populate_from_hal();
    assert_eq!(fs.lookup("ttyUSB0"), None);
    assert_eq!(fs.lookup("ttyUSB1"), Some(second));
    assert_ne!(fs.lookup("ttyUSB2").unwrap(), first);
    assert_eq!(fs.lookup("console"), Some(console));
    let names = fs
        .list()
        .into_iter()
        .map(|entry| entry.name)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        ["null", "zero", "console", "fuse", "ttyUSB1", "ttyUSB2"]
    );
    let mut data = [0];
    assert_eq!(fs.read("ttyUSB0", &mut data), None);
    assert_eq!(fs.read("ttyUSB1", &mut data), Some(1));
    assert_eq!(data, [b'1']);
}
