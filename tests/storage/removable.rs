// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/storage/removable.rs
use std::cell::Cell;
use std::sync::Mutex;

#[path = "../../kernel/src/drivers/storage/attachment.rs"]
mod attachment;
use attachment::Attachment;

static IO_OVERRIDES: Mutex<()> = Mutex::new(());
static SERIAL: Mutex<()> = Mutex::new(());

// Use the kernel's per-disk pass counters with the cache enabled.
const MAX_DISKS: usize = 32;
fn is_ready() -> bool {
    true
}

#[allow(dead_code)]
#[path = "../../kernel/src/fs/blockcache/order.rs"]
mod cache_order;

fn written_pass(disk: u8) -> u64 {
    let pass = cache_order::begin(disk);
    cache_order::written(disk, pass);
    pass
}

mod fat_attachment;
#[path = "../../kernel/src/drivers/storage/removable.rs"]
mod removable;
mod usb_target;

#[derive(Clone, Copy, PartialEq)]
enum Transport {
    Usb,
    Sd,
    Sata,
}

#[derive(Clone, Copy)]
struct Device {
    transport: Transport,
    handler: bool,
    reply: Option<bool>,
}

thread_local! {
    static DEVICE: Cell<Device> = const { Cell::new(Device {
        transport: Transport::Usb, handler: true, reply: None,
    }) };
    static SWITCH: Cell<&'static str> = const { Cell::new("") };
    static SENT: Cell<u32> = const { Cell::new(0) };
    static CONFIRMATIONS: Cell<u32> = const { Cell::new(0) };
    static ANSWERS: Cell<u32> = const { Cell::new(0) };
}

fn answered(ok: bool) -> bool {
    ANSWERS.set(ANSWERS.get() + ok as u32);
    ok
}

fn replace(at: &str) {
    if SWITCH.get() == at {
        let _guard = IO_OVERRIDES
            .try_lock()
            .expect("registry held during device access");
        attachment::changed(12); // unregister
        attachment::changed(12); // register a replacement under the same number
        SWITCH.set("");
    }
}

mod fs {
    pub mod blockcache {
        pub(crate) use crate::fat_attachment::writeback_flush_checked;
        pub mod order {
            pub fn before_flush(disk: u8) -> u64 {
                crate::replace("before dispatch");
                crate::cache_order::before_flush(disk)
            }
            pub fn after_flush(disk: u8, written: u64) {
                assert!(crate::IO_OVERRIDES.try_lock().is_err());
                crate::cache_order::after_flush(disk, written);
                crate::CONFIRMATIONS.set(crate::CONFIRMATIONS.get() + 1);
            }
        }
    }
}

fn flush_disk_now(expected: Attachment) -> bool {
    assert!(IO_OVERRIDES.try_lock().is_ok());
    let done = removable::flush(expected);
    if SWITCH.get() == "new pass after backend" {
        SWITCH.set("");
        written_pass(expected.disk);
    }
    replace("after backend");
    done
}

fn flush() -> bool {
    Attachment::capture(12).flush()
}

fn has_io_override(_: u8) -> bool {
    DEVICE.get().handler
}

mod blockdev {
    pub(super) use super::Transport;
    pub(super) fn find_device(_: u8, partition: Option<u8>) -> Option<super::Device> {
        assert_eq!(partition, None);
        Some(super::DEVICE.get())
    }
}

mod ahci {
    pub mod hotplug {
        pub fn owns(_: u8) -> bool {
            crate::DEVICE.get().transport == crate::Transport::Sata
        }
    }
    pub fn flush_disk(_: u8) -> bool {
        crate::DEVICE.get().reply.unwrap()
    }
}

mod drivers {
    pub mod storage {
        pub(crate) use crate::{answered, Attachment};
        pub(crate) fn flush_disk_checked(disk: u8) -> bool {
            Attachment::capture(disk).flush()
        }
        pub mod blockdev {
            pub(crate) use crate::fat_attachment::get_device;
        }
        pub(crate) use crate::fat_attachment::{read_sectors_on_disk, write_sectors_on_disk};
    }

    pub mod usb {
        pub(crate) use crate::usb_target as storage;
    }
}

#[test]
fn disconnected_usb_target_precedes_handler_removal() {
    let _guard = SERIAL.lock().unwrap();
    assert!(!flush(), "orphan USB handler confirmed a flush");
    DEVICE.set(Device {
        handler: false,
        ..DEVICE.get()
    });
    assert!(!flush());
}

#[test]
fn reuse_cannot_confirm_the_previous_flush() {
    let _guard = SERIAL.lock().unwrap();
    DEVICE.set(Device {
        reply: Some(true),
        ..DEVICE.get()
    });
    for (phase, sent) in [
        ("after writeback", 0),
        ("before dispatch", 0),
        ("before target selection", 0),
        ("after device reply", 1),
        ("after backend", 1),
    ] {
        SENT.set(0);
        CONFIRMATIONS.set(0);
        let mounted = Attachment::capture(12);
        let pending = written_pass(12);
        SWITCH.set(phase);
        replace("after writeback");
        assert!(!mounted.flush(), "{phase}");
        assert_eq!((SENT.get(), CONFIRMATIONS.get()), (sent, 0), "{phase}");
        assert!(!cache_order::durable(12, pending), "{phase}");
        let fresh = written_pass(12);
        assert!(flush(), "new registration must work");
        assert!(cache_order::durable(12, fresh));
        assert_eq!((SENT.get(), CONFIRMATIONS.get()), (sent + 1, 1));
    }
}

#[test]
fn usb_and_sata_propagate_device_status() {
    let _guard = SERIAL.lock().unwrap();
    for transport in [Transport::Usb, Transport::Sata] {
        for ok in [false, true] {
            DEVICE.set(Device {
                transport,
                reply: Some(ok),
                ..DEVICE.get()
            });
            ANSWERS.set(0);
            assert_eq!(flush(), ok);
            assert_eq!(ANSWERS.get(), ok as u32);
        }
    }
}

#[test]
fn sd_still_requires_a_registered_handler() {
    let _guard = SERIAL.lock().unwrap();
    for handler in [true, false] {
        DEVICE.set(Device {
            transport: Transport::Sd,
            handler,
            ..DEVICE.get()
        });
        ANSWERS.set(0);
        assert_eq!(flush(), handler);
        assert_eq!(ANSWERS.get(), 0, "no command was sent");
    }
}

#[test]
fn flush_only_confirms_the_selected_disk_and_passes_written_at_dispatch() {
    let _guard = SERIAL.lock().unwrap();
    DEVICE.set(Device {
        reply: Some(true),
        ..DEVICE.get()
    });
    let other = written_pass(13);
    let first = written_pass(12);
    let later = cache_order::next(12);
    SWITCH.set("new pass after backend");
    assert!(flush());
    assert_eq!(cache_order::next(12), later + 1);
    assert!(cache_order::durable(12, first));
    assert!(!cache_order::durable(12, later));
    assert!(!cache_order::durable(13, other));
    assert!(flush());
    assert!(cache_order::durable(12, later));
    assert!(!cache_order::durable(13, other));
}
