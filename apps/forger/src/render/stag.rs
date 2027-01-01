//! Original procedural deer for the herd and portrait. The contours and walk are
//! hand-authored in metres, using Forger's own ring surfaces and atlas.
//! Origin between the hooves, forward along -Z.

use super::finishes::*;
use super::movers::Movers;
use super::skin::Stand;
use crate::math::{add, dot, floor, scale, sin_cos, sub, V3};

fn wave(t: f32) -> f32 {
    sin_cos(t).0
}

// One hind hoof, then the fore hoof on the same side, then the other pair.
// While planted, local Z advances exactly as far as the animal moves.
// The cubic return matches that velocity at both ends of the airborne arc.
fn hoof(cycle: f32, walking: f32) -> (f32, f32) {
    let t = cycle - floor(cycle) as f32;
    let u = ((t - 0.58) / 0.42).max(0.0);
    let sweep = u * u * (3.0 - 2.0 * u);
    let arch = 4.0 * u * (1.0 - u);
    (walking * 1.10 * (t - 0.29 - sweep), walking * arch * arch)
}

pub(super) struct Deer {
    pub antlers: bool,
    /// One at birth, fading to zero as the fawn grows.
    pub young: f32,
    pub alert: bool,
}

impl Movers {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn stag(&mut self, on: &Stand, seconds: f32, stride: f32, walking: f32, graze: f32, wet: f32, wind: f32, ground: &super::stance::Ground<'_>) {
        let buck = Deer { antlers: true, young: 0.0, alert: false };
        self.deer_model(on, seconds, stride, walking, graze, wet, wind, ground, buck);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn deer_model(&mut self, on: &Stand, seconds: f32, stride: f32, walking: f32, graze: f32, wet: f32, wind: f32, ground: &super::stance::Ground<'_>, deer: Deer) {
        let g = graze * graze * (3.0 - 2.0 * graze);
        let body = ground.back(on, 0.9);
        // Hooves step along the slope below hips and shoulders.
        let below = Stand { pos: on.pos, ..body };
        let on = &body;
        // Express the sampled sole in the inclined body's coordinates. The
        // split hoof and the end of the leg share the very same transform.
        let local = |sole: &Stand, offset: V3| {
            let delta = add(sub(sole.pos, on.pos), sole.turn.apply(scale(offset, sole.size)));
            on.turn.0.map(|axis| dot(delta, axis) / on.size)
        };
        let start = self.vertices.len();
        let near = on.sides >= 8;
        let cycle = stride / 1.10;
        let beat = cycle * core::f32::consts::TAU;
        let roll = walking * wave(beat) * 0.014;
        let bob = walking * wave(2.0 * beat) * 0.015;
        let breath = wave(seconds * 2.25) * 0.006;
        let dry = 1.0 - wet;
        let coat = dry * 0.012;
        let sway = wind.clamp(-1.0, 1.0) * (0.7 + 0.3 * wave(seconds * 4.2)) * dry;
        let shoulder = 1.0 + bob - 0.07 * graze;
        let hip = 1.0 - bob;

        // High rump, tucked flank, deep rib cage, ridge of the withers.
        self.model_tube(
            on,
            &[
                ([-roll, hip, 0.59], 0.066, 0.09),
                ([-roll, hip, 0.50], 0.155, 0.194),
                ([-roll, hip, 0.34], 0.182, 0.211),
                ([0.0, 0.99, 0.15], 0.162, 0.185),
                ([0.0, 0.97, -0.07], 0.191 + breath, 0.222 + breath),
                ([roll, shoulder, -0.28], 0.178 + breath, 0.242),
                ([roll, shoulder, -0.40], 0.145, 0.206),
                ([roll, shoulder, -0.49], 0.078, 0.135),
            ],
            FUR,
            coat,
        );
        self.model_tube(
            on,
            &[([-roll, hip, 0.535], 0.104, 0.14), ([-roll, hip, 0.58], 0.118, 0.135), ([-roll, hip, 0.61], 0.055, 0.08)],
            PALE,
            0.01,
        );
        let flick = if deer.alert { 1.0 } else { ((wave(seconds * 2.1) - 0.78) * 4.5).max(0.0) };
        self.model_tube(
            on,
            &[
                ([-roll, hip + 0.108, 0.56], 0.026, 0.028),
                ([-roll, hip + 0.052 + 0.042 * flick, 0.65], 0.039, 0.034),
                ([0.019 * sway + flick * 0.055, hip - 0.055 + 0.16 * flick, 0.696], 0.01, 0.014),
            ],
            MANE,
            coat,
        );
        if near {
            self.model_tube(
                on,
                &[
                    ([0.0, 0.81, 0.27], 0.059, 0.032),
                    ([0.0, 0.785, 0.10], 0.104, 0.048),
                    ([0.0, 0.76 - breath, -0.12], 0.099, 0.043),
                    ([roll, shoulder - 0.20, -0.32], 0.05, 0.036),
                ],
                PALE,
                coat,
            );
        }

        for s in [-1.0, 1.0] {
            let phase = cycle + if s < 0.0 { 0.0 } else { 0.5 };
            for hind in [true, false] {
                let (sweep, lift) = hoof(if hind { phase } else { phase - 0.25 }, walking);
                let top = if hind { hip } else { shoulder };
                let z = if hind { 0.39 } else { -0.34 };
                let x = s * 0.111;
                let toe = z + sweep;
                let y = lift * if deer.alert { 0.18 } else { 0.129 };
                let mut sole = ground.foot(&below, [x, 0.0, toe - 0.013]);
                // A planted hoof settles through the grass as the stag lowers
                // its head. Move the ankle with it, vertically even on a bank.
                if ground.turf {
                    sole.pos[1] -= 0.020 * g * (1.0 - lift) * sole.size;
                }
                let ankle = |h: f32, dz: f32| local(&sole, [0.0, y + h, dz + 0.013]);
                let shift = sub(ankle(0.056, 0.0), [x, y + 0.056, toe]);
                let root = x + if hind { -roll } else { roll };
                // Stifle forward, hock behind. The fore knee folds forward.
                let bend = if hind { 0.105 } else { -0.027 - 0.084 * lift };
                let joint = z + sweep * 0.45 + bend;
                let elbow = z + sweep * 0.18 + if hind { -0.093 } else { 0.049 };
                self.model_tube(
                    on,
                    &[
                        ([root, top + 0.076, z], 0.052, 0.092),
                        ([root, top - 0.09, z], 0.088, if hind { 0.162 } else { 0.113 }),
                        (add([x, 0.63 + y * 0.52, elbow], scale(shift, 0.29)), 0.058, if hind { 0.092 } else { 0.065 }),
                        (add([x, 0.49 + y, joint], scale(shift, 0.55)), 0.036, 0.046),
                        (add([x, 0.435 + y, joint], scale(shift, 0.60)), 0.029, 0.032),
                        (ankle(0.165, 0.023), 0.018, 0.021),
                        (ankle(0.123, 0.025), 0.025, 0.027),
                        (ankle(0.056, 0.0), 0.021, 0.022),
                    ],
                    FUR,
                    coat,
                );
                // The last segment follows the local ground normal.
                let split = on.sides >= 10;
                for half in 0..if split { 2 } else { 1 } {
                    let dx = if split { 0.015 * (2.0 * half as f32 - 1.0) } else { 0.0 };
                    let r = if split { 0.014 } else { 0.03 };
                    self.model_tube(
                        &sole,
                        &[
                            ([dx, y + 0.076, 0.013], r, 0.023),
                            ([dx, y + 0.023, 0.0], r, 0.047),
                            ([dx, y, 0.0], r, 0.048),
                        ],
                        HORN,
                        0.0,
                    );
                }
            }
        }

        // A fawn has a proportionally larger head. Lift the poll by the
        // extra reach of its muzzle while grazing.
        let large = 1.0 + 0.16 * deer.young;
        let chew = wave(seconds * 6.1) * g;
        let mut poll = [
            roll + 0.021 * wave(seconds * 1.17),
            1.425 - (1.099 - 0.26 * (large - 1.0)) * g + bob * (1.0 - g) + 0.006 * chew,
            -0.623 - 0.158 * g - 0.173 * wave(g * core::f32::consts::PI),
        ];
        // The muzzle grazes beyond the forefeet. On a rising bank the
        // ground there can be higher than the plane through the hooves.
        if g > 0.0 {
            let grass = ground.foot(on, [poll[0], 0.0, poll[2] - 0.105]);
            poll[1] += g * local(&grass, [0.0; 3])[1];
        }
        let mid = [roll, (shoulder + poll[1]) * 0.5 + 0.056, (poll[2] - 0.426) * 0.5];
        self.mane(
            on,
            &[
                ([roll, shoulder, -0.33], 0.137, 0.188),
                ([roll, shoulder + 0.087 - 0.194 * g, -0.462], 0.139, 0.166),
                (mid, 0.103, 0.128),
                (add(poll, [0.0, -0.074 + 0.162 * g, 0.066]), 0.074, 0.092),
                (poll, 0.068, 0.063),
            ],
            coat,
        );
        if near {
            // Short locks along the throat flatten in the rain.
            for i in -4..=4 {
                let x = i as f32 * 0.017;
                let at = add(mid, [x, -0.060, -0.068 + x.abs() * 0.48]);
                self.model_tube(
                    on,
                    &[
                        (at, 0.018, 0.020),
                        (add(at, [0.008 * sway, -0.061, -0.012]), 0.014, 0.017),
                        (add(at, [0.037 * sway, -0.09 - 0.034 * dry - 0.013 * wave(i as f32 * 2.4), 0.013]), 0.003, 0.004),
                    ],
                    MANE,
                    coat,
                );
            }
        }
        let (sn, cs) = sin_cos(-0.15 - 0.90 * g + 0.035 * wave(seconds * 1.42) + 0.018 * chew);
        // Keep the poll fixed while scaling the eyes, ears and jaw together.
        let skull = Stand { size: on.size * large, ..*on };
        let on = &skull;
        let head = |x, y, z| add(scale(poll, 1.0 / large), [x, cs * y - sn * z, sn * y + cs * z]);
        self.model_tube(
            on,
            &[
                (head(0.0, 0.008, 0.069), 0.055, 0.06),
                (head(0.0, 0.0, 0.002), 0.089, 0.106),
                (head(0.0, 0.005, -0.084), 0.078, 0.087),
                (head(0.0, -0.018, -0.168), 0.051, 0.061),
                (head(0.0, -0.037, -0.249), 0.044, 0.043),
            ],
            FUR,
            coat,
        );
        self.model_bead(on, head(0.0, -0.033, -0.263), [0.044, 0.029, 0.026], HORN);
        self.model_tube(
            on,
            &[
                (head(0.0, -0.068, -0.077), 0.055, 0.036),
                (head(0.0, -0.082 + 0.006 * chew, -0.19), 0.034, 0.021),
                (head(0.0, -0.073 + 0.006 * chew, -0.245), 0.029, 0.015),
            ],
            PALE,
            0.0,
        );
        for s in [-1.0, 1.0] {
            let flick = ((wave(seconds * 3.42 + s * 1.8) - 0.82) * 5.5).max(0.0);
            let ear = 0.055 * flick + 0.016 * sway * s;
            self.model_tube(
                on,
                &[
                    (head(s * 0.06, 0.042, 0.042), 0.022, 0.022),
                    (head(s * 0.128, 0.105 - ear, 0.053 + ear), 0.04, 0.025),
                    (head(s * 0.194, 0.147 - ear, 0.068 + ear), 0.006, 0.006),
                ],
                FUR,
                coat,
            );
            let eye = head(s * 0.073, 0.023, -0.086);
            let blink = (1.0 - (wave(seconds * 1.67) - 0.997).max(0.0) * 300.0).max(0.1);
            if near {
                self.model_bead(on, eye, [0.014, 0.014 * blink, 0.021], AMBER);
                self.model_bead(on, add(eye, [s * 0.007, 0.0, -0.002]), [0.009, 0.008 * blink, 0.016], PUPIL);
                if blink > 0.6 {
                    // A catchlight on the curved cornea moves with the viewer.
                    let view = sub(self.eye, add(on.pos, on.turn.apply(scale(eye, on.size))));
                    let view = crate::math::normalize(view);
                    let axis = on.turn.0.map(|axis| dot(view, axis));
                    let normal = crate::math::normalize([s + axis[0] * 0.4, 0.45 + axis[1] * 0.35, -0.26 + axis[2] * 0.5]);
                    let glint = add(eye, [normal[0] * 0.016, normal[1] * 0.012 * blink, normal[2] * 0.019]);
                    self.model_bead(on, glint, [0.003, 0.003 * blink, 0.0038], WHITE);
                }
            } else {
                self.model_bead(on, eye, [0.014, 0.013 * blink, 0.019], PUPIL);
            }
            if !deer.antlers { continue; }
            // Swept beams, brow tine and the fork of the crown.
            self.model_tube(
                on,
                &[
                    (head(s * 0.044, 0.071, 0.006), 0.024, 0.025),
                    (head(s * 0.087, 0.178, 0.042), 0.018, 0.018),
                    (head(s * 0.154, 0.273, 0.121), 0.014, 0.014),
                    (head(s * 0.207, 0.347, 0.162), 0.011, 0.011),
                    (head(s * 0.23, 0.434, 0.144), 0.003, 0.003),
                ],
                ANTLER,
                0.0,
            );
            self.model_tube(
                on,
                &[
                    (head(s * 0.072, 0.14, 0.031), 0.014, 0.014),
                    (head(s * 0.097, 0.197, -0.02), 0.009, 0.009),
                    (head(s * 0.106, 0.262, -0.045), 0.003, 0.003),
                ],
                ANTLER,
                0.0,
            );
            if on.sides >= 6 {
                for (x, y, z) in [(0.154, 0.273, 0.121), (0.207, 0.347, 0.162)] {
                    self.model_tube(
                        on,
                        &[
                            (head(s * x, y, z), 0.011, 0.011),
                            (head(s * (x + 0.011), y + 0.054, z - 0.046), 0.008, 0.008),
                            (head(s * (x + 0.017), y + 0.099, z - 0.059), 0.003, 0.003),
                        ],
                        ANTLER,
                        0.0,
                    );
                }
            }
        }
        // Only this animal's vertices. Wet guard hairs absorb more light.
        for v in self.vertices[start..].chunks_exact_mut(crate::mesh::FLOATS_PER_VERTEX) {
            v[5] *= 1.0 - wet * 0.24;
        }
    }
}
