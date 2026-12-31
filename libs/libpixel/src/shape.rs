//! Filled shapes with soft edges in a buffer of ARGB pixels: rectangles, round
//! rectangles, polygons and pictures. For what a program draws itself, such as
//! the cards and boards of the games. A clip limits what a call may touch.

use crate::coverage;

pub struct Surface<'a> {
    pub pixels: &'a mut [u32],
    pub width: i32,
    pub height: i32,
    /// Left, top, right and bottom. Nothing outside is drawn.
    pub clip: [i32; 4],
}

/// `color` with only `part` of 64 of its opacity over `below`.
#[inline]
pub fn over(below: u32, color: u32, part: u32) -> u32 {
    let alpha = ((color >> 24) * part + 32) / 64;
    if alpha == 0 {
        return below;
    }
    if alpha >= 255 {
        return color;
    }
    let under = (below >> 24) * (255 - alpha) / 255;
    let all = alpha + under;
    let channel = |shift: u32| (((color >> shift & 255) * alpha + (below >> shift & 255) * under + all / 2) / all) << shift;
    all << 24 | channel(16) | channel(8) | channel(0)
}

impl<'a> Surface<'a> {
    /// The height follows from the number of pixels.
    pub fn new(pixels: &'a mut [u32], width: i32) -> Self {
        let height = if width > 0 { (pixels.len() / width as usize) as i32 } else { 0 };
        Self { pixels, width, height, clip: [0, 0, width.max(0), height] }
    }

    /// The part of a rectangle that may be drawn.
    fn visible(&self, x: i32, y: i32, w: i32, h: i32) -> [i32; 4] {
        [
            x.max(self.clip[0]).max(0),
            y.max(self.clip[1]).max(0),
            x.saturating_add(w).min(self.clip[2]).min(self.width),
            y.saturating_add(h).min(self.clip[3]).min(self.height),
        ]
    }

    #[inline]
    fn blend(&mut self, x: i32, y: i32, color: u32, part: u32) {
        let at = (y * self.width + x) as usize;
        self.pixels[at] = over(self.pixels[at], color, part);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let [left, top, right, bottom] = self.visible(x, y, w, h);
        for y in top..bottom {
            for x in left..right {
                self.blend(x, y, color, 64);
            }
        }
    }

    pub fn fill_round(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        let radius = radius.min(w / 2).min(h / 2).max(0);
        let [left, top, right, bottom] = self.visible(x, y, w, h);
        for py in top..bottom {
            let from_edge = (py - y).min(y + h - 1 - py);
            for px in left..right {
                let part = coverage::samples((px - x).min(x + w - 1 - px), from_edge, radius);
                self.blend(px, py, color, part);
            }
        }
    }

    /// A closed outline of at most 128 corners. Where it overlaps itself it is empty.
    pub fn fill_polygon(&mut self, corners: &[[f32; 2]], color: u32) {
        const LINES: usize = 4;
        const MOST: usize = 16;
        let bound = |axis: usize| {
            corners.iter().fold((f32::MAX, f32::MIN), |(low, high), c| (low.min(c[axis]), high.max(c[axis])))
        };
        let ((x0, x1), (y0, y1)) = (bound(0), bound(1));
        if corners.len() < 3 || corners.len() > 128 || !(x1 - x0 < 1e5 && y1 - y0 < 1e5) {
            return;
        }
        let [left, top, right, bottom] =
            self.visible(x0 as i32 - 1, y0 as i32 - 1, (x1 - x0) as i32 + 4, (y1 - y0) as i32 + 4);
        for y in top..bottom {
            let mut cuts = [[0f32; MOST]; LINES];
            let mut count = [0usize; LINES];
            for (n, (cuts, count)) in cuts.iter_mut().zip(&mut count).enumerate() {
                let at = y as f32 + (n as f32 + 0.5) / LINES as f32;
                let mut from = corners[corners.len() - 1];
                for &to in corners {
                    if (from[1] <= at) != (to[1] <= at) && *count < MOST {
                        // Few corners: sorted while they come in.
                        let cut = from[0] + (at - from[1]) * (to[0] - from[0]) / (to[1] - from[1]);
                        let mut place = *count;
                        while place > 0 && cuts[place - 1] > cut {
                            cuts[place] = cuts[place - 1];
                            place -= 1;
                        }
                        cuts[place] = cut;
                        *count += 1;
                    }
                    from = to;
                }
            }
            for x in left..right {
                let (start, end) = (x as f32, x as f32 + 1.0);
                let mut part = 0f32;
                for (cuts, count) in cuts.iter().zip(&count) {
                    for pair in cuts[..*count].chunks_exact(2) {
                        part += (pair[1].min(end) - pair[0].max(start)).max(0.0);
                    }
                }
                let part = (part * 64.0 / LINES as f32 + 0.5) as u32;
                if part > 0 {
                    self.blend(x, y, color, part.min(64));
                }
            }
        }
    }

    /// A picture of `width` pixels per line in its own size.
    pub fn picture(&mut self, picture: &[u32], width: i32, x: i32, y: i32) {
        self.squeezed(picture, width, x, y, width);
    }

    /// Like [`Self::picture`], pressed together to `shown` pixels around its middle.
    pub fn squeezed(&mut self, picture: &[u32], width: i32, x: i32, y: i32, shown: i32) {
        if width <= 0 || shown <= 0 {
            return;
        }
        let shown = shown.min(width);
        let x = x + (width - shown) / 2;
        let [left, top, right, bottom] = self.visible(x, y, shown, (picture.len() / width as usize) as i32);
        for py in top..bottom {
            let line = ((py - y) * width) as usize;
            for px in left..right {
                let color = picture[line + ((px - x) * width / shown) as usize];
                if color >> 24 == 255 {
                    self.pixels[(py * self.width + px) as usize] = color;
                } else if color >> 24 != 0 {
                    self.blend(px, py, color, 64);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_as_polygon_and_as_round_shape_is_the_same() {
        let mut one = [0xff00_0000u32; 400];
        let mut two = one;
        Surface::new(&mut one, 20).fill_polygon(&[[3.0, 4.0], [15.0, 4.0], [15.0, 11.0], [3.0, 11.0]], 0xffff_ffff);
        Surface::new(&mut two, 20).fill_round(3, 4, 12, 7, 0, 0xffff_ffff);
        assert_eq!(one, two);
        assert_eq!(one.iter().filter(|p| **p == 0xffff_ffff).count(), 84);
    }

    #[test]
    fn half_a_pixel_is_half_covered() {
        let mut pixels = [0xff00_0000u32; 16];
        Surface::new(&mut pixels, 4).fill_polygon(&[[1.5, 1.0], [3.0, 1.0], [3.0, 2.0], [1.5, 2.0]], 0xffff_ffff);
        assert!((126..=129).contains(&(pixels[5] & 255)));
        assert_eq!((pixels[6], pixels[4], pixels[1]), (0xffff_ffff, 0xff00_0000, 0xff00_0000));
    }

    #[test]
    fn nothing_is_drawn_outside() {
        let mut pixels = [0u32; 100];
        let mut surface = Surface::new(&mut pixels, 10);
        surface.clip = [2, 2, 5, 5];
        surface.fill_round(-50, -50, 200, 200, 9, 0xff11_2233);
        surface.fill_polygon(&[[-9.0, -9.0], [40.0, -9.0], [40.0, 40.0], [-9.0, 40.0]], 0xff11_2233);
        surface.picture(&[0xff11_2233; 900], 30, -5, -5);
        surface.squeezed(&[0xff11_2233; 900], 30, -5, -5, 7);
        surface.fill_rect(i32::MAX - 2, 0, 50, 50, 0xff11_2233);
        surface.fill_polygon(&[[f32::NAN, 0.0], [1.0, 1.0], [2.0, 9.0]], 0xff11_2233);
        assert_eq!(pixels.iter().filter(|p| **p != 0).count(), 9);
    }

    #[test]
    fn colours_mix_by_opacity() {
        assert_eq!(over(0xff00_0000, 0xffff_ffff, 64), 0xffff_ffff);
        assert_eq!(over(0xff12_3456, 0x00ff_ffff, 64), 0xff12_3456);
        assert_eq!(over(0, 0x80ff_0000, 64), 0x80ff_0000);
        assert_eq!(over(0xff00_0000, 0x80ff_ffff, 64), 0xff80_8080);
    }
}
