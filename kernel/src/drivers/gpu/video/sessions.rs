//! Typed hardware queues with an address-space-owned handle namespace.
//! No user-provided firmware packets, pointers or DMA addresses reach a codec.
use alloc::{boxed::Box, vec::Vec};
use libgpu_abi::{
    encode::{Info, Shape, MAX_ADAPTERS, MAX_SESSIONS},
    video::Caps,
};

pub trait Codec: Send {
    /// Complete device work (including checking the fence and feedback)
    /// before returning. Drop must safely retire any failed submission.
    fn submit(
        &mut self,
        pixels: &[u32],
        stride: usize,
        key: bool,
        output: &mut [u8],
    ) -> Option<usize>;
}

pub type Open = Box<dyn FnMut(Shape) -> Option<Box<dyn Codec>> + Send>;
struct Device {
    info: Info,
    open: Open,
}
struct Stream {
    owner: u64,
    id: u32,
    location: u32,
    shape: Shape,
    // Move the entire context out while submitting, so no registry lock
    // is held across a user copy, GPU wait or encoder teardown.
    context: Option<Context>,
}

pub struct Context {
    codec: Box<dyn Codec>,
    shape: Shape,
    pub pixels: Vec<u32>,
    output: Vec<u8>,
    first: bool,
}

impl Context {
    fn new(codec: Box<dyn Codec>, shape: Shape) -> Option<Self> {
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(shape.pixels()).ok()?;
        pixels.resize(shape.pixels(), 0);
        let mut output = Vec::new();
        output.try_reserve_exact(shape.max_packet()).ok()?;
        output.resize(shape.max_packet(), 0);
        Some(Self {
            codec,
            shape,
            pixels,
            output,
            first: true,
        })
    }

    pub fn encode(&mut self, key: bool) -> Option<&[u8]> {
        let idr = self.first || key;
        let n = self.codec.submit(
            &self.pixels,
            self.shape.width as usize,
            idr,
            &mut self.output,
        )?;
        let packet = self.output.get(..n)?;
        // Require an Annex B slice. An IDR must be independently decodable.
        let (mut sps, mut pps) = (false, false);
        for b in packet.windows(5) {
            if b[..3] != [0, 0, 1] {
                continue;
            }
            if b[3] & 128 != 0 {
                return None;
            }
            match b[3] & 31 {
                7 => sps = true,
                8 if sps => pps = true,
                5 if sps && pps => {
                    self.first = false;
                    return Some(packet);
                }
                1 if !idr => return Some(packet),
                1 | 5 => return None,
                _ => {}
            }
        }
        None
    }
}

pub struct Registry {
    devices: Vec<Device>,
    streams: Vec<Stream>,
    next: u32,
}

impl Registry {
    pub const fn new() -> Self {
        Self {
            devices: Vec::new(),
            streams: Vec::new(),
            next: 1,
        }
    }

    /// The caller must be the device owner, with firmware and an isolated
    /// queue ready. Mere PCI detection must never populate this registry.
    pub fn attach(&mut self, info: Info, mut open: Open) -> bool {
        let Some(shape) = Shape::new(256, 256) else {
            return false;
        };
        if !info.caps.supports(256, 256)
            || info.backend == 0
            || self.devices.len() >= MAX_ADAPTERS as usize
            || self
                .devices
                .iter()
                .any(|d| d.info.location == info.location)
        {
            return false;
        }
        let Some(mut ctx) = open(shape).and_then(|c| Context::new(c, shape)) else {
            return false;
        };
        ctx.pixels.fill(0xff204080);
        if ctx.encode(true).is_none() {
            return false;
        }
        ctx.pixels[0] = 0xff80ff00;
        if ctx.encode(false).is_none() {
            return false;
        }
        drop(ctx);
        self.devices.push(Device { info, open });
        true
    }

    pub fn caps(&self, pci_id: u32, location: u32) -> Caps {
        self.devices
            .iter()
            .find(|d| d.info.pci_id == pci_id && d.info.location == location)
            .map(|d| d.info.caps)
            .unwrap_or_default()
    }

    pub fn open(&mut self, owner: u64, location: u32, shape: Shape) -> Option<u32> {
        if owner == 0
            || self.next == u32::MAX
            || self.streams.len() >= MAX_SESSIONS
            || self
                .streams
                .iter()
                .any(|s| s.owner == owner && s.location == location)
        {
            return None;
        }
        let device = self
            .devices
            .iter_mut()
            .find(|d| d.info.location == location)?;
        if !device
            .info
            .caps
            .supports(shape.width as u32, shape.height as u32)
        {
            return None;
        }
        let context = Context::new((device.open)(shape)?, shape)?;
        let id = self.next;
        self.next += 1;
        self.streams.push(Stream {
            owner,
            id,
            location,
            shape,
            context: Some(context),
        });
        Some(id)
    }

    pub fn take(&mut self, owner: u64, id: u32, capacity: usize) -> Option<Context> {
        let stream = self
            .streams
            .iter_mut()
            .find(|s| s.owner == owner && s.id == id)?;
        if capacity != stream.shape.max_packet() {
            return None;
        }
        stream.context.take()
    }

    pub fn put(&mut self, owner: u64, id: u32, ctx: Context) -> bool {
        let Some(stream) = self
            .streams
            .iter_mut()
            .find(|s| s.owner == owner && s.id == id)
        else {
            return false;
        };
        if stream.context.is_some() || stream.shape != ctx.shape {
            return false;
        }
        stream.context = Some(ctx);
        true
    }

    pub fn close(&mut self, owner: u64, id: u32) -> bool {
        let Some(i) = self
            .streams
            .iter()
            .position(|s| s.owner == owner && s.id == id)
        else {
            return false;
        };
        self.streams.swap_remove(i);
        true
    }

    pub fn release(&mut self, owner: u64) {
        self.streams.retain(|s| s.owner != owner);
    }
}
