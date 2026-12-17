//! Native NVENC channel and single-reference AVC encoder. No host-engine
//! passthrough. Only a kernel GPU owner may implement Queue.
#[path = "encode/ada.rs"]
mod ada;
#[path = "encode/rm.rs"]
mod rm;
#[path = "encode/rpc.rs"]
pub mod rpc;
pub use rm::{classes, Binding, Channel, ENTRIES, FENCE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unsupported,
    Invalid,
    Device,
    Timeout,
    Closed,
    Bitstream,
}

/// Identifies a known *channel* class, including chips where the Falcon
/// picture ABI is unavailable. Never use as a runtime capability.
pub const fn supports(device: u16) -> bool {
    classes(device).is_some()
}

/// Private RM lease from the native PCI driver. No user-supplied handles,
/// addresses, FIFO words, firmware or mappings. The owner provisions an
/// isolated VA space and retains its mappings through close or recovery.
pub trait Queue: Send + 'static {
    fn binding(&self) -> Binding;
    /// Exclusive, stable, pinned bytes mapped at Binding.workspace_va.
    /// CPU access occurs only while the engine is idle.
    fn workspace(&mut self) -> &mut [u8];
    /// Synchronous RM calls. Report errors from transport *and* firmware.
    /// On indeterminate allocation outcome quarantine the lease internally.
    fn control(&mut self, object: u32, cmd: u32, data: &mut [u8]) -> Result<(), Error>;
    fn alloc(
        &mut self,
        parent: u32,
        handle: u32,
        class: u32,
        params: &mut [u8],
    ) -> Result<(), Error>;
    fn free(&mut self, handle: u32) -> Result<(), Error>;
    /// Publish coherent CPU writes, USERD.GPPut and the RM doorbell token.
    /// Wait for both engine completion and GET, check the error notifier,
    /// synchronize DMA for CPU reads and relinquish all GPU access on success.
    fn publish_and_wait(&mut self, submit: Submit) -> Result<(), Error>;
    /// Keep all mappings pinned and inaccessible until reset or proven idle.
    /// Drop must respect this state even for an incomplete RM teardown.
    fn quarantine(&mut self);
}

#[derive(Clone, Copy, Debug)]
pub struct Submit {
    pub token: u32,
    pub put: u32,
    pub sequence: u32,
    pub fence_offset: usize,
    pub timeout_us: u32,
}

fn put(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn read(buf: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap())
}

pub fn workspace_size(device: u16, width: u16, height: u16) -> Result<usize, Error> {
    Ok(ada::Layout::new(device, width, height)?.bytes)
}

pub struct Encoder<Q: Queue> {
    ch: Channel<Q>,
    layout: ada::Layout,
    sequence: u32,
    frame_num: u8,
    idr_id: u8,
    closed: bool,
}

impl<Q: Queue> Encoder<Q> {
    pub fn new(mut queue: Q, width: u16, height: u16) -> Result<Self, Error> {
        let layout = ada::Layout::new(queue.binding().device, width, height)?;
        let memory = queue
            .workspace()
            .get_mut(..layout.bytes)
            .ok_or(Error::Invalid)?;
        memory.fill(0);
        let mut ch = Channel::open(queue)?;
        if ch.classes.nvenc != ada::CLASS {
            return Err(Error::Unsupported);
        }
        ch.schedule()?;
        Ok(Self {
            ch,
            layout,
            sequence: 0,
            frame_num: 0,
            idr_id: 0,
            closed: false,
        })
    }

    pub fn encode(
        &mut self,
        pixels: &[u32],
        stride: usize,
        force_idr: bool,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        if self.closed {
            return Err(Error::Closed);
        }
        let l = &self.layout;
        let width = l.width as usize;
        if stride < width
            || (l.height as usize - 1)
                .checked_mul(stride)
                .and_then(|n| n.checked_add(width))
                .filter(|&n| n <= pixels.len())
                .is_none()
            || out.len() < l.max_packet
        {
            return Err(Error::Invalid);
        }
        let key = force_idr || self.sequence == 0;
        let seq = self.sequence.checked_add(1).ok_or(Error::Closed)?;
        let pic = ada::Picture {
            seq,
            key,
            num: if key { 0 } else { self.frame_num },
            idr_id: self.idr_id,
        };
        let va = self.ch.b.workspace_va;
        let memory = self
            .ch
            .q
            .workspace()
            .get_mut(..l.bytes)
            .ok_or(Error::Invalid)?;
        let put = l.prepare(memory, va, pixels, stride, pic);
        let job = Submit {
            token: self.ch.token,
            put,
            sequence: seq,
            fence_offset: FENCE,
            timeout_us: 100_000,
        };
        if let Err(e) = self.ch.q.publish_and_wait(job) {
            self.closed = true;
            self.ch.quarantine();
            return Err(e);
        }
        let result = self
            .ch
            .q
            .workspace()
            .get(..l.bytes)
            .ok_or(Error::Device)
            .and_then(|memory| l.finish(memory, pic, out));
        if result.is_err() {
            // No subsequent frame may depend on a reference the client missed.
            let _ = self.close();
            return result;
        }
        self.sequence = seq;
        self.frame_num = (pic.num + 1) & 15;
        if key {
            self.idr_id ^= 1;
        }
        result
    }

    pub fn close(&mut self) -> Result<(), Error> {
        self.closed = true;
        self.ch.close()
    }
}
