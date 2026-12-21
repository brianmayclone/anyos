//! Host test for the packaged RTL8852BE firmware and its download protocol.
extern crate alloc;

#[path = "../../kernel/src/crypto/sha256.rs"]
pub mod sha256;
mod crypto {
    pub use crate::sha256;
}

#[test]
fn verify_installed_bytes_before_device_access() {
    let mut file = image();
    assert!(firmware::verified(&file));
    let offset = file.len() / 2;
    file[offset] ^= 1;
    assert!(!firmware::verified(&file));
    assert!(!firmware::verified(&file[..offset]));
}

mod arch {
    pub mod x86 {
        pub mod pit {
            use std::sync::atomic::{AtomicU64, Ordering};
            static CLOCK: AtomicU64 = AtomicU64::new(0);
            pub fn elapsed_100ns() -> u64 {
                CLOCK.fetch_add(100_000, Ordering::Relaxed)
            }
        }
    }
}

#[path = "../../kernel/src/drivers/network/rtw89/rx_ring.rs"]
mod rx_ring;
#[path = "../../kernel/src/drivers/network/rtw89/signal.rs"]
mod signal;

mod pci {
    use std::cell::Cell;
    pub struct RxPacket {
        pub packet_type: u8,
        pub bytes: Vec<u8>,
    }
    pub struct Transport {
        pub status: Cell<u8>,
        pub packets: Vec<(Vec<u8>, bool)>,
        pub fail: bool,
        pub writes: Vec<(u32, u32)>,
    }
    impl Transport {
        pub fn chip_cut(&self) -> Option<u8> {
            Some(1)
        }
        pub fn read8(&self, _: u32) -> u8 {
            self.status.get()
        }
        pub fn read16(&self, _: u32) -> u16 {
            0
        }
        pub fn read32(&self, _: u32) -> u32 {
            0
        }
        pub fn write16(&mut self, reg: u32, value: u16) {
            self.write32(reg, value.into());
        }
        pub fn write8(&mut self, reg: u32, value: u8) {
            self.write32(reg, value.into());
        }
        pub fn update32(&mut self, reg: u32, clear: u32, set: u32) {
            self.write32(reg, (self.read32(reg) & !clear) | set);
        }
        pub fn write32(&mut self, reg: u32, value: u32) {
            self.writes.push((reg, value));
        }
        pub fn tx_firmware(&mut self, data: &[u8], raw: bool) -> bool {
            self.packets.push((data.to_vec(), raw));
            self.status.set(if raw { 0xe0 } else { 4 });
            !self.fail
        }
        pub fn rx_frame(&mut self) -> Option<RxPacket> {
            None
        }
    }
}

#[path = "../../kernel/src/drivers/network/rtw89/efuse.rs"]
mod efuse;
#[path = "../../kernel/src/drivers/network/rtw89/firmware.rs"]
mod firmware;
#[path = "../../kernel/src/drivers/network/rtw89/rf.rs"]
mod rf;
use firmware::FirmwareError;

fn image() -> Vec<u8> {
    let path = std::env::var_os("RTL8852B_FIRMWARE")
        .unwrap_or_else(|| "build/sysroot/System/Drivers/wifi/rtw8852b_fw-1.bin".into());
    std::fs::read(&path).expect("stage the firmware or set RTL8852B_FIRMWARE")
}

#[test]
fn packaged_production_image() {
    let file = image();
    let image = file.as_slice();
    for cut in 0..16 {
        let result = firmware::parse(image, cut);
        if matches!(cut, 1 | 2) {
            let image = result.unwrap();
            assert_eq!(image.header.len(), 80);
            assert_eq!(image.sections.len(), 3);
            assert!(image.sections.iter().all(|section| !section.is_empty()));
        } else {
            assert!(matches!(result, Err(FirmwareError::NoMatchingCut)));
        }
    }
}

#[test]
fn malformed_directory_rejected() {
    let file = image();
    let image = file.as_slice();
    for length in [0, 1, 15, 16, 31, image.len() - 1] {
        assert!(firmware::parse(&image[..length], 1).is_err());
    }
    let mut corrupt = image.to_vec();
    corrupt[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        firmware::parse(&corrupt, 1),
        Err(FirmwareError::InvalidImage)
    ));
}

fn mock(status: u8, fail: bool) -> pci::Transport {
    pci::Transport {
        status: status.into(),
        packets: Vec::new(),
        fail,
        writes: Vec::new(),
    }
}

#[test]
fn firmware_download_sends_all_sections_and_waits_for_ready() {
    let file = image();
    let image = file.as_slice();
    let mut transport = mock(2, false);
    let parsed = firmware::parse(image, 1).unwrap();
    firmware::download(&mut transport, image, 1).unwrap();
    let (header, raw) = &transport.packets[0];
    assert!(!raw);
    assert_eq!(header.len(), parsed.header.len() + 8);
    assert_eq!(&header[36..38], &2020u16.to_le_bytes());
    let expected: Vec<_> = parsed
        .sections
        .iter()
        .flat_map(|section| section.chunks(2020))
        .collect();
    assert_eq!(transport.packets.len(), 1 + expected.len());
    for ((actual, raw), expected) in transport.packets[1..].iter().zip(expected) {
        assert!(*raw);
        assert_eq!(actual, expected);
    }
}

#[test]
fn firmware_error_or_rejected_dma_aborts_download() {
    let file = image();
    let image = file.as_slice();
    for (status, expected) in [
        (0x40, FirmwareError::Checksum),
        (0x60, FirmwareError::Security),
        (0x80, FirmwareError::ChipCut),
        (0xff, FirmwareError::Transport),
    ] {
        let mut transport = mock(status, false);
        assert_eq!(firmware::download(&mut transport, image, 1), Err(expected));
        assert!(transport.packets.is_empty());
        assert_eq!(transport.writes.last(), Some(&(0x88, 1)));
    }
    let mut transport = mock(2, true);
    assert_eq!(
        firmware::download(&mut transport, image, 1),
        Err(FirmwareError::Transport)
    );
    assert_eq!(transport.packets.len(), 1);
    assert_eq!(transport.writes.last(), Some(&(0x88, 1)));
}
