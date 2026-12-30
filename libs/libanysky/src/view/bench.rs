//! The makerspace's test rig. The same model sits outside the hall and,
//! seen straight on, on the plate where the player chooses the parts.

use super::buildings::gauge;
use super::dress::{Part, PAGE};
use super::plates::{Area, Plates};
use super::shape::*;
use super::tanks::{self, pipe, PANE};
use crate::math::*;

const COPPER_PIPE: Paint = [0.76, 0.38, 0.17, 0.96];
const GILT: Paint = [0.78, 0.54, 0.23, 0.98];
const MINT: Paint = [0.21, 0.42, 0.35, 0.68];
const ENAMEL: Paint = [0.12, 0.16, 0.15, 0.60];
const AMBER: Paint = [1.0, 0.57, 0.15, 1.95];
const VAT: V3 = [-0.59, 0.44, 0.0];
const R: f32 = 0.44;

pub(super) fn stand() -> M4 {
    mul(&moved([0.66, 0.1, 0.06]), &sized([0.55; 3]))
}

pub(super) fn boil(s: &mut Shape, t: f32) {
    tanks::bubbles(s, VAT, R, 0.64, t, 7, [0.94, 1.0, 0.58, 1.8]);
}

pub(super) fn machine(s: &mut Shape) {
    rig(s);
    gauge(s, 0, [-0.24, 1.89, 0.21], 0.145);
    gauge(s, 0, [1.01, 0.89, 0.16], 0.19);
    s.within(moved([0.05, 0.49, 0.54]), |s| { s.paint(GILT).gear(0.20, 0.05, 10); });
    for x in [0.84, 1.04] {
        s.paint(GREEN_LIGHT).ball([x, 0.37, 0.54], [0.04; 3], 6);
    }
}

fn rig(s: &mut Shape) {
    // Riveted cast-iron bed on four brass feet.
    for x in [-1.16, 1.16] {
        for z in [-0.43, 0.43] {
            s.paint(BRASS).post([x, 0.0, z], 0.08, 0.10, 8);
        }
    }
    s.paint(IRON).block([0.0, 0.07, 0.0], [2.64, 0.09, 1.19]);
    s.paint(GILT).block([0.0, 0.16, 0.0], [2.64, 0.025, 1.19]);
    s.paint(ENAMEL).block([0.0, 0.185, 0.0], [2.62, 0.03, 1.17]);
    if !s.far() {
        for i in 0..9 {
            s.paint(BRASS).ball([-1.22 + i as f32 * 0.305, 0.115, 0.60], [0.022; 3], 5);
        }
    }
    boiler(s);
    lamp(s);
    // The return runs behind the boiler, the steam line across the top.
    pipe(s, &[[-0.94, 1.36, 0.0], [-1.21, 1.36, 0.0], [-1.21, 0.21, 0.0]], 0.045);
    pipe(s, &[[-0.45, 1.84, 0.0], [-0.45, 2.17, 0.0], [0.56, 2.17, 0.0], [0.56, 1.78, 0.0]], 0.046);
    pipe(s, &[[0.68, 1.22, 0.0], [1.13, 1.22, 0.0], [1.13, 0.21, 0.0]], 0.047);
    s.paint(BRASS).post([1.13, 1.16, 0.0], 0.26, 0.068, 8);
    s.paint(COPPER_PIPE).post([1.13, 1.42, 0.0], 0.05, 0.085, 8);
    if !s.far() {
        for x in [-0.24, 0.36] {
            s.paint(GILT).tube([x - 0.036, 2.17, 0.0], [x + 0.036, 2.17, 0.0], 0.067, 0.067, 10);
        }
        for y in [0.44, 1.35] {
            s.paint(GILT).post([-1.21, y - 0.05, 0.0], 0.10, 0.073, 8);
        }
        s.paint(COPPER_PIPE).tube([-1.21, 0.45, 0.0], [-1.21, 0.45, 0.40], 0.04, 0.04, 8);
        s.within(moved([-1.21, 0.45, 0.40]), |s| { s.paint(LEATHER).wheel(0.105, 0.035, 5); });
        for y in [0.51, 1.71] {
            s.paint(GILT).post([0.56, y, 0.0], 0.035, 0.15, 12);
        }
        for i in 0..4 {
            let y = 0.60 + i as f32 * 0.08;
            s.paint(COPPER_PIPE).ring([1.13, y, 0.0], 0.099, 0.024, 10);
        }
    }
    // Seats for a pair of manometers, the gearbox and relay board.
    s.paint(BRASS).tube([-0.47, 1.76, 0.0], [-0.24, 1.76, 0.21], 0.035, 0.035, 8);
    s.post([-0.24, 1.73, 0.21], 0.16, 0.031, 8);
    s.paint(COPPER_PIPE).post([1.01, 0.88, 0.08], 0.34, 0.032, 8);
    s.paint(MINT).block([0.05, 0.215, 0.37], [0.39, 0.53, 0.26]);
    s.paint(ENAMEL).post([0.05, 0.215, 0.37], 0.02, 0.21, 8);
    for x in [-0.11, 0.21] {
        s.paint(BRASS).post([x, 0.215, 0.51], 0.495, 0.017, 5);
    }
    s.paint(IRON).tube([0.05, 0.49, 0.50], [0.05, 0.49, 0.56], 0.042, 0.042, 8);
    s.paint(BRASS).block([0.05, 0.70, 0.37], [0.42, 0.05, 0.29]);
    s.paint(ENAMEL).block([0.94, 0.215, 0.38], [0.53, 0.30, 0.24]);
    if !s.far() {
        for x in [0.84, 1.04] {
            s.paint(COPPER_PIPE).block([x, 0.36, 0.51], [0.014, 0.14, 0.02]);
            s.paint(GILT).tube([x, 0.345, 0.49], [x, 0.345, 0.53], 0.074, 0.074, 9);
        }
    }
    for y in [0.22, 0.495] {
        s.paint(GILT).block([0.94, y, 0.38], [0.56, 0.035, 0.27]);
    }
}

fn boiler(s: &mut Shape) {
    let [x, y, z] = VAT;
    let top = y + 1.08;
    s.paint(MINT).post([x, 0.215, z], 0.23, R * 0.81, 14);
    s.paint(GILT).ring([x, 0.27, z], R * 0.84, 0.04, 14);
    s.paint(COPPER_PIPE).dome([x, top, z], [R, 0.30, R], 16);
    s.paint(BRASS).post([x, 1.79, z], 0.12, 0.15, 12);
    s.paint(GILT).post([x, 1.90, z], 0.045, 0.18, 12);
    for side in [-1.0, 1.0] {
        for depth in [-1.0, 1.0] {
            let foot = [x + 0.40 * side, 0.215, 0.36 * depth];
            s.paint(MINT).tube(foot, [x + 0.33 * side, y, 0.32 * depth], 0.067, 0.052, 6);
            s.paint(IRON).block(foot, [0.18, 0.045, 0.16]);
        }
    }
    for y in [y, top] {
        s.paint(GILT).post([x, y - 0.065, z], 0.13, R * 1.15, 16);
        s.paint(COAL).post([x, y - 0.01, z], 0.02, R * 1.16, 16);
        s.paint(BRASS).rivets([x, y + 0.069, z], R * 1.06, 0.054, 16);
    }
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0;
        let (dx, dz) = (cos(a) * 0.46, sin(a) * 0.46);
        s.paint(MINT).post([x + dx, y - 0.09, z + dz], 1.26, 0.033, 6);
        for h in [y, top] {
            s.paint(MINT).block([x + dx, h - 0.084, z + dz], [0.115, 0.168, 0.115]);
            s.paint(STEEL).post([x + dx, h + 0.084, z + dz], 0.046, 0.043, 6);
        }
    }
    for dx in [-0.16, 0.16] {
        s.paint(COPPER).post([x + dx, y, z], 1.08, 0.028, 6);
        s.paint(AMBER).post([x + dx, y + 0.04, z], 0.41, 0.072, 8);
        s.paint(LAMP).post([x + dx, y + 0.48, z], 0.50, 0.044, 8);
    }
    s.paint([0.32, 0.73, 0.07, 3.59]).lathe(VAT, &[[0.0, 0.42], [0.64, 0.42]], 18, false);
    s.paint([0.79, 0.97, 0.31, 3.67]).lathe(VAT, &[[0.64, 0.42], [0.65, 0.40], [0.645, 0.0]], 18, false);
    s.paint(PANE).lathe(VAT, &[[0.0, R], [1.08, R]], 16, false);
    if !s.far() {
        for (dx, low, high, width) in [(-0.36, 0.19, 0.94, 0.013), (-0.33, 0.68, 0.91, 0.005), (0.27, 0.35, 0.82, 0.007)] {
            let z = sqrt(R * R - dx * dx);
            s.paint([0.93, 1.0, 0.95, 3.53]).tube([x + dx, y + low, z], [x + dx, y + high, z], width * 0.5, width, 5);
        }
    }
}

fn lamp(s: &mut Shape) {
    let x = 0.56;
    s.paint(GILT).post([x, 0.215, 0.0], 0.08, 0.24, 12);
    s.paint(COPPER).post([x, 0.295, 0.0], 0.16, 0.16, 12);
    s.paint(BRASS).post([x, 0.45, 0.0], 0.065, 0.20, 12).post([x, 1.72, 0.0], 0.09, 0.11, 12);
    s.paint(AMBER).post([x, 0.51, 0.0], 1.17, 0.07, 10);
    s.paint([1.0, 0.86, 0.46, 1.98]).post([x, 0.51, 0.06], 1.17, 0.028, 8);
    s.paint([1.0, 0.80, 0.56, 3.17]).lathe([x, 0.49, 0.0], &[[0.0, 0.10], [0.10, 0.16], [1.1, 0.16], [1.18, 0.13], [1.23, 0.06]], 14, true);
    if s.far() {
        return;
    }
    // Glass condenser around the hot wire. A copper thread inside it
    // catches the light even on the software renderer.
    let mut previous = [x, 0.51, 0.0];
    let steps = if s.fine { 64 } else { 32 };
    for i in 1..=steps {
        let f = i as f32 / steps as f32;
        let radius = 0.26 * (f.min(1.0 - f) * 12.0).min(1.0);
        let p = [x + radius * cos(TAU * 4.0 * f), 0.51 + 1.18 * f, radius * sin(TAU * 4.0 * f)];
        s.paint(COPPER_PIPE).tube(previous, p, 0.022, 0.022, 6);
        s.paint([0.89, 0.91, 0.90, 3.26]).tube(previous, p, 0.049, 0.049, 8);
        previous = p;
    }
}

// A fixed-size photograph in the gap between the knob and the drawing on
// the dress page, even at the largest letter scale (3). Draw the working
// parts separately so changing a plan costs no texture upload.
const PHOTO: [usize; 4] = [80, 590, 440, 382];
const FILL: f32 = 0.97;

pub(super) fn picture(put: &mut dyn FnMut(usize, usize, [f32; 4])) {
    let mut s = Shape::default();
    rig(&mut s);
    // The photo has no time step. Catch bright little air pockets on
    // the front pane, where they are visible through the green water.
    for i in 0..42 {
        let h = hash(i * 17 + 6);
        let dx = (unit(h) - 0.5) * 0.72;
        let y = 0.54 + unit(hash(h)) * 0.54;
        let z = sqrt(0.42 * 0.42 - dx * dx);
        let r = 0.007 + unit(hash(h ^ 12)) * 0.025;
        s.paint([0.49, 0.78, 0.12, 1.20]).ball([VAT[0] + dx, y, z], [r; 3], 6);
        s.paint([1.0, 0.99, 0.67, 1.99]).ball([VAT[0] + dx - r * 0.3, y + r * 0.4, z + r * 0.85], [r * 0.4; 3], 4);
    }
    let [x, y, w, h] = PHOTO;
    let picture = super::photo::take(&s, &turned(0, 0.13), [w, h], 1, FILL);
    for (i, c) in picture.into_iter().enumerate() {
        let (px, py) = (i % w, i / w);
        // Work light from the hot wire and the two lamps in the boiler.
        let glow = |x: f32, y: f32, r: f32, h: f32| {
            let a = (px as f32 - x) / r;
            let b = (py as f32 - y) / h;
            let f = (1.0 - a * a - b * b).max(0.0);
            f * f
        };
        let amber = glow(310.0, 177.0, 90.0, 150.0);
        let green = glow(125.0, 257.0, 83.0, 70.0) * 0.44;
        let tint = add(scale([1.0, 0.42, 0.08], amber), scale([0.62, 1.0, 0.09], green));
        // Bricks in the back wall, each row half a brick out of step.
        let row = py / 29;
        let column = px + 39 * (row % 2);
        let grain = unit(hash(i as u32));
        let mortar = (py % 29).min(column % 78) < 3;
        let clay = if mortar { 0.38 } else { 0.65 + 0.40 * unit(hash2((column / 78) as i32, row as i32, 5)) };
        let wall = scale([0.26, 0.14, 0.087], clay * (0.45 + 0.70 * glow(210.0, 126.0, 265.0, 245.0)));
        let mut pixel = [1.0; 4];
        for j in 0..3 {
            let lit = mix(wall[j], c[j], c[3]) + tint[j] * (0.32 - c[3] * 0.11);
            pixel[j] = lit * (0.92 + 0.14 * grain);
        }
        put(x + px, y + py, pixel);
    }
}

impl Plates {
    pub fn bench(&mut self, a: Area, [boiler, gears, tubes, board]: [u8; 4]) {
        let [x, y, w, h] = PHOTO.map(|v| v as f32);
        let k = (a.w / w).min(a.h / h);
        let cx = a.x + a.w * 0.5;
        let cy = a.y + a.h * 0.5;
        let photo = Area::new(cx - w * k / 2.0, cy - h * k / 2.0, w * k, h * k);
        self.fade(a, [0.062, 0.039, 0.027, 1.0], [0.23, 0.128, 0.064, 1.0]);
        let uv = [x, y, x + w, y + h].map(|p| p / PAGE as f32);
        self.sheet(2, photo, uv, [1.0; 4], [1.0; 4]);

        // Positions on the front of the rig, in units of the cast-iron bed.
        let u = k * w * FILL / 2.64;
        let at = |x: f32, y: f32| [cx + x * u, cy + (1.07 - y) * u];
        let square = |x: f32, y: f32, r: f32| {
            let [x, y] = at(x - r, y + r);
            Area::new(x, y, 2.0 * r * u, 2.0 * r * u)
        };
        self.gauge(at(-0.24, 1.85), 0.17 * u, 0.18 + f32::from(boiler) * 0.3, false);
        self.gauge(at(1.01, 0.85), 0.204 * u, 0.12 + f32::from(tubes + gears) * 0.18, false);
        for i in 0..2 {
            let n = f32::from(i);
            if i < boiler {
                let [x, y] = at(-1.06, 0.76 + n * 0.26);
                self.part(Part::Tube, Area::new(x, y, 0.94 * u, 0.15 * u), 1.0);
            }
            if i < gears {
                self.part(Part::Gear, square(0.04 + 0.18 * n, 0.475 + 0.245 * n, 0.201 - n * 0.058), 1.15);
            }
            if i < tubes {
                let x = 0.35 + n * 0.22;
                let [x0, y0] = at(x - 0.075, 0.605);
                self.fade(Area::new(x0, y0, 0.15 * u, 0.36 * u), [1.0, 0.51, 0.13, 1.0], [0.64, 0.19, 0.025, 1.0]);
                self.line(at(x, 0.28), at(x, 0.58), 0.03 * u, [1.0, 0.88, 0.49, 1.0]);
                self.line(at(x - 0.05, 0.31), at(x - 0.05, 0.55), 0.011 * u, [1.0, 0.95, 0.81, 0.83]);
                for y in [0.245, 0.595] {
                    let [x, y] = at(x - 0.09, y);
                    self.part(Part::Name, Area::new(x, y, 0.18 * u, 0.05 * u), 1.0);
                }
            }
            let x = 0.84 + n * 0.20;
            if i < board {
                let [x, y] = at(x - 0.089, 0.42);
                self.fade(Area::new(x, y, 0.178 * u, 0.224 * u), [0.06, 0.42, 0.23, 1.0], [0.04, 0.19, 0.12, 1.0]);
            }
            self.part(Part::Green, square(x, 0.30, 0.078), if i < board { 1.0 } else { 0.24 });
        }
        self.frame(a, false);
    }
}
