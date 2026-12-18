//! Wave32 Glassy dispatch. The program and descriptor are always selected
//! by the driver. Clients supply image data and checked material constants.
use super::super::native::GlassEngine;
use super::{upload_program, Access, Adapter, AqlLease, Queue, X, Y};
use alloc::boxed::Box;
use core::mem::size_of_val;
use core::{ptr::copy_nonoverlapping, slice, sync::atomic::Ordering};

struct Glass(Queue);

pub(crate) fn engine(adapter: Adapter, lease: Box<dyn AqlLease>) -> Option<Box<dyn GlassEngine>> {
    let binding = lease.binding();
    if binding.adapter != adapter || !binding.valid() || lease.faulted() {
        return None;
    }
    let code: &[u8] = match binding.gfx {
        (10, 3, 6) => include_bytes!("glass.gfx1036"),
        (11, 0, 0) => include_bytes!("glass.gfx1100"),
        _ => return None,
    };
    Some(Box::new(Glass(upload_program(lease, code, 0)?)))
}

// Same asymmetric stimulus as the compositor. Keep 8 KiB off the kernel
// stack and use only binary32 bit patterns in the kernel.
pub(crate) fn verified(adapter: Adapter, lease: Box<dyn AqlLease>) -> Option<Box<dyn GlassEngine>> {
    let mut device = engine(adapter, lease)?;
    let mut scene = alloc::vec![0xff202020; 1024];
    scene[512..].fill(0xffdddddd);
    let mut frost = alloc::vec![0xff202020; 1024];
    let params = [
        0x42000000, 0x42000000, 0x41400000, 0, 0x41800000, 0x41800000, 0x3f800000, 0, 0x3f19999a,
        0, 0, 0,
    ];
    if !device.render(32, 32, &scene, &mut frost, &params) {
        return None;
    }
    let center = frost[528] & 255;
    let upper = frost[16] & 255;
    let lower = frost[1008] & 255;
    ((120..=180).contains(&center) && lower > upper + 45).then_some(device)
}

impl GlassEngine for Glass {
    fn adapter(&self) -> Adapter {
        self.0.b.adapter
    }

    fn render(
        &mut self,
        width: u32,
        height: u32,
        scene: &[u32],
        frost: &mut [u32],
        params: &[u32; 12],
    ) -> bool {
        let q = &self.0;
        if !(4..=libgpu_abi::glass::MAX_DIM).contains(&width)
            || !(4..=libgpu_abi::glass::MAX_DIM).contains(&height)
            || (width * height) as usize > libgpu_abi::glass::MAX_PIXELS
            || scene.len() != (width * height) as usize
            || frost.len() != scene.len()
            || q.lost.load(Ordering::Acquire)
        {
            return false;
        }
        if q.lease.faulted() {
            return q.fail();
        }
        // The entire scene must remain visible for cross-tile refractions.
        // SAFETY: u32 has no padding; the lease copies before returning.
        let bytes = unsafe { slice::from_raw_parts(scene.as_ptr().cast(), size_of_val(scene)) };
        let Some(pin) = q.lease.upload(bytes, Access::ReadOnly) else {
            return false;
        };
        let va = pin.va();
        let code = q.program.va();
        if !q.b.distinct(va, bytes.len(), 4)
            || (va < code + q.program_size as u64 && code < va + bytes.len() as u64)
        {
            return q.fail();
        }

        // Reuse coherent input and output buffers. The kernel reads width
        // and height as integers, never as user-controlled float extents.
        const WORDS: usize = 16;
        const PIXELS: usize = (Y - X) / 4 - WORDS;
        let mut header = [0u32; WORDS];
        header[..12].copy_from_slice(params);
        header[12] = width;
        header[13] = height;
        let x = (q.b.workspace + X) as *mut u32;
        // SAFETY: exclusive lease, no outstanding dispatch on entry.
        unsafe {
            copy_nonoverlapping(header.as_ptr(), x, WORDS);
        }
        for (index, tile) in frost.chunks_mut(PIXELS).enumerate() {
            let shape = ((tile.len() as u64) << 32) | (index * PIXELS) as u64;
            // SAFETY: PIXELS bounds the copy, prior dispatch has completed.
            unsafe {
                copy_nonoverlapping(tile.as_ptr(), x.add(WORDS), tile.len());
            }
            let len = size_of_val(tile);
            // SAFETY: all output bit patterns are valid u32s.
            let dst = unsafe { slice::from_raw_parts_mut(tile.as_mut_ptr().cast(), len) };
            if !q.dispatch(code, va, shape, dst) {
                return false;
            }
        }
        true
    }
}
