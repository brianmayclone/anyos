//! Paints the nine parts of a border image.
//! https://www.w3.org/TR/css-backgrounds-3/#border-image-process

use alloc::sync::Arc;
use alloc::vec::Vec;

use super::{blend_pixel, LayerSampler};
use crate::renderer::{ImageCache, MaskLayer};
use crate::style::border_image::{BorderImage, Filling};
use crate::style::{BackgroundImageVal, BackgroundRepeatVal, BackgroundSizeVal};

#[derive(Clone, Debug)]
pub(crate) struct Frame {
    pub(crate) image: Arc<BorderImage>,
    /// Widths of the border: top, right, bottom, left.
    pub(crate) widths: [i32; 4],
    /// What `currentcolor` means in a gradient.
    pub(crate) current: u32,
}

/// Where each pixel along one axis comes from: the part and the position in
/// the image. Nothing where `space` leaves a gap.
fn axis(size: i32, widths: [i32; 2], source: i32, slices: [i32; 2], filling: Filling, scales: [f32; 2]) -> Vec<Option<(u8, f32)>> {
    let middle = size - widths[0] - widths[1];
    let source_middle = source - slices[0] - slices[1];
    // The middle has the scale of the slice next to it.
    let scale = scales.into_iter().find(|scale| *scale > 0.0).unwrap_or(1.0);
    let natural = (source_middle as f32 * scale).max(1.0);
    let count = middle as f32 / natural;
    let (tile, gap, start) = match filling {
        Filling::Stretch => (middle as f32, 0.0, 0.0),
        Filling::Repeat => (natural, 0.0, (middle as f32 - natural) / 2.0),
        Filling::Round => (middle as f32 / ((count + 0.5) as i32).max(1) as f32, 0.0, 0.0),
        Filling::Space => {
            let whole = count as i32;
            let gap = (middle as f32 - whole as f32 * natural) / (whole + 1) as f32;
            (natural, gap, gap)
        }
    };
    (0..size).map(|at| {
        let center = at as f32 + 0.5;
        if at < widths[0] {
            return (slices[0] > 0).then(|| (0, center * slices[0] as f32 / widths[0] as f32));
        }
        if at >= size - widths[1] {
            let into = center - (size - widths[1]) as f32;
            return (slices[1] > 0).then(|| (2, (source - slices[1]) as f32 + into * slices[1] as f32 / widths[1] as f32));
        }
        if source_middle <= 0 || filling == Filling::Space && count < 1.0 {
            return None;
        }
        let step = tile + gap;
        let mut into = (center - widths[0] as f32 - start) % step;
        if into < 0.0 {
            into += step;
        }
        (into < tile).then(|| (1, slices[0] as f32 + into * source_middle as f32 / tile))
    }).collect()
}

pub(super) fn paint(
    images: &ImageCache,
    frame: &Frame,
    buf: *mut u32,
    stride: u32,
    buf_h: u32,
    (draw_x, draw_y, w, h): (i32, i32, i32, i32),
    clip: (i32, i32, i32, i32),
) {
    if w <= 0 || h <= 0 {
        return;
    }
    // Gradients are as large as the area.
    let (source_w, source_h) = match &frame.image.source {
        BackgroundImageVal::Url(src) => match images.get_ref(src) {
            Some(entry) if entry.has_pixels() => (entry.width as i32, entry.height as i32),
            _ => return,
        },
        _ => (w, h),
    };
    let slices = frame.image.slices((source_w, source_h));
    let widths = frame.image.widths((w, h), frame.widths, slices);
    let whole = (0, 0, source_w, source_h);
    let layer = MaskLayer {
        clip_rect: whole,
        origin_rect: whole,
        image: frame.image.source.clone(),
        current: frame.current,
        size: BackgroundSizeVal::Explicit(source_w, source_h),
        repeat: BackgroundRepeatVal::NoRepeat,
        position_x: 0,
        position_x_is_percent: false,
        position_y: 0,
        position_y_is_percent: false,
        offset: [0; 2],
        scale: [1000; 2],
        joins: None,
    };
    let sampler = LayerSampler::new(images, &layer);
    let scale = |side: usize| if slices[side] > 0 { widths[side] as f32 / slices[side] as f32 } else { 0.0 };
    let columns = axis(w, [widths[3], widths[1]], source_w, [slices[3], slices[1]], frame.image.repeat[0], [scale(0), scale(2)]);
    let rows = axis(h, [widths[0], widths[2]], source_h, [slices[0], slices[2]], frame.image.repeat[1], [scale(3), scale(1)]);
    // Neighbours mix only within their part.
    let near = |(part, at): (u8, f32), [first, last]: [i32; 2], size: i32| {
        let (from, to) = match part {
            0 => (0, first),
            1 => (first, size - last),
            _ => (size - last, size),
        };
        let at = (at - 0.5).max(from as f32).min((to - 1) as f32);
        (at as i32, (at as i32 + 1).min(to - 1), ((at - at as i32 as f32) * 256.0) as u32)
    };
    let top = draw_y.max(clip.1).max(0);
    let left = draw_x.max(clip.0).max(0);
    let right = (draw_x + w).min(clip.0.saturating_add(clip.2)).min(stride as i32);
    let bottom = (draw_y + h).min(clip.1.saturating_add(clip.3)).min(buf_h as i32);
    for y in top..bottom {
        let Some(row) = rows[(y - draw_y) as usize] else { continue };
        let (y0, y1, down) = near(row, [slices[0], slices[2]], source_h);
        for x in left..right {
            let Some(column) = columns[(x - draw_x) as usize] else { continue };
            if (row.0, column.0) == (1, 1) && !frame.image.fill {
                continue;
            }
            let (x0, x1, across) = near(column, [slices[3], slices[1]], source_w);
            let color = if across == 0 && down == 0 {
                sampler.color(x0, y0)
            } else {
                mix(
                    mix(sampler.color(x0, y0), sampler.color(x1, y0), across),
                    mix(sampler.color(x0, y1), sampler.color(x1, y1), across),
                    down,
                )
            };
            if color >> 24 != 0 {
                unsafe { blend_pixel(buf.add(y as usize * stride as usize + x as usize), color) };
            }
        }
    }
}

/// `share` 256ths of the second color, weighted by the opacity of both.
fn mix(first: u32, second: u32, share: u32) -> u32 {
    if first == second || share == 0 {
        return first;
    }
    let (a, b) = ((first >> 24) * (256 - share), (second >> 24) * share);
    let alpha = a + b;
    if alpha == 0 {
        return 0;
    }
    let channel = |shift: u32| (((first >> shift & 0xFF) * a + (second >> shift & 0xFF) * b + alpha / 2) / alpha) << shift;
    (alpha + 128) / 256 << 24 | channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_map_to_their_slices() {
        let parts = |filling| axis(10, [2, 2], 5, [1, 1], filling, [1.0, 1.0]).into_iter()
            .map(|at| at.map_or(9, |at| at.0 * 3 + at.1 as u8)).collect::<Vec<_>>();
        // Source pixels 1 to 3 belong to the middle.
        assert_eq!(parts(Filling::Stretch), [0, 0, 4, 4, 5, 5, 6, 6, 10, 10]);
        assert_eq!(parts(Filling::Round), [0, 0, 4, 5, 6, 4, 5, 6, 10, 10]);
        assert_eq!(axis(9, [1, 1], 5, [1, 1], Filling::Space, [1.0, 1.0]).iter().filter(|at| at.is_none()).count(), 1);
        assert_eq!(mix(0xFFFF0000, 0x00000000, 128), 0x80FF0000);
    }
}
