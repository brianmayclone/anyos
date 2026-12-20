//! RTL8852BE PCI WLAN support.
//!
//! The firmware, board configuration and PCI transport stages are separate
//! from station control. A radio must not be attached to the network stack
//! until the MAC and both RF paths are ready and can exchange data frames.

mod efuse;
mod firmware;
mod pci;
mod rf;

use crate::drivers::firmware::File;

const FIRMWARE: &str = "/System/Drivers/wifi/rtw8852b_fw-1.bin";
const FIRMWARE_LIMIT: usize = 4 * 1024 * 1024;

/// Inspect the installed firmware after mounting the system volume. Keep
/// unsupported devices visible in the missing-driver inventory until the
/// complete hardware initialization sequence has been connected.
pub(crate) fn inspect_installed() {
    if !crate::drivers::pci::devices().iter().any(|p| {
        p.vendor_id == 0x10ec && p.device_id == 0xb852 && p.class_code == 2 && p.subclass == 0x80
    }) {
        return;
    }
    let Some(image) = File::open(FIRMWARE).and_then(|f| f.contents(FIRMWARE_LIMIT)) else {
        crate::serial_println!("RTL8852BE: firmware missing or unreadable, radio inactive");
        return;
    };
    // A raw AX image has no per-cut directory. Its parser accepts any cut,
    // which must not be reported as evidence of silicon compatibility.
    if image.first() != Some(&0xff) {
        if firmware::parse(&image, 0).is_ok() {
            crate::serial_println!(
                "RTL8852BE: legacy firmware structure validated (chip cut unknown), RF/MAC unavailable"
            );
        } else {
            crate::serial_println!("RTL8852BE: invalid firmware image, radio inactive");
        }
        return;
    }
    // Before MMIO initialization, the silicon cut is unknown. Inspect
    // each container cut without selecting firmware for hardware use.
    let mut cuts = 0u16;
    for cut in 0..16u8 {
        if firmware::parse(&image, cut).is_ok() {
            cuts |= 1u16 << cut;
        }
    }
    if cuts == 0 {
        crate::serial_println!("RTL8852BE: invalid firmware image, radio inactive");
    } else {
        crate::serial_println!(
            "RTL8852BE: firmware structure validated (cut mask {:#06x}), RF/MAC unavailable",
            cuts
        );
    }
}

use crate::net::wifi::open_station;
use alloc::vec::Vec;

/// TXWD for one open nonaggregated 802.11 MPDU, using MAC ID 0 and the
/// software sequence number. PCI transport appends WP/address descriptors.
/// Layout from Linux rtw89 txrx.h and core.c (BSD-3-Clause).
fn transmit_mpdu(transport: &mut pci::Transport, frame: &[u8]) -> bool {
    if !(24..=1532).contains(&frame.len()) {
        return false;
    }
    let management = frame[0] & 0x0c == 0;
    let (channel, queue) = if management { (8, 0x12) } else { (0, 0) };
    let mut words = [0u32; 12];
    words[0] = (1 << 22) | (channel << 16) | (12 << 11);
    words[2] = (queue << 17) | frame.len() as u32;
    words[3] = u32::from(u16::from_le_bytes([frame[22], frame[23]]) >> 4);
    // Conservative fixed 1 Mbps rate for 2.4 GHz only.
    words[6] = (1 << 30) | (1 << 10);
    let mut descriptor = [0u8; 48];
    for (dst, word) in descriptor.chunks_exact_mut(4).zip(words) {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    transport.tx_frame_raw(&descriptor, frame)
}

/// Stage an Ethernet packet on the open station's PCI data ring. Requires
/// the hardware MAC/PHY path and a completed open association.
fn transmit_ethernet(
    transport: &mut pci::Transport,
    station: &mut open_station::Station,
    ethernet: &[u8],
) -> bool {
    station
        .transmit(ethernet)
        .is_some_and(|frame| transmit_mpdu(transport, &frame))
}

/// The PCI layer supplies complete MPDUs without FCS. Only an associated
/// open station may decapsulate data for the kernel Ethernet stack.
fn receive_ethernet(
    station: &mut open_station::Station,
    packet: &pci::RxPacket,
) -> Option<Vec<u8>> {
    if packet.packet_type != 0 {
        return None;
    }
    station.receive_data(&packet.bytes)
}
