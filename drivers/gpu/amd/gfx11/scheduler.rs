// SPDX-License-Identifier: MIT
//! Serialized GC11 MES 11.0 scheduler ring 0. See AMD mes_v11_0.c:
//! WPtr and doorbell are 64-bit dword counters, RPtr is the low dword.
//! MES ring units differ from the packet counters on the AQL user ring.
use super::{Adapter, Batch, Binding, Error, Queue};
use core::{
    ptr::{read_volatile, write_volatile},
    sync::atomic::{fence, Ordering},
};

#[derive(Clone, Copy)]
pub(crate) struct Mapping {
    pub adapter: Adapter,
    pub version: u32,
    pub ring: usize,
    pub dwords: u32,
    pub read: usize,
    pub write: usize,
    pub doorbell: usize,
    pub doorbell_dword: u32,
    pub status: usize,
    pub status_vm0: u64,
}

/// Privileged scheduler resources for one prepared queue.
///
/// # Safety
/// The owner has booted authenticated MES firmware, installed its resources,
/// isolated the VM, invalidated stale translations, and exclusively owns both
/// the idle scheduler ring and the prepared AQL arena for the entire lease.
/// The CPU addresses must name disjoint, aligned, coherent kernel mappings
/// of the specified lengths. The status page must correspond to status_vm0.
/// Only doorbell is MMIO, a reserved 64-bit MES register. The scheduler does
/// not use this private status page for other jobs. quarantine() must stop
/// DMA or retain **all** the mappings through device teardown. Dropping this
/// owner without successful retirement must preserve those pins as well.
pub(crate) unsafe trait Owner {
    fn mapping(&self) -> Mapping;
    fn micros(&self) -> u64;
    fn faulted(&self) -> bool;
    fn dispatch_idle(&self) -> bool;
    fn quarantine(&mut self);
}

impl Mapping {
    fn validate(self, q: &Queue) -> Result<(), Error> {
        if self.adapter != q.window.adapter
            || self.version != q.window.scheduler_version
            || self.status_vm0 != q.window.status_vm0
        {
            return Err(Error::Device);
        }
        if !(1024..=65536).contains(&self.dwords)
            || !self.dwords.is_power_of_two()
            || self.doorbell_dword == 0
            || self.doorbell_dword >= 1 << 26
            || self.doorbell_dword & 1 != 0
            || self.doorbell_dword == q.doorbell
        {
            return Err(Error::Mapping);
        }
        let ranges = [
            (
                q.binding.ring,
                super::super::super::glass_queue::BYTES,
                4096,
            ),
            (q.binding.doorbell, 8, 8),
            (self.ring, self.dwords as usize * 4, 4096),
            (self.read, 4, 4),
            (self.write, 8, 8),
            (self.doorbell, 8, 8),
            (self.status, 4096, 4096),
        ];
        for (i, &(p, size, align)) in ranges.iter().enumerate() {
            let end = p.checked_add(size).ok_or(Error::Mapping)?;
            if p == 0 || p % align != 0 || ranges[..i].iter().any(|&(a, n, _)| p < a + n && a < end)
            {
                return Err(Error::Mapping);
            }
        }
        Ok(())
    }
}

#[must_use = "retire the MES queue before releasing the assignment"]
pub(crate) struct Active<C: Owner> {
    owner: C,
    map: Mapping,
    queue: Queue,
    producer: u64,
    sequence: u32,
    live: bool,
}
impl Queue {
    /// Only hand a binding to the shader verifier after *both* completions.
    /// The caller still has to dispatch and read back a real test job.
    ///
    /// # Safety
    /// The caller must pass the owner that prepared this exact queue including
    /// the process, gang, VM, PASID, MQD and AQL allocations. CPU aliases of
    /// the writable arena must have ended before this handoff.
    pub(crate) unsafe fn activate<C: Owner>(
        self,
        owner: C,
        sequence: u32,
    ) -> Result<Active<C>, Error> {
        let map = owner.mapping();
        map.validate(&self)?;
        if sequence == 0 || sequence == u32::MAX || owner.faulted() {
            return Err(Error::Device);
        }
        let producer = unsafe { read_volatile(map.write as *const u64) };
        if producer % 64 != 0 || producer.checked_add(256).is_none() {
            return Err(Error::Mapping);
        }
        let add = self.add(sequence).ok_or(Error::Device)?;
        let mut active = Active {
            owner,
            map,
            queue: self,
            producer,
            sequence,
            live: true,
        };
        active.issue(&add)?;
        Ok(active)
    }
}
impl<C: Owner> Active<C> {
    pub(crate) fn binding(&self) -> Option<Binding> {
        (!self.owner.faulted()).then_some(self.queue.binding)
    }
    pub(crate) fn retire(mut self) -> Result<(), Error> {
        if !self.owner.dispatch_idle() {
            return Err(Error::Fault);
        }
        let remove = self.queue.remove(self.sequence + 1).ok_or(Error::Device)?;
        self.issue(&remove)?;
        self.live = false;
        Ok(())
    }

    fn issue(&mut self, batch: &Batch) -> Result<(), Error> {
        let m = self.map;
        let next = self.producer + batch.words.len() as u64;
        let start = self.owner.micros();
        let ack = m.status as *mut u64;
        let seq = (m.status + 64) as *mut u64;
        if self.owner.faulted() {
            return Err(Error::Fault);
        }
        // The entire ring must be idle. No allocator may race this writer.
        // SAFETY: Owner keeps all validated mappings pinned and exclusive.
        unsafe {
            if read_volatile(m.write as *const u64) != self.producer
                || read_volatile(m.read as *const u32) != self.producer as u32
            {
                return Err(Error::Readback);
            }
            write_volatile(ack, 0);
            write_volatile(seq, 0);
            for (i, &word) in batch.words.iter().enumerate() {
                let at = ((self.producer as usize).wrapping_add(i)) & (m.dwords as usize - 1);
                write_volatile((m.ring as *mut u32).add(at), word)
            }
            fence(Ordering::Release);
            if self.owner.faulted() {
                return Err(Error::Fault);
            }
            write_volatile(m.write as *mut u64, next);
            fence(Ordering::SeqCst);
            write_volatile(m.doorbell as *mut u64, next);
        }
        // Limit polling even with a stalled time source. No lock release,
        // queue reuse or automatic resubmission on a missing acknowledgement.
        for _ in 0..8_000_000 {
            if self.owner.faulted() {
                return Err(Error::Fault);
            }
            if self.owner.micros().wrapping_sub(start) >= 2_100_000 {
                break;
            }
            let done = unsafe { read_volatile(seq) };
            if done != 0 {
                fence(Ordering::Acquire);
                if !batch.complete(unsafe { read_volatile(ack) }, done)
                    || unsafe { read_volatile(m.write as *const u64) } != next
                {
                    return Err(Error::Readback);
                }
                if unsafe { read_volatile(m.read as *const u32) } == next as u32 {
                    self.producer = next;
                    return Ok(());
                }
            }
            core::hint::spin_loop();
        }
        Err(Error::Timeout)
    }
}
impl<C: Owner> Drop for Active<C> {
    fn drop(&mut self) {
        if self.live {
            self.owner.quarantine()
        }
    }
}
