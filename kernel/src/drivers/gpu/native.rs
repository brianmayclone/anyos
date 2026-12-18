//! Native compute interface for PCI adapters. The GPU mutex serializes
//! operations. No BAR mappings, shader binaries or user pointers cross here.
use alloc::{boxed::Box, vec::Vec};
use libgpu_abi::{
    ComputeInfo, Gemv, INFO_FIRMWARE_SCANOUT, INFO_PCI, MAX_COMPUTE_UPLOAD, NATIVE_OPS,
};

const PROCESS_BUDGET: u32 = 256 << 20;
const MAX_HANDLES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Adapter {
    pub pci_id: u32,
    pub location: u32,
}

/// A vendor driver may publish an engine only after validating the operations
/// against hardware, including DMA completion and error recovery. All transfers
/// must finish before returning. Drop must retire all outstanding device work.
pub trait GlassEngine: Send {
    fn adapter(&self) -> Adapter;
    fn render(&mut self, width: u32, height: u32, scene: &[u32], frost: &mut [u32],
              params: &[u32; 12]) -> bool;
}

pub trait Engine: Send {
    fn adapter(&self) -> Adapter;
    fn caps(&self) -> u32;
    fn upload(&mut self, data: &[u8]) -> Option<Box<dyn Resident>>;
    fn grid(&mut self, _job: libgpu_abi::Grid<'_>, _data: &mut [u8]) -> bool { false }
}

/// Opaque, immutable device allocation. The driver releases the allocation in
/// Drop. It must keep its own device references valid through the last Drop.
pub trait Resident: Send {
    fn gemv(&mut self, job: Gemv, input: &[u8], output: &mut [u8]) -> bool;
}

struct Buffer {
    owner: u64,
    id: u32,
    size: u32,
    resident: Option<Box<dyn Resident>>,
}

pub(super) struct Queue {
    adapter: Adapter,
    buffers: Vec<Buffer>,
    engine: Option<Box<dyn Engine>>,
    glass: Option<Box<dyn GlassEngine>>,
    last_id: u32,
}

impl Queue {
    pub fn new(adapter: Adapter) -> Self {
        Self {
            adapter,
            buffers: Vec::new(),
            engine: None,
            glass: None,
            last_id: 0,
        }
    }

    pub fn attach(&mut self, engine: Box<dyn Engine>) -> bool {
        if self.engine.is_some()
            || self.adapter != engine.adapter()
            || engine.caps() & NATIVE_OPS == 0
        {
            return false;
        }
        self.engine = Some(engine);
        true
    }

    pub fn attach_glass(&mut self, engine: Box<dyn GlassEngine>) -> bool {
        if self.glass.is_some() || self.adapter != engine.adapter() {
            return false;
        }
        self.glass = Some(engine);
        true
    }

    pub fn render_glass(&mut self, job: &libgpu_abi::glass::Job, scene: &[u32], frost: &mut [u32]) -> bool {
        if self.adapter.pci_id != job.pci_id || self.adapter.location != job.location
            || scene.len() != (job.width * job.height) as usize || frost.len() != scene.len() {
            return false;
        }
        let Some(engine) = self.glass.as_mut() else { return false };
        if engine.render(job.width, job.height, scene, frost, &job.params) {
            return true;
        }
        // A failed submission cannot be reused until the vendor has
        // recovered the queue and passed its hardware probe again.
        self.glass = None;
        false
    }

    pub fn caps(&self) -> u32 {
        let glass = if self.glass.is_some() { libgpu_abi::GPU_COMPUTE_GLASS } else { 0 };
        glass | self.engine.as_ref().map_or(0, |e| e.caps() & NATIVE_OPS)
    }

    pub fn grid(&mut self, job: libgpu_abi::Grid<'_>, data: &mut [u8]) -> bool {
        data.len() == job.bytes()
            && self.caps() & libgpu_abi::GPU_COMPUTE_GRID != 0
            && self.engine.as_mut().is_some_and(|e| e.grid(job, data))
    }

    pub fn info(&self) -> ComputeInfo {
        let caps = self.caps();
        ComputeInfo {
            flags: INFO_PCI | INFO_FIRMWARE_SCANOUT,
            pci_id: self.adapter.pci_id,
            location: self.adapter.location,
            caps,
            max_upload_bytes: if caps & NATIVE_OPS == 0 { 0 } else { MAX_COMPUTE_UPLOAD },
            process_budget_bytes: if caps & NATIVE_OPS == 0 { 0 } else { PROCESS_BUDGET },
        }
    }

    /// The caller registers the owner for teardown before returning an ID.
    /// Reservations also count against the budget until destroyed.
    pub fn create(&mut self, owner: u64, size: u32) -> Option<u32> {
        if self.caps() == 0
            || owner == 0
            || !(1..=MAX_COMPUTE_UPLOAD).contains(&size)
            || self.buffers.len() >= MAX_HANDLES
        {
            return None;
        }
        let bytes = self
            .buffers
            .iter()
            .filter(|b| b.owner == owner)
            .try_fold(size, |n, b| n.checked_add(b.size))?;
        if bytes > PROCESS_BUDGET {
            return None;
        }
        let id = self.last_id.checked_add(1).filter(|&id| id != u32::MAX)?;
        self.buffers.try_reserve(1).ok()?;
        self.buffers.push(Buffer {
            owner,
            id,
            size,
            resident: None,
        });
        self.last_id = id;
        Some(id)
    }

    pub fn upload(&mut self, owner: u64, id: u32, data: &[u8]) -> bool {
        let Some(b) = self
            .buffers
            .iter_mut()
            .find(|b| b.owner == owner && b.id == id)
        else {
            return false;
        };
        if data.len() != b.size as usize || b.resident.is_some() {
            return false;
        }
        b.resident = self.engine.as_mut().and_then(|engine| engine.upload(data));
        b.resident.is_some()
    }

    pub fn dispatch(&mut self, owner: u64, job: Gemv, input: &[u8], output: &mut [u8]) -> bool {
        if job.op & self.caps() == 0
            || Gemv::new(job.op, job.weights, job.cols, job.rows) != Some(job)
            || input.len() != job.cols * 4
            || output.len() != job.rows * 4
        {
            return false;
        }
        self.buffers
            .iter_mut()
            .find(|b| {
                b.owner == owner && b.id == job.weights && b.size as usize == job.weight_bytes
            })
            .and_then(|b| b.resident.as_mut())
            .is_some_and(|r| r.gemv(job, input, output))
    }

    pub fn destroy(&mut self, owner: u64, id: u32) -> bool {
        let Some(i) = self
            .buffers
            .iter()
            .position(|b| b.owner == owner && b.id == id)
        else {
            return false;
        };
        self.buffers.swap_remove(i);
        true
    }

    pub fn release(&mut self, owner: u64) {
        self.buffers.retain(|b| b.owner != owner);
    }
}
