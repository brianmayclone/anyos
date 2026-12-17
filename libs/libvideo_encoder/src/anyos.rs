//! Built-in bridge to anyOS GPU drivers. No device handle leaves the process.
use super::{Caps, Provider};
use alloc::{boxed::Box, vec::Vec};
use core::{ffi::c_void, ptr, slice};
use libsyscall::{
    encode::Shape,
    encoder::{adapters, Stream},
    video,
};

struct Context {
    stream: Stream,
    shape: Shape,
    padded: Vec<u32>,
}

unsafe extern "C" fn query(dst: *mut Caps) -> i32 {
    let mut limits = Caps::default();
    for info in adapters().filter(|a| a.caps.flags & video::REQUIRED == video::REQUIRED) {
        limits.flags = video::REQUIRED;
        limits.max_width = limits.max_width.max(info.caps.max_width);
        limits.max_height = limits.max_height.max(info.caps.max_height);
    }
    if limits.flags == 0 {
        return -1;
    }
    *dst = limits;
    0
}

unsafe extern "C" fn open(w: u32, h: u32, qp: u32) -> *mut c_void {
    if qp != 26 {
        return ptr::null_mut();
    }
    let Some(shape) = Shape::new(w, h) else {
        return ptr::null_mut();
    };
    let Some(stream) = Stream::open(w, h) else {
        return ptr::null_mut();
    };
    Box::into_raw(Box::new(Context {
        stream,
        shape,
        padded: Vec::new(),
    }))
    .cast()
}

unsafe extern "C" fn encode(
    ctx: *mut c_void,
    rgb: *const u32,
    w: u32,
    h: u32,
    stride: usize,
    key: u32,
    dst: *mut u8,
    capacity: usize,
    written: *mut usize,
) -> i32 {
    let ctx = &mut *ctx.cast::<Context>();
    let (width, height) = (ctx.shape.width as usize, ctx.shape.height as usize);
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w > width || h > height || stride < w {
        return -1;
    }
    let frame = if w == width && h == height && stride == width {
        slice::from_raw_parts(rgb, ctx.shape.pixels())
    } else {
        if ctx.padded.is_empty() {
            if ctx.padded.try_reserve_exact(ctx.shape.pixels()).is_err() {
                return -1;
            }
            ctx.padded.resize(ctx.shape.pixels(), 0);
        }
        for (y, row) in ctx.padded.chunks_exact_mut(width).enumerate() {
            let src = slice::from_raw_parts(rgb.add(y.min(h - 1) * stride), w);
            row[..w].copy_from_slice(src);
            row[w..].fill(src[w - 1]);
        }
        &ctx.padded
    };
    let Some(n) = ctx.stream.encode_raw(frame, key != 0, dst, capacity) else {
        return -1;
    };
    *written = n;
    0
}

unsafe extern "C" fn close(ctx: *mut c_void) {
    drop(Box::from_raw(ctx.cast::<Context>()));
}

static DRIVER: Provider = Provider {
    version: video::VERSION,
    size: core::mem::size_of::<Provider>() as u32,
    query,
    open,
    encode,
    close,
};

pub fn register() -> Result<(), super::Error> {
    // All callbacks are statically linked, the kernel owns and validates the queues.
    unsafe { super::register(&DRIVER) }
}
