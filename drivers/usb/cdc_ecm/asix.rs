// SPDX-License-Identifier: MIT
//! ASIX AX88772 with embedded PHY, standard four-byte packet headers.
//! AX88772A/B and external PHY boards require different startup sequences.
use super::{ControllerType, SetupPacket, UsbDevice, UsbSpeed};
use alloc::{collections::VecDeque, vec::Vec};

const PHY: u16 = 0x10;

#[derive(Clone, Copy)]
pub(super) struct Bus {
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
        let setup = SetupPacket {
            bm_request_type: 0x40,
            b_request: 8,
            w_value: PHY,
            w_index: reg,
            w_length: 2,
        };
        let bytes = value.to_le_bytes();
        match self.controller {
            ControllerType::Xhci => {
                super::super::xhci::class_control_out(self.address, &setup, &bytes)
            }
            ControllerType::Ohci => super::super::ohci::class_control_out(
                self.address,
                self.speed,
                self.ep0,
                &setup,
                &bytes,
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

    pub(super) fn initialize(dev: &UsbDevice) -> Option<([u8; 6], Link)> {
        let bus = Self {
            address: dev.address,
            controller: dev.controller,
            speed: dev.speed,
            ep0: dev.max_packet_size,
        };
        let mut phy = [0; 2];
        bus.control(0x19, 0, 0, &mut phy)?;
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
            bus.set(request, value)?;
            crate::arch::hal::delay_ms(delay);
        }
        bus.set(0x10, 0)?;
        let mut mac = [0; 6];
        bus.control(0x13, 0, 0, &mut mac)?;
        if mac == [0; 6] || mac[0] & 1 != 0 {
            return None;
        }
        bus.with_mii(|| {
            bus.write_mii(4, 0x01e1)?; // 10/100, half/full, no pause
            bus.write_mii(0, 0x1200) // autonegotiation enable and restart
        })?;
        bus.control(0x12, 0x0c15, 0x12, &mut [])?;
        bus.set(0x10, 0x8a)?; // 2 KiB aggregate, broadcast and multicast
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

    pub(super) fn refresh(&self, old: u16) -> Option<u16> {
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
