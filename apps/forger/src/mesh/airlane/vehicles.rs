//! Street scenery in vehicle coordinates. The front is +z and y=0 is the road.
use super::*;
use block::{
    Id, AMBER_GLASS, BASALT, BRICK, CLAY, CONCRETE, GREEN_GLASS, LIMESTONE, SANDSTONE, WOOD_LOG,
    WOOD_PLANKS, WOOL,
};

pub(super) fn vehicle(
    out: &mut Vec<f32>,
    pos: V3,
    turn: Turn,
    era: u8,
    tram: bool,
    travel: f32,
    close: bool,
) {
    let mut model = Model {
        out,
        pos,
        turn,
        close,
    };
    match era {
        1 | 2 => model.wagon(travel, era == 1),
        3 | 4 => model.electric(era, tram),
        _ => {}
    }
}

struct Model<'a> {
    out: &'a mut Vec<f32>,
    pos: V3,
    turn: Turn,
    close: bool,
}

impl Model<'_> {
    fn face(&mut self, p: [V3; 4], id: Id, light: f32) {
        let n = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let points = p.map(|v| add(self.pos, self.turn.apply(v)));
        paint(self.out, points, id, light, self.turn.apply(n));
    }

    // Four sides and two ends of a swept quadrilateral. The first face
    // winds toward the viewer when seen from the start of the sweep.
    fn sweep(&mut self, a: [V3; 4], b: [V3; 4], id: Id, light: f32) {
        self.face(a, id, light);
        self.face([b[3], b[2], b[1], b[0]], id, light);
        for i in 0..4 {
            let j = (i + 1) % 4;
            self.face([a[i], b[i], b[j], a[j]], id, light);
        }
    }

    // A continuous waist, windscreen or roof between two heights, with a
    // separate half-width and front/rear overhang at each height.
    fn layer(&mut self, low: [f32; 4], high: [f32; 4], id: Id) {
        let ring = |[y, w, back, front]: [f32; 4]| {
            [[-w, y, back], [w, y, back], [w, y, front], [-w, y, front]]
        };
        self.sweep(ring(low), ring(high), id, 1.);
    }

    // Beam between points in the same longitudinal plane.
    fn beam(&mut self, a: V3, b: V3, width: f32, depth: f32, id: Id) {
        let side = [width, 0., 0.];
        let h = scale(normalize(cross(sub(b, a), side)), depth);
        let ring = |c| {
            [
                sub(sub(c, side), h),
                add(sub(c, side), h),
                add(add(c, side), h),
                sub(add(c, side), h),
            ]
        };
        self.sweep(ring(a), ring(b), id, 1.);
    }

    fn wheels(&mut self, width: f32, z: f32, r: f32, wood: bool, travel: f32) {
        let count = if self.close { 12 } else { 6 };
        let edge = |i: i32, x: f32, radius: f32| {
            let (s, c) = sin_cos(i as f32 * TAU / count as f32);
            [x, r + radius * c, z + radius * s]
        };
        for sign in [-1., 1.] {
            let x = width * sign;
            let inside = x - sign * 0.14;
            for i in 0..count {
                let (a, b) = if sign > 0. { (i, i + 1) } else { (i + 1, i) };
                let p = edge(a, x, r);
                let q = edge(b, x, r);
                self.face([p, edge(a, inside, r), edge(b, inside, r), q], BASALT, 1.);
                let hole = if wood && self.close { r - 0.07 } else { 0. };
                self.face(
                    [p, q, edge(b, x, hole), edge(a, x, hole)],
                    if wood { WOOD_LOG } else { BASALT },
                    1.,
                );
                if hole > 0. {
                    self.face(
                        [
                            edge(b, inside, r),
                            edge(a, inside, r),
                            edge(a, inside, hole),
                            edge(b, inside, hole),
                        ],
                        WOOD_LOG,
                        1.,
                    );
                }
            }
            if self.close {
                if wood {
                    for i in 0..4 {
                        let (s, c) = sin_cos(travel / r + i as f32 * TAU / 8.);
                        let d = [0., r * 0.94 * c, r * 0.94 * s];
                        let centre = [x - sign * 0.07, r, z];
                        self.beam(sub(centre, d), add(centre, d), 0.04, 0.023, WOOD_PLANKS);
                    }
                }
                self.beam([x, r - 0.1, z], [x, r + 0.1, z], 0.045, 0.1, CONCRETE);
            }
        }
    }

    fn wagon(&mut self, travel: f32, canvas: bool) {
        self.wheels(0.9, -2.14, 0.52, true, travel);
        self.wheels(0.9, -0.43, 0.52, true, travel);
        self.layer(
            [0.49, 0.64, -2.64, 0.21],
            [1.13, 0.77, -2.72, 0.23],
            WOOD_PLANKS,
        );
        if !canvas {
            // Glazed station carriage with a dark projecting roof.
            self.layer(
                [1.13, 0.74, -2.61, 0.06],
                [1.84, 0.66, -2.51, -0.03],
                AMBER_GLASS,
            );
            self.layer([1.84, 0.82, -2.74, 0.15], [1.95, 0.76, -2.67, 0.1], BASALT);
            for x in [-0.69, 0.69] {
                for z in [-2.57, -1.30, 0.] {
                    self.beam([x, 1.08, z], [x, 1.85, z], 0.06, 0.07, WOOD_LOG);
                }
            }
        } else {
            // Rolled canvas over curved ribs, open at both ends.
            let count = if self.close { 10 } else { 4 };
            let bow = |i, z| {
                let (s, c) = sin_cos(i as f32 * TAU / (2 * count) as f32);
                [0.79 * c, 1.08 + 1.23 * s, z]
            };
            for i in 0..count {
                let p = [
                    bow(i, -2.71),
                    bow(i + 1, -2.71),
                    bow(i + 1, -0.16),
                    bow(i, -0.16),
                ];
                self.face(p, WOOL, 1.);
                if self.close {
                    self.face([p[3], p[2], p[1], p[0]], WOOL, 0.7);
                }
            }
        }
        let phase = travel * (TAU / (0.52 * TAU / 2.));
        let bob = sin_cos(phase * 2.).0 * 0.035;
        // The shafts run on either side of the horse's shoulders.
        for x in [-0.38, 0.38] {
            self.beam([x, 0.66, 0.], [x, 1.1, 2.1], 0.04, 0.05, WOOD_PLANKS);
        }
        self.layer(
            [0.88 + bob, 0.24, 1.06, 2.16],
            [1.45 + bob, 0.33, 0.95, 2.25],
            WOOD_LOG,
        );
        self.beam(
            [0., 1.31 + bob, 2.],
            [0., 1.88 + bob, 2.33],
            0.19,
            0.22,
            WOOD_LOG,
        );
        self.beam(
            [0., 1.88 + bob, 2.25],
            [0., 1.59 + bob, 2.82],
            0.16,
            0.16,
            WOOD_LOG,
        );
        self.beam([0., 1.4 + bob, 1.02], [0., 0.57, 0.65], 0.09, 0.08, BASALT);
        if self.close {
            self.beam(
                [0., 1.42 + bob, 1.83],
                [0., 1.99 + bob, 2.21],
                0.08,
                0.1,
                BASALT,
            );
            for x in [-0.11, 0.11] {
                self.beam(
                    [x, 1.92 + bob, 2.34],
                    [x, 2.16 + bob, 2.31],
                    0.04,
                    0.05,
                    WOOD_LOG,
                );
                let eye = x * 1.52;
                self.beam(
                    [eye, 1.84 + bob, 2.49],
                    [eye, 1.89 + bob, 2.49],
                    0.024,
                    0.027,
                    BASALT,
                );
            }
        }
        // Opposite legs alternate stance and swing. Bend the forelegs
        // forward and the hind legs back at the knee and hock.
        for (i, (x, z)) in [(-0.2, 1.18), (0.2, 2.06), (0.2, 1.18), (-0.2, 2.06)]
            .into_iter()
            .enumerate()
        {
            let (s, c) = sin_cos(phase + i as f32 * TAU / 4.);
            let lift = s.max(0.) * 0.19;
            let foot = z - 0.25 * c;
            let knee = (z + foot) * 0.5 + if z > 1.5 { 0.075 } else { -0.085 };
            let joint = [x, 0.51 + lift * 0.55, knee];
            self.beam([x, 1.14 + bob, z], joint, 0.105, 0.105, WOOD_LOG);
            self.beam(joint, [x, 0.09 + lift, foot], 0.065, 0.061, WOOD_LOG);
            self.beam([x, lift, foot], [x, lift + 0.13, foot], 0.08, 0.094, BASALT);
        }
    }

    fn electric(&mut self, era: u8, tram: bool) {
        let vintage = era == 3;
        let colour = match (tram, vintage) {
            (true, true) => BRICK,
            (true, false) => LIMESTONE,
            (false, true) => CLAY,
            (false, false) => CONCRETE,
        };
        let trim = if vintage { SANDSTONE } else { BASALT };
        let (w, length, axle, r) = if tram {
            (0.91, 3.35, 2.3, 0.36)
        } else {
            (0.8, 1.94, 1.24, 0.3)
        };
        for z in [-axle, axle] {
            self.wheels(w + 0.02, z, r, false, 0.);
        }
        let waist = if tram { 1.38 } else { 0.84 };
        let top = if tram {
            2.68
        } else if vintage {
            1.52
        } else {
            1.35
        };
        let (back, front) = if tram {
            (-length, length)
        } else {
            (-1.38, 0.95)
        };
        let inset = if tram { 0.1 } else { 0.35 };
        self.layer(
            [r, w - 0.08, -length + 0.12, length - 0.12],
            [waist, w, -length, length],
            colour,
        );
        self.layer(
            [waist, w, back, front],
            [top, w - 0.11, back + inset, front - inset],
            GREEN_GLASS,
        );
        self.layer(
            [top, w - 0.07, back + inset - 0.05, front - inset + 0.05],
            [
                top + 0.14,
                w - 0.19,
                back + inset + 0.1,
                front - inset - 0.1,
            ],
            trim,
        );
        for sign in [-1., 1.] {
            let x = sign * (w - 0.22);
            let z = length + 0.004;
            self.face(
                [
                    [x - 0.11, waist - 0.18, z],
                    [x + 0.11, waist - 0.18, z],
                    [x + 0.11, waist - 0.03, z],
                    [x - 0.11, waist - 0.03, z],
                ],
                AMBER_GLASS,
                2.8,
            );
            let panes = if tram { 7 } else { 2 };
            for i in 1..panes {
                let line = back + (front - back) * i as f32 / panes as f32;
                self.beam(
                    [sign * (w - 0.055), waist, line],
                    [sign * (w - 0.055), top, line],
                    0.064,
                    0.045,
                    trim,
                );
            }
        }
        if tram {
            for sign in [-1., 1.] {
                let knee = [0., 3.31, sign * 0.73];
                self.beam([0., 2.8, 0.], knee, 0.045, 0.05, BASALT);
                self.beam(knee, [0., 3.79, 0.], 0.045, 0.05, BASALT);
                if self.close {
                    for z in [-2.57, 2.57] {
                        self.beam(
                            [sign * (w - 0.05), 0.41, z],
                            [sign * (w - 0.05), top, z],
                            0.07,
                            0.31,
                            trim,
                        );
                    }
                }
            }
            self.beam([0., 3.76, 0.], [0., 3.85, 0.], 0.62, 0.07, BASALT);
        }
    }
}
