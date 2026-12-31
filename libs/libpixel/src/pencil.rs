//! Draw a polyline like a soft pencil on a transparent ARGB layer.
//! The caller owns the pixels. Grain belongs to the paper, so a stroke looks
//! the same whether drawn in one pass or extended over many frames.

pub struct Pencil<'a> {
    pixels: &'a mut [u32],
    width: usize,
    height: usize,
    rgb: u32,
    bounds: [usize; 4],
}

impl<'a> Pencil<'a> {
    pub fn new(pixels: &'a mut [u32], width: u32, rgb: u32) -> Option<Self> {
        let width = width as usize;
        let height = pixels.len().checked_div(width)?;
        if height == 0 || height * width != pixels.len() {
            return None;
        }
        Some(Self {
            pixels,
            width,
            height,
            rgb: rgb & 0x00ff_ffff,
            bounds: [width, height, 0, 0],
        })
    }

    /// Join successive points (pixel x, y, tip radius) with rounded ends.
    /// Use the maximum coverage at crossings rather than darkening the joins.
    pub fn line(&mut self, a: [f32; 3], b: [f32; 3]) {
        let [x, y, r] = a;
        let (dx, dy) = (b[0] - x, b[1] - y);
        let len2 = dx * dx + dy * dy;
        let pad = r.max(b[2]) + 1.5;
        let left = (x.min(b[0]) - pad) as usize;
        let top = (y.min(b[1]) - pad) as usize;
        let right = self.width.min((x.max(b[0]) + pad + 1.0) as usize);
        let bottom = self.height.min((y.max(b[1]) + pad + 1.0) as usize);
        for py in top..bottom {
            for px in left..right {
                let (u, v) = (px as f32 + 0.5 - x, py as f32 + 0.5 - y);
                let t = ((u * dx + v * dy) / len2.max(0.0001)).clamp(0.0, 1.0);
                let (u, v) = (u - t * dx, v - t * dy);
                let d2 = u * u + v * v;
                let radius = r + t * (b[2] - r);
                // Vary both the edge and the deposit on individual paper fibres.
                let seed =
                    (px as u32).wrapping_mul(0x9e3779b9) ^ (py as u32).wrapping_mul(0x85ebca6b);
                let grain = (seed ^ (seed >> 16)).wrapping_mul(0x7feb352d);
                // Keep edge variation below 0.2 physical pixels at every scale.
                let tip = radius + ((grain >> 24) as f32 - 127.5) * 0.0007;
                // Signed distance near the edge, without a square root.
                let coverage = (0.5 + (tip * tip - d2) / (2.0 * tip.max(0.5))).clamp(0.0, 1.0);
                let alpha = (coverage * (255 - (grain & 7)) as f32) as u32;
                let pixel = &mut self.pixels[py * self.width + px];
                if alpha > *pixel >> 24 {
                    *pixel = (alpha << 24) | self.rgb;
                    let [l, t, r, b] = &mut self.bounds;
                    *l = (*l).min(px);
                    *t = (*t).min(py);
                    *r = (*r).max(px + 1);
                    *b = (*b).max(py + 1);
                }
            }
        }
    }

    /// Changed pixels as [left, top, width, height], suitable for Canvas.
    pub fn damage(&self) -> Option<[u32; 4]> {
        let [l, t, r, b] = self.bounds;
        if r <= l || b <= t {
            return None;
        }
        Some([l as u32, t as u32, (r - l) as u32, (b - t) as u32])
    }
}
