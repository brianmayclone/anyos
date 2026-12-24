use super::{label, ui, HEIGHT, WIDTH};
use alloc::vec;

/// `radius` is given in half pixels, a single line gets round ends.
fn plate(buf: &mut [u32], stride: u32, (x, y, w, h): (u32, u32, u32, u32), radius: i32, colour: u32) {
    for py in 0..h {
        let dy = (radius - (2 * py.min(h - 1 - py) + 1) as i32).max(0);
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
    let font = px(13) as u16;
    let width = |text: &str| ui::measure_text(text, 1, font).0;
    let max = w - px(16);
    let (first, second) = label::lines(name, |line| width(line) <= max);
    let step = px(15);
    // One line keeps some distance to the icon, two need the room.
    let (top, height) = if second.is_some() { (px(58), px(20) + step) } else { (px(61), px(22)) };
    let text = second.as_deref().map_or(0, width).max(width(&first)).min(max);
    let plate_width = text + px(14);
    let colour = if selected { 0xFF1678E6 } else { 0x6607152D };
    plate(&mut pixels, w, ((w - plate_width) / 2, top, plate_width, height), px(22) as i32, colour);
    canvas.copy_pixels_from(&pixels);
    let inset = if second.is_some() { px(2) } else { px(3) };
    for (n, line) in [Some(first), second].into_iter().flatten().enumerate() {
        let x = w.saturating_sub(width(&line)) / 2;
        canvas.draw_text(x as i32, (top + inset + n as u32 * step) as i32, 0xFFFFFFFF, 1, font, &line);
    }
}
