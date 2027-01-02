//! The people of the island. Everybody is put together from build, clothes,
//! hat, hair and what they carry, so hardly two look the same.

use super::motion::{joints, Age, Joints, Pose, HIP};
use super::shape::*;
use super::skin::*;
use super::tools;
use crate::math::*;

const SKIN: [Paint; 5] = [[0.62, 0.485, 0.405, 0.0], [0.54, 0.41, 0.325, 0.0], [0.41, 0.295, 0.225, 0.0], [0.66, 0.54, 0.465, 0.0], [0.31, 0.215, 0.165, 0.0]];
const HAIR: [Paint; 5] = [[0.12, 0.09, 0.07, 0.0], [0.28, 0.17, 0.10, 0.0], [0.46, 0.24, 0.12, 0.0], [0.58, 0.46, 0.28, 0.0], [0.56, 0.55, 0.53, 0.0]];
const LINEN: Paint = [0.565, 0.535, 0.47, 0.0];
const HIDE: Paint = [0.30, 0.215, 0.155, 0.08];
const BOOT: Paint = [0.17, 0.115, 0.085, 0.12];
const FELT: Paint = [0.115, 0.105, 0.11, 0.0];

/// Height of the collar and the chin of a grown person.
const COLLAR: f32 = 0.352;
const CHIN: f32 = 0.382;

/// One look, always the same for the same number.
struct Look {
    skin: Paint,
    hair: Paint,
    /// Trousers or skirt, and what is worn above.
    below: Paint,
    coat: Paint,
    vest: Paint,
    skirt: bool,
    beard: bool,
    hat: u32,
    carries: u32,
    tall: f32,
    wide: f32,
    age: Age,
}

/// How old this resident is. Who works or drives is always grown.
pub fn age(n: u32) -> Age {
    match hash(n ^ 79) % 16 {
        0 | 1 => Age::Child,
        2 | 3 => Age::Old,
        _ => Age::Grown,
    }
}
/// How large somebody is. Who is small takes small steps.
pub fn height(n: u32, age: Age) -> f32 {
    (0.94 + unit(hash(n ^ 77)) * 0.13) * match age { Age::Child => 0.66, Age::Old => 0.95, Age::Grown => 1.0 }
}

fn look(level: u8, n: u32, age: Age) -> Look {
    let pick = |seed: u32, count: usize| hash(n ^ seed * 0x9E37) as usize % count;
    const WORK: [Paint; 6] = [[0.36, 0.23, 0.14, 0.0], [0.34, 0.31, 0.23, 0.0], [0.45, 0.35, 0.23, 0.0], [0.24, 0.28, 0.31, 0.0], [0.40, 0.20, 0.13, 0.0], [0.29, 0.31, 0.22, 0.0]];
    const FINE: [Paint; 6] = [[0.36, 0.10, 0.11, 0.0], [0.11, 0.21, 0.28, 0.0], [0.22, 0.15, 0.28, 0.0], [0.13, 0.24, 0.17, 0.0], [0.17, 0.155, 0.16, 0.0], [0.40, 0.28, 0.16, 0.0]];
    const VEST: [Paint; 4] = [[0.52, 0.38, 0.17, 0.2], [0.42, 0.13, 0.11, 0.0], [0.20, 0.33, 0.30, 0.0], [0.56, 0.50, 0.40, 0.0]];
    let coats = if level == 1 { &WORK } else { &FINE };
    let skirt = pick(1, 5) < 2;
    Look {
        skin: SKIN[pick(2, 5)],
        hair: HAIR[if age == Age::Old { 4 } else { pick(3, 5) }],
        below: if skirt { worn(coats[pick(4, 6)]) } else { [[0.21, 0.17, 0.14, 0.0], [0.25, 0.25, 0.26, 0.0], [0.30, 0.24, 0.17, 0.0]][pick(4, 3)] },
        coat: worn(coats[pick(5, 6)]),
        vest: worn(VEST[pick(6, 4)]),
        skirt,
        beard: !skirt && age != Age::Child && pick(7, 5) < if age == Age::Old { 4 } else { 2 },
        hat: pick(8, 6) as u32,
        carries: if age == Age::Child { 5 } else { pick(9, 6) as u32 },
        tall: height(n, age),
        wide: 0.93 + unit(hash(n ^ 78)) * 0.20,
        age,
    }
}

/// Cloth that saw a lot of sun and soot.
fn worn(c: Paint) -> Paint {
    let grey = (c[0] + c[1] + c[2]) / 3.0;
    [mix(c[0], grey, 0.30) * 0.92, mix(c[1], grey, 0.30) * 0.92, mix(c[2], grey, 0.30) * 0.92, c[3]]
}

/// Arm or leg of two parts with a joint between them.
fn limb(s: &mut Shape, p: [V3; 3], r: [f32; 3], paint: [Paint; 2]) {
    s.paint(paint[0]).of(CLOTH).tube(p[0], p[1], r[0], r[1], 6);
    s.ball(p[1], [r[1] * 1.02; 3], 5);
    s.paint(paint[1]).of(CLOTH).tube(p[1], p[2], r[1], r[2], 6);
}

/// Somebody standing at the origin and looking to +x. `step` moves arms and
/// legs, 0 stands still. The first level works in leather, the second goes in
/// frock coat and top hat.
pub fn person(s: &mut Shape, level: u8, n: u32, step: f32) {
    act(s, level, n, &Pose { step, ..Pose::STILL });
}

/// The same, doing something.
pub fn act(s: &mut Shape, level: u8, n: u32, pose: &Pose) {
    wearing(s, level, n, &look(level, n, pose.age), pose);
}

/// Somebody of the town watch: a long dark coat and a tall helmet.
pub fn watch(s: &mut Shape, n: u32, pose: &Pose) {
    const BLUE: Paint = [0.085, 0.115, 0.19, 0.05];
    let l = look(2, n, Age::Grown);
    wearing(s, 2, n, &Look { below: BLUE, coat: BLUE, vest: [0.52, 0.38, 0.17, 0.4], skirt: false, hat: WATCH, carries: 4, ..l }, pose);
}

/// Somebody who steals: dark cloth, a flat cap and a scarf up to the nose.
pub fn thief(s: &mut Shape, n: u32, pose: &Pose) {
    const DARK: Paint = [0.10, 0.09, 0.09, 0.0];
    let l = look(1, n, Age::Grown);
    wearing(s, 1, n, &Look { below: DARK, coat: DARK, vest: [0.24, 0.07, 0.06, 0.0], skirt: false, beard: false, hat: THIEF, carries: 4, ..l }, pose);
}

/// A doctor or nurse: a white coat and a green cap.
pub fn healer(s: &mut Shape, n: u32, pose: &Pose) {
    let l = look(2, n, Age::Grown);
    wearing(s, 2, n, &Look { coat: [0.64, 0.62, 0.55, 0.0], vest: [0.14, 0.34, 0.25, 0.1], hat: HEALER, carries: 4, ..l }, pose);
}

/// Hats that only belong to an office, or to the opposite of one.
const WATCH: u32 = 20;
const THIEF: u32 = 21;
const HEALER: u32 = 22;

fn wearing(s: &mut Shape, level: u8, n: u32, look: &Look, pose: &Pose) {
    // The right hand is taken by a stick, a basket or the like.
    let holds = !pose.deed.busy() && level < 4 && (pose.age == Age::Old || holds(level >= 2, look));
    let j = joints(pose, look.wide, n, holds);
    s.within(sized([look.tall; 3]), |s| {
        match level {
            4.. => diver(s, look, &j),
            _ => body(s, level, n, look, &j),
        }
        if level == 3 {
            s.within(j.trunk, |s| signaller(s, look, pose.step));
            s.within(mul(&j.trunk, &j.head), headphones);
        }
        if holds && pose.age == Age::Old {
            tools::stick(s, j.hands[0]);
        } else if holds {
            carry(s, level >= 2, look, j.hands[0]);
        }
        tools::draw(s, pose, &j);
    });
}

fn holds(fine: bool, l: &Look) -> bool {
    match (fine, l.skirt, l.carries) {
        (true, _, 0..=2) | (false, _, 3) | (false, false, 4) | (false, true, 0..=2) => true,
        _ => false,
    }
}

/// What signallers wear above the rest: a long coat and a small set of valves
/// on the back.
fn signaller(s: &mut Shape, l: &Look, step: f32) {
    let sway = if step == 0.0 { 0.0 } else { 0.008 * sin(step) };
    s.within(sized([0.80, 1.0, l.wide]), |s| { s.paint(l.coat).of(CLOTH).lathe([-0.010 + sway, 0.0, 0.0], &[[0.070, 0.082], [0.075, 0.084], [0.15, 0.066], [HIP + 0.022, 0.053]], 11, true); });
    s.paint(COPPER).of(BRUSHED).block([-0.072, 0.245, 0.0], [0.040, 0.085, 0.075]);
    s.paint(BRASS).block([-0.072, 0.328, 0.0], [0.044, 0.006, 0.079]);
    for z in [-0.022, 0.0, 0.022] {
        s.paint([1.0, 0.60, 0.26, 1.85]).post([-0.072, 0.334, z], 0.024, 0.0075, 6);
    }
    s.paint(IRON).tube([-0.085, 0.33, 0.030], [-0.100, 0.52, 0.036], 0.0025, 0.0015, 4);
}

/// Headphones with a bow over the hat and a wire to the back.
fn headphones(s: &mut Shape) {
    let ear = CHIN + 0.036;
    for z in [-0.033, 0.033] {
        s.paint(HIDE).ball([0.0, ear, z], [0.0155, 0.0175, 0.0080], 7).paint(BRASS).ball([0.0, ear, z * 1.14], [0.0100, 0.0115, 0.0055], 6);
        s.tube([0.0, ear + 0.012, z * 1.05], [0.0, ear + 0.034, z * 1.08], 0.0030, 0.0030, 4);
    }
    s.paint(COAL).tube([-0.004, ear - 0.014, 0.034], [-0.060, 0.33, 0.026], 0.0022, 0.0022, 4);
}

/// A pressure suit of leather and brass with a round helmet.
fn diver(s: &mut Shape, l: &Look, j: &Joints) {
    let suit: Paint = [0.27 + l.skin[0] * 0.08, 0.205, 0.135, 0.08];
    for i in 0..2 {
        let out = [0.0, 0.0, if i == 0 { 0.010 } else { -0.010 }];
        let [hip, knee, foot] = [j.hips[i], j.knees[i], j.feet[i]].map(|p| add(p, out));
        limb(s, [hip, knee, add(foot, [0.0, 0.008, 0.0])], [0.036, 0.031, 0.029], [suit, suit]);
        s.paint(BRASS).ring(knee, 0.031, 0.0045, 8);
        s.within(mul(&moved(foot), &turned(2, j.toes[i])), |s| { s.paint(IRON).block([0.012, -0.022, 0.0], [0.078, 0.026, 0.044]); });
        let [shoulder, elbow, hand] = [j.shoulders[i], j.elbows[i], j.hands[i]].map(|p| add(p, scale(out, 1.3)));
        limb(s, [shoulder, elbow, hand], [0.029, 0.025, 0.022], [suit, suit]);
        s.paint(BRASS).ring(add(shoulder, [0.0, -0.012, 0.0]), 0.029, 0.0045, 8);
        s.paint(HIDE).ball(add(hand, [0.004, -0.012, 0.0]), [0.021, 0.023, 0.019], 6);
    }
    s.within(j.trunk, |s| {
        s.paint(suit).of(CLOTH).within(sized([0.82, 1.0, 1.0]), |s| { s.lathe([0.0; 3], &[[HIP - 0.020, 0.058], [HIP + 0.030, 0.064], [0.31, 0.074], [COLLAR, 0.066], [0.372, 0.040]], 11, true); });
        s.paint(BRASS).ring([0.0, 0.366, 0.0], 0.044, 0.0085, 14).within(sized([0.82, 1.0, 1.0]), |s| { s.ring([0.0, HIP + 0.028, 0.0], 0.065, 0.0060, 12); });
        // A dial on the chest and two bottles behind.
        s.within(moved([0.060, 0.292, 0.0]), |s| { s.within(turned(2, -PI / 2.0), |s| { s.paint(BRASS).post([0.0; 3], 0.008, 0.021, 10).paint([0.45, 1.0, 0.6, 1.7]).post([0.0, 0.006, 0.0], 0.004, 0.015, 8); }); });
        for z in [-0.026, 0.026] {
            s.paint(COPPER).post([-0.080, 0.215, z], 0.125, 0.024, 9).dome([-0.080, 0.340, z], [0.024, 0.017, 0.024], 9);
            s.paint(HIDE).tube([-0.076, 0.352, z], [-0.030, 0.400, z * 1.4], 0.0065, 0.0065, 5);
        }
    });
    s.within(mul(&j.trunk, &j.head), |s| {
        let y = 0.424;
        s.paint(BRASS).of(PLATE).ball([-0.004, y, 0.0], [0.056, 0.058, 0.056], 14);
        // Round panes in front and at both sides.
        for (a, r) in [(0.0f32, 0.034f32), (1.25, 0.020), (-1.25, 0.020)] {
            s.within(mul(&moved([-0.004, y + 0.002, 0.0]), &mul(&turned(1, a), &turned(2, -PI / 2.0))), |s| {
                s.paint(COPPER).ring([0.0, 0.050, 0.0], r, 0.0060, 12).paint([0.24, 0.50, 0.47, 1.12]).post([0.0, 0.040, 0.0], 0.0165, r, 12);
            });
        }
    });
}

fn body(s: &mut Shape, level: u8, n: u32, l: &Look, j: &Joints) {
    let fine = level >= 2;
    let w = l.wide;
    let sits = j.hips[0][1] < 0.17;
    for i in 0..2 {
        let (hip, knee, foot) = (j.hips[i], j.knees[i], j.feet[i]);
        if !l.skirt {
            limb(s, [hip, knee, foot], [0.027 * w, 0.0205, 0.0145], [l.below, if fine { l.below } else { BOOT }]);
        } else if sits {
            // The cloth falls from the knees.
            s.paint(l.below).of(CLOTH).tube(hip, knee, 0.036, 0.032, 7).ball(knee, [0.032; 3], 6).tube(knee, add(foot, [0.0, 0.022, 0.0]), 0.032, 0.036, 7);
        } else {
            s.paint(BOOT).tube(mix3(knee, foot, 0.2), foot, 0.014, 0.014, 5);
        }
        s.within(mul(&moved(foot), &turned(2, j.toes[i])), |s| {
            s.paint(BOOT).of(PLAIN).ball([0.013, -0.007, 0.0], [0.031, 0.0145, 0.0145], 6);
            s.block([-0.010, -0.021, 0.0], [0.018, 0.016, 0.021]);
        });
    }
    let child = l.age == Age::Child;
    let name = [n, u32::from(level) * 8 + l.age as u32 * 2 + l.hat / 20 * (64 + 64 * (l.hat % 20))];
    s.within(j.trunk, |s| {
        // Who sits has the skirt around the knees and not around the hips.
        s.part([4, name[0], name[1] + u32::from(sits), 0, 0], false, |s| trunk(s, fine, l, w, sits));
        if !sits {
            tails(s, fine, l, (j.feet[0][0] - j.feet[1][0]) * 6.0, w);
        }
        // Children have larger heads for their size.
        let grown = if child { mul(&moved([0.0, CHIN, 0.0]), &mul(&sized([1.24; 3]), &moved([0.0, -CHIN, 0.0]))) } else { ONE };
        s.within(mul(&j.head, &grown), |s| { s.part([5, name[0], name[1], 0, 0], false, |s| head(s, fine, l, CHIN)); });
    });
    for i in 0..2 {
        let (shoulder, elbow, hand) = (j.shoulders[i], j.elbows[i], j.hands[i]);
        let sleeve = if fine { l.coat } else { LINEN };
        limb(s, [shoulder, elbow, hand], [0.021, 0.0165, 0.0125], [sleeve, if fine { l.coat } else { l.skin }]);
        s.paint(sleeve).of(CLOTH).ball(shoulder, [0.024, 0.022, 0.022], 6);
        if fine {
            s.paint(LINEN).tube(mix3(elbow, hand, 0.90), hand, 0.0150, 0.0150, 6);
        } else {
            s.paint(HIDE).tube(mix3(elbow, hand, 0.55), mix3(elbow, hand, 0.95), 0.0155, 0.0160, 6);
        }
        // The palm goes on where the arm points, the thumb beside it.
        let along = normalize(sub(hand, elbow));
        let palm = add(hand, scale(along, 0.009));
        s.paint(l.skin).of(PLAIN).ball(palm, [0.0125, 0.0130, 0.0115], 5);
        s.tube(palm, add(palm, scale(along, 0.014)), 0.0095, 0.0060, 5);
        s.tube(palm, add(palm, [0.011, 0.005, 0.0]), 0.0050, 0.0035, 4);
    }
}

/// The tails of a frock coat, which swing with the legs.
fn tails(s: &mut Shape, fine: bool, l: &Look, swing: f32, w: f32) {
    for z in if fine && !l.skirt { [0.026f32, -0.026].iter() } else { [].iter() } {
        let out = swing * z.signum() * 0.010;
        s.within(mul(&moved([-0.024, HIP + 0.02, z * w]), &turned(2, -0.10 + out)), |s| { s.paint(l.coat).of(CLOTH).taper([0.0, -0.125, 0.0], [0.024, 0.125, 0.046], 1.0); });
    }
}

/// Coat, belt and what hangs from it.
fn trunk(s: &mut Shape, fine: bool, l: &Look, w: f32, sits: bool) {
    let flat = |s: &mut Shape, x: f32, y: f32, f: &dyn Fn(&mut Shape)| {
        // Seen from the front a body is wider than from the side.
        s.within(mul(&moved([x, y, 0.0]), &sized([0.74, 1.0, w])), |s| f(s));
    };
    let waist = if l.skirt { 0.041 } else { 0.047 };
    let cloth = if fine { l.coat } else if l.skirt { l.coat } else { LINEN };
    flat(s, 0.0, 0.0, &|s| {
        s.paint(cloth).of(CLOTH).lathe([0.0; 3], &[[HIP - 0.012, 0.050], [HIP + 0.030, waist], [0.285, 0.055], [0.325, 0.060], [COLLAR, 0.050], [0.368, 0.024], [0.392, 0.019]], 9, true);
    });
    if l.skirt && !sits {
        // Down to the boots, with a bustle behind for the finer ones.
        flat(s, 0.0, 0.0, &|s| {
            s.paint(l.below).of(CLOTH).lathe([0.0; 3], &[[0.045, 0.098], [0.050, 0.100], [0.12, 0.080], [0.19, 0.060], [HIP + 0.028, waist + 0.002]], 11, true);
            s.paint(if fine { l.vest } else { LINEN }).of(CLOTH).lathe([0.0; 3], &[[0.036, 0.094], [0.046, 0.101], [0.058, 0.098]], 11, true);
        });
        if fine {
            s.paint(l.coat).of(CLOTH).ball([-0.044, 0.205, 0.0], [0.044, 0.036, 0.044], 7);
            s.ball([-0.058, 0.165, 0.0], [0.036, 0.050, 0.038], 7);
        }
    }
    // Belt with a buckle.
    flat(s, 0.0, 0.0, &|s| { s.paint(HIDE).lathe([0.0; 3], &[[HIP + 0.016, waist + 0.004], [HIP + 0.034, waist + 0.004]], 9, false); });
    s.paint(BRASS).block([0.74 * waist + 0.003, HIP + 0.015, 0.0], [0.006, 0.020, 0.022]);
    if fine {
        // Waistcoat between the open coat, watch chain, and the tails behind.
        s.paint(l.vest).of(CLOTH).taper([0.037, HIP + 0.030, 0.0], [0.020, 0.105, 0.040 * w], 1.25);
        s.paint(LINEN).of(PLAIN).block([0.043, 0.332, 0.0], [0.012, 0.034, 0.020]);
        s.paint(l.vest).block([0.050, 0.352, 0.0], [0.010, 0.012, 0.026]);
        s.paint(BRASS).tube([0.049, 0.268, -0.016], [0.051, 0.258, 0.004], 0.0022, 0.0022, 4).tube([0.051, 0.258, 0.004], [0.049, 0.270, 0.018], 0.0022, 0.0022, 4);
        for y in [0.285, 0.305] {
            s.ball([0.0485, y, 0.0], [0.0032; 3], 4);
        }
        return;
    }
    if sits {
        return;
    }
    if l.skirt {
        s.paint(LINEN).of(CLOTH).taper([0.066, 0.085, 0.0], [0.010, 0.135, 0.095], 0.55);
        s.taper([0.043, 0.235, 0.0], [0.010, 0.085, 0.052], 1.1);
        return;
    }
    // A leather apron on straps, tools in its pocket.
    s.paint(HIDE).taper([0.040, 0.105, 0.0], [0.012, 0.125, 0.088 * w], 0.86).taper([0.042, 0.228, 0.0], [0.012, 0.095, 0.074 * w], 0.72);
    for z in [0.024, -0.024] {
        s.tube([0.044, 0.318, z], [0.0, 0.366, z * 1.1], 0.0055, 0.0055, 4).tube([0.0, 0.366, z * 1.1], [-0.044, 0.300, -z * 0.4], 0.0055, 0.0055, 4);
    }
    s.block([0.049, 0.140, 0.014], [0.010, 0.036, 0.040]);
    s.paint(STEEL).tube([0.051, 0.160, 0.006], [0.054, 0.205, 0.004], 0.0035, 0.0045, 4);
    s.paint(BRASS).tube([0.051, 0.160, 0.024], [0.052, 0.196, 0.027], 0.0040, 0.0040, 4);
    match l.carries {
        // A satchel at the hip, or a small boiler on the back.
        0 | 1 => { s.paint(HIDE).block([-0.006, 0.165, -0.066 * w], [0.062, 0.050, 0.022]).paint(BRASS).block([0.004, 0.180, -0.079 * w], [0.012, 0.014, 0.004]); }
        2 => {
            s.paint(COPPER).post([-0.062, 0.235, 0.0], 0.095, 0.030, 8).dome([-0.062, 0.330, 0.0], [0.030, 0.018, 0.030], 8);
            s.paint(BRASS).ring([-0.062, 0.250, 0.0], 0.030, 0.0045, 8).ring([-0.062, 0.315, 0.0], 0.030, 0.0045, 8).post([-0.062, 0.345, 0.0], 0.028, 0.005, 5);
        }
        _ => {}
    }
}

/// Face, hair, goggles and hat. `y` is the height of the chin.
fn head(s: &mut Shape, fine: bool, l: &Look, y: f32) {
    s.paint(l.skin).of(PLAIN).ball([0.004, y + 0.036, 0.0], [0.0300, 0.0375, 0.0265], 8);
    // Nose and ears.
    s.taper([0.034, y + 0.026, 0.0], [0.012, 0.016, 0.009], 0.5);
    for z in [0.0265, -0.0265] {
        s.ball([0.002, y + 0.032, z], [0.006, 0.010, 0.004], 4);
    }
    s.paint(l.hair).of(ROUGH).ball([-0.006, y + 0.043, 0.0], [0.0300, 0.0355, 0.0290], 8);
    if l.beard {
        s.ball([0.017, y + 0.010, 0.0], [0.0165, 0.0190, 0.0200], 7);
        s.block([0.034, y + 0.018, 0.0], [0.007, 0.006, 0.026]);
    } else if l.skirt {
        // A knot in the neck.
        s.ball([-0.034, y + 0.036, 0.0], [0.0155, 0.0165, 0.0165], 6);
    }
    let brim = y + 0.053;
    // Goggles, up on the hat or in front of the eyes.
    let up = l.carries != 5;
    let (gy, gx) = if up { (brim + 0.010, 0.030) } else { (y + 0.038, 0.024) };
    if up {
        for z in [-0.0105, 0.0105] {
            s.paint(LINEN).of(PLAIN).ball([0.0295, y + 0.038, z], [0.0040, 0.0036, 0.0046], 5);
            s.paint([0.07, 0.06, 0.06, 0.2]).ball([0.0325, y + 0.038, z], [0.0020, 0.0028, 0.0026], 5);
            s.paint(l.hair).of(PLAIN).block([0.0310, y + 0.0435, z], [0.0050, 0.0026, 0.0120]);
        }
        s.paint([l.skin[0] * 0.86, l.skin[1] * 0.68, l.skin[2] * 0.66, 0.0]).block([0.0290, y + 0.0165, 0.0], [0.0050, 0.0026, 0.0110]);
    }
    s.paint(HIDE).within(mul(&moved([0.0, gy, 0.0]), &sized([1.0, 1.0, 0.93])), |s| { s.lathe([0.0; 3], &[[-0.004, 0.0325], [0.004, 0.0325]], 9, false); });
    for z in [-0.0115, 0.0115] {
        s.paint(BRASS).tube([gx, gy, z], [gx + 0.013, gy, z], 0.0100, 0.0095, 7);
        s.paint([0.22, 0.42, 0.40, 1.12]).tube([gx + 0.013, gy, z], [gx + 0.0145, gy, z], 0.0072, 0.0072, 6);
    }
    let round = |s: &mut Shape, paint: Paint, profile: &[[f32; 2]]| {
        s.within(mul(&moved([-0.002, brim, 0.0]), &sized([1.0, 1.0, 0.94])), |s| { s.paint(paint).of(CLOTH).lathe([0.0; 3], profile, 10, false); });
    };
    match (fine, l.skirt, l.hat) {
        (_, _, WATCH) => {
            round(s, l.coat, &[[-0.006, 0.0], [-0.006, 0.0460], [0.000, 0.0450], [0.004, 0.0350], [0.030, 0.0320], [0.055, 0.0210], [0.064, 0.0]]);
            s.paint(BRASS).of(BRUSHED).lathe([-0.002, brim, 0.0], &[[0.003, 0.0362], [0.010, 0.0356]], 10, false).post([-0.002, brim + 0.062, 0.0], 0.018, 0.0045, 5);
            s.ball([0.030, brim + 0.026, 0.0], [0.0050, 0.0110, 0.0095], 6);
        }
        (_, _, THIEF) => {
            round(s, l.coat, &[[0.0, 0.0330], [0.006, 0.0410], [0.015, 0.0400], [0.021, 0.0]]);
            s.paint(l.coat).of(CLOTH).taper([0.038, brim - 0.002, 0.0], [0.038, 0.005, 0.048], 0.8);
            s.paint(l.vest).lathe([0.002, y - 0.010, 0.0], &[[0.0, 0.026], [0.014, 0.0345], [0.034, 0.0345], [0.036, 0.0]], 9, false);
        }
        (_, _, HEALER) => round(s, l.vest, &[[-0.010, 0.0330], [0.010, 0.0345], [0.024, 0.0300], [0.027, 0.0]]),
        (true, false, 0..=3) => {
            // A top hat with a gear in its band.
            let high = 0.062 + (l.hat % 3) as f32 * 0.010;
            round(s, FELT, &[[0.0, 0.0], [-0.001, 0.052], [0.004, 0.053], [0.005, 0.0335], [high * 0.6, 0.0315], [high, 0.0350], [high + 0.001, 0.0]]);
            round(s, l.vest, &[[0.005, 0.0345], [0.017, 0.0342]]);
            s.paint(BRASS).within(moved([0.006, brim + 0.018, 0.033]), |s| { s.gear(0.013, 0.004, 7); });
        }
        (true, false, _) => round(s, l.coat, &[[0.0, 0.0], [0.000, 0.047], [0.005, 0.047], [0.006, 0.0335], [0.024, 0.0315], [0.036, 0.020], [0.040, 0.0]]),
        (true, true, _) => {
            // Small and tilted, with a feather.
            s.within(mul(&moved([0.008, brim + 0.010, 0.006]), &turned(0, 0.28)), |s| {
                s.paint(l.coat).of(CLOTH).lathe([0.0; 3], &[[0.0, 0.0], [0.0, 0.040], [0.004, 0.040], [0.005, 0.024], [0.034, 0.021], [0.035, 0.0]], 10, false);
                s.paint(BRASS).lathe([0.0; 3], &[[0.005, 0.0250], [0.012, 0.0246]], 10, false);
                s.paint(l.vest).tube([-0.004, 0.008, 0.024], [-0.034, 0.062, 0.030], 0.0045, 0.0010, 5);
            });
        }
        (false, false, 0 | 1) => {
            // The helmet of a flyer with flaps over the ears.
            round(s, HIDE, &[[-0.020, 0.0325], [0.0, 0.0345], [0.014, 0.0300], [0.024, 0.0165], [0.027, 0.0]]);
            for z in [0.029, -0.029] {
                s.paint(HIDE).block([0.0, y + 0.012, z], [0.024, 0.034, 0.005]);
            }
        }
        (false, false, 2..=4) => {
            // A flat cap.
            round(s, l.coat, &[[0.0, 0.0330], [0.006, 0.0400], [0.015, 0.0390], [0.021, 0.0]]);
            s.paint(l.coat).of(CLOTH).taper([0.036, brim, 0.0], [0.034, 0.005, 0.046], 0.8);
        }
        (false, false, _) => round(s, BRASS, &[[0.0, 0.0], [0.0, 0.0450], [0.004, 0.0450], [0.005, 0.0345], [0.020, 0.0310], [0.030, 0.0180], [0.033, 0.0]]),
        (false, true, 0..=2) => {
            // A kerchief, tied behind.
            round(s, l.vest, &[[-0.016, 0.0335], [0.0, 0.0350], [0.014, 0.0300], [0.024, 0.0160], [0.026, 0.0]]);
            s.paint(l.vest).of(CLOTH).taper([-0.040, brim - 0.030, 0.0], [0.010, 0.026, 0.022], 0.4);
        }
        (false, true, _) => round(s, CANVAS, &[[0.0, 0.0], [-0.004, 0.0620], [0.001, 0.0620], [0.005, 0.0340], [0.020, 0.0310], [0.027, 0.0]]),
    }
}

/// What one hand holds.
fn carry(s: &mut Shape, fine: bool, l: &Look, hand: V3) {
    let [x, y, z] = hand;
    match (fine, l.skirt, l.carries) {
        (true, false, 0..=2) => {
            // A walking stick with a knob of brass.
            s.paint(DARK_WOOD).tube([x + 0.016, 0.006, z], [x, y + 0.006, z], 0.0042, 0.0050, 5);
            s.paint(BRASS).ball([x, y + 0.012, z], [0.0090; 3], 6);
        }
        (true, true, 0..=2) => {
            // A parasol, its stick on the shoulder.
            let top = [x - 0.070, y + 0.275, z + 0.010];
            s.paint(DARK_WOOD).tube([x, y - 0.012, z], top, 0.0040, 0.0040, 5);
            s.within(mul(&moved(top), &turned(2, 0.26)), |s| {
                let c = l.vest;
                s.paint(c).of(CLOTH).lathe([0.0; 3], &[[-0.050, 0.120], [-0.026, 0.092], [-0.008, 0.050], [0.004, 0.0]], 10, true);
                s.paint(scale3(c, 0.45)).of(PLAIN).lathe([0.0; 3], &[[0.002, 0.0], [-0.010, 0.049], [-0.028, 0.091], [-0.051, 0.119]], 10, true);
                s.paint(BRASS).post([0.0, 0.0, 0.0], 0.022, 0.0030, 4);
            });
        }
        (false, _, 3) => {
            // A lunch box.
            s.paint(IRON).of(BRUSHED).block([x, y - 0.072, z + 0.004], [0.058, 0.036, 0.026]);
            s.paint(BRASS).tube([x - 0.018, y - 0.036, z + 0.004], [x, y - 0.016, z + 0.004], 0.0030, 0.0030, 4).tube([x, y - 0.016, z + 0.004], [x + 0.018, y - 0.036, z + 0.004], 0.0030, 0.0030, 4);
        }
        (false, false, 4) => {
            // A large wrench.
            s.paint(STEEL).tube([x - 0.030, y - 0.045, z + 0.002], [x + 0.040, y + 0.050, z + 0.006], 0.0060, 0.0050, 5);
            s.within(mul(&moved([x + 0.045, y + 0.056, z + 0.006]), &turned(2, 0.93)), |s| { s.block([0.004, -0.014, 0.0], [0.014, 0.028, 0.009]).block([0.018, 0.006, 0.0], [0.020, 0.008, 0.009]).block([0.018, -0.014, 0.0], [0.020, 0.008, 0.009]); });
        }
        (false, true, 0..=2) => {
            // A basket.
            s.paint(WOOD).of(CLOTH).lathe([x, y - 0.085, z + 0.012], &[[0.0, 0.0], [0.0, 0.028], [0.034, 0.036], [0.034, 0.031], [0.020, 0.028], [0.020, 0.0]], 8, false);
            s.paint([0.46, 0.55, 0.16, 0.0]).ball([x + 0.008, y - 0.056, z + 0.016], [0.014; 3], 5).paint([0.60, 0.22, 0.13, 0.0]).ball([x - 0.012, y - 0.056, z + 0.008], [0.013; 3], 5);
            s.paint(WOOD).tube([x - 0.034, y - 0.052, z + 0.012], [x, y - 0.006, z], 0.0030, 0.0030, 4).tube([x, y - 0.006, z], [x + 0.034, y - 0.052, z + 0.012], 0.0030, 0.0030, 4);
        }
        _ => {}
    }
}

fn scale3(c: Paint, k: f32) -> Paint {
    [c[0] * k, c[1] * k, c[2] * k, c[3]]
}
