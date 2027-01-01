//! Original procedural figure for the portrait study. Dimensions are metres.
//! The ankle follows the ground through stance. The two fixed-length leg
//! segments meet at the forward intersection of their circles.

use super::finishes::*;
use super::movers::Movers;
use super::skin::Stand;
use crate::math::*;

fn between(a: V3, b: V3, t: f32) -> V3 {
    add(a, scale(sub(b, a), t))
}

fn bell(t: f32, centre: f32, radius: f32) -> f32 {
    let k = (1.0 - (t - centre).abs() / radius).max(0.0);
    k * k * (3.0 - 2.0 * k)
}

fn ankle(stride: f32, side: f32, walk: f32) -> V3 {
    // Half a cycle plants the boot for 60 cm. On return the heel lifts
    // and the toe passes the planted foot before settling back down.
    let p = (stride / 1.2 + if side < 0.0 { 0.5 } else { 0.0 }) % 1.0;
    let (h, z) = if p < 0.5 {
        (0.0, p * 1.2 - 0.3)
    } else {
        let t = (p - 0.5) * 2.0;
        (0.11 * sin_cos(t * core::f32::consts::PI).0, 0.3 - 0.6 * t * t * (3.0 - 2.0 * t))
    };
    [side * (0.15 - 0.045 * walk), 0.092 + h * walk, z * walk + side * 0.035 * (1.0 - walk)]
}

impl Movers {
    fn boot(&mut self, on: &Stand, hip: V3, foot: V3, sole: &Stand, height: f32) {
        let axis = normalize(sub(foot, hip));
        let forward = normalize(cross([1.0, 0.0, 0.0], axis));
        let bend = sqrt((0.42 * 0.42 - dot(sub(foot, hip), sub(foot, hip)) * 0.25).max(0.0));
        let knee = add(between(hip, foot, 0.5), scale(forward, bend));
        let calf = |t| between(knee, foot, t);
        self.model_tube(
            on,
            &[
                (add(hip, [0.0, 0.075, 0.0]), 0.082, 0.096),
                (hip, 0.094, 0.102),
                (between(hip, knee, 0.55), 0.081, 0.086),
                (knee, 0.064, 0.069),
                (calf(0.13), 0.071, 0.065),
                (calf(0.34), 0.073, 0.074),
                (calf(0.68), 0.054, 0.061),
                (calf(0.79), 0.062, 0.061),
                (foot, 0.043, 0.046),
            ],
            TROUSERS,
            0.0,
        );
        self.model_tube(on, &[(calf(0.68), 0.061, 0.068), (calf(0.74), 0.066, 0.070), (foot, 0.056, 0.062)], LEATHER, 0.0);
        // At rest the centre of the sole is exactly one radius above the ground.
        for (dy, r, id) in [(-0.074, 0.018, SOLE), (-0.033, 0.049, LEATHER)] {
            let at = |z| [0.0, height + dy, z];
            self.model_tube(
                sole,
                &[(at(0.063), 0.041, r), (at(0.0), 0.06, r), (at(-0.107), 0.064, r * 0.82), (at(-0.17), 0.039, r * 0.61)],
                id,
                0.0,
            );
        }
    }

    fn fingers(&mut self, on: &Stand, wrist: V3, direction: V3, side: f32, open: f32) {
        let across = [side, 0.0, 0.0];
        let palm = add(wrist, scale(direction, 0.047));
        let tips = add(wrist, scale(direction, 0.085));
        self.model_tube(on, &[(wrist, 0.031, 0.026), (palm, 0.041, 0.021), (tips, 0.035, 0.018)], SKIN, 0.0);
        if on.sides < 8 {
            self.model_tube(on, &[(tips, 0.035, 0.017), (add(tips, scale(direction, 0.069)), 0.028, 0.013)], SKIN, 0.0);
            return;
        }
        let curl = scale(cross([1.0, 0.0, 0.0], direction), 0.035 * (1.0 - open));
        for (i, len) in [0.072, 0.079, 0.071, 0.054].into_iter().enumerate() {
            let lane = i as f32 - 1.5;
            let root = add(tips, scale(across, 0.0175 * lane));
            let out = add(scale(direction, len), scale(across, 0.009 * open * lane));
            let joint = |t| add(add(root, scale(out, t)), scale(curl, t * t));
            self.model_tube(
                on,
                &[(root, 0.009, 0.01), (joint(0.45), 0.008, 0.009), (joint(0.78), 0.007, 0.008), (joint(1.0), 0.005, 0.005)],
                SKIN,
                0.0,
            );
        }
        let knuckle = add(palm, scale(across, -0.047));
        self.model_tube(
            on,
            &[
                (wrist, 0.018, 0.022),
                (knuckle, 0.015, 0.017),
                (add(add(knuckle, scale(across, -0.014)), scale(direction, 0.041)), 0.009, 0.011),
            ],
            SKIN,
            0.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tailor(&mut self, on: &Stand, seconds: f32, stride: f32, walking: f32, mood: f32, mouth: [f32; 2], wet: f32, wind: f32, ground: &super::stance::Ground<'_>) {
        let (step, swing) = sin_cos(stride * core::f32::consts::TAU / 1.2);
        let breath = sin_cos(seconds * 1.7).0;
        let idle = sin_cos(seconds * 1.12).0 * (1.0 - walking);
        let shift = 0.024 * (idle + step * walking);
        let mut rise = 0.026 * walking * step * step;
        let boots = [-1.0, 1.0].map(|side| {
            let [x, height, z] = ankle(stride, side, walking);
            let mut sole = ground.foot(on, [x, 0.0, z]);
            // Include the lowest point of each ring even at reduced detail.
            sole.sides = sole.sides.div_ceil(4) * 4;
            let world = add(sole.pos, scale(sole.turn.0[1], height * sole.size));
            let foot = on.turn.0.map(|axis| dot(sub(world, on.pos), axis) / on.size);
            let hip_x = side * 0.093 + shift;
            // Keep both hips level. The downhill leg limits how high the
            // pelvis may rise before the knee would have to straighten.
            let dx = foot[0] - hip_x;
            let reach = sqrt((0.84 * 0.84 - dx * dx - foot[2] * foot[2]).max(0.0));
            rise = rise.min(foot[1] + reach - 0.85);
            (hip_x, foot, sole, height)
        });
        for (hip_x, foot, sole, height) in boots {
            self.boot(on, [hip_x, 0.85 + rise, 0.0], foot, &sole, height);
        }
        // Positive Z is behind the walker, so a negative grade is uphill.
        // Pivot at the hips without stretching the spine. Let the shoulders
        // take a little over half the incline, capped at about 22 degrees.
        let grade = ground.grade[1];
        let lean = (0.57 * grade / sqrt(1.0 + grade * grade)).clamp(-0.38, 0.38);
        let upright = sqrt(1.0 - lean * lean);
        let chest = |y: f32| [shift, 0.85 + rise + (y - 0.85) * upright, (y - 0.85) * lean];
        let collar = (chest(1.424), 0.105, 0.088);
        let chest_depth = 0.127 + 0.006 * breath;
        self.model_tube(
            on,
            &[
                (chest(0.825), 0.171, 0.108),
                (chest(0.87), 0.197, 0.136),
                (chest(0.98), 0.178, 0.122),
                (chest(1.01), 0.183, 0.129),
                (chest(1.045), 0.168, 0.115),
                (chest(1.09), 0.178, 0.126),
                (chest(1.14), 0.174, 0.117),
                (chest(1.28), 0.209, chest_depth),
                (chest(1.35), 0.219, 0.117),
                (chest(1.395), 0.188, 0.091),
                (chest(1.41), 0.148, 0.093),
                collar,
            ],
            SHIRT,
            0.0,
        );
        self.model_tube(on, &[(chest(0.904), 0.196, 0.14), (chest(0.962), 0.19, 0.132)], LEATHER, 0.0);
        self.model_bead(on, add(chest(0.934), [0.0, 0.0, -0.138]), [0.036, 0.026, 0.009], BUTTON);
        self.model_tube(on, &[(chest(1.37), 0.076, 0.078), (chest(1.53), 0.059, 0.064)], SKIN, 0.0);
        self.model_tube(on, &[collar, (chest(1.431), 0.104, 0.091), (chest(1.456), 0.085, 0.089)], TROUSERS, 0.0);
        if on.sides >= 8 {
            for y in [1.01, 1.095, 1.185, 1.28, 1.36] {
                self.model_bead(on, add(chest(y), [0.0, 0.0, -0.125]), [0.008, 0.008, 0.009], BUTTON);
            }
        }
        let cycle = seconds % 12.0;
        let wave = bell(cycle, 2.1, 1.7) * (1.0 - walking);
        let talk = (bell(cycle, 5.1, 1.4) + bell(cycle, 7.4, 0.9)) * (1.0 - walking);
        for side in [-1.0, 1.0] {
            let gesture = if side > 0.0 { wave } else { 0.0 };
            let shoulder = add(chest(1.353), [0.202 * side, 0.0, 0.0]);
            let angle = 0.13 + 0.39 * walking * swing * side + 0.65 * gesture + 0.30 * talk;
            let (s, c) = sin_cos(angle);
            let elbow = add(shoulder, [0.054 * side, -0.293 * c, -0.293 * s]);
            let (s, c) = sin_cos(angle + 0.18 + 2.27 * gesture + 0.94 * talk);
            let direction = [0.0, -c, -s];
            let wrist = add(elbow, scale(direction, 0.246));
            self.model_tube(
                on,
                &[
                    (add(shoulder, [-0.030 * side, 0.050, 0.0]), 0.016, 0.028),
                    (add(shoulder, [-0.019 * side, 0.043, 0.0]), 0.047, 0.058),
                    (add(shoulder, [-0.007 * side, 0.025, 0.0]), 0.067, 0.076),
                    (shoulder, 0.078, 0.084),
                    (between(shoulder, elbow, 0.56), 0.064, 0.069),
                    (elbow, 0.053, 0.056),
                    (between(elbow, wrist, 0.12), 0.059, 0.059),
                    (between(elbow, wrist, 0.21), 0.057, 0.053),
                ],
                SHIRT,
                0.0,
            );
            let roll = |k| between(elbow, wrist, k);
            self.model_tube(on, &[(roll(0.12), 0.062, 0.061), (roll(0.22), 0.063, 0.062), (roll(0.26), 0.055, 0.056)], TROUSERS, 0.0);
            self.model_tube(on, &[(roll(0.2), 0.048, 0.05), (roll(0.45), 0.044, 0.046), (wrist, 0.029, 0.025)], SKIN, 0.0);
            let hand = normalize(add(direction, [gesture * 0.37 * sin_cos(seconds * 11.0).0, 0.0, 0.0]));
            self.fingers(on, wrist, hand, side, gesture + talk);
        }
        let pos = add(on.pos, on.turn.apply(scale(chest(1.44 + 0.003 * breath), on.size)));
        let toward = normalize(sub(self.eye, pos));
        let [x, y, z] = on.turn.0;
        let focus = (-dot(toward, z) * 2.0).clamp(0.0, 1.0);
        let gaze = [dot(toward, x) * focus, dot(toward, y) * focus];
        let shake = sin_cos(seconds * 8.0).0 * talk * 0.13;
        let mut turn = on.turn;
        turn.spin(add(scale(x, gaze[1] * 0.42 + shake * mood.max(0.0)), scale(y, -gaze[0] * 0.55 + shake * (-mood).max(0.0))));
        self.portrait(&Stand { pos, turn, ..*on }, seconds, gaze, mouth, mood, wet, wind);
    }
}
