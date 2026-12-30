// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/storage/removable.rs
use std::cell::Cell;
use std::sync::Mutex;

#[path = "../../kernel/src/drivers/storage/attachment.rs"]
mod attachment;
use attachment::Attachment;

static IO_OVERRIDES: Mutex<()> = Mutex::new(());
static SERIAL: Mutex<()> = Mutex::new(());

#[path = "../../kernel/src/drivers/storage/removable.rs"]
mod removable;
mod fat_attachment;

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
    static DURABLE: Cell<u64> = const { Cell::new(0) };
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
            pub fn before_flush(_: u8) -> u64 {
                crate::replace("before dispatch");
                41
            }
            pub fn after_flush(_: u8, written: u64) {
                assert!(crate::IO_OVERRIDES.try_lock().is_err());
                crate::DURABLE.set(written);
            }
        }
    }
}

fn flush_disk_now(expected: Attachment) -> bool {
    assert!(IO_OVERRIDES.try_lock().is_ok());
    let done = removable::flush(expected);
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
        pub(crate) use crate::Attachment;
        pub mod blockdev {
            pub(crate) use crate::fat_attachment::get_device;
        }
        pub(crate) use crate::fat_attachment::{read_sectors_on_disk, write_sectors_on_disk};
    }

    pub mod usb {
        pub mod storage {
            pub fn flush(expected: crate::Attachment) -> Option<bool> {
                crate::replace("before target selection");
                if expected.current_disk() != Some(12) {
                    return Some(false);
                }
                crate::SENT.set(crate::SENT.get() + 1);
                let reply = crate::DEVICE.get().reply;
                crate::replace("after device reply");
                reply
            }
        }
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
        DURABLE.set(0);
        let mounted = Attachment::capture(12);
        SWITCH.set(phase);
        replace("after writeback");
        assert!(!mounted.flush(), "{phase}");
        assert_eq!((SENT.get(), DURABLE.get()), (sent, 0), "{phase}");
        assert!(flush(), "new registration must work");
        assert_eq!((SENT.get(), DURABLE.get()), (sent + 1, 41));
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
            assert_eq!(flush(), ok);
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
        assert_eq!(flush(), handler);
    }
}
