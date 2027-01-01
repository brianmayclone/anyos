//! Miniature reliefs on the chart. The same uneven shore serves as the edge
//! of the plateau, the foot of the cliff and the contour lines in the sky.

use alloc::vec;
use alloc::vec::Vec;

use crate::math::{fract, hash2, mix3, noise, scale, sin, smooth, sqrt, unit, V3};
use crate::rules::sites::Site;

const INK: V3 = [63., 39., 23.];
const OCHRE: V3 = [179., 129., 77.];
const PAPER: V3 = [248., 225., 180.];
const WATER: V3 = [108., 152., 145.];
const LEAVES: V3 = [123., 136., 78.];

/// Overlapping hills, in hundredths of the drawing's width.
fn shore(site: Site, x: f32, y: f32) -> f32 {
    let hills = match site {
        Site::Spring => [[-19., -7., 16., 11.], [1., -5., 21., 21.], [17., 5., 19., 14.]],
        Site::Glass => [[-16., -9., 13., 15.], [0., 1., 20., 16.], [19., 3., 14., 9.]],
        Site::Storm => [[-18., 10., 15., 10.], [2., -1., 17., 18.], [18., -12., 15., 14.]],
        Site::Growth => [[-15., 3., 17., 17.], [-3., -10., 19., 15.], [14., 2., 19., 18.]],
        Site::Archive => [[-15., -7., 13., 18.], [-5., 6., 21., 16.], [14., 7., 16., 11.]],
        Site::Launch => [[-18., 2., 17., 16.], [6., -5., 23., 21.], [24., 4., 12., 14.]],
        Site::Wreck => [[-20., 6., 14., 13.], [2., -3., 21., 15.], [19., -7., 15., 18.]],
        _ => return 100.,
    };
    let mut d = 100.0f32;
    for [cx, cy, a, b] in hills {
        let (u, v) = ((x - cx) / a, (y - cy) / b);
        let edge = (sqrt(u * u + v * v) - 1.) * a.min(b);
        // Soften only the bays where two hills meet.
        d = d.min(edge) - (5. - (d - edge).abs()).max(0.) * 0.2;
    }
    let rough = |r: f32| noise(x / r, y / r, site as u32 + 8) - 0.5;
    d + 8. * rough(10.) + 3. * rough(4.) + 1.2 * rough(1.6)
}

fn relief(site: Site, x: f32, y: f32) -> (V3, f32) {
    let grain = unit(hash2((x * 4.) as i32, (y * 4.) as i32, site as u32));
    let wash = noise(x / 8., y / 7., 163);
    let d = shore(site, x, y);
    // The light falls from the upper left. Displace the foot of the
    // island down and right, keeping all its headlands.
    let foot = shore(site, x - 1.8, y - 5.) + 0.6;
    let edge = d.min(foot);
    let pen = |at: f32| 1. - smooth(0.1, 0.85, (edge - at).abs());
    if edge > 0. {
        let shadow = 0.62 * (1. - smooth(0., 6., edge)) * smooth(-2., 3., d - foot);
        let lines = 0.68 * pen(2.5) + 0.48 * pen(5.1) + 0.32 * pen(8.);
        return (INK, (pen(0.) + shadow + lines * (0.55 + 0.5 * wash)).min(1.));
    }

    let hatch = |t: f32| smooth(0.45, 0.95, fract(t + 0.35 * wash));
    let ground = match site {
        Site::Growth => [203., 190., 131.],
        Site::Glass | Site::Spring => [230., 208., 170.],
        Site::Storm | Site::Archive => [197., 155., 111.],
        _ => [216., 180., 131.],
    };
    let mut colour = if d > 0. {
        let cuts = hatch(x * 0.45 - y * 0.15) + hatch((x + y) * 0.33) * 0.4;
        mix3(OCHRE, INK, 0.22 + 0.42 * cuts + 0.21 * wash)
    } else {
        let rim = smooth(-6., -1., d);
        let slope = (shore(site, x + 1., y + 1.) - d).clamp(-1., 1.);
        let shade = 0.5 + slope * 0.3 + 0.3 * hatch((x + y) / 2.8);
        let cliff = mix3(PAPER, [110., 68., 36.], shade);
        let top = mix3(ground, PAPER, 0.58 * wash);
        let land = mix3(top, cliff, rim);
        let contour = |at: f32| 1. - smooth(0., 0.85, (d - at).abs());
        mix3(land, INK, 0.78 * contour(0.) + 0.55 * contour(-4.) + 0.29 * contour(-6.5))
    };
    colour = mix3(colour, INK, pen(0.) * 0.96);
    (scale(colour, 0.88 + 0.12 * grain + 0.11 * wash), 1.)
}

/// Ink drawings in the clear space above each pin. A fine outline encloses
/// the wash; ribs, panes and masonry share the same nib.
fn landmark(site: Site, x: f32, y: f32, mut colour: V3) -> V3 {
    let line = |d: f32| 1. - smooth(0.14, 0.85, d.abs());
    let stripes = |x: f32| line((fract(x / 4.) - 0.5) * 4.);
    let oval = |u: f32, v: f32, a: f32, b: f32| (sqrt(u * u / (a * a) + v * v / (b * b)) - 1.) * a.min(b);
    let paper = colour;
    let mut paint = |d: f32, tint: V3, ink: f32| {
        let face = mix3(tint, INK, ink.clamp(0., 1.));
        colour = mix3(colour, face, 1. - smooth(-0.2, 0.2, d));
        colour = mix3(colour, INK, line(d));
    };
    match site {
        Site::Growth => {
            // The great winter garden and the lower wings on either side.
            for (at, r) in [(-10., 6.), (10., 6.), (0., 9.)] {
                let u = x - at;
                let v = (y + 8.).min(0.);
                let pane = oval(u, v, r, r * 1.24).max(y + 5.);
                let ribs = line(u) + line(u.abs() - r * 0.58 + v * v * 0.03);
                paint(pane, mix3(PAPER, LEAVES, 0.47 + 0.35 * u / r), 0.65 * (ribs + stripes(y)));
            }
            paint((x.abs() - 17.).max((y + 5.).abs() - 1.), OCHRE, 0.);
        }
        Site::Spring => {
            for r in [15., 11., 7.] {
                paint(oval(x, y + 5., r, r * 0.28), if r == 11. { PAPER } else { WATER }, 0.);
            }
            // Two jets, each arching back to its own reflection.
            for (side, h) in [(-1., 17.), (1., 21.)] {
                let u = x * side;
                let jet = y + h - 0.45 * (u - 5.) * (u - 5.);
                let stream = (jet.abs() - 1.75).max(y + 5.).max(-u);
                paint(stream, WATER, 0.85 * line(jet + 1.));
            }
            paint(oval(x, y + 5., 8., 1.5), PAPER, 0.);
        }
        Site::Glass => {
            for (at, h, lean) in [(-10., 14., -0.45), (6., 16., 0.45), (-2., 23., 0.07)] {
                let u = x - at + (y + 5.) * lean;
                let d = (u.abs() - 4.).max(u.abs() + (-y - h) * 0.65).max(y + 4.);
                paint(d, if u > 0. { WATER } else { PAPER }, 0.65 * line(u));
            }
        }
        Site::Wreck => {
            let v = y + 12. + 0.26 * x;
            let hull = oval(x, v, 20., 7.).max(x - 5. + 1.7 * sin(v));
            paint(hull, mix3(PAPER, OCHRE, 0.55 + v * 0.08), 0.7 * (stripes(x) + line(v)));
            paint((v + 2.).abs().max(x - 17.).max(9. - x) - 2., OCHRE, stripes(x));
            paint((v - 4.).abs().max(x - 14.).max(8. - x) - 1., OCHRE, 0.);
        }
        Site::Storm => {
            for (cx, h) in [(-11., 13.), (12., 19.), (1., 24.)] {
                let u = x - cx;
                let peak = (u.abs() - (y + h) * 0.65).max(y + 4.);
                let ridge = u - 1.4 * sin(y * 0.65);
                let rock = if ridge > 0. { OCHRE } else { PAPER };
                paint(peak, rock, 0.8 * line(ridge) + 0.42 * stripes(u + y * 0.65));
            }
        }
        Site::Archive => {
            for (cx, h) in [(-10., 14.), (10., 17.), (0., 22.)] {
                let u = x - cx;
                let rack = (u.abs() - 5.).max(-y - h).max(y + 5.);
                paint(rack, OCHRE, 0.75 * stripes(y) + 0.35 * line(u.abs() - 3.));
                paint(oval(u, y + h + 4., 3., 3.), PAPER, line(u) + line(y + h + 4.));
            }
        }
        Site::Launch => {
            paint((x.abs() - 17.).max((y + 5.).abs() - 2.), OCHRE, stripes(x));
            paint(((x + 8.).abs() - 3.).max(-y - 21.).max(y + 7.), PAPER, stripes(y));
            let u = x - 2.;
            paint((u.abs() - 8.).max(u.abs() - y - 14.).max(y + 7.), OCHRE, 0.);
            paint((u.abs() - 4.).max(u.abs() - (y + 25.) * 0.5).max(y + 6.), PAPER, 0.4 * u);
            paint(oval(u, y + 15., 1.7, 1.7), WATER, 0.);
        }
        _ => {}
    }
    mix3(paper, colour, 0.75 + 0.15 * noise(x, y, 482))
}

pub(super) fn island(site: Site, size: usize) -> Vec<u8> {
    let mut image = vec![0; size * size * 4];
    if matches!(site, Site::Home | Site::Orbit) {
        return image;
    }
    let step = 100. / size as f32;
    for (i, pixel) in image.chunks_exact_mut(4).enumerate() {
        let x = (i % size) as f32 * step + step * 0.5 - 50.;
        let y = (i / size) as f32 * step + step * 0.5 - 50.;
        let (mut colour, alpha) = relief(site, x, y);
        if x.abs() < 24. && (-27.0..0.0).contains(&y) {
            let wiggle = |seed| 0.8 * (noise(x / 2., y / 2., seed) - 0.5);
            colour = landmark(site, x + wiggle(21), y + wiggle(32), colour);
        }
        pixel[..3].copy_from_slice(&colour.map(|c| c as u8));
        pixel[3] = (alpha * 255.) as u8;
    }
    image
}
