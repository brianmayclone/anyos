//! One native-pixel portrait and mask per account. Moving the portrait never
//! reopens the configured image or recalculates its anti-aliased edges.
use super::{read_avatar_path, ui, String, Vec};

#[path = "../../../../libs/librender/src/coverage.rs"]
mod coverage;

pub const PAD: i32 = 12;

pub struct Portrait {
    pub canvas: ui::Canvas,
    pixels: Vec<u32>,
    // Only the thin outer ring changes when the pointer enters or leaves.
    ring: Vec<(usize, u32)>,
    last: u32,
}

fn circle(x: i32, y: i32, size: i32, inset: i32) -> u32 {
    if x < inset || y < inset || x >= size - inset || y >= size - inset {
        return 0;
    }
    coverage::disc_samples(x - inset, y - inset, size - 2 * inset)
}

impl Portrait {
    pub fn new(logical: u32, uid: u32, username: &str, display: &str) -> Self {
        let side = logical + (2 * PAD) as u32;
        Self::render(ui::Canvas::new(side, side), logical, uid, username, display)
    }

    pub fn render(canvas: ui::Canvas, logical: u32, uid: u32, username: &str, display: &str) -> Self {
        let scale = ui::theme::get_scale_factor();
        let physical = |n| ui::dpi::scale_size(n, scale);
        let side = logical + (2 * PAD) as u32;
        canvas.set_size(side, side);
        let native = canvas.set_pixel_size(physical(side), physical(side));
        let scaled = |n| if native { physical(n) } else { n };
        let size = scaled(side) as i32;
        let pad = scaled(PAD as u32) as i32;
        let diameter = (size - 2 * pad) as u32;
        let photo = read_avatar_path(uid).and_then(|path| load_avatar_image(&path, diameter));
        let base = avatar_color(username);
        let top = blend_rgb(base, 0xFFFFFFFF, 54);
        let bottom = blend_rgb(base, 0xFF080B24, 58);
        let mut pixels = alloc::vec![0u32; (size * size) as usize];
        let mut ring = Vec::new();
        for y in 0..size {
            let t = (y - pad).clamp(0, diameter as i32 - 1) as u32 * 255 / (diameter - 1);
            let fill = blend_rgb(top, bottom, t);
            // The blurred wallpaper is already available through this layer.
            // Tint the fallback glass without reducing portrait photo opacity.
            let tint = if photo.is_some() { 255 } else { 190 + t / 8 };
            for x in 0..size {
                let idx = (y * size + x) as usize;
                let coverage = circle(x, y, size, pad);
                if coverage != 0 {
                    let mut rgb = fill;
                    if let Some((src, w, h)) = &photo {
                        let px = (x - pad) as u32 * w / diameter;
                        let py = (y - pad) as u32 * h / diameter;
                        let texel = src[(py * w + px) as usize];
                        rgb = blend_rgb(fill, texel, texel >> 24);
                    }
                    // Thin internal edge light, strongest at the top.
                    let edge = coverage - circle(x, y, size, pad + scaled(1) as i32);
                    rgb = blend_rgb(rgb, 0xFFFFFFFF, (70 - t / 5) * edge / 64);
                    pixels[idx] = (rgb & 0xFFFFFF) | (((coverage * tint + 32) / 64) << 24);
                }
                let outer = circle(x, y, size, pad - scaled(5) as i32);
                if outer != 0 {
                    let inner = circle(x, y, size, pad - scaled(3) as i32);
                    if outer > inner {
                        ring.push((idx, outer - inner));
                    }
                }
            }
        }
        canvas.copy_pixels_from(&pixels);
        if photo.is_none() {
            let initials = compute_initials(display, username);
            let font_size = (diameter * 2 / 5) as u16;
            let (w, h) = ui::measure_text(&initials, 1, font_size);
            canvas.draw_text(
                (size - w as i32) / 2,
                (size - h as i32) / 2,
                0xFFFFFFFF,
                1,
                font_size,
                &initials,
            );
            canvas.copy_pixels_to(&mut pixels);
        }
        Self {
            canvas,
            pixels,
            ring,
            last: 0,
        }
    }

    pub fn emphasis(&mut self, alpha: u32) {
        if self.last == alpha {
            return;
        }
        self.last = alpha;
        for &(idx, coverage) in &self.ring {
            let a = (coverage * alpha + 32) / 64;
            self.pixels[idx] = if a == 0 { 0 } else { (a << 24) | 0xFFFFFF };
        }
        self.canvas.copy_pixels_from(&self.pixels);
    }

    pub fn place(&self, x: i32, y: i32) {
        self.canvas.set_position(x - PAD, y - PAD);
    }
}

const AVATAR_PALETTE: [u32; 8] = [
    0xFF4E79A7, 0xFFF28E2B, 0xFFE15759, 0xFF76B7B2, 0xFF59A14F, 0xFFB07AA1, 0xFF9C755F, 0xFF5470C6,
];

fn avatar_color(seed: &str) -> u32 {
    let mut h: u32 = 0x811C9DC5;
    for b in seed.bytes() {
        h = h.wrapping_mul(0x01000193) ^ b as u32;
    }
    AVATAR_PALETTE[(h as usize) % AVATAR_PALETTE.len()]
}

fn compute_initials(display: &str, fallback: &str) -> String {
    let src = if display.trim().is_empty() {
        fallback
    } else {
        display
    };
    let mut out = String::new();
    let mut prev_space = true;
    for c in src.chars() {
        if c.is_whitespace() {
            prev_space = true;
            continue;
        }
        if prev_space {
            for u in c.to_uppercase() {
                out.push(u);
            }
            if out.chars().count() >= 2 {
                break;
            }
            prev_space = false;
        }
    }
    if out.is_empty() {
        out.push('?');
    }
    out
}

fn rgba(a: u32, r: u32, g: u32, b: u32) -> u32 {
    ((a.min(255)) << 24) | ((r.min(255)) << 16) | ((g.min(255)) << 8) | b.min(255)
}

fn blend_rgb(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(255);
    let inv = 255 - t;
    let aa = (a >> 24) & 0xFF;
    let ar = (a >> 16) & 0xFF;
    let ag = (a >> 8) & 0xFF;
    let ab = a & 0xFF;
    let ba = (b >> 24) & 0xFF;
    let br = (b >> 16) & 0xFF;
    let bg = (b >> 8) & 0xFF;
    let bb = b & 0xFF;
    rgba(
        (aa * inv + ba * t) / 255,
        (ar * inv + br * t) / 255,
        (ag * inv + bg * t) / 255,
        (ab * inv + bb * t) / 255,
    )
}

fn load_image_pixels(path: &str, max_pixels: usize) -> Option<(Vec<u32>, u32, u32)> {
    use anyos_std::fs;
    let fd = fs::open(path, 0);
    if fd == u32::MAX {
        return None;
    }
    let mut data: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = fs::read(fd, &mut buf);
        if n == 0 || n == u32::MAX {
            break;
        }
        data.extend_from_slice(&buf[..n as usize]);
    }
    fs::close(fd);
    let info = libimage_client::probe(&data)?;
    let w = info.width;
    let h = info.height;
    if w == 0 || h == 0 {
        return None;
    }
    let pixel_count = (w as usize).saturating_mul(h as usize);
    if pixel_count == 0 || pixel_count > max_pixels {
        return None;
    }
    let mut pixels = alloc::vec![0u32; pixel_count];
    let mut scratch = alloc::vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut pixels, &mut scratch).ok()?;
    Some((pixels, w, h))
}

fn load_avatar_image(path: &str, target_size: u32) -> Option<(Vec<u32>, u32, u32)> {
    let (pixels, w, h) = load_image_pixels(path, 4 * 1024 * 1024)?;
    let side = w.min(h);
    let ox = (w - side) / 2;
    let oy = (h - side) / 2;
    let mut cropped = alloc::vec![0u32; (side as usize) * (side as usize)];
    for y in 0..side {
        let src_off = ((oy + y) * w + ox) as usize;
        let dst_off = (y * side) as usize;
        cropped[dst_off..dst_off + side as usize]
            .copy_from_slice(&pixels[src_off..src_off + side as usize]);
    }
    let mut scaled = alloc::vec![0u32; (target_size as usize) * (target_size as usize)];
    if libimage_client::scale_image(
        &cropped,
        side,
        side,
        &mut scaled,
        target_size,
        target_size,
        libimage_client::MODE_SCALE,
    ) {
        Some((scaled, target_size, target_size))
    } else {
        Some((cropped, side, side))
    }
}
