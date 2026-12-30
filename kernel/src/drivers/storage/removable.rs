// SPDX-License-Identifier: MIT
//! Cache flush dispatch for removable media.
use super::{ahci, blockdev, has_io_override, Attachment};

pub(super) fn flush(disk: u8) -> bool {
    let attachment = Attachment::capture(disk);
    let done = if ahci::hotplug::owns(disk) {
        ahci::flush_disk(disk)
    } else if let Some(done) = crate::drivers::usb::storage::flush(disk) {
        done
    } else {
        // USB disconnect removes the transfer target before detach unregisters
        // its I/O handlers. During that gap an override cannot confirm a flush.
        has_io_override(disk)
            && !blockdev::find_device(disk, None)
                .is_some_and(|dev| dev.transport == blockdev::Transport::Usb)
    };
    done && attachment.current()
}
