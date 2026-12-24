// SPDX-License-Identifier: MIT
//! Bursts that the controller cuts into segments (TCP segmentation offload).
//! A context descriptor describes the headers, data descriptors follow.
use super::*;
use crate::net::large;

const REPORT: u32 = 1 << 27;
const EXTENDED: u32 = 1 << 29;
const SEGMENT: u32 = 1 << 26;
const FRAME_CHECK: u32 = 1 << 25;
const LAST: u32 = 1 << 24;
/// In a context descriptor bits 24 and 25 name the protocols.
const TCP: u32 = 1 << 24;
const IPV4: u32 = 1 << 25;
const DATA: u32 = 1 << 20;
const INSERT_IP: u32 = 1 << 8;
const INSERT_TCP: u32 = 1 << 9;

/// The four words of the context descriptor.
fn context(layout: large::Layout, headers: usize, payload: usize, mss: u16) -> [u32; 4] {
    let ip = large::ETHERNET as u32;
    let tcp = layout.tcp as u32;
    let first = if layout.ipv6 { ip } else { ip | (ip + 10) << 8 | (tcp - 1) << 16 };
    let family = if layout.ipv6 { 0 } else { IPV4 };
    [
        first,
        tcp | (tcp + 16) << 8,
        payload as u32 | TCP | family | SEGMENT | REPORT | EXTENDED,
        (headers as u32) << 8 | (mss as u32) << 16,
    ]
}

impl E1000 {
    /// The PCIe controller has trouble with this at 10 and 100 Mbit/s.
    pub(super) fn cuts_bursts(&self) -> bool {
        !self.pcie || unsafe { mmio_read(self.mmio_base, REG_STATUS) } >> 6 & 3 == 2
    }

    pub(super) fn transmit_burst(&mut self, headers: &[u8], payload: &[u8], mss: u16) -> bool {
        let Some(layout) = large::layout(headers) else { return false };
        let total = headers.len() + payload.len();
        let count = 1 + total.div_ceil(RX_BUFFER_SIZE);
        let start = self.tx_tail as usize;
        // The controller works in order: when the last one is free, all are.
        // One stays free, otherwise a full ring looks empty.
        if count + 1 >= NUM_TX_DESC || !self.free((start + count) % NUM_TX_DESC) {
            return false;
        }
        for (i, word) in context(layout, headers.len(), payload.len(), mss).into_iter().enumerate() {
            unsafe { core::ptr::write_volatile((self.tx.descriptor(start) as *mut u32).add(i), word) };
        }
        let mut rest = payload;
        for n in 1..count {
            let at = (start + n) % NUM_TX_DESC;
            let buffer = self.tx.buffer_ptr(at);
            let mut used = 0;
            if n == 1 {
                unsafe { core::ptr::copy_nonoverlapping(headers.as_ptr(), buffer, headers.len()) };
                used = headers.len();
                // The controller fills these in for each segment.
                let ip = large::ETHERNET;
                let fields = if layout.ipv6 { [ip + 4, ip + 4] } else { [ip + 2, ip + 10] };
                for field in fields {
                    unsafe { core::ptr::write_bytes(buffer.add(field), 0, 2) };
                }
            }
            let (part, next) = rest.split_at(rest.len().min(RX_BUFFER_SIZE - used));
            rest = next;
            unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), buffer.add(used), part.len()) };
            used += part.len();
            let last = if n + 1 == count { LAST } else { 0 };
            let insert = if layout.ipv6 { INSERT_TCP } else { INSERT_TCP | INSERT_IP };
            let descriptor = self.tx.descriptor(at) as *mut u32;
            unsafe {
                (*self.tx.descriptor(at)).buffer_addr = self.tx.buffer_address(at);
                let command = DATA | FRAME_CHECK | SEGMENT | REPORT | EXTENDED | last;
                core::ptr::write_volatile(descriptor.add(2), used as u32 | command);
                core::ptr::write_volatile(descriptor.add(3), insert);
            }
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        self.tx_packets += payload.len().div_ceil(mss as usize) as u64;
        self.tx_bytes += total as u64;
        self.tx_tail = ((start + count) % NUM_TX_DESC) as u16;
        unsafe { mmio_write(self.mmio_base, REG_TDT, self.tx_tail as u32) };
        true
    }

    fn free(&self, index: usize) -> bool {
        let status = unsafe { core::ptr::read_volatile(&(*self.tx.descriptor(index)).status) };
        status & TDESC_STA_DD != 0
    }
}

pub(super) fn cuts_bursts() -> bool {
    E1000_STATE.lock().as_ref().is_some_and(E1000::cuts_bursts)
}

pub(super) fn transmit(headers: &[u8], payload: &[u8], mss: u16) -> bool {
    E1000_STATE.lock().as_mut().is_some_and(|e| e.transmit_burst(headers, payload, mss))
}
