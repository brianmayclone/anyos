//! A bounded snapshot of WinRT containers and solid or textured sprites.
//! Keep the original geometry so resize can resolve relative dimensions anew.
use super::*;

pub(super) struct Sprites {
    image: ui::ImageView,
    nodes: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Bounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    opacity: f32,
}

// A high parent bit marks a texture. The low 16 bits index the parent
// packet, bits 16–17 encode stretch, and bit 18 selects linear filtering.
// The color word holds width and height. Following packets contain two
// alignment ratios and straight ARGB texels, padded to whole packets.
struct Texture<'a> {
    pixels: &'a [u8],
    width: usize,
    height: usize,
    origin: (f32, f32),
    scale: (f32, f32),
    linear: bool,
}
impl<'a> Texture<'a> {
    fn decode(bytes: &'a [u8], flags: u32, extent: u32, b: Bounds) -> Option<(Self, usize)> {
        let w = (extent & 65535) as usize;
        let h = (extent >> 16) as usize;
        if w == 0 || h == 0 {
            return None;
        }
        let length = w.checked_mul(h)?.checked_mul(4)?.checked_add(8)?;
        let pixels = bytes.get(8..length)?;
        let x = f32::from_le_bytes(bytes[..4].try_into().ok()?);
        let y = f32::from_le_bytes(bytes[4..8].try_into().ok()?);
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return None;
        }
        // Match the rounded sprite edges, including negative origins.
        // Mixing rounded coverage with a half-pixel origin loses the last row.
        let round = |v: f32| {
            let t = v + 0.5;
            let n = t as i64 as f32;
            if n > t {
                n - 1.
            } else {
                n
            }
        };
        let left = round(b.x);
        let top = round(b.y);
        let width = round(b.x + b.w) - left;
        let height = round(b.y + b.h) - top;
        let (sx, sy) = (width / w as f32, height / h as f32);
        let (sx, sy) = match (flags >> 16) & 3 {
            0 => (1., 1.),
            1 => (sx, sy),
            2 => (sx.min(sy), sx.min(sy)),
            _ => (sx.max(sy), sx.max(sy)),
        };
        let origin = (
            left + (width - sx * w as f32) * x,
            top + (height - sy * h as f32) * y,
        );
        Some((
            Self {
                pixels,
                width: w,
                height: h,
                origin,
                scale: (sx, sy),
                linear: flags & (1 << 18) != 0,
            },
            length.div_ceil(SPRITE_BYTES),
        ))
    }

    fn sample(&self, x: usize, y: usize) -> u32 {
        let x = (x as f32 + 0.5 - self.origin.0) / self.scale.0;
        let y = (y as f32 + 0.5 - self.origin.1) / self.scale.1;
        if !(0.0..self.width as f32).contains(&x) || !(0.0..self.height as f32).contains(&y) {
            return 0;
        }
        let at = |i: usize, j: usize| {
            let k = 4 * (j * self.width + i);
            u32::from_le_bytes(self.pixels[k..k + 4].try_into().unwrap())
        };
        if !self.linear {
            return at(x as usize, y as usize);
        }
        let x = (x - 0.5).clamp(0., (self.width - 1) as f32);
        let y = (y - 0.5).clamp(0., (self.height - 1) as f32);
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f32, y - j as f32);
        if fx == 0. && fy == 0. {
            return at(i, j);
        }
        let (r, b) = ((i + 1).min(self.width - 1), (j + 1).min(self.height - 1));
        let taps = [
            (at(i, j), (1. - fx) * (1. - fy)),
            (at(r, j), fx * (1. - fy)),
            (at(i, b), (1. - fx) * fy),
            (at(r, b), fx * fy),
        ];
        // Interpolate premultiplied samples, then return straight ARGB.
        let mut a = 0.;
        let mut rgb = [0.; 3];
        for (c, weight) in taps {
            let alpha = (c >> 24) as f32 * weight;
            a += alpha;
            for (shift, ch) in rgb.iter_mut().enumerate() {
                *ch += ((c >> (shift * 8)) & 255) as f32 * alpha;
            }
        }
        if a < 0.5 {
            return 0;
        }
        let mut result = ((a + 0.5) as u32) << 24;
        for (shift, ch) in rgb.iter().enumerate() {
            result |= ((ch / a + 0.5) as u32) << (shift * 8);
        }
        result
    }
}

impl Sprites {
    pub(super) fn set(child: &mut Child, data: &[u8], scale: u32) -> Option<()> {
        if !data.is_empty() {
            // Keep the original GDI layer below the composition overlay.
            child.backing_view();
        }
        Self::attach(&mut child.sprites, child.ctrl, data, scale)
    }

    /// Show the tree above the own picture of `ctrl`. An empty one removes it.
    pub(super) fn attach(slot: &mut Option<Self>, ctrl: ui::Control, data: &[u8], scale: u32) -> Option<()> {
        if data.is_empty() {
            if let Some(old) = slot.take() {
                old.image.remove();
            }
            return Some(());
        }
        let size = ctrl.get_size();
        let sprites = slot.get_or_insert_with(|| {
            let image = ui::ImageView::new(0, 0);
            image.set_scale_mode(ui::SCALE_STRETCH);
            ctrl.add_child(image.id());
            Self {
                image,
                nodes: Vec::new(),
            }
        });
        sprites.nodes.clear();
        sprites.nodes.try_reserve_exact(data.len()).ok()?;
        sprites.nodes.extend_from_slice(data);
        sprites.update(size, scale)
    }

    pub(super) fn update(&self, size: (u32, u32), scale: u32) -> Option<()> {
        let w = dpi::scale_size(size.0, scale) as usize;
        let h = dpi::scale_size(size.1, scale) as usize;
        let count = w.checked_mul(h)?;
        if count > 4096 * 4096 {
            return None;
        }
        self.image.set_size(size.0, size.1);
        if count == 0 {
            return Some(());
        }
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).ok()?;
        pixels.resize(count, 0u32);
        let mut hierarchy = Vec::new();
        hierarchy
            .try_reserve_exact(self.nodes.len() / SPRITE_BYTES + 1)
            .ok()?;
        hierarchy.push(Bounds {
            x: 0.,
            y: 0.,
            w: w as f32,
            h: h as f32,
            opacity: 1.,
        });
        let mut cursor = 0;
        while cursor < self.nodes.len() {
            let entry = self.nodes.get(cursor..cursor + SPRITE_BYTES)?;
            cursor += SPRITE_BYTES;
            let word = |i: usize| u32::from_le_bytes(entry[i * 4..i * 4 + 4].try_into().unwrap());
            let f = |i| f32::from_bits(word(i));
            let p = *hierarchy.get((word(0) & 65535) as usize)?;
            let b = Bounds {
                x: p.x + f(1) + p.w * f(3),
                y: p.y + f(2) + p.h * f(4),
                w: f(5) + p.w * f(7),
                h: f(6) + p.h * f(8),
                opacity: p.opacity * f(9).clamp(0., 1.),
            };
            hierarchy.push(b);
            let color = word(10);
            let texture = if word(0) >> 31 != 0 {
                let (image, blocks) = Texture::decode(&self.nodes[cursor..], word(0), color, b)?;
                cursor += blocks * SPRITE_BYTES;
                if cursor > self.nodes.len() {
                    return None;
                }
                hierarchy.resize(hierarchy.len() + blocks, b);
                Some(image)
            } else {
                None
            };
            if (texture.is_none() && color >> 24 == 0) || b.opacity <= 0. || b.w <= 0. || b.h <= 0.
            {
                continue;
            }
            let edge = |coord: f32, limit: usize| ((coord + 0.5) as usize).min(limit);
            let (left, right) = (edge(b.x, w), edge(b.x + b.w, w));
            if right <= left {
                continue;
            }
            for y in edge(b.y, h)..edge(b.y + b.h, h) {
                for (offset, dst) in pixels[y * w + left..y * w + right].iter_mut().enumerate() {
                    let color = texture
                        .as_ref()
                        .map_or(color, |t| t.sample(left + offset, y));
                    let alpha = ((color >> 24) as f32 * b.opacity + 0.5) as u32;
                    if alpha == 0 {
                        continue;
                    }
                    let behind = ((*dst >> 24) * (255 - alpha) + 127) / 255;
                    let a = alpha + behind;
                    let channel = |shift: u32| {
                        (((color >> shift) & 255) * alpha
                            + ((*dst >> shift) & 255) * behind
                            + a / 2)
                            / a
                    };
                    *dst = (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
                }
            }
        }
        self.image.set_pixels(&pixels, w as u32, h as u32);
        Some(())
    }
}
