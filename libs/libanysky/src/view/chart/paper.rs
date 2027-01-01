//! A surveyor's sheet. Coordinates for the engravings are in a 768 by 640 drawing.

use alloc::vec::Vec;
use crate::math::{cos, hash2, mix, noise, sin, smooth, sqrt, unit, TAU};

const SEPIA: [u8; 3] = [65, 36, 16];
const LIGHT: [u8; 3] = [255, 239, 198];

struct Sheet {
    pixels: Vec<u8>,
    width: usize,
    height: usize,
}

pub(super) fn paper(width: usize, height: usize) -> Vec<u8> {
    let mut page = Sheet { pixels: Vec::with_capacity(width * height * 4), width, height };
    for j in 0..height {
        let y = (j as f32 + 0.5) * 640.0 / height as f32;
        for i in 0..width {
            let x = (i as f32 + 0.5) * 768.0 / width as f32;
            let edge = x.min(768.0 - x).min(y.min(640.0 - y));
            let grain = unit(hash2(i as i32, j as i32, 731));
            let cloud = noise(x / 74.0, y / 74.0, 91);
            let pulp = noise(x / 15.0, y / 15.0, 10);
            let fibre = noise(x / 6.0, y / 1.7, 13);
            let foxing = smooth(0.68, 0.94, pulp * 0.6 + cloud * 0.2 + grain * 0.2);
            let stain = (1.0 - smooth(0.0, 110.0, edge)) * (0.28 + cloud);
            let wear = stain * 23.0 + foxing * 37.0 + (1.0 - smooth(0.0, 17.0, edge)) * 45.0;
            let tone = (grain - 0.5) * 24.0 + (cloud - 0.5) * 19.0
                + (pulp - 0.5) * 12.0 + (fibre - 0.5) * 14.0;
            page.pixels.extend_from_slice(&[
                (227.0 + tone - wear) as u8,
                (206.0 + tone - wear * 1.16) as u8,
                (173.0 + tone - wear * 1.26) as u8,
                255,
            ]);
        }
    }
    page.graticule();
    page.corner_straps();
    page.rose([100.0, 529.0]);
    page.airship([96.0, 210.0]);
    page.pixels
}

impl Sheet {
    /// A round-ended stroke. Only visit the small rectangle around the cut.
    fn stroke(&mut self, a: [f32; 2], b: [f32; 2], width: f32, ink: [u8; 3], strength: f32) {
        let (kx, ky) = (self.width as f32 / 768.0, self.height as f32 / 640.0);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let inv = 1.0 / (dx * dx + dy * dy).max(0.001);
        let r = width * 0.5;
        let x0 = ((a[0].min(b[0]) - r) * kx) as usize;
        let y0 = ((a[1].min(b[1]) - r) * ky) as usize;
        let x1 = ((a[0].max(b[0]) + r) * kx) as usize + 1;
        let y1 = ((a[1].max(b[1]) + r) * ky) as usize + 1;
        for j in y0..y1.min(self.height) {
            for i in x0..x1.min(self.width) {
                let x = (i as f32 + 0.5) / kx - a[0];
                let y = (j as f32 + 0.5) / ky - a[1];
                let t = ((x * dx + y * dy) * inv).clamp(0.0, 1.0);
                let (u, v) = (x - t * dx, y - t * dy);
                let d = sqrt(u * u + v * v);
                let cover = (r + 0.5 - d).clamp(0.0, width.min(1.0));
                let at = (j * self.width + i) * 4;
                for (pixel, dye) in self.pixels[at..at + 3].iter_mut().zip(ink) {
                    *pixel = mix(*pixel as f32, dye as f32, strength * cover) as u8;
                }
            }
        }
    }

    fn graticule(&mut self) {
        // The middle meridians pass through the workshop.
        for vertical in [false, true] {
            let (across, along) = if vertical { (768.0, 640.0) } else { (640.0, 768.0) };
            let point = |x, y| if vertical { [x, y] } else { [y, x] };
            for n in 0..12 {
                let x = if vertical { 55.0 } else { 23.0 } + n as f32 * 68.0;
                if x < across - 20.0 {
                    self.stroke(point(x, 20.0), point(x, along - 20.0), 1.1, SEPIA, 0.29);
                }
            }
            for edge in [0.0, across] {
                let at = |x: f32, y| point((edge - x).abs(), y);
                for (x, w, alpha) in [(12.0, 1.4, 0.8), (14.0, 1.0, 0.6), (19.0, 1.4, 0.85), (21.0, 0.8, 0.55)] {
                    self.stroke(at(x, x), at(x, along - x), w, SEPIA, alpha);
                }
                for n in 1..((along - 38.0) / 8.5) as usize {
                    let y = 19.0 + n as f32 * 8.5;
                    self.stroke(at(14.0, y), at(if n % 4 == 0 { 23.5 } else { 17.0 }, y), 1.0, SEPIA, 0.75);
                    if n % 8 == 4 && y + 34.0 < along - 19.0 {
                        self.stroke(at(16.5, y), at(16.5, y + 34.0), 4.0, SEPIA, 0.52);
                    }
                }
            }
        }
        // Small registration crosses for aligning the printing plates.
        for [x, y] in [[191.0, 91.0], [327.0, 159.0], [599.0, 295.0], [531.0, 499.0], [259.0, 567.0], [123.0, 363.0]] {
            self.stroke([x - 5.0, y], [x + 5.0, y], 1.7, SEPIA, 0.68);
            self.stroke([x, y - 5.0], [x, y + 5.0], 1.7, SEPIA, 0.68);
        }
        // Survey arcs and the fine radial divisions of the plotting circle.
        let at = |a: f32, r: f32| [395.0 + cos(a) * r, 365.0 + sin(a) * r];
        for i in 0..360 {
            let a = i as f32 * TAU / 360.0;
            let b = (i + 1) as f32 * TAU / 360.0;
            for r in [134.0, 250.0] {
                self.stroke(at(a, r), at(b, r), 1.0, SEPIA, 0.31);
                let len = if i % 15 == 0 { 8.0 } else { 3.0 };
                self.stroke(at(a, r), at(a, r - len), 0.8, SEPIA, 0.36);
            }
            if i % 15 == 0 {
                self.stroke(at(a, 24.0), at(a, 250.0), 0.9, SEPIA, 0.15);
            }
        }
    }

    /// Curled brass straps pin the ruled sheet down at its four corners.
    fn corner_straps(&mut self) {
        for (x, y, sx, sy) in [(0., 0., 1., 1.), (768., 0., -1., 1.),
                                (0., 640., 1., -1.), (768., 640., -1., -1.)] {
            let point = |u: f32, v: f32| [x + u * sx, y + v * sy];
            let mut strip = |a: [f32; 2], b: [f32; 2], w: f32| {
                self.stroke([a[0] + 1., a[1] + 1.6], [b[0] + 1., b[1] + 1.6], w + 1.5, SEPIA, 0.42);
                self.stroke(a, b, w + 0.9, SEPIA, 0.98);
                self.stroke(a, b, w - 1.1, [171, 129, 78], 1.);
                self.stroke([a[0] - 0.6, a[1] - 0.6], [b[0] - 0.6, b[1] - 0.6], 0.8, LIGHT, 0.75);
            };
            for flip in [false, true] {
                let pt = |u, v| if flip { point(v, u) } else { point(u, v) };
                strip(pt(9., 9.), pt(75., 9.), 4.5);
                let mut prev = pt(66., 9.);
                // A bowed rib curls back around a pierced centre.
                for i in 1..=45 {
                    let t = i as f32 / 45.;
                    let a = -1.1 + 6.6 * t;
                    let r = 22. * (1. - t) + 1.8 * t;
                    let next = pt(38. + cos(a) * r + 18. * (1. - t) * (1. - t),
                                  24. + sin(a) * r * 0.73);
                    strip(prev, next, 2.8);
                    prev = next;
                }
                strip(pt(11., 11.), pt(26., 26.), 4.);
            }
            let pin = point(15., 15.);
            self.stroke(pin, pin, 10., SEPIA, 1.);
            self.stroke([pin[0] - 0.5, pin[1] - 0.7], pin, 7.8, [196, 154, 95], 1.);
            self.stroke([pin[0] - 2., pin[1] + 1.6], [pin[0] + 2., pin[1] - 1.6], 1.5, SEPIA, 1.);
        }
    }

    fn rose(&mut self, [x, y]: [f32; 2]) {
        let at = |a: f32, r: f32| [x + cos(a) * r, y + sin(a) * r];
        for i in 0..120 {
            let a = i as f32 * TAU / 120.0;
            let b = (i + 1) as f32 * TAU / 120.0;
            for (r, w) in [(35.0, 1.2), (42.0, 1.7), (45.0, 0.9)] {
                self.stroke(at(a, r), at(b, r), w, SEPIA, 0.82);
            }
            self.stroke(at(a, 41.0), at(a, if i % 5 == 0 { 35.0 } else { 38.5 }), 0.9, SEPIA, 0.75);
        }
        for i in 0..8 {
            let a = i as f32 * TAU / 8.0;
            let tip = at(a, if i % 2 == 0 { 55.0 } else { 31.0 });
            for side in [-1.0, 1.0] {
                let base = at(a + side * TAU / 16.0, 11.0);
                // One half of the compass needle is hatched, the other catches light.
                for j in 0..10 {
                    let p = [mix(x, base[0], j as f32 / 10.0), mix(y, base[1], j as f32 / 10.0)];
                    self.stroke(p, tip, 1.0, if side < 0.0 { SEPIA } else { LIGHT }, 0.64);
                }
                self.stroke(base, tip, 1.3, SEPIA, 0.92);
            }
        }
        for (w, ink) in [(14.0, SEPIA), (11.0, LIGHT), (8.0, SEPIA), (4.0, LIGHT)] {
            self.stroke([x, y], [x, y], w, ink, 0.95);
        }
    }

    fn airship(&mut self, [x, y]: [f32; 2]) {
        let mut line = |u, v, w, h, size, shade| {
            self.stroke([x + u, y + v], [x + w, y + h], size, SEPIA, shade);
        };
        // A few runs of the burin suggest its shadow over the sheet.
        for i in -42..42 {
            let h = 11.0 * sqrt(1.0 - (i * i) as f32 / 1849.0);
            line(i as f32, 38.0 - h, i as f32 + 8.0, 38.0 + h, 0.9, 0.15);
        }
        // Rudder, rigging and the little observation car.
        for side in [-1.0, 1.0] {
            line(-26.0, 0.0, -39.0, side * 18.0, 1.6, 0.93);
            line(-39.0, side * 18.0, -52.0, side * 18.0, 1.7, 0.93);
            for n in 0..10 {
                line(-52.0 + n as f32, side * 18.0, -46.0 + n as f32, 0.0, 1.0, 0.48);
            }
        }
        for u in [-31.0, -20.0, 10.0, 24.0] {
            line(u, 10.0, u * 0.65, 25.0, 1.2, 0.95);
        }
        line(-23.0, 24.0, 19.0, 24.0, 2.5, 1.0);
        line(-18.0, 29.0, 15.0, 29.0, 5.0, 0.92);
        line(-16.0, 32.0, 12.0, 32.0, 1.4, 0.97);
        for u in [-18.0, -12.0, -6.0, 0.0, 6.0, 12.0] {
            line(u, 24.0, u + 1.0, 30.0, 1.6, 0.88);
        }
        // The belly is in shadow, with the seams of each gas cell catching light.
        for i in -47..=47 {
            let t = i as f32 / 48.0;
            let h = 16.0 * sqrt(1.0 - t * t) * (1.0 + 0.16 * t);
            let u = i as f32;
            self.stroke([x + u, y - h], [x + u, y + h], 1.5, [167, 124, 73], 0.92);
            self.stroke([x + u, y - h * 0.76], [x + u, y - h * 0.22], 1.6, LIGHT, 0.67 * (1.0 - t.abs()));
            self.stroke([x + u, y + h * 0.18], [x + u, y + h], 1.6, SEPIA, 0.49 + 0.32 * t.abs());
            if i % 3 == 0 {
                self.stroke([x + u, y + h * 0.10], [x + u, y + h], 0.85, SEPIA, 0.72);
            }
        }
        for i in 0..96 {
            let a = i as f32 * TAU / 96.0;
            let at = |a: f32, k| [x + cos(a) * 48.0, y + sin(a) * (1.0 + 0.16 * cos(a)) * 16.0 * k];
            for k in [1.0, 0.62, 0.20] {
                self.stroke(at(a, k), at(a + TAU / 96.0, k), 1.2, SEPIA, 0.93);
            }
        }
        for u in [-38.0, -27.0, -12.0, 5.0, 22.0, 36.0] {
            let h = 16.0 * sqrt(1.0 - u * u / 2304.0) * (1.0 + 0.16 * u / 48.0);
            let bow = u * 0.09;
            for (dx, ink) in [(1.5, LIGHT), (0.0, SEPIA)] {
                for side in [-1.0, 1.0] {
                    self.stroke([x + u + dx, y + side * h], [x + u + dx + bow, y], 1.4, ink, 0.87);
                }
            }
        }
    }
}
