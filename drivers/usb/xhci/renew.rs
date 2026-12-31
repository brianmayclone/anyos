// SPDX-License-Identifier: MIT
//! Reset a device that stays plugged in, and read anew what it is.
//!
//! The slot is given up and set up again. That retires all rings and leaves
//! nothing of what the device did before. It keeps its address and its port
//! number, by which the rest of the system knows it.
//!
//! Only the USB worker may call this. It also watches the ports, and a port in
//! reset looks to it like one whose device was pulled out.
use super::*;

/// Attempts, as some devices do not answer right after a reset
const ATTEMPTS: u32 = 3;
/// Nothing is in the port any more.
pub(in crate::drivers::usb) const EMPTY: &str = "xHCI: device disconnected";

pub(in crate::drivers::usb) fn renew(addr: u8) -> ResultHC<UsbDevice> {
    let device = talk::Device::find(addr)?;
    let (path, port, op, packet) = device.with(|ctrl, idx| {
        let slot = &ctrl.slots[idx];
        // The children of a hub would lose their way.
        if slot.hub_ports != 0 {
            return Err("xHCI: hubs cannot be reset alone");
        }
        Ok((slot.path, slot.port, ctrl.op_base, slot.packet))
    })?;
    device.give_up();
    let mut last = "xHCI: reset failed";
    for _ in 0..ATTEMPTS {
        let speed = match path.depth {
            0 => reset_port(op, path.root),
            _ => crate::drivers::usb::hub::reset_child(port).map(psi),
        };
        let speed = match speed {
            Ok(speed) => speed,
            Err(error) => {
                last = error;
                continue;
            }
        };
        settle_ms(RECOVERY_MS);
        match setup::attach(device.host, path, speed, Some(addr), Some(packet)) {
            Ok(device) => return Ok(device),
            Err(error) => last = error,
        }
    }
    Err(last)
}

pub(super) fn psi(speed: UsbSpeed) -> u32 {
    match speed {
        UsbSpeed::Low => PSI_LOW,
        UsbSpeed::Full => PSI_FULL,
        UsbSpeed::High => PSI_HIGH,
        UsbSpeed::Super => PSI_SUPER,
    }
}

/// Reset a port of the controller itself. Returns the speed of its device.
fn reset_port(op: u64, port: u8) -> ResultHC<u32> {
    let off = portsc_off(port);
    if rd32(op, off) & PORTSC_CCS == 0 {
        return Err(EMPTY);
    }
    wr32(op, off, PORTSC_PP | PORTSC_PR);
    for _ in 0..200 {
        settle_ms(1);
        let status = rd32(op, off);
        if status & PORTSC_CCS == 0 {
            // The worker finds the change of the connection by itself.
            return Err(EMPTY);
        }
        if status & (PORTSC_PR | PORTSC_PED) == PORTSC_PED {
            wr32(op, off, PORTSC_PP | status & (PORTSC_WRC | PORTSC_PRC | PORTSC_PEC));
            return Ok((status & PORTSC_SPEED_MASK) >> PORTSC_SPEED_SHIFT);
        }
    }
    Err("xHCI: port reset timeout")
}
