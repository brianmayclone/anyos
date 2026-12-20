//! A bounded snapshot of WinRT container and solid-color sprite visuals.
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

impl Sprites {
    pub(super) fn set(child: &mut Child, data: &[u8], scale: u32) -> Option<()> {
        if data.is_empty() {
            if let Some(old) = child.sprites.take() {
                old.image.remove();
            }
            return Some(());
        }
        let ctrl = child.ctrl;
        let size = ctrl.get_size();
        // Keep the original GDI layer below the composition overlay.
        child.backing_view();
        let sprites = child.sprites.get_or_insert_with(|| {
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
        if count > 1024 * 1024 {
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
        for entry in self.nodes.chunks_exact(SPRITE_BYTES) {
            let word = |i: usize| u32::from_le_bytes(entry[i * 4..i * 4 + 4].try_into().unwrap());
            let f = |i| f32::from_bits(word(i));
            let p = *hierarchy.get(word(0) as usize)?;
            let b = Bounds {
                x: p.x + f(1) + p.w * f(3),
                y: p.y + f(2) + p.h * f(4),
                w: f(5) + p.w * f(7),
                h: f(6) + p.h * f(8),
                opacity: p.opacity * f(9).clamp(0., 1.),
            };
            hierarchy.push(b);
            let color = word(10);
            let alpha = ((color >> 24) as f32 * b.opacity + 0.5) as u32;
            if alpha == 0 || b.w <= 0. || b.h <= 0. {
                continue;
            }
            let edge = |coord: f32, limit: usize| ((coord + 0.5) as usize).min(limit);
            let (left, right) = (edge(b.x, w), edge(b.x + b.w, w));
            if right <= left {
                continue;
            }
            for y in edge(b.y, h)..edge(b.y + b.h, h) {
                for dst in &mut pixels[y * w + left..y * w + right] {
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
