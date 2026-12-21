//! Input-only HID game controllers for AVM. The USB worker owns all
//! physical I/O. Neither guest requests nor guest buffers reach the device.
mod lease;
mod report;
use super::{ControllerType, UsbDevice, UsbInterface, UsbSpeed};
use crate::sync::spinlock::Spinlock;
use alloc::vec::Vec;
use lease::{Lease, Packet};

const MAX_PADS: usize = 8;
struct Pad {
    token: u32,
    vid: u16,
    pid: u16,
    address: u8,
    controller: ControllerType,
    speed: UsbSpeed,
    ep: u8,
    max: u16,
    length: usize,
    toggle: u8,
    generation: u64,
    report: Vec<u8>,
    lease: Lease,
}
static PADS: Spinlock<Vec<Pad>> = Spinlock::new(Vec::new());
static NEXT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

pub(super) fn probe(dev: &UsbDevice, iface: &UsbInterface, desc: Vec<u8>) -> bool {
    let [ep] = iface.endpoints.as_slice() else {
        return false;
    };
    if dev.num_configs != 1
        || dev.interfaces.len() != 1
        || dev.address == 0
        || dev.address >= 127
        || dev.controller == ControllerType::Ehci
        || !matches!(dev.speed, UsbSpeed::Full | UsbSpeed::Low)
        || (iface.class, iface.subclass, iface.protocol, iface.alternate) != (3, 0, 0, 0)
        || !(0x81..=0x8f).contains(&ep.address)
        || ep.attributes != 3
        || ep.interval == 0
        || (dev.speed == UsbSpeed::Low && ep.max_packet_size > 8)
    {
        return false;
    }
    let Some(length) = report::input_bytes(&desc, ep.max_packet_size as usize) else {
        return false;
    };
    let mut pads = PADS.lock();
    if pads.len() >= MAX_PADS
        || pads
            .iter()
            .any(|p| p.address == dev.address && p.controller == dev.controller)
    {
        return false;
    }
    use core::sync::atomic::Ordering::Relaxed;
    let Ok(token) = NEXT.fetch_update(Relaxed, Relaxed, |i| i.checked_add(1)) else {
        return false;
    };
    pads.push(Pad {
        token,
        vid: dev.vendor_id,
        pid: dev.product_id,
        address: dev.address,
        controller: dev.controller,
        speed: dev.speed,
        ep: ep.address,
        max: ep.max_packet_size,
        length,
        toggle: 0,
        generation: 0,
        report: desc,
        lease: Lease::default(),
    });
    true
}

pub(super) fn disconnect(dev: &UsbDevice) {
    PADS.lock()
        .retain(|p| p.controller != dev.controller || p.address != dev.address);
}

pub(crate) fn cleanup_for_thread(tid: u32) {
    for pad in PADS.lock().iter_mut() {
        pad.lease.release(tid);
    }
}

pub(super) fn poll() {
    // All controller polling and hotplug callbacks run in the same worker.
    // Copy transfer parameters before I/O. A token never follows a replacement
    // device, even when it reconnects to the same port.
    for index in 0..MAX_PADS {
        let (token, generation, address, controller, speed, ep, max, mut toggle) = {
            let pads = PADS.lock();
            let Some(p) = pads.get(index) else { break };
            if p.lease.free() {
                continue;
            }
            (
                p.token,
                p.generation,
                p.address,
                p.controller,
                p.speed,
                p.ep,
                p.max,
                p.toggle,
            )
        };
        let mut bytes = [0u8; 64];
        let result = super::interrupt_in_transfer(
            address,
            controller,
            speed,
            ep,
            max,
            &mut toggle,
            &mut bytes[..max as usize],
        );
        let mut pads = PADS.lock();
        if let Some(p) = pads.get_mut(index).filter(|p| p.token == token) {
            p.toggle = toggle;
            if generation == p.generation && result == Ok(p.length) {
                p.lease.publish(Packet {
                    bytes,
                    length: p.length,
                });
            }
        }
    }
}

/// Syscall 623. Only the hypervisor can request a session. No operation
/// accepts a device address, raw endpoint, HID control packet or DMA pointer.
pub(crate) fn syscall(op: u32, token: u32, ptr: u64, len: u64) -> u32 {
    use crate::{syscall::handlers::helpers::copy_to_user_bytes, task::scheduler};
    let tid = scheduler::current_tid();
    let mut out = [0u8; 520];
    let size = {
        let mut pads = PADS.lock();
        if op == 0 {
            let mut size = 0;
            for p in pads.iter().filter(|p| p.lease.free()) {
                out[size..size + 4].copy_from_slice(&p.token.to_le_bytes());
                out[size + 4..size + 6].copy_from_slice(&p.vid.to_le_bytes());
                out[size + 6..size + 8].copy_from_slice(&p.pid.to_le_bytes());
                size += 8;
            }
            size
        } else {
            let Some(p) = pads.iter_mut().find(|p| p.token == token) else {
                return u32::MAX;
            };
            match op {
                1 if len >= 520 && p.generation < u64::MAX && p.lease.claim(tid) => {
                    p.generation += 1;
                    out[0..2].copy_from_slice(&p.vid.to_le_bytes());
                    out[2..4].copy_from_slice(&p.pid.to_le_bytes());
                    out[4] = p.length as u8;
                    out[8..8 + p.report.len()].copy_from_slice(&p.report);
                    8 + p.report.len()
                }
                2 if len >= 64 => match p.lease.take(tid) {
                    None => return u32::MAX,
                    Some(None) => return 0,
                    Some(Some(data)) => {
                        out[..data.length].copy_from_slice(&data.bytes[..data.length]);
                        data.length
                    }
                },
                3 if p.lease.release(tid) => return 0,
                _ => return u32::MAX,
            }
        }
    };
    if size == 0 || (len >= size as u64 && copy_to_user_bytes(ptr, &out[..size], size)) {
        return size as u32;
    }
    if op == 1 {
        if let Some(p) = PADS.lock().iter_mut().find(|p| p.token == token) {
            p.lease.release(tid);
        }
    }
    u32::MAX
}
