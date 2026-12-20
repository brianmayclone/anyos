//! USB Bluetooth HCI initialization and opt-in classic discovery.
//! Controller SSP and optional xHCI ACL profiles for Classic HID and A2DP.

pub mod hci;
pub mod l2cap;
pub mod usb_transport;

use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

/// Bluetooth Device Address (BD_ADDR), 6 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BdAddr(pub [u8; 6]);

impl BdAddr {
    pub fn is_zero(&self) -> bool {
        self.0 == [0; 6]
    }
}

impl core::fmt::Display for BdAddr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
            self.0[5], self.0[4], self.0[3], self.0[2], self.0[1], self.0[0]
        )
    }
}

/// A discovered Bluetooth device.
#[derive(Debug, Clone)]
pub struct BtDevice {
    pub addr: BdAddr,
    pub class_of_device: u32,
    pub rssi: i8,
    pub name: [u8; 248],
    pub name_len: u8,
}

/// Global list of discovered devices.
static DISCOVERED: Spinlock<Vec<BtDevice>> = Spinlock::new(Vec::new());

/// Check if a Bluetooth adapter is available.
pub fn is_available() -> bool {
    usb_transport::status().1.is_some()
}

/// Start device discovery (inquiry). Non-blocking — results arrive via HCI events.
pub fn start_discovery() -> bool {
    usb_transport::inquiry(false)
}

pub fn cancel_discovery() -> bool {
    usb_transport::inquiry(true)
}

fn clear_discovered() {
    DISCOVERED.lock().clear();
}

/// Four records per ioctl. Encode fields explicitly to avoid exposing
/// padding, stale names or a controller-dependent structure layout.
pub const DISCOVERY_PAGE_SIZE: usize = 4 * 260;
pub fn discovery_page(first: usize, out: &mut [u8; DISCOVERY_PAGE_SIZE]) -> u32 {
    let list = DISCOVERED.lock();
    for (row, device) in out.chunks_exact_mut(260).zip(list.iter().skip(first)) {
        row[..6].copy_from_slice(&device.addr.0);
        row[6] = device.rssi as u8;
        row[7] = device.name_len;
        row[8..12].copy_from_slice(&device.class_of_device.to_le_bytes());
        let n = device.name_len as usize;
        row[12..12 + n].copy_from_slice(&device.name[..n]);
    }
    list.len() as u32
}

/// Add a discovered device (called from HCI event handler).
pub(crate) fn add_discovered(dev: BtDevice) {
    let mut list = DISCOVERED.lock();
    // Update if already known, otherwise add
    if let Some(existing) = list.iter_mut().find(|d| d.addr == dev.addr) {
        existing.rssi = dev.rssi;
        existing.class_of_device = dev.class_of_device;
        if dev.name_len > 0 {
            existing.name = dev.name;
            existing.name_len = dev.name_len;
        }
    } else if list.len() < 256 && list.try_reserve(1).is_ok() {
        list.push(dev);
    }
}

#[path = "../../../../drivers/usb/bluetooth/management.rs"]
pub(crate) mod management;
