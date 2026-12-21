// SPDX-License-Identifier: MIT
//! Microchip/SMSC LAN9500, LAN9500A and LAN951x with integrated 10/100 PHY.
//! Register locations and fields follow the LAN9500 register description.
use super::{Bus, UsbSpeed};
use crate::arch::hal::delay_ms;

const HW_CFG: u16 = 0x14;
const MAC_CR: u16 = 0x100;
const MII_ADDR: u16 = 0x114;
const MII_DATA: u16 = 0x118;
const PHY_ONE: u32 = 1 << 11;
const BUSY: u32 = 1;

impl Bus {
    fn lan_read(&self, reg: u16) -> Option<u32> {
        let mut data = [0; 4];
        self.control(0xa1, 0, reg, &mut data)?;
        Some(u32::from_le_bytes(data))
    }
    fn lan_write(&self, reg: u16, value: u32) -> Option<()> {
        self.write(0xa0, 0, reg, &value.to_le_bytes())
    }
    fn lan_mdio_ready(&self) -> Option<()> {
        for _ in 0..10 {
            if self.lan_read(MII_ADDR)? & BUSY == 0 {
                return Some(());
            }
            delay_ms(1);
        }
        None
    }
    fn lan_phy(&self, reg: u32) -> Option<u16> {
        self.lan_mdio_ready()?;
        self.lan_write(MII_ADDR, PHY_ONE | (reg << 6) | BUSY)?;
        self.lan_mdio_ready()?;
        Some(self.lan_read(MII_DATA)? as u16)
    }
    fn lan_set_phy(&self, reg: u32, data: u16) -> Option<()> {
        self.lan_mdio_ready()?;
        self.lan_write(MII_DATA, data as u32)?;
        self.lan_write(MII_ADDR, PHY_ONE | (reg << 6) | 2 | BUSY)?;
        self.lan_mdio_ready()
    }
    pub(super) fn start_lan95xx(&self) -> Option<[u8; 6]> {
        let packets = match self.speed {
            UsbSpeed::Full => 4096 / 64,
            UsbSpeed::High => 4096 / 512,
            _ => return None,
        };
        if !matches!(self.lan_read(0)? >> 16, 0x9500 | 0x9e00 | 0xec00)
            || self.lan_read(HW_CFG)? & 4 != 0
        {
            return None;
        }
        // Keep the factory address across the MAC reset. Do not invent
        // addresses for boards that require platform provisioning.
        let lo = self.lan_read(0x108)?;
        let hi = self.lan_read(0x104)? & 0xffff;
        if (lo == 0 && hi == 0) || lo & 1 != 0 {
            return None;
        }
        let mut mac = [0; 6];
        mac[..4].copy_from_slice(&lo.to_le_bytes());
        mac[4..].copy_from_slice(&(hi as u16).to_le_bytes());

        self.lan_write(HW_CFG, 8)?;
        for _ in 0..100 {
            delay_ms(10);
            if self.lan_read(HW_CFG)? & 8 == 0 {
                break;
            }
        }
        let cfg = self.lan_read(HW_CFG)?;
        if cfg & 0xc != 0 {
            return None;
        }
        self.lan_write(0x108, lo)?;
        self.lan_write(0x104, hi)?;
        self.lan_write(0x38, packets)?; // cap aggregates at one receive page
        self.lan_write(0x6c, 0x2000)?; // bulk-IN delay

        // Bulk-IN response, two-byte data offset, multiple frames, burst cap
        self.lan_write(HW_CFG, (cfg & !0x600) | 0x1422)?;
        self.lan_write(8, u32::MAX)?; // clear pending interrupt status
        self.lan_write(0x130, 0)?; // no checksum suffix or TX offload
        self.lan_write(MAC_CR, 0)?;
        self.lan_set_phy(0, 0x8000)?;
        for _ in 0..50 {
            delay_ms(10);
            if self.lan_phy(0)? & 0x8000 == 0 {
                self.lan_set_phy(4, 0x1e1)?;
                self.lan_set_phy(0, 0x1200)?;
                self.lan_write(0x10, 4)?; // TX FIFO on
                return Some(mac);
            }
        }
        None
    }

    pub(super) fn lan95xx_link(&self, old: u16) -> Option<u16> {
        self.lan_phy(1)?; // clear latched loss of signal
        let status = self.lan_phy(1)?;
        let media = if status == 0xffff || status & 0x24 != 0x24 {
            0
        } else {
            let common = self.lan_phy(4)? & self.lan_phy(5)?;
            [0x100, 0x80, 0x40, 0x20]
                .into_iter()
                .find(|mode| common & mode != 0)
                .unwrap_or(0)
        };
        if media != old {
            // PHY selects line rate. Enable multicast, RX and TX only
            // with carrier. Half-duplex inhibits reception of own TX.
            let mode = match media {
                0 => 0,
                0x100 | 0x40 => 0x0018_000c,
                _ => 0x0088_000c,
            };
            self.lan_write(MAC_CR, mode)?;
        }
        Some(media)
    }
}
