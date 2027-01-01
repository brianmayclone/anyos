//! Straight-alpha texture inputs for the GPU. Window decorations and
//! rounded corners already live in the owned pixels. Applying their
//! coverage a second time would darken the antialiased edge.
use super::{blend::fade, Layer, Rect};
use alloc::vec::Vec;

/// Match the source precedence and row strides of paint_cpu_into.
/// External storage must stay mapped only until the snapshot is taken.
pub(super) fn valid(layer: &Layer, fb_ptr: *mut u32, fb_pitch: u32) -> bool {
    let Some(count) = layer.width.checked_mul(layer.height) else {
        return false;
    };
    if count == 0 {
        return false;
    }
    if layer.is_vram {
        return !fb_ptr.is_null()
            && fb_ptr.is_aligned()
            && fb_pitch % 4 == 0
            && fb_pitch / 4 >= layer.width
            && layer
                .vram_y
                .checked_add(layer.height)
                .and_then(|end| end.checked_mul(fb_pitch))
                .is_some();
    }
    if !layer.shm_ptr.is_null() {
        return layer.shm_ptr.is_aligned();
    }
    layer.pixels.len() == count as usize
}

/// Tightly packed pixels of layer.bounds(), including any client clip.
pub(super) fn prepare<'a>(
    layer: &'a Layer,
    fb_ptr: *mut u32,
    fb_pitch: u32,
    scratch: &'a mut Vec<u32>,
) -> Option<&'a [u32]> {
    pack(
        layer,
        fb_ptr,
        fb_pitch,
        scratch,
        layer.bounds(),
        layer.bounds(),
    )
}

/// Mesh UVs refer to the original surface. Keep their origin and scale
/// by padding clipped texels with transparent black. Use OVER if clipped.
pub(super) fn prepare_mesh<'a>(
    layer: &'a Layer,
    fb_ptr: *mut u32,
    fb_pitch: u32,
    scratch: &'a mut Vec<u32>,
) -> Option<&'a [u32]> {
    pack(
        layer,
        fb_ptr,
        fb_pitch,
        scratch,
        layer.bounds(),
        Rect::new(layer.x, layer.y, layer.width, layer.height),
    )
}

/// A clipped, one-to-one update never needs to read a whole client surface.
pub(super) fn patch<'a>(
    layer: &'a Layer,
    fb_ptr: *mut u32,
    fb_pitch: u32,
    scratch: &'a mut Vec<u32>,
    clip: Rect,
) -> Option<&'a [u32]> {
    if !layer.bounds().fully_contains(&clip) {
        return None;
    }
    pack(layer, fb_ptr, fb_pitch, scratch, clip, clip)
}

fn pack<'a>(
    layer: &'a Layer,
    fb_ptr: *mut u32,
    fb_pitch: u32,
    scratch: &'a mut Vec<u32>,
    visible: Rect,
    output: Rect,
) -> Option<&'a [u32]> {
    if !valid(layer, fb_ptr, fb_pitch) {
        return None;
    }
    let len = output.width.checked_mul(output.height)? as usize;
    let width = visible.width as usize;
    let (ptr, stride, base) = if layer.is_vram {
        let pitch = (fb_pitch / 4) as usize;
        (fb_ptr.cast_const(), pitch, pitch * layer.vram_y as usize)
    } else if !layer.shm_ptr.is_null() {
        (layer.shm_ptr.cast_const(), layer.width as usize, 0)
    } else {
        // Borrow contiguous owned rows directly, even with a vertical clip.
        if visible == output && visible.width == layer.width && layer.opacity == 255 {
            let start = (visible.y - layer.y) as usize * width;
            return layer.pixels.get(start..start + len);
        }
        (layer.pixels.as_ptr(), layer.width as usize, 0)
    };
    if visible != output {
        scratch.clear();
    }
    scratch
        .try_reserve(len.saturating_sub(scratch.len()))
        .ok()?;
    scratch.resize(len, 0);
    if visible.is_empty() {
        return Some(scratch);
    }
    let first = base + (visible.y - layer.y) as usize * stride + (visible.x - layer.x) as usize;
    let start =
        (visible.y - output.y) as usize * output.width as usize + (visible.x - output.x) as usize;
    for row in 0..visible.height as usize {
        let dst = start + row * output.width as usize;
        let line = &mut scratch[dst..dst + width];
        // The compositor owns scratch. Layer storage stays live under its
        // lock. bounds() restricts reads to the active columns of each row.
        // Never lend a slice of a client mapping to the texture cache.
        unsafe {
            core::ptr::copy_nonoverlapping(ptr.add(first + row * stride), line.as_mut_ptr(), width);
        }
        if layer.opacity != 255 {
            for pixel in line {
                *pixel = fade(*pixel, layer.opacity as u32);
            }
        }
    }
    Some(scratch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compositor::Compositor;

    #[test]
    fn rounded_edge_and_fade_are_each_applied_once() {
        let mut fb = [0; 12];
        let ptr = fb.as_mut_ptr();
        let mut c = Compositor::new(ptr, 4, 3, 16);
        let id = c.add_layer(-7, 2, 4, 3, false);
        let layer = c.get_layer_mut(id).unwrap();
        layer.rounded_frame = true;
        layer.pixels.fill(0xff12_3456);
        layer.pixels[4] = 0x8012_3456;
        layer.clip = Some(Rect::new(-7, 3, 4, 1));
        let mut scratch = Vec::new();
        let direct = prepare(layer, ptr, 16, &mut scratch).unwrap();
        assert_eq!(direct.as_ptr(), layer.pixels[4..].as_ptr());
        assert_eq!(direct[0], 0x8012_3456);
        layer.opacity = 128;
        let faded = prepare(layer, ptr, 16, &mut scratch).unwrap();
        assert_eq!(faded, &[0x4012_3456, 0x8012_3456, 0x8012_3456, 0x8012_3456]);
        assert_eq!(layer.pixels[4], 0x8012_3456);
    }

    #[test]
    fn shared_clip_keeps_mesh_coordinates_and_snapshots_the_source() {
        let mut fb = [0; 12];
        let ptr = fb.as_mut_ptr();
        let mut c = Compositor::new(ptr, 4, 3, 16);
        let mut source = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let id = c.add_shm_layer(3, -5, 4, 3, true, 1, source.as_mut_ptr());
        let layer = c.get_layer_mut(id).unwrap();
        layer.clip = Some(Rect::new(4, -4, 2, 2));
        let mut scratch = vec![99; 12];
        let pixels = prepare(layer, ptr, 16, &mut scratch).unwrap();
        source[5] = 50;
        assert_eq!(pixels, &[6, 7, 10, 11]);
        let mesh = prepare_mesh(layer, ptr, 16, &mut scratch).unwrap();
        assert_eq!(mesh, &[0, 0, 0, 0, 0, source[5], 7, 0, 0, 10, 11, 0]);
        layer.clip = Some(Rect::new(0, 0, 2, 2));
        assert_eq!(
            prepare_mesh(layer, ptr, 16, &mut scratch).unwrap(),
            &[0; 12]
        );
    }

    #[test]
    fn vram_uses_offscreen_y_and_skips_padding() {
        let mut fb = [99; 24];
        let ptr = fb.as_mut_ptr();
        let mut c = Compositor::new(ptr, 3, 2, 24);
        c.init_vram_allocator(96);
        let id = c.add_vram_layer(0, 0, 3, 2).unwrap();
        let layer = c.get_layer_mut(id).unwrap();
        fb[12..15].copy_from_slice(&[1, 2, 3]);
        fb[18..21].copy_from_slice(&[4, 5, 6]);
        layer.clip = Some(Rect::new(1, 0, 2, 2));
        let mut scratch = Vec::new();
        assert_eq!(
            prepare(layer, ptr, 24, &mut scratch).unwrap(),
            &[2, 3, 5, 6]
        );
        assert!(!valid(layer, ptr, 8));
        assert!(!valid(layer, ptr, 15));
        assert!(!valid(layer, core::ptr::null_mut(), 24));
        layer.vram_y = u32::MAX;
        assert!(!valid(layer, ptr, 24));
    }
}
