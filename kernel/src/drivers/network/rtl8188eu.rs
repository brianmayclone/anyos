//! Realtek WLAN USB detection and transport bring-up.
//! The USB OUT data stage, MCU ready acknowledgment, channel programming
//! and encrypted RX/TX are required before attaching a usable radio.
//! Never perform a synchronous channel sweep under the USB controller lock.

use super::super::usb::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;

// ── Supported USB IDs ─────────────────────────────────────────────────────────

/// Recognition only. Some models need entirely different chip drivers.
const DETECTED_IDS: &[(u16, u16)] = &[
    (0x0BDA, 0x8179), // RTL8188EUS (most common)
    (0x0BDA, 0x8176), // RTL8188CE-VAU
    (0x0BDA, 0x8187), // RTL8187
    (0x2001, 0x3319), // D-Link DWA-131 rev E1
    (0x7392, 0x7811), // Edimax EW-7811Un
];

// ── Key Registers ─────────────────────────────────────────────────────────────

/// Command register: bit0 = RST, bit2 = RE (RX enable), bit3 = TE (TX enable).
const REG_CR: u16 = 0x0100;
/// Media Status Register: bits[1:0]: 0=no link, 1=WiFi, 3=USB
const REG_MSR: u16 = 0x0102;
/// SIFS timing register (CCK mode). Reserved for future RF configuration.
#[allow(dead_code)]
const REG_SIFS_CCK: u16 = 0x0114;
/// TX configuration register.
const REG_TCR: u16 = 0x0604;
/// RX configuration register: bit12=CBSSID_BCN, bit10=CBSSID_DATA, bit6=ACRC32 (accept bad CRC)
const REG_RCR: u16 = 0x0608;
/// MACID register: 6 bytes, read sequentially starting here.
const REG_MACID: u16 = 0x0610;
/// BSSID register (6 bytes).
const REG_BSSID: u16 = 0x0618;
/// RXDMA control register.
const REG_RXDMA: u16 = 0x0228;

// ── USB vendor request codes ──────────────────────────────────────────────────

/// Vendor control request: write register.
const VENDOR_WRITE: u8 = 0x05;
/// bmRequestType for vendor write (host-to-device, vendor, device).
const BM_WRITE: u8 = 0x40;
/// bmRequestType for vendor read (device-to-host, vendor, device).
const BM_READ: u8 = 0xC0;

// ── TX descriptor format (8 bytes) ───────────────────────────────────────────
//
// Word 0 (bytes 0-3, little-endian):
//   bits[15:0]  = packet length (total bytes including descriptor)
//   bits[30:16] = reserved
//   bit[31]     = OWN (set by host, cleared by chip when transmitted)
//
// Word 1 (bytes 4-7, little-endian):
//   bits[12:8]  = queue select: 0x12 = Best Effort (BE) AC queue

const TX_DESC_SIZE: usize = 8;
/// BE queue ID in TX descriptor word 1 bits[12:8].
const TX_QUEUE_BE: u8 = 0x12;

// ── RX descriptor format (24 bytes) ──────────────────────────────────────────
//
// Word 0 (bytes 0-3, little-endian):
//   bits[13:0]  = packet length
//   bit[14]     = CRC error
//   bit[31]     = PHY status included before packet

const RX_DESC_SIZE: usize = 24;

// ── Buffer sizes ──────────────────────────────────────────────────────────────

/// Maximum 802.11 MSDU + headers + padding, rounded to page boundary.
const TX_BUF_SIZE: usize = 2 * 4096; // 2 pages = 8 KB
const RX_BUF_SIZE: usize = 2 * 4096;

// ── RX queue ──────────────────────────────────────────────────────────────────

/// Decoded Ethernet frames ready for the network stack.
static RX_QUEUE: Spinlock<Vec<Vec<u8>>> = Spinlock::new(Vec::new());

/// Maximum number of buffered RX frames before we drop.
const MAX_RX_QUEUE: usize = 64;

// ── Driver instance ───────────────────────────────────────────────────────────

pub struct Rtl8188euDriver {
    usb_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    bulk_in_ep: u8,
    bulk_out_ep: u8,
    max_packet_in: u16,
    max_packet_out: u16,
    mac: [u8; 6],
    tx_toggle: u8,
    rx_toggle: u8,
    /// Physical address of TX DMA bounce buffer (2 pages).
    tx_buf_phys: u64,
    /// Physical address of RX DMA bounce buffer (2 pages).
    rx_buf_phys: u64,
}

/// Global driver instance (only one RTL8188EU at a time).
static DRIVER: Spinlock<Option<Rtl8188euDriver>> = Spinlock::new(None);

// ── Register access ───────────────────────────────────────────────────────────

/// Write a 16-bit value to a register at `addr`.
fn reg_write16(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_pkt: u16,
    addr: u16,
    value: u16,
) {
    let setup = SetupPacket {
        bm_request_type: BM_WRITE,
        b_request: VENDOR_WRITE,
        w_value: value,
        w_index: addr,
        w_length: 2,
    };
    let _ = super::super::usb::hid_control_transfer(
        dev_addr, controller, speed, max_pkt, &setup, false, 0,
    );
}

/// Write a single byte to a register at `addr`.
fn reg_write8(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_pkt: u16,
    addr: u16,
    value: u8,
) {
    let setup = SetupPacket {
        bm_request_type: BM_WRITE,
        b_request: VENDOR_WRITE,
        w_value: value as u16,
        w_index: addr,
        w_length: 1,
    };
    let _ = super::super::usb::hid_control_transfer(
        dev_addr, controller, speed, max_pkt, &setup, false, 0,
    );
}

/// Read `len` bytes from register `addr`. Returns data or empty vec on error.
fn reg_read(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_pkt: u16,
    addr: u16,
    len: u16,
) -> Vec<u8> {
    let setup = SetupPacket {
        bm_request_type: BM_READ,
        b_request: VENDOR_WRITE,
        w_value: 0,
        w_index: addr,
        w_length: len,
    };
    super::super::usb::hid_control_transfer(dev_addr, controller, speed, max_pkt, &setup, true, len)
        .unwrap_or_default()
}

// ── Hardware initialisation ───────────────────────────────────────────────────

/// Attempt to upload firmware from the VFS.
/// Returns true if firmware was uploaded successfully.
fn upload_firmware(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_pkt: u16,
) -> bool {
    crate::serial_verbose_println!(
        "[rtl8188eu] Attempting firmware load from /System/Drivers/wifi/rtl8188eu.bin"
    );

    // Try to open the firmware file via VFS
    let fw_data = crate::fs::vfs::read_file_to_vec("/System/Drivers/wifi/rtl8188eu.bin");
    let fw = match fw_data {
        Ok(data) => {
            crate::serial_verbose_println!("[rtl8188eu] Firmware: {} bytes", data.len());
            data
        }
        Err(_) => {
            crate::serial_verbose_println!("[rtl8188eu] Firmware not found — reduced mode");
            return false;
        }
    };

    if fw.len() < 32 {
        crate::serial_verbose_println!("[rtl8188eu] Firmware file too small");
        return false;
    }

    // RTL8188EU firmware upload sequence:
    //
    // 1. Assert MCU reset (write 0x04 to SYS_FUNC_EN to reset 8051)
    // 2. Transfer firmware payload in 64-byte chunks via control transfers
    //    to the firmware load register (0x1000 + offset)
    // 3. De-assert reset and wait for MCU ready (poll MCUFWDL register)
    //
    // Firmware load register base
    const FW_REG_BASE: u16 = 0x1000;
    const CHUNK_SIZE: usize = 64;

    let mut offset = 0usize;
    let mut page: u16 = 0;

    while offset < fw.len() {
        let chunk_len = (fw.len() - offset).min(CHUNK_SIZE);
        let reg_addr = FW_REG_BASE + (offset as u16 % 0x1000);

        // Advance page if we've wrapped the 4 KB register window
        if offset > 0 && (offset % 0x1000) == 0 {
            page += 1;
            // Write page select to MCUFWDL register (0x0080), bits[7:4]
            reg_write8(dev_addr, controller, speed, max_pkt, 0x0080, page as u8);
        }

        // Upload this chunk byte-by-byte via reg_write8.
        // The hid_control_transfer API does not currently support a write-data
        // buffer path, so we fall back to individual byte writes.
        // In a production driver you would extend the USB layer with a
        // bulk-write path (bm_request_type=0x40, w_index=addr, data payload).
        let _ = reg_addr; // address is encoded per-byte below
        for i in 0..chunk_len {
            reg_write8(
                dev_addr,
                controller,
                speed,
                max_pkt,
                FW_REG_BASE + (offset + i) as u16,
                fw[offset + i],
            );
        }

        offset += chunk_len;
    }

    // Set MCUFWDL_EN bit in 0x0080 to trigger load
    reg_write8(dev_addr, controller, speed, max_pkt, 0x0080, 0x01);
    // Wait for MCU ready (poll bit 1 of 0x0080 up to 50 ms)
    for _ in 0..50 {
        crate::arch::x86::pit::delay_ms(1);
        let status = reg_read(dev_addr, controller, speed, max_pkt, 0x0080, 1);
        if !status.is_empty() && (status[0] & 0x02) != 0 {
            crate::serial_verbose_println!("[rtl8188eu] Firmware loaded OK");
            return true;
        }
    }

    crate::serial_verbose_println!("[rtl8188eu] Firmware load timeout");
    false
}

/// Read the 6-byte MAC address from the MACID hardware register.
fn read_mac(dev_addr: u8, controller: ControllerType, speed: UsbSpeed, max_pkt: u16) -> [u8; 6] {
    let data = reg_read(dev_addr, controller, speed, max_pkt, REG_MACID, 6);
    if data.len() >= 6 {
        let mut mac = [0u8; 6];
        mac.copy_from_slice(&data[..6]);
        mac
    } else {
        // Fallback: locally administered unicast address
        [0x02, 0x00, 0x00, 0xFF, 0x88, 0x1E]
    }
}

/// Configure the AP's BSSID into hardware for frame filtering.
fn set_bssid(
    dev_addr: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    max_pkt: u16,
    bssid: &[u8; 6],
) {
    for i in 0..6 {
        reg_write8(
            dev_addr,
            controller,
            speed,
            max_pkt,
            REG_BSSID + i as u16,
            bssid[i],
        );
    }
}

/// Set the channel by writing the RF control registers.
///
/// A full channel-change sequence involves PHY/RF register writes via
/// indirect access registers.  For now we log the channel change; a
/// production driver would perform the complete RF programming sequence.
fn set_channel(
    _dev_addr: u8,
    _controller: ControllerType,
    _speed: UsbSpeed,
    _max_pkt: u16,
    channel: u8,
) {
    crate::serial_verbose_println!("[rtl8188eu] Set channel {}", channel);
    // In a full implementation this would write to:
    //   REG_FPGA0_RFMOD  (0x800)
    //   REG_RF_A_CHANNEL (0x7C, via RF indirect access)
    // using the rtl8188eu-specific RF band/channel tables.
}

/// Perform the hardware reset and basic MAC initialisation.
fn hw_init(dev_addr: u8, controller: ControllerType, speed: UsbSpeed, max_pkt: u16) {
    // 1. Reset: write CR[0] = 1
    reg_write8(dev_addr, controller, speed, max_pkt, REG_CR, 0x00);
    crate::arch::x86::pit::delay_ms(5);
    reg_write8(dev_addr, controller, speed, max_pkt, REG_CR, 0xFF);
    crate::arch::x86::pit::delay_ms(5);

    // 2. Configure RX: accept all, no CRC filtering during scan
    //    RCR bits: ACRC32(6) + AB(3) + AM(2) + APM(1) + AAP(0) = 0x0000004F
    reg_write16(dev_addr, controller, speed, max_pkt, REG_RCR, 0x004F);

    // 3. TX config: normal mode
    reg_write16(dev_addr, controller, speed, max_pkt, REG_TCR, 0x0000);

    // 4. RXDMA: enable
    reg_write8(dev_addr, controller, speed, max_pkt, REG_RXDMA, 0x06);

    // 5. Set media status to WiFi (bits[1:0] = 01)
    reg_write8(dev_addr, controller, speed, max_pkt, REG_MSR, 0x01);

    // 6. Enable TX + RX in CR (TE|RE bits 3,2)
    reg_write8(dev_addr, controller, speed, max_pkt, REG_CR, 0x0C);
}

// ── TX / RX ───────────────────────────────────────────────────────────────────

/// Build an 8-byte RTL8188EU TX descriptor for a packet of `pkt_len` bytes
/// (not including the descriptor itself).
fn build_tx_desc(pkt_len: usize) -> [u8; TX_DESC_SIZE] {
    let mut desc = [0u8; TX_DESC_SIZE];
    // Word 0: OWN(31) | length[15:0]
    // Total length = descriptor + packet
    let total_len = (TX_DESC_SIZE + pkt_len) as u32;
    let word0 = (1u32 << 31) | (total_len & 0xFFFF);
    desc[0..4].copy_from_slice(&word0.to_le_bytes());
    // Word 1: queue select in bits[12:8] = TX_QUEUE_BE
    let word1 = (TX_QUEUE_BE as u32) << 8;
    desc[4..8].copy_from_slice(&word1.to_le_bytes());
    desc
}

/// Inner transmit — does not lock DRIVER.
fn rtl_transmit_inner(drv: &mut Rtl8188euDriver, data: &[u8]) -> bool {
    let total = TX_DESC_SIZE + data.len();
    if total > TX_BUF_SIZE {
        crate::serial_verbose_println!("[rtl8188eu] TX: frame too large ({})", data.len());
        return false;
    }

    let desc = build_tx_desc(data.len());

    // Copy descriptor + frame into TX DMA buffer
    unsafe {
        let Some(buf) = crate::memory::physmap::phys_to_virt(
            crate::memory::address::PhysAddr::new(drv.tx_buf_phys)
        ) else {return false};
        core::ptr::copy_nonoverlapping(desc.as_ptr(), buf, TX_DESC_SIZE);
        core::ptr::copy_nonoverlapping(data.as_ptr(), buf.add(TX_DESC_SIZE), data.len());
    }

    super::super::usb::bulk_transfer(
        drv.usb_addr,
        drv.controller,
        drv.speed,
        drv.bulk_out_ep,
        drv.max_packet_out,
        &mut drv.tx_toggle,
        drv.tx_buf_phys,
        total,
    )
    .is_ok()
}

/// Parse an incoming bulk IN buffer and dispatch frames.
fn rtl_poll_rx_inner(drv: &mut Rtl8188euDriver, generation: u64) {
    let result = super::super::usb::bulk_transfer(
        drv.usb_addr,
        drv.controller,
        drv.speed,
        drv.bulk_in_ep,
        drv.max_packet_in,
        &mut drv.rx_toggle,
        drv.rx_buf_phys,
        RX_BUF_SIZE,
    );

    let rx_len = match result {
        Ok(n) if n > RX_DESC_SIZE && n <= RX_BUF_SIZE => n,
        _ => return,
    };

    // Copy from DMA buffer
    let mut raw = alloc::vec![0u8; rx_len];
    unsafe {
        let Some(ptr) = crate::memory::physmap::phys_to_virt(
            crate::memory::address::PhysAddr::new(drv.rx_buf_phys)
        ) else {return};
        core::ptr::copy_nonoverlapping(ptr, raw.as_mut_ptr(), rx_len);
    }

    // Parse RX descriptor (24 bytes)
    // Word 0: packet length in bits[13:0], CRC error in bit[14]
    let word0 = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let pkt_len = (word0 & 0x3FFF) as usize;
    let crc_error = (word0 >> 14) & 1 != 0;

    if crc_error {
        crate::serial_verbose_println!("[rtl8188eu] RX: CRC error, dropping");
        return;
    }

    if pkt_len == 0 || RX_DESC_SIZE + pkt_len > rx_len {
        return;
    }

    let offset = RX_DESC_SIZE + ((word0 >> 16) & 15) as usize * 8 + ((word0 >> 24) & 3) as usize;
    if word0 & (1 << 15) != 0 || offset + pkt_len > rx_len {return;}
    // Only beacons/probe responses, never unverified data or an EAPOL
    // notification that could authorize the port from a USB completion.
    crate::net::wifi::report_bss(generation, &raw[offset..offset+pkt_len], i8::MIN, 0);
}

/// Decapsulate an 802.11 data frame to a raw Ethernet II frame.
///
/// 802.11 data frame layout (infrastructure mode, from AP):
///   Frame Control   [0..2]
///   Duration/ID     [2..4]
///   Address 1 (DA)  [4..10]
///   Address 2 (SA)  [10..16]  — transmitter (AP)
///   Address 3 (BSSID/SA)[16..22]
///   Sequence Ctrl   [22..24]
///   QoS Control     [24..26]  (if QoS Data subtype, bit 7 of FC byte 0)
///   LLC/SNAP header [26..34] or [24..32] depending on QoS
///     AA AA 03 00 00 00 <EtherType 2 bytes>
///   Payload         [34..] or [32..]
///
/// We build: dst[6] + src[6] + ethertype[2] + payload
fn decap_data_frame(frame: &[u8]) -> Option<Vec<u8>> {
    if frame.len() < 24 {
        return None;
    }

    let fc0 = frame[0];
    // bit 7 of FC byte 0 = subtype bit 3 (QoS bit for data subtypes)
    let is_qos = (fc0 & 0x80) != 0;
    // FC byte 1 bit 6 = From DS
    let from_ds = (frame[1] & 0x02) != 0;

    // Determine header length
    let header_len = if is_qos { 26 } else { 24 };

    if frame.len() < header_len + 8 {
        return None;
    }

    // LLC/SNAP: must be AA AA 03 00 00 00 <EtherType>
    let llc = &frame[header_len..header_len + 8];
    if llc[0] != 0xAA
        || llc[1] != 0xAA
        || llc[2] != 0x03
        || llc[3] != 0x00
        || llc[4] != 0x00
        || llc[5] != 0x00
    {
        // Not a standard Ethernet encapsulation; drop
        return None;
    }

    let ethertype = [llc[6], llc[7]];
    let payload_start = header_len + 8;
    let payload = &frame[payload_start..];

    // Destination address: Address 1
    let da = &frame[4..10];
    // Source address: depends on DS bits
    //   From DS=1: Address 3 is the original SA
    //   From DS=0: Address 2 is the SA
    let sa = if from_ds {
        &frame[16..22]
    } else {
        &frame[10..16]
    };

    let mut eth = Vec::with_capacity(14 + payload.len());
    eth.extend_from_slice(da);
    eth.extend_from_slice(sa);
    eth.extend_from_slice(&ethertype);
    eth.extend_from_slice(payload);

    Some(eth)
}

// ── Probe ─────────────────────────────────────────────────────────────────────

pub fn detected(dev: &UsbDevice) -> bool {
    DETECTED_IDS.contains(&(dev.vendor_id, dev.product_id))
        && dev.interfaces.iter().any(|i| i.class == 0xff)
}

pub fn probe(dev: &UsbDevice, iface: &UsbInterface) {
    if !detected(dev) || iface.class != 0xff {return;}
    crate::serial_verbose_println!(
        "  USB WLAN {:04x}:{:04x} detected, radio transport unavailable",
        dev.vendor_id,dev.product_id
    );
}

/// Pop one decoded Ethernet frame from the RX queue (FIFO order).
/// Called from net::poll_rx() to feed the TCP/IP stack.
pub fn recv_packet() -> Option<Vec<u8>> {
    let mut q = RX_QUEUE.lock();
    if q.is_empty() {
        None
    } else {
        Some(q.remove(0))
    }
}

// ── NetworkDriver trait impl ──────────────────────────────────────────────────

use crate::drivers::network::NetworkDriver;

struct Rtl8188euNetworkDriver;

impl NetworkDriver for Rtl8188euNetworkDriver {
    fn name(&self) -> &str {
        "RTL8188EU 802.11n WiFi"
    }

    fn transmit(&mut self, data: &[u8]) -> bool {
        let mut guard = DRIVER.lock();
        match guard.as_mut() {
            Some(drv) => rtl_transmit_inner(drv, data),
            None => false,
        }
    }

    fn get_mac(&self) -> [u8; 6] {
        DRIVER.lock().as_ref().map(|d| d.mac).unwrap_or([0; 6])
    }

    fn link_up(&self) -> bool {
        crate::net::wifi::is_connected()
    }
}
