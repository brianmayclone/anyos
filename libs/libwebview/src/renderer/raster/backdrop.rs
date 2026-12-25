//! What lies behind a box, blurred (`backdrop-filter: blur()`).
use super::*;

/// Half the width of the averages. Two of them in a row have the spread of
/// the Gaussian that CSS asks for: 2 * (width² - 1) / 12 = deviation².
fn reach(deviation: i32) -> usize {
    let wanted = 6 * deviation * deviation + 1;
    let mut half = 0;
    while (2 * half + 2) * (2 * half + 2) < wanted {
        half += 1;
    }
    half as usize
}

/// Four channels in lanes of 16 bits, enough for 257 samples.
fn unpack(pixel: u32) -> u64 {
    (pixel & 0x00ff00ff) as u64 | (((pixel >> 8) & 0x00ff00ff) as u64) << 32
}

fn average(sum: u64, count: usize) -> u32 {
    let inverse = (1u64 << 24) / count as u64 + 1;
    let lane = |shift: u32| ((((sum >> shift) & 0xffff) + count as u64 / 2) * inverse >> 24) as u32;
    lane(0) | lane(32) << 8 | lane(16) << 16 | lane(48) << 24
}

/// Averages each pixel of a row with its neighbours, as far as there are any.
fn blur_row(from: &[u32], to: &mut [u32], half: usize) {
    let (mut sum, mut low, mut high) = (0, 0, 0);
    for (at, out) in to.iter_mut().enumerate() {
        while high < from.len() && high <= at + half {
            sum += unpack(from[high]);
            high += 1;
        }
        if low + half < at {
            sum -= unpack(from[low]);
            low += 1;
        }
        *out = average(sum, high - low);
    }
}

/// The same for the columns, row by row.
fn blur_columns(from: &[u32], to: &mut [u32], width: usize, half: usize) {
    let rows = from.len() / width;
    let mut sums = vec![0u64; width];
    let (mut low, mut high) = (0, 0);
    for (at, out) in to.chunks_exact_mut(width).enumerate() {
        while high < rows && high <= at + half {
            for (sum, &pixel) in sums.iter_mut().zip(&from[high * width..]) {
                *sum += unpack(pixel);
            }
            high += 1;
        }
        if low + half < at {
            for (sum, &pixel) in sums.iter_mut().zip(&from[low * width..]) {
                *sum -= unpack(pixel);
            }
            low += 1;
        }
        for (out, &sum) in out.iter_mut().zip(&sums) {
            *out = average(sum, high - low);
        }
    }
}

/// Reads only the current tile, and only what lies behind the box: neighbours
/// must not shine into its edges (Filter Effects 2, "Backdrop Image").
pub(in crate::renderer) fn blur_backdrop(
    images: &ImageCache,
    cmd: &DrawCmd,
    buf: *mut u32,
    stride: u32,
    height: u32,
    tile_y: i32,
    clip: (i32, i32, i32, i32),
    deviation: i32,
    radii: [i32; 4],
) {
    let (x, y, w, h) = clip;
    let (x0, y0) = (x.max(0), y.max(0));
    let x1 = x.saturating_add(w).min(stride as i32);
    let y1 = y.saturating_add(h).min(height as i32);
    if buf.is_null() || x1 <= x0 || y1 <= y0 || deviation < 1 {
        return;
    }
    let half = reach(deviation);
    let margin = 2 * half as i32;
    let left = (x0 - margin).max(cmd.x).clamp(0, x0);
    let right = x1.saturating_add(margin).min(cmd.x.saturating_add(cmd.w)).clamp(x1, stride as i32);
    let top = (y0 - margin).max(cmd.y - tile_y).clamp(0, y0);
    let bottom = y1.saturating_add(margin).min(cmd.y.saturating_add(cmd.h) - tile_y).clamp(y1, height as i32);

    let pixels = unsafe { core::slice::from_raw_parts_mut(buf, stride as usize * height as usize) };
    let width = (right - left) as usize;
    let mut blurred = vec![0u32; width * (bottom - top) as usize];
    let mut other = blurred.clone();
    for (row, out) in (top..bottom).zip(blurred.chunks_exact_mut(width)) {
        let line = &mut other[..width];
        blur_row(&pixels[row as usize * stride as usize + left as usize..][..width], line, half);
        blur_row(line, out, half);
    }
    blur_columns(&blurred, &mut other, width, half);
    blur_columns(&other, &mut blurred, width, half);

    let masks: Vec<_> = cmd.masks.iter().map(|mask| LayerSampler::new(images, mask)).collect();
    for row in y0..y1 {
        let doc_y = row + tile_y;
        for col in x0..x1 {
            if !rounded_clips_contain(col, doc_y, &cmd.rounded_clips) {
                continue;
            }
            let coverage = rounded_rect_coverage(col, doc_y, cmd.x, cmd.y, cmd.w, cmd.h, radii);
            let weight = combined_mask_alpha(col, doc_y, &masks) * cmd.opacity as u32 * coverage / (255 * 4);
            let pixel = &mut pixels[row as usize * stride as usize + col as usize];
            let behind = blurred[(row - top) as usize * width + (col - left) as usize];
            *pixel = if weight == 255 { behind } else { lerp_argb_premul(*pixel, behind, weight) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_keep_even_areas_and_have_the_asked_spread() {
        assert_eq!([1, 2, 4, 10, 64].map(reach), [1, 2, 4, 12, 78]);
        let even = [0x80ff_0a03u32; 50];
        let mut out = [0; 50];
        blur_row(&even, &mut out, 12);
        assert_eq!(out, even);
        blur_columns(&even, &mut out, 5, 78);
        assert_eq!(out, even);
        // An edge between black and white: about 17 % (44) one deviation away.
        let edge: Vec<u32> = (0..200).map(|x| if x < 100 { 0 } else { !0 }).collect();
        let (mut once, mut twice) = ([0; 200], [0; 200]);
        blur_row(&edge, &mut once, reach(10));
        blur_row(&once, &mut twice, reach(10));
        assert!((38..51).contains(&(twice[90] & 255)), "{}", twice[90] & 255);
    }

    #[test]
    #[ignore = "measures time"]
    fn cost_of_a_tile() {
        let mut tile = vec![0xff336699u32; 1100 * 256];
        let cmd = super::super::span_tests::command([0, 0, 1100, 256], DrawKind::BackdropBlur { radius: 20, radii: [0; 4] }, 255);
        let start = std::time::Instant::now();
        for _ in 0..50 {
            blur_backdrop(&ImageCache::new(), &cmd, tile.as_mut_ptr(), 1100, 256, 0, (0, 0, 1100, 256), 20, [0; 4]);
        }
        println!("{:?} per tile", start.elapsed() / 50);
    }
}
