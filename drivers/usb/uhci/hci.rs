//! Non-blocking, dedicated full-speed UHCI queues for USB Bluetooth.
//! The existing synchronous schedule owns QH[0], TDs at +256 and the low
//! half of the transfer buffer. These two queues use disjoint permanent
//! storage. A NAK leaves the interrupt TD active without spinning the CPU.

use super::{
    make_token, UhciQh, UhciTd, LP_DEPTH, LP_QH, LP_TERMINATE, PID_IN, PID_OUT, PID_SETUP,
    TD_ACTIVE, TD_ERR_MASK, TD_NAK,
};
use crate::drivers::usb::SetupPacket;
use core::ptr::{addr_of_mut, copy_nonoverlapping, read_volatile, write_volatile};
use core::sync::atomic::{fence, Ordering};

const COMMAND_QH: u64 = 16;
const EVENT_QH: u64 = 32;
const EVENT_TD: u64 = 64;
const EVENT_BUFFER: u64 = 128; // up to 64 bytes
pub(super) const COMMAND_TD: u64 = 2048; // up to 35 * 32 bytes
const SETUP: u64 = 3200;
const PAYLOAD: u64 = 3264;

pub(crate) struct Pipes {
    qh: u64,
    data: u64,
    count: usize,
}

impl Pipes {
    // All accesses are from the USB kernel thread or during controller
    // initialisation. The controller owns these two low DMA pages for life.
    pub(super) fn new(qh: u64, data: u64) -> Self {
        Self { qh, data, count: 0 }
    }

    /// Link these queues behind the regular schedule before starting the HC.
    /// `next` is what follows them.
    pub(super) unsafe fn initialize(&self, next: u32) {
        self.stop();
        (*crate::memory::physmap::ptr::<UhciQh>(self.qh)).head_link = (self.qh + COMMAND_QH) as u32 | LP_QH;
        (*crate::memory::physmap::ptr::<UhciQh>(self.qh + COMMAND_QH)).head_link = (self.qh + EVENT_QH) as u32 | LP_QH;
        (*crate::memory::physmap::ptr::<UhciQh>(self.qh + EVENT_QH)).head_link = next;
    }

    fn link(&self, offset: u64) -> *mut u32 {
        unsafe { addr_of_mut!((*crate::memory::physmap::ptr::<UhciQh>(self.qh + offset)).element_link) }
    }

    pub(crate) fn stop(&self) {
        unsafe {
            write_volatile(self.link(COMMAND_QH), LP_TERMINATE);
            write_volatile(self.link(EVENT_QH), LP_TERMINATE);
        }
    }

    pub(crate) fn command(&mut self, addr: u8, mps: u16, setup: SetupPacket, bytes: &[u8]) {
        assert!(matches!(mps, 8 | 16 | 32 | 64) && bytes.len() <= 258);
        assert!(setup.bm_request_type & 0x80 == 0 && setup.w_length as usize == bytes.len());
        let td_base = self.data + COMMAND_TD;
        self.count = bytes.len().div_ceil(mps as usize) + 2;
        unsafe {
            write_volatile(crate::memory::physmap::ptr::<SetupPacket>(self.data + SETUP), setup);
            copy_nonoverlapping(
                bytes.as_ptr(),
                crate::memory::physmap::ptr::<u8>(self.data + PAYLOAD),
                bytes.len(),
            );
            for i in 0..self.count {
                let td = crate::memory::physmap::ptr::<UhciTd>(td_base).add(i);
                let last = i + 1 == self.count;
                let (pid, toggle, len, buffer) = if i == 0 {
                    (PID_SETUP, 0, 8, self.data + SETUP)
                } else if last {
                    (PID_IN, 1, 0, 0)
                } else {
                    let offset = (i - 1) * mps as usize;
                    (
                        PID_OUT,
                        (i & 1) as u8,
                        (bytes.len() - offset).min(mps as usize) as u16,
                        self.data + PAYLOAD + offset as u64,
                    )
                };
                (*td).link_ptr = if last {
                    LP_TERMINATE
                } else {
                    td.add(1) as u32 | LP_DEPTH
                };
                (*td).token = make_token(pid, addr, 0, toggle, len);
                (*td).buffer_ptr = buffer as u32;
                (*td).ctrl_status = TD_ACTIVE | (3 << 27);
            }
            fence(Ordering::Release);
            write_volatile(self.link(COMMAND_QH), td_base as u32);
        }
    }

    fn completion(td: *const UhciTd) -> Result<Option<usize>, &'static str> {
        let status = unsafe { read_volatile(core::ptr::addr_of!((*td).ctrl_status)) };
        if status & TD_ACTIVE != 0 {
            return Ok(None);
        }
        if status & (TD_ERR_MASK & !TD_NAK) != 0 {
            return Err("USB transfer error");
        }
        fence(Ordering::Acquire);
        Ok(Some(((status + 1) & 0x7ff) as usize))
    }

    pub(crate) fn command_done(&self) -> Result<bool, &'static str> {
        let base = crate::memory::physmap::ptr::<UhciTd>(self.data + COMMAND_TD);
        for i in 0..self.count {
            let td = unsafe { base.add(i) };
            let Some(transferred) = Self::completion(td)? else {
                return Ok(false);
            };
            let expected = unsafe { (((*td).token >> 21) + 1) & 0x7ff };
            if transferred != expected as usize {
                return Err("short control OUT");
            }
        }
        // The HC writes the terminate bit after it completes the last TD.
        Ok(unsafe { read_volatile(self.link(COMMAND_QH)) & LP_TERMINATE != 0 })
    }

    pub(crate) fn listen(&self, addr: u8, ep: u8, toggle: u8, len: u16) {
        assert!((1..=64).contains(&len));
        let td = crate::memory::physmap::ptr::<UhciTd>(self.qh + EVENT_TD);
        unsafe {
            (*td).link_ptr = LP_TERMINATE;
            (*td).token = make_token(PID_IN, addr, ep, toggle, len);
            (*td).buffer_ptr = (self.qh + EVENT_BUFFER) as u32;
            (*td).ctrl_status = TD_ACTIVE | (3 << 27);
            fence(Ordering::Release);
            write_volatile(self.link(EVENT_QH), td as u32);
        }
    }

    pub(crate) fn event(&self, dst: &mut [u8]) -> Result<Option<usize>, &'static str> {
        let td = crate::memory::physmap::ptr::<UhciTd>(self.qh + EVENT_TD);
        let Some(len) = Self::completion(td)? else {
            return Ok(None);
        };
        if unsafe { read_volatile(self.link(EVENT_QH)) } & LP_TERMINATE == 0 {
            return Ok(None);
        }
        if len > 64 || len > dst.len() {
            return Err("oversized interrupt IN");
        }
        unsafe {
            copy_nonoverlapping(crate::memory::physmap::ptr::<u8>(self.qh + EVENT_BUFFER), dst.as_mut_ptr(), len);
        }
        Ok(Some(len))
    }
}
