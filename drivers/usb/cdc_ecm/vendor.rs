// SPDX-License-Identifier: MIT
//! Vendor USB Ethernet transport and AX88772 embedded PHY initialization.
//! AX88772A/B and external PHY boards require different startup sequences.
use super::{ControllerType, SetupPacket, UsbDevice, UsbInterface, UsbSpeed};
use alloc::{collections::VecDeque, vec::Vec};

#[path = "ax88179.rs"]
mod ax88179;
#[path = "ax88179_frame.rs"]
mod gigabit;
#[path = "smsc95xx.rs"]
mod smsc95xx;
#[path = "smsc95xx_frame.rs"]
mod smsc_frame;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Chip {
    Ax88772,
    Ax88179,
    Lan95xx,
}

impl Chip {
    pub(super) fn detect(dev: &UsbDevice, iface: &UsbInterface) -> Option<Self> {
        if iface.class != 255
            || iface.number != 0
            || !matches!(dev.controller, ControllerType::Ohci | ControllerType::Xhci)
        {
            return None;
        }
        Self::known(dev.vendor_id, dev.product_id, iface)
    }

    pub(super) fn known(vendor: u16, product: u16, iface: &UsbInterface) -> Option<Self> {
        match (vendor, product, iface.subclass, iface.protocol) {
            (0x0b95, 0x7720, _, _) => Some(Self::Ax88772),
            (0x0b95, 0x1790, 255, 0) => Some(Self::Ax88179),
            (0x0424, 0x9500 | 0x9e00 | 0xec00, _, _) => Some(Self::Lan95xx),
            _ => None,
        }
    }
}

const PHY: u16 = 0x10;

#[derive(Clone, Copy)]
pub(super) struct Bus {
    chip: Chip,
    address: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    ep0: u16,
}

impl Bus {
    fn control(&self, request: u8, value: u16, index: u16, bytes: &mut [u8]) -> Option<()> {
        let read = !bytes.is_empty();
        let packet = SetupPacket {
            bm_request_type: if read { 0xc0 } else { 0x40 },
            b_request: request,
            w_value: value,
            w_index: index,
            w_length: bytes.len() as u16,
        };
        let reply = super::super::hid_control_transfer(
            self.address,
            self.controller,
            self.speed,
            self.ep0,
            &packet,
            read,
            bytes.len() as u16,
        )
        .ok()?;
        bytes.copy_from_slice(reply.get(..bytes.len())?);
        Some(())
    }
    fn set(&self, request: u8, value: u16) -> Option<()> {
        self.control(request, value, 0, &mut [])
    }
    fn mii(&self, reg: u16) -> Option<u16> {
        let mut data = [0; 2];
        self.control(7, PHY, reg, &mut data)?;
        Some(u16::from_le_bytes(data))
    }
    fn write_mii(&self, reg: u16, value: u16) -> Option<()> {
        self.write(8, PHY, reg, &value.to_le_bytes())
    }
    fn write(&self, request: u8, value: u16, index: u16, bytes: &[u8]) -> Option<()> {
        let setup = SetupPacket {
            bm_request_type: 0x40,
            b_request: request,
            w_value: value,
            w_index: index,
            w_length: bytes.len() as u16,
        };
        match self.controller {
            ControllerType::Xhci => {
                super::super::xhci::class_control_out(self.address, &setup, bytes)
            }
            ControllerType::Ohci => super::super::ohci::class_control_out(
                self.address,
                self.speed,
                self.ep0,
                &setup,
                bytes,
            ),
            _ => return None,
        }
        .ok()
    }
    fn with_mii<T>(&self, f: impl FnOnce() -> Option<T>) -> Option<T> {
        self.set(6, 0)?;
        let result = f();
        self.set(10, 0)?; // Always release the serial bus to the hardware.
        result
    }

    pub(super) fn initialize(dev: &UsbDevice, chip: Chip) -> Option<([u8; 6], Link)> {
        let bus = Self {
            chip,
            address: dev.address,
            controller: dev.controller,
            speed: dev.speed,
            ep0: dev.max_packet_size,
        };
        let mac = match chip {
            Chip::Ax88772 => bus.start_fast()?,
            Chip::Ax88179 => bus.start_gigabit()?,
            Chip::Lan95xx => bus.start_lan95xx()?,
        };
        let media = bus.refresh(0)?;
        Some((
            mac,
            Link {
                bus,
                pending: VecDeque::new(),
                media,
                checking: false,
                last: crate::arch::hal::timer_current_ticks(),
            },
        ))
    }

    fn start_fast(&self) -> Option<[u8; 6]> {
        let mut phy = [0; 2];
        self.control(0x19, 0, 0, &mut phy)?;
        if phy[1] & 31 != PHY as u8 {
            return None;
        }
        // Reload EEPROM, select embedded PHY, cycle power and release reset.
        for (request, value, delay) in [
            (0x1f, 0xb0, 65),
            (0x22, 1, 20),
            (0x20, 0, 65),
            (0x20, 0x48, 250),
            (0x20, 8, 1),
            (0x20, 0x28, 250),
        ] {
            self.set(request, value)?;
            crate::arch::hal::delay_ms(delay);
        }
        self.set(0x10, 0)?;
        let mut mac = [0; 6];
        self.control(0x13, 0, 0, &mut mac)?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        self.with_mii(|| {
            self.write_mii(4, 0x01e1)?; // 10/100, half/full, no pause
            self.write_mii(0, 0x1200) // autonegotiation enable and restart
        })?;
        self.control(0x12, 0x0c15, 0x12, &mut [])?;
        self.set(0x10, 0x8a)?; // 2 KiB aggregate, broadcast and multicast
        Some(mac)
    }

    pub(super) fn refresh(&self, old: u16) -> Option<u16> {
        if self.chip == Chip::Lan95xx {
            return self.lan95xx_link(old);
        }
        if self.chip == Chip::Ax88179 {
            return self.gigabit_link(old);
        }

        let media = self.with_mii(|| {
            self.mii(1)?; // BMSR link bit latches low
            let status = self.mii(1)?;
            if status == 0xffff || status & 0x24 != 0x24 {
                return Some(0);
            }
            let common = self.mii(4)? & self.mii(5)?;
            Some(if common & 256 != 0 {
                0x306
            } else if common & 128 != 0 {
                0x304
            } else if common & 64 != 0 {
                0x106
            } else if common & 32 != 0 {
                0x104
            } else {
                0
            })
        })?;
        if media != old {
            self.set(0x1b, media | 4)?;
        }
        Some(media)
    }
}

pub(super) struct Link {
    pub bus: Bus,
    pub pending: VecDeque<Vec<u8>>,
    pub media: u16,
    pub checking: bool,
    pub last: u32,
}

#[path = "asix_frame.rs"]
pub(super) mod frame;

impl Link {
    pub(super) fn name(&self) -> &'static str {
        match self.bus.chip {
            Chip::Ax88772 => "AX88772",
            Chip::Ax88179 => "AX88179",
            Chip::Lan95xx => "LAN95xx",
        }
    }
    pub(super) fn driver(&self) -> &'static str {
        match self.bus.chip {
            Chip::Ax88772 => super::AX_DRIVER,
            Chip::Ax88179 => super::AX_GE_DRIVER,
            Chip::Lan95xx => super::LAN_DRIVER,
        }
    }
    pub(super) fn encode(&self, frame: &[u8], packet: usize, out: &mut [u8]) -> Option<usize> {
        match self.bus.chip {
            Chip::Ax88772 => frame::encode(frame, packet, out),
            Chip::Ax88179 => gigabit::encode(frame, packet, out),
            Chip::Lan95xx => smsc_frame::encode(frame, out),
        }
    }
    pub(super) fn decode(&self, data: &[u8], deliver: impl FnMut(&[u8])) -> Option<()> {
        match self.bus.chip {
            Chip::Ax88772 => frame::decode(data, deliver),
            Chip::Ax88179 => gigabit::decode(data, deliver),
            Chip::Lan95xx => smsc_frame::decode(data, deliver),
        }
    }
}
