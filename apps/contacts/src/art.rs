//! Rounded shapes and avatar images, drawn as ARGB pixel buffers.
use alloc::vec::Vec;
use libanyui_client as ui;
use ui::Widget;

pub fn image(rgba: &[u32], w: u32, h: u32) -> ui::ImageView {
    let image = ui::ImageView::new(w, h);
    image.set_pixels(rgba, w, h);
    image.set_scale_mode(ui::SCALE_STRETCH);
    image
}

/// Anti-aliased corner coverage for a rounded rectangle.
fn round(color: u32, x: u32, y: u32, w: u32, h: u32, r: u32) -> u32 {
    if r == 0 {
        return color;
    }
    let dx = r.saturating_sub(x.min(w - x - 1));
    let dy = r.saturating_sub(y.min(h - y - 1));
    if dx == 0 || dy == 0 {
        return color;
    }
    let edge = (r * r + r).saturating_sub(dx * dx + dy * dy);
    let alpha = (edge * 255 / (2 * r)).min(255);
    (color & 0xffffff) | (((color >> 24) * alpha / 255) << 24)
}

pub fn rounded(w: u32, h: u32, r: u32, color: u32) -> ui::ImageView {
    let px: Vec<u32> = (0..w * h).map(|i| round(color, i % w, i / w, w, h, r)).collect();
    image(&px, w, h)
}

pub fn circle(size: u32, color: u32) -> ui::ImageView {
    rounded(size, size, size / 2, color)
}

fn blend(a: u32, b: u32, t: u32) -> u32 {
    let ch = |s: u32| (((a >> s & 255) * (255 - t) + (b >> s & 255) * t) / 255) << s;
    0xff000000 | ch(16) | ch(8) | ch(0)
}

/// Circle with a diagonal gradient (used for the large avatar).
pub fn gradient_circle(size: u32, color: u32) -> ui::ImageView {
    let dark = blend(color, 0xff000000, 70);
    let px: Vec<u32> = (0..size * size)
        .map(|i| {
            let (x, y) = (i % size, i / size);
            round(blend(color, dark, (x + y) * 255 / (2 * size)), x, y, size, size, size / 2)
        })
        .collect();
    image(&px, size, size)
}

/// Decode a photo and crop it to a circle of `size` pixels.
pub fn photo_circle(data: &[u8], size: u32) -> Option<ui::ImageView> {
    let info = libimage_client::probe(data)?;
    if info.width == 0 || info.height == 0 || info.width > 4096 || info.height > 4096 {
        return None;
    }
    let mut src = alloc::vec![0u32; (info.width * info.height) as usize];
    let mut scratch = alloc::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(data, &mut src, &mut scratch).ok()?;
    let side = info.width.min(info.height);
    let (ox, oy) = ((info.width - side) / 2, (info.height - side) / 2);
    let px: Vec<u32> = (0..size * size)
        .map(|i| {
            let (x, y) = (i % size, i / size);
            let sx = ox + x * side / size;
            let sy = oy + y * side / size;
            round(src[(sy * info.width + sx) as usize] | 0xff000000, x, y, size, size, size / 2)
        })
        .collect();
    Some(image(&px, size, size))
}
