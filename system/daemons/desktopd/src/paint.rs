use super::{ui, HEIGHT, WIDTH};
use alloc::{string::String, vec};

fn pill(buf: &mut [u32], stride: u32, x: u32, y: u32, w: u32, h: u32, colour: u32) {
    let radius = h as i32;
    for py in 0..h {
        let dy = 2 * py as i32 + 1 - radius;
        for px in 0..w {
            let dx = (radius - (2 * px.min(w - 1 - px) + 1) as i32).max(0);
            let d2 = dy * dy + dx * dx;
            let alpha = ((radius + 1) * (radius + 1) - d2).clamp(0, 4 * radius) as u32
                * (colour >> 24)
                / (4 * radius as u32);
            if alpha > 0 {
                buf[((py + y) * stride + px + x) as usize] = (alpha << 24) | (colour & 0xFFFFFF);
            }
        }
    }
}

pub fn draw(
    canvas: &ui::Canvas,
    name: &str,
    icon: Option<&ui::Icon>,
    selected: bool,
    mut scale: u32,
) {
    let mut w = ui::dpi::scale_size(WIDTH, scale);
    let mut h = ui::dpi::scale_size(HEIGHT, scale);
    if canvas.get_stride() != w && !canvas.set_pixel_size(w, h) {
        scale = 100;
        w = WIDTH;
        h = HEIGHT;
    }
    let px = |n| ui::dpi::scale_size(n, scale);
    let mut pixels = vec![0; (w * h) as usize];
    let size = px(50);
    if let Some(icon) = icon.filter(|i| i.width > 0 && i.height > 0) {
        for y in 0..size {
            for x in 0..size {
                let src = y * icon.height / size * icon.width + x * icon.width / size;
                let dst = (px(6) + y) * w + (w - size) / 2 + x;
                pixels[dst as usize] = icon.pixels[src as usize];
            }
        }
    }
    let mut title = String::from(name);
    let font = px(13) as u16;
    let width = |text: &str| ui::measure_text(text, 1, font).0;
    let max = w - px(16);
    if width(&title) > max {
        while !title.is_empty() && width(&title) + width("…") > max {
            title.pop();
        }
        title.push('…');
    }
    let tw = width(&title).min(max);
    let label = tw + px(14);
    pill(
        &mut pixels,
        w,
        (w - label) / 2,
        px(61),
        label,
        px(22),
        if selected { 0xFF1678E6 } else { 0x6607152D },
    );
    canvas.copy_pixels_from(&pixels);
    canvas.draw_text(
        ((w - tw) / 2) as i32,
        px(64) as i32,
        0xFFFFFFFF,
        1,
        font,
        &title,
    );
}
