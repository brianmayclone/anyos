//! An original procedural portrait of a village craftsman. All profiles,
//! locks and expressions are drawn here from local measurements in mm.
//! No scanned geometry, external models or reference portraits.

use super::finishes::*;
use super::movers::Movers;
use super::skin::Stand;
use crate::math::sin_cos;

impl Movers {
    /// The base of the neck follows the torso. Forward is local -Z.
    pub(super) fn portrait(&mut self, on: &Stand, seconds: f32, gaze: [f32; 2], mouth: [f32; 2], mood: f32, wet: f32, wind: f32) {
        let near = on.sides >= 10;
        let middle = on.sides >= 6;
        let head = Stand {
            pos: on.pos,
            turn: on.turn,
            hurt: on.hurt,
            size: on.size * 0.001,
            sides: if near {
                20
            } else if middle {
                12
            } else {
                8
            },
        };
        let face = Stand { sides: if near { 8 } else { 5 }, ..head };
        let strand = Stand { sides: 5, ..head };
        let open = mouth[0].clamp(0.0, 1.0);
        // Keep the jaw and the stretch of the lips independent. Rounded
        // vowels project forward, spread vowels draw the corners apart.
        let wide = mouth[1].clamp(-1.0, 1.0);
        let round = (-wide).max(0.0);
        let width = 27.0 + wide * 9.0;
        let pout = round * 4.0;
        let jaw = 9.0 * open;
        let expression = mood.clamp(-1.0, 1.0);
        let smile = expression.max(0.0);
        let concern = (-expression).max(0.0);
        let damp = wet.clamp(0.0, 1.0);
        let gust = wind.clamp(0.0, 1.0) * (1.0 - 0.78 * damp);
        let sway = |phase: f32| gust * (4.0 + 3.0 * sin_cos(seconds * 3.7 + phase).0 + 1.5 * sin_cos(seconds * 6.1 - phase).0);

        self.model_tube(
            &face,
            &[([0.0, -26.0, 11.0], 61.0, 54.0), ([0.0, 39.0, 10.0], 49.0, 48.0), ([0.0, 109.0, 12.0], 53.0, 52.0)],
            SKIN,
            0.0,
        );
        // Keep the centres on one axis so changes in depth don't tilt
        // neighbouring rings into the bridge of the nose.
        self.model_tube(
            &head,
            &[
                ([0.0, 60.0 - jaw, 0.0], 31.0, 61.0),
                ([0.0, 77.0 - jaw, 0.0], 55.0, 86.0),
                ([0.0, 101.0 - jaw * 0.4, 0.0], 69.0, 91.0),
                ([0.0, 135.0, 0.0], 80.0, 94.0),
                ([0.0, 151.0, 0.0], 83.0, 96.0),
                ([0.0, 170.0, 0.0], 80.0, 88.0),
                ([0.0, 191.0, 0.0], 82.0, 96.0),
                ([0.0, 222.0, 0.0], 81.0, 94.0),
                ([0.0, 249.0, 0.0], 73.0, 83.0),
                ([0.0, 271.0, 0.0], 54.0, 61.0),
                ([0.0, 282.0, 0.0], 24.0, 32.0),
            ],
            SKIN,
            0.0,
        );
        self.model_tube(
            &head,
            &[
                ([0.0, 114.0, 39.0], 58.0, 62.0),
                ([0.0, 178.0, 37.0], 84.0, 82.0),
                ([0.0, 227.0, 23.0], 88.0, 89.0),
                ([0.0, 252.0, 5.0], 86.0, 97.0),
                ([0.0, 280.0, 1.0], 68.0, 74.0),
                ([0.0, 295.0, 0.0], 36.0, 41.0),
                ([0.0, 299.0, 0.0], 12.0, 15.0),
            ],
            HAIR,
            0.018,
        );
        // The chin and lower lip drop together, the upper lip stays put.
        self.model_tube(
            &head,
            &[
                ([0.0, 35.0 - jaw, -54.0], 18.0, 25.0),
                ([0.0, 57.0 - jaw, -54.0], 46.0, 47.0),
                ([0.0, 80.0 - jaw, -54.0], 58.0, 49.0),
                ([0.0, 95.0 - jaw, -54.0], 48.0, 39.0),
            ],
            HAIR,
            0.045,
        );
        self.model_bead(&face, [0.0, 107.0 - jaw * 0.5, -81.0], [42.0, 25.0, 20.0], SKIN);
        self.model_tube(
            &face,
            &[
                ([0.0, 129.0, -99.0], 11.0, 13.0),
                ([0.0, 138.0, -103.0], 13.0, 19.0),
                ([0.0, 159.0, -95.0], 9.0, 13.0),
                ([0.0, 191.0, -86.0], 10.0, 10.0),
            ],
            SKIN,
            0.0,
        );

        // A short closure followed by a slower opening. A second blink
        // occurs only once during the longer cycle.
        let cycle = seconds % 10.7;
        let blink = |at: f32| {
            let t = cycle - at;
            (1.0 - t.abs() / if t < 0.0 { 0.065 } else { 0.115 }).max(0.0)
        };
        let closed = blink(2.4).max(blink(6.7)).max(blink(7.04));
        let aperture = (1.0 - closed) * (1.0 - 0.29 * smile + 0.12 * concern);
        for s in [-1.0, 1.0] {
            self.model_bead(&face, [s * 80.0, 152.0, 2.0], [15.0, 32.0, 19.0], SKIN);
            self.model_bead(&face, [s * 12.0, 133.0, -98.0], [8.0, 7.0, 12.0], SKIN);
            if near {
                self.model_bead(&face, [s * 12.0, 129.0, -107.0], [4.1, 2.1, 2.4], MOUTH);
                self.model_bead(&face, [s * 92.0, 155.0, -2.0], [3.4, 17.0, 9.0], EAR);
            }
            let x = s * 33.0;
            let y = 169.0 + 1.6 * smile;
            if aperture > 0.09 {
                let px = x + gaze[0].clamp(-1.0, 1.0) * 6.0;
                let py = y + gaze[1].clamp(-1.0, 1.0) * aperture * 2.0;
                if middle {
                    self.model_bead(&face, [x, y, -82.0], [16.0, 6.8 * aperture, 7.0], WHITE);
                    self.model_bead(&face, [px, py, -88.0], [6.4, 6.0 * aperture, 2.0], IRIS);
                }
                let radius = if near { 3.5 } else { 5.5 };
                self.model_bead(&face, [px, py, -90.0], [radius, radius * aperture, 1.5], PUPIL);
                if near && aperture > 0.5 {
                    self.model_bead(&strand, [px - 1.6, py + 1.7, -91.5], [1.1, 1.1, 0.7], WHITE);
                }
            }
            if middle {
                for edge in [-1.0, 1.0] {
                    let rise = edge * aperture * 7.2;
                    self.model_tube(
                        &strand,
                        &[
                            ([s * 16.0, y - 0.8, -87.0], 1.2, 1.4),
                            ([s * 30.0, y + rise, -89.0], 2.5, 2.0),
                            ([s * 41.0, y + rise * 0.8, -87.0], 2.2, 2.0),
                            ([s * 50.0, y + 0.5, -78.0], 1.0, 1.2),
                        ],
                        SKIN,
                        0.0,
                    );
                }
            }
            self.model_tube(
                &strand,
                &[
                    ([s * 13.0, 188.0 + 9.0 * concern - 2.0 * smile, -94.0], 3.6, 4.1),
                    ([s * 33.0, 190.0 + 4.0 * smile + 2.0 * concern, -88.0], 4.3, 5.0),
                    ([s * 57.0, 182.0 + 4.0 * expression, -65.0], 1.3, 1.6),
                ],
                HAIR,
                0.04,
            );
            let lip = 106.0 - jaw * 0.52;
            let corner = [s * (width + expression * 5.0), 105.0 + 10.0 * smile - 8.0 * concern - jaw * 0.22, -96.0 - pout];
            self.model_tube(
                &strand,
                &[
                    ([0.0, lip, -101.5 - pout], 1.5, 1.0 + open * 5.1),
                    ([s * width * 0.55, lip + 2.6 * expression, -100.0 - pout], 1.6, 1.0 + open * 4.1),
                    (corner, 1.0, 0.9),
                ],
                MOUTH,
                0.0,
            );
            self.model_tube(
                &strand,
                &[
                    ([s * 1.5, 116.0, -103.0], 5.0, 5.0),
                    ([s * 16.0, 115.0 + expression, -100.0], 5.6, 6.0),
                    ([s * (width + 3.0), corner[1] + 4.0, -94.0], 4.7, 5.0),
                    ([s * 36.0, 91.0 - jaw, -87.0], 2.1, 3.0),
                ],
                HAIR,
                0.035,
            );
            self.model_tube(
                &face,
                &[
                    ([s * 76.0, 192.0, -25.0], 12.0, 18.0),
                    ([s * 72.0, 139.0, -32.0], 10.0, 13.0),
                    ([s * 63.0, 105.0, -46.0], 13.0, 18.0),
                    ([s * 44.0, 73.0 - jaw, -65.0], 16.0, 22.0),
                ],
                HAIR,
                0.055,
            );
        }
        // Sweep from an off-centre part towards the left temple. Damp
        // locks flatten against the forehead and hang a little lower.
        let locks = if near {
            13
        } else if middle {
            7
        } else {
            4
        };
        let width = 87.0 / locks as f32;
        for i in 0..locks {
            let t = (i as f32 + 0.5) / locks as f32 * 2.0 - 1.0;
            let crown = 1.0 - t * t;
            let part = if t < 0.4 { -1.0 } else { 1.0 };
            let phase = i as f32 * 2.43;
            let curl = sin_cos(phase).0;
            let x = t * 71.0;
            let z = -93.0 + t * t * 41.0;
            let fall = 220.0 + 14.0 * t + 6.0 * curl - damp * 7.0;
            self.model_tube(
                &strand,
                &[
                    ([x * 0.6 - part * 9.0, 266.0 + crown * 20.0, -31.0], width, 9.0),
                    ([x * 0.85 - part * 8.0, 254.0 + crown * 10.0, z + 11.0], width * 1.4, 17.0 - damp * 5.0),
                    ([x, 240.0 + curl * 4.0, z - 1.0 + damp * 3.0], width * 1.25, 10.0),
                    ([x + part * 10.0 + sway(phase), fall, z - 2.0 + damp * 3.0], 1.0, 1.6),
                ],
                if i % 5 == 2 && damp < 0.5 { LOCK } else { HAIR },
                0.04,
            );
        }
        if !middle {
            return;
        }
        let count = if near { 17 } else { 7 };
        for i in 0..count {
            let t = 2.0 * (i as f32 + 0.5) / count as f32 - 1.0;
            let x = t * 51.0;
            let phase = t * 19.0;
            let curl = sin_cos(phase).0;
            let z = -103.0 + t * t * 22.0;
            let y = 33.0 + t * t * 22.0 - jaw + curl * 5.0 - damp * 4.0;
            let w = 67.0 / count as f32;
            self.model_tube(
                &strand,
                &[
                    ([x, 85.0 - jaw, z + 5.0], w, 6.0),
                    ([x + curl * 1.5, 65.0 - jaw + t * t * 8.0, z], w * 1.2, 6.0 - damp * 2.0),
                    ([x * 0.82 + sway(phase), y, z + 9.0 + curl * 3.0], 0.8, 1.0),
                ],
                if i % 6 == 1 { LOCK } else { HAIR },
                0.05,
            );
        }
    }
}
