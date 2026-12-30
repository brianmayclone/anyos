// SPDX-License-Identifier: MIT
//! Run the USB target selector with simulated devices and SCSI replies.
use super::{replace, Attachment, DEVICE, IO_OVERRIDES, SENT, SERIAL};
use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};

#[path = "../../drivers/usb/storage/target.rs"]
mod target;
pub(crate) use target::flush;

struct Target {
    disk_id: u8,
    is_cdrom: bool,
}

struct Registry(Mutex<()>);
static USB_STORAGE_DEVICES: Registry = Registry(Mutex::new(()));
thread_local! {
    static EXPECTED: Cell<u8> = const { Cell::new(12) };
    static RESIDUE: Cell<u32> = const { Cell::new(0) };
    static CDROM: Cell<bool> = const { Cell::new(false) };
}

struct Devices {
    lock: Option<MutexGuard<'static, ()>>,
    list: Vec<Target>,
}

impl Registry {
    fn lock(&'static self) -> Devices {
        // The replacement arrives while the caller is still acquiring the list.
        replace("before target selection");
        let lock = self.0.try_lock().unwrap();
        let mut list = vec![Target {
            disk_id: 13,
            is_cdrom: false,
        }];
        if DEVICE.get().reply.is_some() {
            list.push(Target {
                disk_id: 12,
                is_cdrom: CDROM.get(),
            });
        }
        Devices {
            lock: Some(lock),
            list,
        }
    }
}

impl Devices {
    fn iter_mut(&mut self) -> std::slice::IterMut<'_, Target> {
        self.list.iter_mut()
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        drop(self.lock.take());
        replace("after device reply");
    }
}

fn synchronize(target: &mut Target) -> Result<u32, &'static str> {
    assert_eq!(target.disk_id, EXPECTED.get());
    assert!(USB_STORAGE_DEVICES.0.try_lock().is_err());
    assert!(IO_OVERRIDES.try_lock().is_ok());
    SENT.set(SENT.get() + 1);
    if DEVICE.get().reply.unwrap() {
        Ok(RESIDUE.get())
    } else {
        Err("command failed")
    }
}

#[test]
fn missing_target_optical_media_and_stale_request_are_distinct() {
    let _guard = SERIAL.lock().unwrap();
    let old = Attachment::capture(12);
    assert_eq!(flush(old), None);
    DEVICE.set(super::Device {
        reply: Some(false),
        ..DEVICE.get()
    });
    CDROM.set(true);
    assert_eq!(flush(old), Some(true));
    super::SWITCH.set("before target selection");
    assert_eq!(flush(old), Some(false));
    assert_eq!(SENT.get(), 0);
}

#[test]
fn either_live_disk_can_be_selected() {
    let _guard = SERIAL.lock().unwrap();
    DEVICE.set(super::Device {
        reply: Some(true),
        ..DEVICE.get()
    });
    for disk in [12, 13, 12] {
        EXPECTED.set(disk);
        assert_eq!(flush(Attachment::capture(disk)), Some(true));
    }
    assert_eq!(SENT.get(), 3);
}

#[test]
fn no_data_flush_rejects_nonzero_residue() {
    let _guard = SERIAL.lock().unwrap();
    DEVICE.set(super::Device {
        reply: Some(true),
        ..DEVICE.get()
    });
    let pending = super::written_pass(12);
    for residue in [1, u32::MAX] {
        RESIDUE.set(residue);
        assert!(!super::flush(), "accepted residue {residue}");
        assert!(!super::cache_order::durable(12, pending));
        assert_eq!(super::CONFIRMATIONS.get(), 0);
    }
    RESIDUE.set(0);
    assert!(super::flush());
    assert!(super::cache_order::durable(12, pending));
    assert_eq!(SENT.get(), 3);
}
