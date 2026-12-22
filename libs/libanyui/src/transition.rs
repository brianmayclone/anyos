//! Page transitions. The old pixels of an area are kept when a program is
//! about to replace its contents. While the new page is already complete in
//! the back buffer, publication mixes both into the window surface.
use alloc::vec::Vec;

pub const FADE: u32 = 0;
/// The new page comes in from the right.
pub const FORWARD: u32 = 1;
/// The new page comes in from the left.
pub const BACK: u32 = 2;

pub type Area = (i32, i32, u32, u32);

pub struct Transition {
    old: Vec<u32>,
    /// Physical pixels, inside the window
    pub area: Area,
    kind: u32,
    duration_ms: u32,
    /// Set by the first frame. Building the new page costs no animation time.
    start_ms: Option<u32>,
}

impl Transition {
    /// Keep the pixels of `area`. None if it is not completely in the window.
    pub fn capture(
        pixels: &[u32], stride: u32, area: Area, kind: u32, duration_ms: u32,
    ) -> Option<Self> {
        let (x, y, w, h) = area;
        let rows = pixels.len() as u32 / stride.max(1);
        if x < 0 || y < 0 || w == 0 || h == 0 || kind > BACK || duration_ms == 0
            || (x as u32).checked_add(w)? > stride || (y as u32).checked_add(h)? > rows
        {
            return None;
        }
        let mut old = Vec::new();
        old.try_reserve_exact(w as usize * h as usize).ok()?;
        for row in 0..h as usize {
            let from = (y as usize + row) * stride as usize + x as usize;
            old.extend_from_slice(&pixels[from..from + w as usize]);
        }
        Some(Self { old, area, kind, duration_ms: duration_ms.min(1000), start_ms: None })
    }

    /// Eased position, 0 to 256. The page starts fast and settles gently.
    pub fn position(&mut self, now: u32) -> u32 {
        let start = *self.start_ms.get_or_insert(now);
        let elapsed = now.wrapping_sub(start);
        if elapsed >= self.duration_ms {
            return 256;
        }
        let left = 256 - elapsed * 256 / self.duration_ms;
        256 - (left * left * left >> 16)
    }

    /// Write the picture at `position` to `out`. Both buffers cover the window.
    pub fn compose(&self, new: &[u32], out: &mut [u32], stride: u32, position: u32) {
        let (x, y, w, h) = self.area;
        let (w, shift) = (w as usize, (w * position / 256) as usize);
        for row in 0..h as usize {
            let at = (y as usize + row) * stride as usize + x as usize;
            let (new, out) = (&new[at..at + w], &mut out[at..at + w]);
            let old = &self.old[row * w..][..w];
            match self.kind {
                FORWARD => {
                    out[..w - shift].copy_from_slice(&old[shift..]);
                    out[w - shift..].copy_from_slice(&new[..shift]);
                }
                BACK => {
                    out[shift..].copy_from_slice(&old[..w - shift]);
                    out[..shift].copy_from_slice(&new[w - shift..]);
                }
                _ => {
                    for ((out, new), old) in out.iter_mut().zip(new).zip(old) {
                        *out = mix(*old, *new, position);
                    }
                }
            }
        }
    }
}

fn mix(from: u32, to: u32, amount: u32) -> u32 {
    let part = |mask: u32| {
        ((from & mask) * (256 - amount) + (to & mask) * amount) >> 8 & mask
    };
    let high = |v: u32| v >> 8 & 0x00FF_00FF;
    let ag = (high(from) * (256 - amount) + high(to) * amount) & 0xFF00_FF00;
    ag | part(0x00FF_00FF)
}
