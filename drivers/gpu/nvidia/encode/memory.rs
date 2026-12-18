//! R570.144 graphics memory protocol. Addresses in ALLOC_MEMORY are
//! device-domain IOVAs. MAP_MEMORY_DMA supplies the separate GPU VA.
//! Layouts from g_rpc-structures.h, sdk-structures.h and g_sdk-structures.h.
use super::{context::Graphics, put, Error, Ring, Transport};

pub(super) const IMPORT: u32 = 4;
pub(super) const MAP: u32 = 14;
pub(super) const UNMAP: u32 = 15;
const LIMIT: u64 = (1 << 40) - 1;

#[derive(Clone, Copy)]
pub struct Region {
    pub handle: u32,
    pub io: u64,
    pub bytes: u64,
    /// USERD and notifier are referenced by handle only.
    pub va: Option<u64>,
    pub read_only: bool,
    pub notifier: bool,
}

fn range(base: u64, size: u64, end: u64) -> bool {
    base != 0
        && size != 0
        && (base | size) & 4095 == 0
        && base.checked_add(size).is_some_and(|x| x <= end)
}

fn set64(data: &mut [u8], off: usize, n: u64) {
    data[off..off + 8].copy_from_slice(&n.to_le_bytes());
}

impl<T: Ring> Transport<T> {
    fn import(&mut self, device: u32, r: Region) -> Result<(), Error> {
        // rpc_alloc_memory_v13_01. Contiguous at the device, one direct
        // page number, no PTE adjust, pitch-linear format, coherent PCI.
        let mut data = [0u8; 48];
        let flags = (1 << 12) | ((r.notifier as u32) << 19) | ((r.read_only as u32) << 22);
        put(&mut data, 0, flags);
        set64(&mut data, 16, r.bytes);
        put(&mut data, 24, 1); // pageCount for contiguous GSP allocations
        put(&mut data, 32, 1 << 16); // pte_desc.idr=0, length=1
        set64(&mut data, 40, r.io >> 12);
        self.call(
            IMPORT,
            &[self.client, device, r.handle, 0x3e],
            16,
            &mut data,
        )
    }

    fn bind(&mut self, device: u32, dma: u32, r: Region, va: u64) -> Result<(), Error> {
        // NVOS46_PARAMETERS_v03_00: fixed 4 KiB, snooped, offset zero.
        let mut data = [0u8; 40];
        set64(&mut data, 8, r.bytes);
        put(&mut data, 16, 0x8110 | r.read_only as u32);
        set64(&mut data, 24, va);
        let expected = data;
        self.call(MAP, &[self.client, device, dma, r.handle], 16, &mut data)?;
        // An unexpected address could refer to a live mapping. Do not
        // attempt to unmap the requested VA or release the physical pins.
        if data[..32] != expected[..32] {
            self.poisoned = true;
            return Err(Error::Device);
        }
        Ok(())
    }

    fn unbind(&mut self, device: u32, dma: u32, r: Region, va: u64) -> Result<(), Error> {
        let mut data = [0u8; 24];
        set64(&mut data, 8, va);
        let expected = data;
        self.call(UNMAP, &[self.client, device, dma, r.handle], 16, &mut data)?;
        if data[..16] != expected[..16] {
            self.poisoned = true;
            return Err(Error::Device);
        }
        Ok(())
    }
}

/// A single private VA object and five dedicated, pinned allocations.
/// The caller retains all pins through close and quarantines the entire
/// lease if either open or close fails. No shared or inherited addresses.
pub struct Mappings {
    dma: u32,
    regions: [Region; 5],
    live: usize,
    bound: usize,
    virtual_live: bool,
}

impl Mappings {
    /// # Safety
    /// All five IOVA ranges must be exclusively mapped for this client,
    /// coherent and pinned, with matching rights. The DMA object and all
    /// memory handles must be fresh. No outstanding channel may access
    /// these addresses when closing or rolling back.
    pub unsafe fn open<T: Ring>(
        ctx: &mut Graphics<T>,
        dma: u32,
        regions: [Region; 5],
    ) -> Result<Self, Error> {
        if !ctx.unused(dma) {
            return Err(Error::Invalid);
        }
        for (i, r) in regions.iter().enumerate() {
            if !ctx.unused(r.handle)
                || r.handle == dma
                || !range(r.io, r.bytes, 1 << 47)
                || r.va.is_some_and(|v| !range(v, r.bytes, LIMIT + 1))
                || regions[..i].iter().any(|q| {
                    q.handle == r.handle
                        || (q.io < r.io + r.bytes && r.io < q.io + q.bytes)
                        || q.va
                            .zip(r.va)
                            .is_some_and(|(a, b)| a < b + r.bytes && b < a + q.bytes)
                })
            {
                return Err(Error::Invalid);
            }
        }
        let mut m = Self {
            dma,
            regions,
            live: 0,
            bound: 0,
            virtual_live: false,
        };
        if let Err(e) = m.install(ctx) {
            if m.close(ctx).is_err() {
                ctx.quarantine();
            }
            return Err(e);
        }
        Ok(m)
    }

    fn install<T: Ring>(&mut self, ctx: &mut Graphics<T>) -> Result<(), Error> {
        let h = ctx.handles();
        let rm = ctx.client().ok_or(Error::Closed)?;
        let mut params = [0; 24];
        set64(&mut params, 8, LIMIT);
        put(&mut params, 16, h.vaspace);
        rm.alloc(h.device, self.dma, 0x70, &mut params)?;
        self.virtual_live = true;
        let limit = u64::from_le_bytes(params[8..16].try_into().unwrap());
        for (i, &r) in self.regions.iter().enumerate() {
            if r.va.is_some_and(|v| v + r.bytes - 1 > limit) {
                return Err(Error::Device);
            }
            rm.import(h.device, r)?;
            self.live = i + 1;
            if let Some(va) = r.va {
                rm.bind(h.device, self.dma, r, va)?;
            }
            self.bound = self.live;
        }
        Ok(())
    }

    pub fn close<T: Ring>(&mut self, ctx: &mut Graphics<T>) -> Result<(), Error> {
        let result = self.release(ctx);
        if result.is_err() {
            ctx.quarantine();
        }
        result
    }

    fn release<T: Ring>(&mut self, ctx: &mut Graphics<T>) -> Result<(), Error> {
        let dev = ctx.handles().device;
        let rm = ctx.client().ok_or(Error::Closed)?;
        while self.live != 0 {
            let r = self.regions[self.live - 1];
            if self.bound == self.live {
                if let Some(va) = r.va {
                    rm.unbind(dev, self.dma, r, va)?;
                }
                self.bound -= 1;
            }
            rm.free(r.handle)?;
            self.live -= 1;
        }
        if self.virtual_live {
            rm.free(self.dma)?;
            self.virtual_live = false;
        }
        Ok(())
    }
}
