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

// A small bevel, front grille and activity light make disks recognizable
// at low resolution. External media use amber instead of the internal silver.
pub fn drive(size: u32, removable: bool) -> ui::Icon {
    let mut pixels = vec![0; (size * size) as usize];
    let edge = |x: i32, y: i32, w: i32, h: i32, r: i32| {
        let dx = (x.abs() - w + r).max(0);
        let dy = (y.abs() - h + r).max(0);
        dx * dx + dy * dy <= r * r
    };
    for row in 0..size {
        for col in 0..size {
            // Four samples per pixel in a 200x200 reference square.
            let (mut r, mut g, mut b, mut n) = (0, 0, 0, 0);
            for off_y in [1, 3] {
                for off_x in [1, 3] {
                    let x = ((4 * col + off_x) * 50 / size) as i32 - 100;
                    let y = ((4 * row + off_y) * 50 / size) as i32;
                    let mut rgb = if edge(x, y - 101, 91, 79, 20) {
                        (76, 85, 101)
                    } else {
                        continue;
                    };
                    if edge(x, y - 100, 89, 76, 18) {
                        rgb = (151, 163, 180);
                    }
                    if edge(x, y - 154, 87, 20, 12) {
                        rgb = (44, 53, 69);
                        if (-72..=32).contains(&x)
                            && x.rem_euclid(10) < 4
                            && (144..=164).contains(&y)
                        {
                            rgb = (13, 19, 30);
                        }
                        if edge(x - 58, y - 154, 12, 5, 5) {
                            rgb = (84, 238, 167);
                        }
                    }
                    if edge(x, y - 76, 89, 53, 18) {
                        let light = if x + y < 30 { 14 } else { 0 };
                        let tone = 225 - y / 3 + light;
                        rgb = if removable {
                            (252, tone - 20, tone / 3)
                        } else {
                            (tone + 8, tone + 14, tone + 23)
                        };
                        if edge(x, y - 76, 27, 6, 6) {
                            rgb = if removable {
                                (161, 96, 10)
                            } else {
                                (104, 121, 145)
                            };
                        }
                        if y < 28 {
                            rgb = (251, 253, 255);
                        }
                    }
                    r += rgb.0;
                    g += rgb.1;
                    b += rgb.2;
                    n += 1;
                }
            }
            if n > 0 {
                pixels[(row * size + col) as usize] =
                    ((255 * n / 4) << 24 | (r / n) << 16 | (g / n) << 8 | b / n) as u32;
            }
        }
    }
    ui::Icon {
        pixels,
        width: size,
        height: size,
    }
}
