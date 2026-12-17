//! AMD VCN 3.x encode ring. The client's IB is addressed by VMID.
//! The completion word is instead owned by the kernel, in the ring's
//! system address space. Never accept its address from an application.
use super::{Device, Error, Queue, PAGE};
use core::sync::atomic::{fence, Ordering};

const SLOT: usize = 64;
const IB: u32 = 2;
const FENCE: u32 = 3;
const TRAP: u32 = 4;
const END: u32 = 1;

#[derive(Clone, Copy)]
pub struct Binding {
    pub vmid: u32,
    /// First page is a private IB. All following pages form the workspace.
    pub client_va: u64,
    pub completion_gpu_addr: u64,
    /// Empty encoder ring with pointers in dwords.
    pub ring_dwords: usize,
}

/// Adapter-owned mappings. One dedicated ring, pinned VMID, and one
/// outstanding job. The device owner retains sole control of MMIO.
///
/// # Safety
/// reserve must set up, flush and hold the VCN VM until all DMA stops.
/// The first page in client memory is IB storage, followed by the data.
/// The ring, rptr, completion word (initially zero) and doorbell must be
/// distinct, exclusively reserved and valid throughout this lease. All
/// mappings are coherent. Readbacks must be volatile or equivalent.
/// publish must order all DMA writes before notifying the encoder.
/// Quarantine must retain resources until the engine is quiescent.
pub unsafe trait Lease: Send {
    fn device(&self) -> Device;
    fn reserve(&mut self, bytes: usize) -> Result<Binding, Error>;
    fn client(&mut self) -> &mut [u8];
    /// Return the designated free slot, never a slice over active slots.
    fn slot(&mut self, offset_dw: usize) -> &mut [u32; SLOT];
    fn read_pointer(&self) -> usize;
    fn write_pointer(&self) -> usize;
    fn completion(&self) -> u32;
    fn publish(&mut self, write_dw: usize) -> Result<(), Error>;
    fn now_us(&self) -> u64;
    /// Wait for a trap or yield. Must always return within the timeout.
    fn wait_event(&mut self, timeout_us: u32) -> Result<(), Error>;
    fn quarantine(&mut self);
}

pub struct Native<L: Lease> {
    lease: L,
    bound: Option<Binding>,
    writer: usize,
    completed: u32,
    busy: bool,
    lost: bool,
}

impl<L: Lease> Native<L> {
    pub fn new(lease: L) -> Self {
        Self {
            lease,
            bound: None,
            writer: 0,
            completed: 0,
            busy: false,
            lost: false,
        }
    }
}

unsafe impl<L: Lease> Queue for Native<L> {
    fn device(&self) -> Device {
        self.lease.device()
    }

    fn bind(&mut self, bytes: usize) -> Result<u64, Error> {
        if self.lost || self.bound.is_some() || !self.device().compatible() {
            return Err(Error::Queue);
        }
        let size = bytes.checked_add(PAGE).ok_or(Error::Buffer)?;
        let b = self.lease.reserve(size)?;
        let n = b.ring_dwords;
        let w = self.lease.write_pointer();
        if !(1..=15).contains(&b.vmid)
            || !(2 * SLOT..=65536).contains(&n)
            || !n.is_power_of_two()
            || w >= n
            || w % SLOT != 0
            || self.lease.read_pointer() != w
            || self.lease.completion() != 0
            || b.client_va == 0
            || b.client_va % PAGE as u64 != 0
            || !b
                .client_va
                .checked_add(size as u64)
                .is_some_and(|end| end <= 1 << 47)
            || b.completion_gpu_addr == 0
            || b.completion_gpu_addr % 4 != 0
            || b.completion_gpu_addr >= 1 << 48
            || self.lease.client().len() < size
        {
            return Err(Error::Buffer);
        }
        self.writer = w;
        self.bound = Some(b);
        Ok(b.client_va + PAGE as u64)
    }

    fn memory(&mut self) -> &mut [u8] {
        if self.lost || self.busy || self.bound.is_none() {
            return &mut [];
        }
        &mut self.lease.client()[PAGE..]
    }

    unsafe fn submit(&mut self, words: &[u32], sequence: u32) -> Result<(), Error> {
        let b = self.bound.ok_or(Error::Queue)?;
        let next = (self.writer + SLOT) & (b.ring_dwords - 1);
        let reader = self.lease.read_pointer();
        if self.busy
            || self.lost
            || self.completed.checked_add(1) != Some(sequence)
            || words.is_empty()
            || words.len() > PAGE / 4
            || reader >= b.ring_dwords
            || (reader.wrapping_sub(self.writer + 1) & (b.ring_dwords - 1)) < SLOT
        {
            return Err(Error::Queue);
        }
        for (dst, word) in self.lease.client()[..PAGE].chunks_exact_mut(4).zip(words) {
            dst.copy_from_slice(&word.to_le_bytes());
        }
        let addr = b.client_va;
        let done = b.completion_gpu_addr;
        let slot = self.lease.slot(self.writer);
        slot.fill(0); // VCN_ENC_CMD_NO_OP
        slot[..11].copy_from_slice(&[
            IB,
            b.vmid,
            addr as u32,
            (addr >> 32) as u32,
            words.len() as u32,
            FENCE,
            done as u32,
            (done >> 32) as u32,
            sequence,
            TRAP,
            END,
        ]);
        fence(Ordering::Release);
        self.busy = true;
        self.lease.publish(next)?;
        self.writer = next;
        Ok(())
    }

    fn wait(&mut self, sequence: u32, timeout_us: u32) -> Result<(), Error> {
        if self.lost || !self.busy || self.completed.checked_add(1) != Some(sequence) {
            return Err(Error::Queue);
        }
        let start = self.lease.now_us();
        loop {
            let done = self.lease.completion();
            if done == sequence {
                fence(Ordering::Acquire);
                self.completed = done;
                self.busy = false;
                return Ok(());
            }
            if done != self.completed {
                return Err(Error::Queue);
            }
            let elapsed = self.lease.now_us().wrapping_sub(start);
            if elapsed >= u64::from(timeout_us) {
                return Err(Error::Timeout);
            }
            self.lease.wait_event(timeout_us - elapsed as u32)?;
        }
    }

    fn quarantine(&mut self) {
        if !self.lost {
            self.lost = true;
            self.lease.quarantine();
        }
    }
}

impl<L: Lease> Drop for Native<L> {
    fn drop(&mut self) {
        if self.busy {
            self.quarantine();
        }
    }
}
