// SPDX-License-Identifier: MIT
//! Validation only. This entry point never opens a driver or submits a frame.
#![no_std]

use core::slice;
use libvideo_gpu::sequence::DxvaAvcIdr;

type Result<T> = core::result::Result<T, &'static str>;

#[allow(dead_code)]
#[path = "video_icd/windows.rs"]
mod windows;

/// Return 1 only for a complete supported AVC IDR targeting this output layer.
///
/// # Safety
/// The caller checks all buffer capacities before calling. Non-null pointers
/// must remain readable and immutable for 1040, 224, control_len and byte_len
/// bytes respectively until return. No pointer is retained.
#[no_mangle]
pub unsafe extern "C" fn anyos_dxva_import(
    width: u32,
    height: u32,
    layer: u32,
    picture: *const u8,
    matrix: *const u8,
    controls: *const u8,
    control_len: u32,
    bytes: *const u8,
    byte_len: u32,
) -> i32 {
    if picture.is_null()
        || matrix.is_null()
        || controls.is_null()
        || bytes.is_null()
        || !(10..=4096 * 10).contains(&control_len)
        || control_len % 10 != 0
        || !(1..=16 << 20).contains(&byte_len)
    {
        return 0;
    }
    // SAFETY: the C++ owner holds these four byte buffers through validation.
    let p = unsafe { &*picture.cast::<[u8; 1040]>() };
    if layer != u32::from(p[4]) {
        return 0;
    }
    let Some(level) = DxvaAvcIdr::minimum_level(p) else {
        return 0;
    };
    let (matrix, controls, bytes) = unsafe {
        (
            slice::from_raw_parts(matrix, 224),
            slice::from_raw_parts(controls, control_len as usize),
            slice::from_raw_parts(bytes, byte_len as usize),
        )
    };
    // No device-specific alignment is required until submission.
    match DxvaAvcIdr::parse(p, matrix, bytes, controls, level, width, height, 1) {
        Ok(_) => {
            windows::print("VIDEO DXVK AVC import accepted decoded=0\n");
            1
        }
        Err(_) => {
            windows::print("VIDEO DXVK AVC import rejected decoded=0\n");
            0
        }
    }
}
