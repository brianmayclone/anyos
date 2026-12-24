//! Interrupt IN endpoints that stay queued while their device has no data.
//! The controller asks each device once per frame and the CPU only looks at
//! the result. One page holds a queue head, a descriptor and a buffer per slot.

use super::{
    make_token, UhciQh, UhciTd, LP_QH, LP_TERMINATE, PID_IN, TD_ACTIVE, TD_ERR_MASK, TD_LOW_SPEED,
    TD_NAK,
};
use core::ptr::{addr_of, addr_of_mut, copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

const SLOTS: usize = 16;
const STRIDE: u64 = 128;
const TD: u64 = 32;
const BUFFER: u64 = 64;
const PACKET: u16 = 64;
/// Nobody polls a device that is gone.
const IDLE_MS: u32 = 1000;
/// The controller may use an unlinked descriptor until its frame ends.
const SETTLE_MS: u32 = 2;

#[derive(Clone, Copy, PartialEq)]
struct Endpoint {
    address: u8,
    number: u8,
    low_speed: bool,
    length: u16,
}
#[derive(Clone, Copy)]
enum Slot {
    Free,
    /// Taken out of the schedule at this time
    Settling(u32),
    Queued { endpoint: Endpoint, toggle: u8, polled: u32 },
}

#[derive(Clone, Copy)]
pub(super) struct Slots {
    base: u64,
    slots: [Slot; SLOTS],
}

impl Slots {
    /// Takes a page below 4 GiB for the life of the controller.
    pub(super) unsafe fn new(base: u64) -> Self {
        core::ptr::write_bytes(crate::memory::physmap::ptr::<u8>(base), 0, 4096);
        let new = Self { base, slots: [Slot::Free; SLOTS] };
        for i in 0..SLOTS {
            let next = if i + 1 == SLOTS { LP_TERMINATE } else { new.at(i + 1) as u32 | LP_QH };
            (*crate::memory::physmap::ptr::<UhciQh>(new.at(i))).head_link = next;
            write_volatile(new.element(i), LP_TERMINATE);
        }
        new
    }
    /// Link to the first queue head, for the end of the regular schedule
    pub(super) fn link(&self) -> u32 {
        self.base as u32 | LP_QH
    }
    fn at(&self, i: usize) -> u64 {
        self.base + i as u64 * STRIDE
    }
    fn element(&self, i: usize) -> *mut u32 {
        unsafe { addr_of_mut!((*crate::memory::physmap::ptr::<UhciQh>(self.at(i))).element_link) }
    }

    fn queue(&mut self, i: usize, endpoint: Endpoint, toggle: u8, now: u32) {
        let at = self.at(i) + TD;
        let td = crate::memory::physmap::ptr::<UhciTd>(at);
        let speed = if endpoint.low_speed { TD_LOW_SPEED } else { 0 };
        unsafe {
            (*td).link_ptr = LP_TERMINATE;
            (*td).token =
                make_token(PID_IN, endpoint.address, endpoint.number, toggle, endpoint.length);
            (*td).buffer_ptr = (self.at(i) + BUFFER) as u32;
            write_volatile(addr_of_mut!((*td).ctrl_status), TD_ACTIVE | speed | (3 << 27));
            fence(Ordering::Release);
            write_volatile(self.element(i), at as u32);
        }
        self.slots[i] = Slot::Queued { endpoint, toggle, polled: now };
    }
    fn remove(&mut self, i: usize, now: u32) {
        unsafe { write_volatile(self.element(i), LP_TERMINATE) };
        self.slots[i] = Slot::Settling(now);
    }

    /// Number of bytes received, zero if the device has nothing new
    pub(super) fn poll(
        &mut self,
        now: u32,
        address: u8,
        low_speed: bool,
        number: u8,
        length: u16,
        toggle: &mut u8,
        out: &mut [u8],
    ) -> Result<usize, &'static str> {
        if !(1..=PACKET).contains(&length) {
            return Err("invalid UHCI interrupt packet size");
        }
        let wanted = Endpoint { address, number: number & 0xf, low_speed, length };
        let mut own = None;
        for i in 0..SLOTS {
            match self.slots[i] {
                Slot::Queued { endpoint: e, toggle: t, polled } => {
                    if (e.address, e.number) == (wanted.address, wanted.number) {
                        // Another device got the address, or the endpoint was reset.
                        if e == wanted && t == *toggle & 1 {
                            own = Some(i);
                        } else {
                            self.remove(i, now);
                        }
                    } else if now.wrapping_sub(polled) > IDLE_MS {
                        self.remove(i, now);
                    }
                }
                Slot::Settling(since) if now.wrapping_sub(since) >= SETTLE_MS => {
                    self.slots[i] = Slot::Free;
                }
                _ => {}
            }
        }
        let Some(i) = own else {
            if let Some(i) = self.slots.iter().position(|s| matches!(s, Slot::Free)) {
                self.queue(i, wanted, *toggle & 1, now);
            } else if !self.slots.iter().any(|s| matches!(s, Slot::Settling(_))) {
                return Err("too many UHCI interrupt endpoints");
            }
            return Ok(0);
        };
        if let Slot::Queued { polled, .. } = &mut self.slots[i] {
            *polled = now;
        }
        let td = crate::memory::physmap::ptr::<UhciTd>(self.at(i) + TD);
        let status = unsafe { read_volatile(addr_of!((*td).ctrl_status)) };
        if status & TD_ACTIVE != 0 {
            return Ok(0);
        }
        if status & (TD_ERR_MASK & !TD_NAK) != 0 {
            self.remove(i, now);
            return Err("interrupt transfer error");
        }
        // The controller finishes the queue head after the descriptor.
        if unsafe { read_volatile(self.element(i)) } & LP_TERMINATE == 0 {
            return Ok(0);
        }
        fence(Ordering::Acquire);
        let received = ((status + 1) & 0x7ff) as usize;
        let count = received.min(length as usize).min(out.len());
        unsafe { copy_nonoverlapping(crate::memory::physmap::ptr::<u8>(self.at(i) + BUFFER), out.as_mut_ptr(), count) };
        *toggle = (*toggle & 1) ^ 1;
        self.queue(i, wanted, *toggle, now);
        Ok(count)
    }
}
