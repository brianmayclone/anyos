//! Device filesystem (/dev) -- maps file operations to kernel device drivers.
//! Provides virtual files like /dev/null, /dev/zero, and /dev/console,
//! and bridges to HAL-registered hardware devices.

use crate::fs::file::{DirEntry, FileType};
use alloc::string::String;
use alloc::vec::Vec;

/// Device filesystem instance holding registered device entries.
pub struct DevFs {
    devices: Vec<DeviceEntry>,
    next_inode: usize,
}

struct DeviceEntry {
    inode: usize,
    name: String,
    backend: DeviceBackend,
}

enum DeviceBackend {
    /// Built-in virtual devices (null, zero, console)
    Callback {
        read_fn: Option<fn(&mut [u8]) -> usize>,
        write_fn: Option<fn(&[u8]) -> usize>,
    },
    /// HAL-registered hardware device — proxies to hal::device_read/write
    Hal { path: String },
    /// FUSE character device — read pulls the next pending request frame,
    /// write delivers a reply. See [`crate::fs::fuse::devfs_read`] /
    /// [`crate::fs::fuse::devfs_write`].
    Fuse,
}

impl DevFs {
    /// Create a new DevFs with the standard devices (null, zero, console).
    pub fn new() -> Self {
        let mut devfs = DevFs {
            devices: Vec::new(),
            next_inode: 0,
        };

        // Register standard virtual devices
        devfs.register_callback("null", Some(dev_null_read), Some(dev_null_write));
        devfs.register_callback("zero", Some(dev_zero_read), Some(dev_null_write));
        devfs.register_callback("console", None, Some(dev_console_write));

        // FUSE character device — backed by the kernel FUSE session
        // registry. Userspace daemons open `/dev/fuse` and
        // read/write opaque request/reply frames through it.
        devfs.devices.push(DeviceEntry {
            inode: devfs.next_inode,
            name: String::from("fuse"),
            backend: DeviceBackend::Fuse,
        });

        devfs.next_inode += 1;
        devfs
    }

    /// Register a virtual device with direct read/write callbacks.
    fn register_callback(
        &mut self,
        name: &str,
        read_fn: Option<fn(&mut [u8]) -> usize>,
        write_fn: Option<fn(&[u8]) -> usize>,
    ) {
        self.devices.push(DeviceEntry {
            inode: self.next_inode,
            name: String::from(name),
            backend: DeviceBackend::Callback { read_fn, write_fn },
        });
        self.next_inode += 1;
    }

    /// Populate from HAL device registry. Each HAL device at "/dev/xyz" gets
    /// registered as "xyz" with a Hal backend. Skips names already registered.
    pub fn populate_from_hal(&mut self) {
        let hal_devices = crate::drivers::hal::list_devices();
        // Open files retain their inode. Removing an earlier sibling must
        // neither renumber them nor redirect an old descriptor to a new tty.
        self.devices.retain(|d| match &d.backend {
            DeviceBackend::Hal { path } => hal_devices.iter().any(|(p, _, _)| p == path),
            _ => true,
        });
        for (path, _name, _dtype) in hal_devices {
            // HAL paths are like "/dev/blk0", "/dev/ttyS0" — strip prefix
            let dev_name = if path.starts_with("/dev/") {
                &path[5..]
            } else {
                continue;
            };

            // Skip if already registered (e.g. "console" is both virtual and HAL)
            if self.devices.iter().any(|d| d.name == dev_name) {
                continue;
            }

            self.devices.push(DeviceEntry {
                inode: self.next_inode,
                name: String::from(dev_name),
                backend: DeviceBackend::Hal { path: path.clone() },
            });
            self.next_inode += 1;
        }
    }

    /// Look up a device by name. Returns the stable inode if found.
    pub fn lookup(&self, name: &str) -> Option<usize> {
        self.devices.iter().find(|d| d.name == name).map(|d| d.inode)
    }

    /// List all registered device entries.
    pub fn list(&self) -> Vec<DirEntry> {
        self.devices
            .iter()
            .map(|d| DirEntry {
                atime: 0,
                mtime_nsec: 0,
                mtime: 0,
                dos_attrs: 0,
                name: d.name.clone(),
                file_type: FileType::Device,
                size: 0,
                is_symlink: false,
                uid: 0,
                gid: 0,
                mode: 0xFFF,
            })
            .collect()
    }

    /// Read from a named device into `buf`. Returns `None` if not found or not readable.
    pub fn read(&self, name: &str, buf: &mut [u8]) -> Option<usize> {
        let dev = self.devices.iter().find(|d| d.name == name)?;
        match &dev.backend {
            DeviceBackend::Callback { read_fn, .. } => read_fn.map(|f| f(buf)),
            DeviceBackend::Hal { path } => crate::drivers::hal::device_read(path, 0, buf).ok(),
            DeviceBackend::Fuse => crate::fs::fuse::devfs_read(buf),
        }
    }

    /// Write `buf` to a named device. Returns `None` if not found or not writable.
    pub fn write(&self, name: &str, buf: &[u8]) -> Option<usize> {
        let dev = self.devices.iter().find(|d| d.name == name)?;
        match &dev.backend {
            DeviceBackend::Callback { write_fn, .. } => write_fn.map(|f| f(buf)),
            DeviceBackend::Hal { path } => crate::drivers::hal::device_write(path, 0, buf).ok(),
            DeviceBackend::Fuse => crate::fs::fuse::devfs_write(buf),
        }
    }
}

fn dev_null_read(_buf: &mut [u8]) -> usize {
    0 // EOF
}

fn dev_null_write(buf: &[u8]) -> usize {
    buf.len() // Discard all
}

fn dev_zero_read(buf: &mut [u8]) -> usize {
    for b in buf.iter_mut() {
        *b = 0;
    }
    buf.len()
}

fn dev_console_write(buf: &[u8]) -> usize {
    crate::drivers::serial::write_bytes(buf);
    buf.len()
}
