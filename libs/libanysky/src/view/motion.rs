//! How people hold themselves and move: where hips, feet and hands are while
//! they walk, talk or work. Knees and elbows follow from that.

use crate::math::*;

/// Height of the hip and the shoulders of a grown person.
pub const HIP: f32 = 0.212;
pub const SHOULDER: f32 = 0.340;
/// Height of a foot that stands on the ground.
const SOLE: f32 = 0.022;
/// The point where the rider's boot meets the pedal.
pub(super) fn pedal(angle: f32, side: f32) -> V3 {
    [0.038 + 0.045 * cos(angle) * side, 0.096 + 0.045 * sin(angle) * side, 0.037 * side]
}
/// Half of a step. A foot on the ground stays where it is while the body goes on.
const STRIDE: f32 = 0.080;
/// How far the legs of a grown person turn in one field.
pub const PACE: f32 = PI / (2.0 * STRIDE);

/// What somebody does with the upper part of the body.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    /// Nothing special: the arms hang or swing.
    Free,
    Talk,
    Listen,
    /// Up at something tall.
    Look,
    Hoe,
    Sow,
    Mow,
    Sweep,
    /// On a bench, 0 still standing to 1.
    Sit(f32),
    /// Crank angle of the right pedal.
    Cycle(f32),
    Drink,
    /// Busy with both hands at a table.
    Tinker,
    /// Both hands on a hoe or a scythe that stands on the ground.
    Rest(bool),
    /// On the way with a hoe or a scythe over the shoulder.
    Shoulder(bool),
}

impl Deed {
    /// Needs both hands, so there is none for a basket.
    pub fn busy(self) -> bool {
        matches!(self, Deed::Hoe | Deed::Sow | Deed::Mow | Deed::Sweep | Deed::Sit(_) | Deed::Cycle(_) | Deed::Drink | Deed::Tinker | Deed::Rest(_) | Deed::Shoulder(_))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Age {
    Child,
    Grown,
    Old,
}

/// One moment of somebody.
#[derive(Clone, Copy)]
pub struct Pose {
    pub deed: Deed,
    /// Moves the legs, 0 stands still.
    pub step: f32,
    /// Seconds, for everything else that moves.
    pub time: f32,
    pub age: Age,
    /// A lantern in the left hand.
    pub lantern: bool,
}

impl Pose {
    pub const STILL: Pose = Pose { deed: Deed::Free, step: 0.0, time: 0.0, age: Age::Grown, lantern: false };
}

/// Where everything is. Of two sides the first one is the right, towards +z.
pub struct Joints {
    /// From the upright body to where it is above the hips.
    pub trunk: M4,
    /// The head on top of that.
    pub head: M4,
    pub hips: [V3; 2],
    pub knees: [V3; 2],
    pub feet: [V3; 2],
    /// How far the toes point up.
    pub toes: [f32; 2],
    pub shoulders: [V3; 2],
    pub elbows: [V3; 2],
    pub hands: [V3; 2],
    /// Where a tool begins and ends.
    pub tool: [V3; 2],
}

/// The joint between `a` and `b` with two bones of this length, on the side of `to`.
fn joint(a: V3, b: V3, bone: f32, to: V3) -> V3 {
    let d = sub(b, a);
    let long = length(d).max(1e-4);
    let axis = scale(d, 1.0 / long);
    let side = normalize(sub(to, scale(axis, dot(to, axis))));
    add(mix3(a, b, 0.5), scale(side, sqrt((bone * bone - long * long / 4.0).max(0.0))))
}

/// Foot of one leg: how far ahead, how high and how its toes point. `k` runs
/// from 0 to 1 once for every two steps.
fn tread(k: f32) -> (f32, f32, f32) {
    if k < 0.5 {
        // On the ground, from the heel to the toes.
        let v = k * 2.0;
        let (heel, off) = (1.0 - smooth(0.0, 0.22, v), smooth(0.70, 1.0, v));
        (STRIDE * (1.0 - 2.0 * v), 0.016 * off + 0.004 * heel, 0.34 * heel - 0.62 * off)
    } else {
        let v = (k - 0.5) * 2.0;
        let go = smooth(0.0, 1.0, v);
        (STRIDE * (2.0 * go - 1.0), 0.016 * (1.0 - v) + 0.004 * v + 0.026 * sin(PI * v), mix(-0.62, 0.34, smooth(0.1, 0.9, v)))
    }
}

/// `w`: how broad somebody is, `n`: who it is, `right`: whether the right
/// hand holds something.
pub fn joints(pose: &Pose, w: f32, n: u32, right: bool) -> Joints {
    let t = pose.time + unit(hash(n ^ 51)) * 40.0;
    let walks = pose.step != 0.0;
    let old = pose.age == Age::Old;
    let phase = pose.step / TAU;
    let sides = [1.0f32, -1.0];

    let mut hip = [0.0, HIP, 0.0];
    let (mut lean, mut twist, mut nod, mut gaze);
    (lean, nod) = (if old { 0.20 } else { 0.03 }, 0.0);
    let mut feet = [[0.008, SOLE, 0.027 * w], [-0.006, SOLE, -0.027 * w]];
    let mut toes = [0.0; 2];
    if walks {
        let k = [fract(phase), fract(phase + 0.5)];
        for i in 0..2 {
            let (x, y, toe) = tread(k[i]);
            feet[i] = [x, SOLE + y, sides[i] * 0.021 * w];
            toes[i] = toe;
        }
        // Highest above the leg that stands upright, and a little over it.
        hip[1] += -0.004 - 0.006 * cos(phase * 2.0 * TAU);
        hip[2] = 0.007 * sin(phase * TAU);
        twist = -0.13 * cos(phase * TAU);
        lean += 0.05;
        gaze = 0.35 * (noise(t * 0.21, 0.5, n) - 0.5);
    } else {
        // The weight rests on one leg, now and then on the other one.
        let side = smooth(0.40, 0.60, noise(t * 0.13, 7.5, n)) * 2.0 - 1.0;
        hip[2] = 0.009 * side;
        hip[1] -= 0.002;
        twist = 0.05 * side;
        lean += 0.012 * sin(t * 1.5);
        gaze = 1.3 * (smooth(0.3, 0.7, noise(t * 0.30, 0.5, n)) - 0.5);
        nod = 0.05 * sin(t * 0.7);
    }

    let beat = |speed: f32| fract(t * speed);
    let mut tool = [[0.0; 3]; 2];
    // What the blade of a hoe does: up, down into the ground, and back.
    let chop = { let k = beat(0.42); if k < 0.45 { smooth(0.0, 0.45, k) } else { 1.0 - smooth(0.45, 0.56, k) } };
    match pose.deed {
        Deed::Free => {}
        Deed::Talk => {
            gaze *= 0.15;
            nod = 0.06 * sin(t * 4.1) * noise(t * 0.9, 2.5, n);
            twist += 0.06 * sin(t * 1.3);
        }
        Deed::Listen => {
            gaze *= 0.12;
            // Yes, yes.
            nod = 0.20 * smooth(0.62, 0.75, noise(t * 0.45, 4.5, n)) * sin(t * 7.0);
        }
        Deed::Look => {
            nod = -0.42 + 0.06 * sin(t * 0.5);
            gaze *= 0.5;
            lean -= 0.07;
        }
        Deed::Hoe => {
            lean = 0.42 - 0.20 * chop;
            (nod, gaze) = (0.15, 0.0);
            if !walks {
                feet = [[-0.045, SOLE, 0.032 * w], [0.050, SOLE, -0.030 * w]];
                hip[1] -= 0.014;
            }
        }
        Deed::Sow => (nod, gaze, twist) = (0.15, gaze * 0.3, twist + 0.22 * sin(t * 2.6)),
        Deed::Mow => {
            twist = 0.55 * sin(t * 1.9);
            (lean, nod, gaze) = (0.24, 0.10, 0.0);
            if !walks {
                feet = [[0.02, SOLE, 0.045 * w], [-0.02, SOLE, -0.045 * w]];
                hip[1] -= 0.010;
            }
        }
        Deed::Sweep => (lean, nod, gaze, twist) = (0.17, 0.22, 0.0, 0.25 * sin(t * 2.8)),
        Deed::Sit(k) => {
            hip = [mix(0.0, -0.035, k), mix(HIP, 0.128, k), 0.0];
            lean = mix(lean, 0.02, k) + 0.25 * sin(k * PI);
            for (i, f) in feet.iter_mut().enumerate() {
                *f = [mix(f[0], 0.062, k), SOLE, sides[i] * 0.030 * w];
            }
            nod = 0.05 + 0.05 * sin(t * 0.4);
        }
        Deed::Cycle(angle) => {
            hip = [-0.018, 0.255, 0.0];
            (lean, twist, gaze) = (0.32, 0.0, 0.0);
            for (i, f) in feet.iter_mut().enumerate() {
                *f = add(pedal(angle, sides[i]), [-0.012, SOLE, 0.0]);
            }
        }
        Deed::Drink | Deed::Tinker => gaze *= 0.3,
        Deed::Rest(_) => lean += 0.09,
        Deed::Shoulder(_) => {}
    }
    if pose.deed == Deed::Tinker {
        (lean, nod) = (0.16, 0.28);
    }

    let trunk = mul(&moved(hip), &mul(&turned(1, twist), &mul(&turned(2, -lean), &moved([0.0, -HIP, 0.0]))));
    // The eyes stay level while the back bends.
    let head = {
        let neck = [0.0, SHOULDER + 0.030, 0.0];
        let back = mul(&turned(1, gaze - twist * 0.8), &turned(2, lean * 0.75 - nod));
        mul(&moved(neck), &mul(&back, &moved(scale(neck, -1.0))))
    };
    let shoulders = sides.map(|z| point(&trunk, [0.0, SHOULDER, z * 0.050 * w]));
    // Hands first as they belong to the upright trunk.
    let swing = if walks { cos(phase * TAU) } else { 0.0 };
    let hang = |i: usize| {
        let a = -swing * sides[i];
        let still = if walks { 0.0 } else { 0.004 * sin(t * 1.5) };
        [0.016 + 0.062 * a + still, 0.196 + 0.016 * a.abs() + 0.008 * a, sides[i] * (0.067 - 0.006 * a) * w]
    };
    let mut hands = [hang(0), hang(1)];
    let free = [!right, !pose.lantern];
    if right {
        // A stick or a basket is carried a little ahead.
        hands[0] = [0.070 - 0.014 * swing, 0.226, 0.072 * w];
    }
    match pose.deed {
        Deed::Talk => {
            // One hand explains, sometimes both.
            let big = smooth(0.35, 0.55, noise(t * 0.5, 9.5, n));
            for i in (0..2).filter(|i| free[*i]) {
                let (k, a) = (if free[0] && i == 1 { big } else { 1.0 }, t + i as f32 * 1.3);
                let up = [0.082 + 0.018 * sin(a * 3.1), 0.282 + 0.026 * sin(a * 2.3), sides[i] * (0.048 + 0.022 * sin(a * 1.7)) * w];
                hands[i] = mix3(hands[i], up, k);
            }
        }
        Deed::Listen if free == [true; 2] => match hash(n ^ 52) % 4 {
            // Folded arms, hands behind the back, or one on the hip.
            0 => hands = [[0.056, 0.268, -0.020], [0.062, 0.256, 0.022]],
            1 => hands = [[-0.052, 0.200, 0.008], [-0.056, 0.192, -0.008]],
            2 => hands[1] = [0.006, 0.226, -0.052 * w],
            _ => {}
        },
        Deed::Look if free[0] && hash(n ^ 53) % 2 == 0 => {
            // Against the light.
            hands[0] = mix3(hands[0], [0.052, 0.436, 0.026], smooth(0.42, 0.55, noise(t * 0.22, 5.5, n)));
        }
        Deed::Sow => {
            let k = 0.5 + 0.5 * sin(t * 2.6);
            hands = [[mix(0.045, 0.110, k), mix(0.226, 0.262, k), mix(-0.020, 0.100, k)], [0.050, 0.236, -0.050 * w]];
        }
        Deed::Sit(k) => {
            for i in (0..2).filter(|i| free[*i]) {
                hands[i] = mix3(hands[i], [0.078, 0.226, sides[i] * 0.030], k);
            }
        }
        Deed::Cycle(_) => hands = sides.map(|side| [0.145, 0.290, 0.073 * side]),
        Deed::Drink => {
            // To the mouth and back to the table.
            let k = smooth(0.55, 0.68, beat(0.11)) * (1.0 - smooth(0.82, 0.94, beat(0.11)));
            hands[0] = mix3([0.092, 0.250, 0.030], [0.052, 0.392, 0.012], k);
        }
        Deed::Tinker => hands = [[0.100 + 0.012 * sin(t * 5.0), 0.262 + 0.010 * sin(t * 7.0), 0.026], [0.096, 0.258 + 0.006 * sin(t * 3.1), -0.030]],
        _ => {}
    }
    if pose.lantern {
        hands[1] = LAMP_HAND;
        hands[1][0] += 0.008 * swing;
        hands[1][2] *= w;
    }
    let mut hands = hands.map(|h| point(&trunk, h));
    if right && pose.deed != Deed::Drink {
        // The stick touches the ground, however the body leans.
        hands[0][1] = hands[0][1].max(0.215);
    }
    // Tools stand on the real ground, the hands go where they are.
    let hold = |tool: &[V3; 2], a: f32, b: f32| [mix3(tool[0], tool[1], a), mix3(tool[0], tool[1], b)];
    match pose.deed {
        Deed::Hoe => {
            let a = mix(-0.84, 0.72, chop);
            let butt = [mix(0.030, 0.050, chop), mix(0.258, 0.280, chop), 0.020];
            tool = [butt, add(butt, [0.345 * cos(a), 0.345 * sin(a), -0.030])];
            hands = hold(&tool, 0.04, 0.32);
        }
        Deed::Mow => {
            let m = mul(&moved([0.0, hip[1] - HIP, 0.0]), &turned(1, twist));
            tool = [[0.035, 0.300, 0.040], [0.235, 0.014, 0.0]].map(|p| point(&m, p));
            hands = hold(&tool, 0.06, 0.30);
        }
        Deed::Sweep => {
            let side = 0.070 * sin(t * 2.8);
            tool = [[0.045, 0.350, 0.012], [0.190, 0.004, side]];
            hands = hold(&tool, 0.14, 0.38);
        }
        Deed::Shoulder(_) => {
            tool = [[0.105, 0.262, 0.046], [-0.195, 0.450, 0.064]].map(|p| add(p, [0.0, hip[1] - HIP, 0.0]));
            hands[0] = mix3(tool[0], tool[1], 0.12);
        }
        Deed::Rest(_) => {
            tool = [[0.098, 0.300, 0.014], [0.110, 0.004, 0.018]];
            hands = [[0.098, 0.298, 0.022], [0.099, 0.282, 0.000]];
        }
        _ => {}
    }

    let hips = sides.map(|z| add(hip, [0.0, -0.004, z * 0.023 * w]));
    let ankles: [V3; 2] = core::array::from_fn(|i| add(feet[i], [-0.006 * toes[i], 0.0, 0.0]));
    // Knees bend ahead, elbows back and a little outwards.
    let knees = core::array::from_fn(|i| joint(hips[i], ankles[i], 0.0965, [1.0, 0.15, sides[i] * 0.12]));
    let elbows = core::array::from_fn(|i| {
        let out = if pose.deed == Deed::Listen || pose.deed.busy() { 0.9 } else { 0.35 };
        joint(shoulders[i], hands[i], 0.0800, [-0.8, -0.5, sides[i] * out])
    });
    Joints { trunk, head, hips, knees, feet: ankles, toes, shoulders, elbows, hands, tool }
}

/// The left hand with a lantern in it, on the upright trunk.
const LAMP_HAND: V3 = [0.088, 0.258, -0.074];

/// The flame of the lantern of somebody of this size, seen from the feet.
pub fn flame(tall: f32) -> V3 {
    scale([LAMP_HAND[0] + 0.016, LAMP_HAND[1] - 0.060, LAMP_HAND[2]], tall)
}
