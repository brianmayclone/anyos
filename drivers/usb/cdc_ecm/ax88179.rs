// SPDX-License-Identifier: MIT
//! ASIX AX88179 (0b95:1790) MAC and embedded Gigabit PHY.
//! The USB transport supplies one 4096-byte RX page per transfer.
use super::{Bus, UsbSpeed};
const MAC: u8 = 1;
const PHY: u8 = 2;
const GMII: u16 = 3;
const RX_CTL: u16 = 0x0b;
const MEDIUM: u16 = 0x22;
const RX_ENABLE: u16 = 0x03aa; // IP alignment, CRC filter, directed, broadcast, multicast

impl Bus {
    fn mac_write(&self, reg: u16, data: &[u8]) -> Option<()> {
        self.write(MAC, reg, data.len() as u16, data)
    }
    pub(super) fn start_gigabit(&self) -> Option<[u8; 6]> {
        self.mac_write(0x26, &[0, 0])?;
        self.mac_write(0x26, &[32, 0])?;
        crate::arch::hal::delay_ms(500);
        self.mac_write(0x33, &[3])?;
        crate::arch::hal::delay_ms(200);
        let mut mac = [0; 6];
        self.control(MAC, 0x10, 6, &mut mac)?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        self.mac_write(MEDIUM, &[0, 0])?;
        self.mac_write(RX_CTL, &[0, 0])?;
        self.mac_write(0x34, &[0])?; // RX checksum offload
        self.mac_write(0x35, &[0])?; // TX checksum offload
        self.write(PHY, GMII, 4, &0x01e1u16.to_le_bytes())?;
        self.write(PHY, GMII, 9, &0x0200u16.to_le_bytes())?; // 1000BASE-T full
        self.write(PHY, GMII, 0, &0x1200u16.to_le_bytes())?;
        Some(mac)
    }

    pub(super) fn gigabit_link(&self, old: u16) -> Option<u16> {
        let mut bytes = [0; 2];
        self.control(PHY, GMII, 0x11, &mut bytes)?;
        let status = u16::from_le_bytes(bytes);
        let media = if status & 0x400 == 0 || status >> 14 == 3 {
            0
        } else {
            let rate = match status >> 14 {
                2 => 9,
                1 => 0x200,
                _ => 0,
            };
            0x100 | rate | if status & 0x2000 != 0 { 2 } else { 0 }
        };
        if media == old {
            return Some(media);
        }
        self.mac_write(MEDIUM, &[0, 0])?;
        self.mac_write(RX_CTL, &[0, 0])?;
        if media == 0 {
            return Some(0);
        }
        let timer: u16 = match (status >> 14, self.speed) {
            (2, UsbSpeed::Super) => 0x4f,
            (2, UsbSpeed::High) => 0x320,
            (1, UsbSpeed::High | UsbSpeed::Super) => 0x7ae,
            _ => 0x4ccc,
        };
        // Aggregate capacity = (size + 2) KiB. Limit to the transport page.
        self.mac_write(0x2e, &[7, timer as u8, (timer >> 8) as u8, 2, 8])?;
        self.mac_write(RX_CTL, &RX_ENABLE.to_le_bytes())?;
        // Never block unrelated USB devices waiting for the TX FIFO.
        // Leave media disabled and retry at the next link poll.
        let mut fifo = [0; 4];
        self.control(0x81, 0x8c, 0, &mut fifo)?;
        if u32::from_le_bytes(fifo) & 0x40000000 != 0 {
            return Some(0);
        }
        self.mac_write(MEDIUM, &media.to_le_bytes())?;
        Some(media)
    }
}
