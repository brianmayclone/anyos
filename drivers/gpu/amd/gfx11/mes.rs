//! GC11 Micro Engine Scheduler frames. All input addresses here belong
//! to the privileged owner, never to a user process or a guest. See
//! tests/graphics/amd.md for the AMD MES v11 field layout and units.
#[path = "scheduler.rs"]
pub(crate) mod scheduler;
use super::super::{
    glass_queue::{Error, Resources, COUNTERS, MQD, VA},
    interval,
    radeon::Inventory,
    Adapter, Binding,
};

/// One controller assignment. All VM0 pages are distinct, pinned and
/// coherent. The v2 counter alias must map the queue's counter page,
/// read-only to the scheduler. No alias is needed by MES API v1.
#[derive(Clone, Copy)]
pub(crate) struct Context {
    pub adapter: Adapter,
    pub scheduler_version: u32,
    pub pasid: u16,
    pub process_vm0: u64,
    pub gang_vm0: u64,
    pub counters_vm0: Option<u64>,
    pub status_vm0: u64,
    pub vm_control: u32,
}

/// A normal-priority AQL assignment. Only construct this after preparing
/// the MQD and root together for the same, privately owned GC11 adapter.
pub(crate) struct Queue {
    binding: Binding,
    root: u64,
    mqd: u64,
    window: Context,
    doorbell: u32,
    producer: u64,
}

pub(crate) struct Batch {
    // A second frame confirms that the scheduler passed this request.
    pub words: [u32; 128],
    sequence: u32,
}

fn put(out: &mut [u32], i: usize, value: u64) {
    out[i] = value as u32;
    out[i + 1] = (value >> 32) as u32;
}

impl Batch {
    /// The owner clears both completion slots before submitting the
    /// frames together and reads them with acquire ordering. Never use a
    /// timed-out slot again until the owner has retired the DMA mapping.
    pub fn complete(&self, ack: u64, sequence: u64) -> bool {
        ack == 1 && sequence == u64::from(self.sequence)
    }
}

impl Queue {
    pub fn prepare(
        arena: &mut [u8],
        device: Inventory,
        resources: Resources,
        vmid: u8,
        window: Context,
    ) -> Result<Self, Error> {
        if device.adapter() != window.adapter
            || window.pasid == 0
            || window.vm_control == 0
            || window.vm_control == u32::MAX
        {
            return Err(Error::Device);
        }
        let api = (window.scheduler_version >> 12) & 0xfff;
        let producer = match (api, window.counters_vm0) {
            (1, None) => VA + COUNTERS as u64,
            (2, Some(page)) if page != 0 => page,
            _ => return Err(Error::Device),
        };
        let pages = [
            resources.mqd_vm0,
            window.process_vm0,
            window.gang_vm0,
            window.status_vm0,
            window.counters_vm0.unwrap_or(0),
        ];
        for i in 0..if api == 1 { 4 } else { 5 } {
            if !interval(pages[i], 4096, 4096) || pages[..i].contains(&pages[i]) {
                return Err(Error::Mapping);
            }
        }
        let (binding, root) = super::prepare_glass(arena, device, resources, vmid)?;
        Ok(Self {
            binding,
            root,
            mqd: resources.mqd_vm0,
            window,
            doorbell: resources.bell_dword,
            producer,
        })
    }

    /// The owner must use fresh, nonzero sequence numbers on a serialized
    /// ring. The VM bounds are inclusive page numbers. MQD and GCVM page
    /// tables sit outside this address space.
    pub fn add(&self, sequence: u32) -> Option<Batch> {
        let mut frame = self.frames(2, 37, sequence)?;
        let w = &mut frame.words;
        w[1] = self.window.pasid.into();
        put(w, 2, self.root);
        put(w, 6, ((VA + MQD as u64) >> 12) - 1);
        put(w, 8, 100_000); // 10 ms in 100 ns units
        put(w, 10, self.window.process_vm0);
        put(w, 12, 10_000); // 1 ms
        put(w, 14, self.window.gang_vm0);
        w[16] = 1;
        w[17] = 1;
        w[18] = self.doorbell;
        put(w, 19, self.mqd);
        put(w, 21, self.producer);
        w[27] = 1; // Compute
        w[29] = self.binding.slots * 16; // AQL ring length in dwords
        w[35] = self.window.vm_control;
        w[36] = (1 << 9) | (1 << 11); // process context and AQL, no traps or debug flags
        Some(frame)
    }

    pub fn remove(&self, sequence: u32) -> Option<Batch> {
        let mut frame = self.frames(3, 5, sequence)?;
        frame.words[1] = self.doorbell;
        put(&mut frame.words, 2, self.window.gang_vm0);
        Some(frame)
    }

    fn frames(&self, opcode: u32, status: usize, sequence: u32) -> Option<Batch> {
        if sequence == 0 {
            return None;
        }
        let mut words = [0; 128];
        let header = |op: u32| (64 << 12) | (op << 4) | 1;
        words[0] = header(opcode);
        put(&mut words, status, self.window.status_vm0);
        put(&mut words, status + 2, 1);
        words[64] = header(11); // QUERY_SCHEDULER_STATUS
        put(&mut words, 66, self.window.status_vm0 + 64);
        put(&mut words, 68, sequence.into());
        Some(Batch { words, sequence })
    }
}
