//! Bursts that the host cuts into segments, or passes on uncut to another
//! guest. One burst takes a chain of the send buffers.
use super::*;
use crate::net::large;

const NEEDS_CHECKSUM: u8 = 1;
const TCP_V4: u8 = 1;
const TCP_V6: u8 = 4;
const BUFFER: usize = 4096;
/// Buffers of the largest burst.
const CHAIN: usize = (large::MOST + 128).div_ceil(BUFFER);

/// The header in front of the frame.
fn describe(layout: large::Layout, headers: usize, mss: u16) -> [u8; VIRTIO_NET_HDR_SIZE] {
    let mut out = [0u8; VIRTIO_NET_HDR_SIZE];
    out[0] = NEEDS_CHECKSUM;
    out[1] = if layout.ipv6 { TCP_V6 } else { TCP_V4 };
    for (field, value) in [(2, headers as u16), (4, mss), (6, layout.tcp as u16), (8, 16)] {
        out[field..field + 2].copy_from_slice(&value.to_le_bytes());
    }
    out
}

impl VirtioNet {
    pub(super) fn cuts_bursts(&self) -> bool {
        self.features & BURSTS == BURSTS
    }

    pub(super) fn transmit_burst(&mut self, headers: &[u8], payload: &[u8], mss: u16) -> bool {
        self.pump_tx();
        let Some(layout) = large::layout(headers) else { return false };
        let count = (VIRTIO_NET_HDR_SIZE + headers.len() + payload.len()).div_ceil(BUFFER);
        // Frames that wait go first.
        if !self.cuts_bursts() || count > CHAIN || !self.pending_tx.is_empty()
            || self.tx_free_slots.len() < count
        {
            return false;
        }
        // The host expects the length in the sum over the addresses.
        let mut head = [0u8; 74];
        let head = &mut head[..headers.len()];
        head.copy_from_slice(headers);
        let field = layout.tcp + 16;
        let sum = u16::from_be_bytes([head[field], head[field + 1]]) as u32
            + (headers.len() - layout.tcp + payload.len()) as u32;
        head[field..field + 2].copy_from_slice(&crate::net::checksum::fold(sum).to_be_bytes());

        let mut parts = [(0u64, 0u32); CHAIN];
        let mut slots = [INVALID_BUFFER_SLOT; CHAIN];
        let mut rest = payload;
        for n in 0..count {
            let Some(slot) = self.tx_free_slots.pop_front() else { break };
            slots[n] = slot;
            let buffer = self.tx_bufs_virt[slot as usize] as *mut u8;
            let mut used = 0;
            let mut put = |bytes: &[u8]| {
                unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer.add(used), bytes.len()) };
                used += bytes.len();
                BUFFER - used
            };
            let mut room = BUFFER;
            if n == 0 {
                put(&describe(layout, headers.len(), mss));
                room = put(head);
            }
            let (part, next) = rest.split_at(rest.len().min(room));
            rest = next;
            put(part);
            parts[n] = (self.tx_bufs_phys[slot as usize], used as u32);
        }
        let Some(id) = self.transmitq.push(&parts[..count], &[]) else {
            self.tx_free_slots.extend(&slots[..count]);
            return false;
        };
        self.tx_desc_to_slot[id as usize] = slots[0];
        for pair in slots[..count].windows(2) {
            self.tx_next_slot[pair[0] as usize] = pair[1];
        }
        self.tx_in_flight += 1;
        self.vdev.notify_queue(1);
        true
    }
}
