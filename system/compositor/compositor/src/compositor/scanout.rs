//! Translate logical compositor damage to hardware scanout coordinates.
//! Keep the transformed rectangle and the memory writes together. This
//! also applies to software cursor updates, independent of layer damage.

use super::rect::Rect;

/// Copy the clipped region and return the exact physical pixels to present.
/// The input transform in desktop/input.rs is the inverse of this mapping.
///
/// # Safety
/// The destination must be disjoint from the source and cover the native
/// output with `stride` pixels per row, including any padding.
pub(super) unsafe fn copy_rotated_to_fb(
    src: &[u32],
    width: u32,
    height: u32,
    dst: *mut u32,
    stride: u32,
    rotation: u8,
    damage: Rect,
) -> Rect {
    let r = damage.clip_to_screen(width, height);
    let native_width = if rotation & 1 == 0 { width } else { height };
    if r.is_empty() || stride < native_width || src.len() < width as usize * height as usize {
        return Rect::new(0, 0, 0, 0);
    }
    let right = width as i32 - r.right();
    let bottom = height as i32 - r.bottom();
    let output = match rotation & 3 {
        1 => Rect::new(bottom, r.x, r.height, r.width),
        2 => Rect::new(right, bottom, r.width, r.height),
        3 => Rect::new(r.y, right, r.height, r.width),
        _ => r,
    };

    let w = width as usize;
    let h = height as usize;
    let pitch = stride as usize;
    let x = output.x as usize;
    let n = output.width as usize;
    // Keep VRAM stores sequential, even when the source is transposed.
    for y in output.y as usize..output.bottom() as usize {
        let row = dst.add(y * pitch + x);
        match rotation & 3 {
            1 => {
                for i in 0..n {
                    *row.add(i) = src[(h - 1 - x - i) * w + y];
                }
            }
            2 => {
                for i in 0..n {
                    *row.add(i) = src[(h - y) * w - 1 - x - i];
                }
            }
            3 => {
                for i in 0..n {
                    *row.add(i) = src[(x + i) * w + w - 1 - y];
                }
            }
            _ => core::ptr::copy_nonoverlapping(src.as_ptr().add(y * w + x), row, n),
        }
    }
    output
}
