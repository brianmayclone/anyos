// SPDX-License-Identifier: MIT
//! Select the registered USB target while holding the device list.
use super::{synchronize, USB_STORAGE_DEVICES};

pub(crate) fn flush(attachment: crate::drivers::storage::Attachment) -> Option<bool> {
    let mut devices = USB_STORAGE_DEVICES.lock();
    // Disconnect removes the target under this lock before unregistering
    // its handler. A replacement has already registered before being added.
    let Some(disk_id) = attachment.current_disk() else {
        return Some(false);
    };
    let dev = devices.iter_mut().find(|d| d.disk_id == disk_id)?;
    if dev.is_cdrom {
        return Some(true);
    }
    // SYNCHRONIZE CACHE has no data phase. Even a successful BOT status
    // cannot account for a nonzero residue. UAS returns zero on success.
    Some(crate::drivers::storage::answered(synchronize(dev) == Ok(0)))
}
