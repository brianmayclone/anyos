//! GLES2 client-side GL_FLOAT arrays, used by Android text meshes.
//! Inputs are borrowed only during synchronous software draws.

/// # Safety
/// As for glVertexAttribPointer, the application must keep its enabled array
/// readable through the last referenced vertex until the draw returns.
pub(crate) unsafe fn floats(address: usize, size: i32, stride: i32, index: u32) -> Option<[f32; 4]> {
    if address < 4096 || !(1..=4).contains(&size) || stride < 0 {
        return None;
    }
    let bytes = size as usize * 4;
    let step = if stride == 0 { bytes } else { stride as usize };
    let start = address.checked_add(step.checked_mul(index as usize)?)?;
    start.checked_add(bytes)?;
    let mut result = [0., 0., 0., 1.];
    for (i, dst) in result.iter_mut().take(size as usize).enumerate() {
        *dst = unsafe { ((start + 4 * i) as *const f32).read_unaligned() };
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_and_tightly_packed_float_arrays() {
        let v = [1f32, 2., 3., 4., 5., 6., 7., 8.];
        let ptr = v.as_ptr() as usize;
        unsafe {
            assert_eq!(floats(ptr, 2, 16, 1), Some([5., 6., 0., 1.]));
            assert_eq!(floats(ptr + 8, 2, 16, 1), Some([7., 8., 0., 1.]));
            assert_eq!(floats(ptr, 4, 0, 1), Some([5., 6., 7., 8.]));
            assert_eq!(floats(ptr, 5, 0, 1), None);
            assert_eq!(floats(ptr, 1, -1, 0), None);
            assert_eq!(floats(0, 2, 16, 1), None);
            assert_eq!(floats(usize::MAX - 4, 2, 16, 0), None);
        }
    }
}
