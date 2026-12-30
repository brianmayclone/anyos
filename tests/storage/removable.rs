// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/storage/removable.rs
use std::cell::Cell;

#[path = "../../kernel/src/drivers/storage/removable.rs"]
mod removable;

#[derive(Clone, Copy, PartialEq)]
enum Transport { Usb, Sd, Sata }

#[derive(Clone, Copy)]
struct Device {
    transport: Transport,
    handler: bool,
    reply: Option<bool>,
    replaced: bool,
}

thread_local! {
    static DEVICE: Cell<Device> = const { Cell::new(Device {
        transport: Transport::Usb, handler: true, reply: None, replaced: false,
    }) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

struct Attachment(u64);
impl Attachment {
    fn capture(disk: u8) -> Self {
        assert_eq!(disk, 12);
        Self(GENERATION.get())
    }
    fn current(self) -> bool { self.0 == GENERATION.get() }
}

fn has_io_override(_: u8) -> bool { DEVICE.get().handler }

mod blockdev {
    pub(super) use super::Transport;
    pub(super) fn find_device(_: u8, partition: Option<u8>) -> Option<super::Device> {
        assert_eq!(partition, None);
        Some(super::DEVICE.get())
    }
}

mod ahci {
    pub mod hotplug {
        pub fn owns(_: u8) -> bool { crate::DEVICE.get().transport == crate::Transport::Sata }
    }
    pub fn flush_disk(_: u8) -> bool { crate::DEVICE.get().reply.unwrap() }
}

mod drivers {
    pub mod usb {
        pub mod storage {
            pub fn flush(_: u8) -> Option<bool> {
                let dev = crate::DEVICE.get();
                if dev.replaced {
                    crate::GENERATION.set(crate::GENERATION.get() + 1);
                }
                dev.reply
            }
        }
    }
}

#[test]
fn disconnected_usb_target_precedes_handler_removal() {
    assert!(!removable::flush(12), "orphan USB handler confirmed a flush");
    DEVICE.set(Device { handler: false, ..DEVICE.get() });
    assert!(!removable::flush(12));
}

#[test]
fn changed_attachment_cannot_confirm_the_previous_flush() {
    DEVICE.set(Device { replaced: true, reply: Some(true), ..DEVICE.get() });
    assert!(!removable::flush(12));
}

#[test]
fn usb_and_sata_propagate_device_status() {
    for transport in [Transport::Usb, Transport::Sata] {
        for ok in [false, true] {
            DEVICE.set(Device { transport, reply: Some(ok), ..DEVICE.get() });
            assert_eq!(removable::flush(12), ok);
        }
    }
}

#[test]
fn sd_still_requires_a_registered_handler() {
    for handler in [true, false] {
        DEVICE.set(Device { transport: Transport::Sd, handler, ..DEVICE.get() });
        assert_eq!(removable::flush(12), handler);
    }
}
