//! The people of the island. Everybody is put together from build, clothes,
//! hat, hair and what they carry, so hardly two look the same.

use super::shape::*;
use super::skin::*;
use crate::math::*;

const SKIN: [Paint; 5] = [[0.62, 0.485, 0.405, 0.0], [0.54, 0.41, 0.325, 0.0], [0.41, 0.295, 0.225, 0.0], [0.66, 0.54, 0.465, 0.0], [0.31, 0.215, 0.165, 0.0]];
const HAIR: [Paint; 5] = [[0.12, 0.09, 0.07, 0.0], [0.28, 0.17, 0.10, 0.0], [0.46, 0.24, 0.12, 0.0], [0.58, 0.46, 0.28, 0.0], [0.56, 0.55, 0.53, 0.0]];
const LINEN: Paint = [0.565, 0.535, 0.47, 0.0];
const HIDE: Paint = [0.30, 0.215, 0.155, 0.08];
const BOOT: Paint = [0.17, 0.115, 0.085, 0.12];
const FELT: Paint = [0.115, 0.105, 0.11, 0.0];

/// Height of the hip, the shoulders and the chin of a grown person.
const HIP: f32 = 0.212;
const SHOULDER: f32 = 0.352;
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
}

fn look(level: u8, n: u32) -> Look {
    let pick = |seed: u32, count: usize| hash(n ^ seed * 0x9E37) as usize % count;
    const WORK: [Paint; 6] = [[0.36, 0.23, 0.14, 0.0], [0.34, 0.31, 0.23, 0.0], [0.45, 0.35, 0.23, 0.0], [0.24, 0.28, 0.31, 0.0], [0.40, 0.20, 0.13, 0.0], [0.29, 0.31, 0.22, 0.0]];
    const FINE: [Paint; 6] = [[0.36, 0.10, 0.11, 0.0], [0.11, 0.21, 0.28, 0.0], [0.22, 0.15, 0.28, 0.0], [0.13, 0.24, 0.17, 0.0], [0.17, 0.155, 0.16, 0.0], [0.40, 0.28, 0.16, 0.0]];
    const VEST: [Paint; 4] = [[0.52, 0.38, 0.17, 0.2], [0.42, 0.13, 0.11, 0.0], [0.20, 0.33, 0.30, 0.0], [0.56, 0.50, 0.40, 0.0]];
    let coats = if level == 1 { &WORK } else { &FINE };
    let skirt = pick(1, 5) < 2;
    Look {
        skin: SKIN[pick(2, 5)],
        hair: HAIR[pick(3, 5)],
        below: if skirt { worn(coats[pick(4, 6)]) } else { [[0.21, 0.17, 0.14, 0.0], [0.25, 0.25, 0.26, 0.0], [0.30, 0.24, 0.17, 0.0]][pick(4, 3)] },
        coat: worn(coats[pick(5, 6)]),
        vest: worn(VEST[pick(6, 4)]),
        skirt,
        beard: !skirt && pick(7, 5) < 2,
        hat: pick(8, 6) as u32,
        carries: pick(9, 6) as u32,
        tall: 0.94 + unit(hash(n ^ 77)) * 0.13,
        wide: 0.93 + unit(hash(n ^ 78)) * 0.20,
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
    let look = look(level, n);
    let k = look.tall;
    s.within(sized([k, k, k]), |s| match level {
        4.. => diver(s, &look, step),
        3 => {
            body(s, level, n, &look, step);
            signaller(s, &look, step);
        }
        _ => body(s, level, n, &look, step),
    });
}

/// What signallers wear above the rest: a long coat, headphones and a small
/// set of valves on the back.
fn signaller(s: &mut Shape, l: &Look, step: f32) {
    let sway = if step == 0.0 { 0.0 } else { 0.008 * sin(step) };
    s.within(sized([0.80, 1.0, l.wide]), |s| { s.paint(l.coat).of(CLOTH).lathe([-0.010 + sway, 0.0, 0.0], &[[0.070, 0.082], [0.075, 0.084], [0.15, 0.066], [HIP + 0.022, 0.053]], 11, true); });
    s.paint(COPPER).of(BRUSHED).block([-0.072, 0.245, 0.0], [0.040, 0.085, 0.075]);
    s.paint(BRASS).block([-0.072, 0.328, 0.0], [0.044, 0.006, 0.079]);
    for z in [-0.022, 0.0, 0.022] {
        s.paint([1.0, 0.60, 0.26, 1.85]).post([-0.072, 0.334, z], 0.024, 0.0075, 6);
    }
    s.paint(IRON).tube([-0.085, 0.33, 0.030], [-0.100, 0.52, 0.036], 0.0025, 0.0015, 4);
    // Headphones, a bow over the hat and a wire to the back.
    let ear = CHIN + 0.036;
    for z in [-0.033, 0.033] {
        s.paint(HIDE).ball([0.0, ear, z], [0.0155, 0.0175, 0.0080], 7).paint(BRASS).ball([0.0, ear, z * 1.14], [0.0100, 0.0115, 0.0055], 6);
        s.tube([0.0, ear + 0.012, z * 1.05], [0.0, ear + 0.034, z * 1.08], 0.0030, 0.0030, 4);
    }
    s.paint(COAL).tube([-0.004, ear - 0.014, 0.034], [-0.060, 0.33, 0.026], 0.0022, 0.0022, 4);
}

/// A pressure suit of leather and brass with a round helmet.
fn diver(s: &mut Shape, l: &Look, step: f32) {
    let swing = sin(step);
    let bob = if step == 0.0 { 0.0 } else { 0.006 * cos(step * 2.0) };
    let suit: Paint = [0.27 + l.skin[0] * 0.08, 0.205, 0.135, 0.08];
    for (z, a) in [(0.034f32, swing), (-0.034, -swing)] {
        let foot = [a * 0.060, 0.030, z];
        let knee = [a * 0.030 + 0.008, 0.120, z];
        limb(s, [[0.0, HIP + bob, z * 0.8], knee, foot], [0.036, 0.031, 0.029], [suit, suit]);
        s.paint(BRASS).ring([knee[0], knee[1], z], 0.031, 0.0045, 8);
        s.paint(IRON).block([foot[0] + 0.012, 0.0, z], [0.078, 0.026, 0.044]);
    }
    s.paint(suit).of(CLOTH).within(sized([0.82, 1.0, 1.0]), |s| { s.lathe([0.0, bob, 0.0], &[[HIP - 0.020, 0.058], [HIP + 0.030, 0.064], [0.31, 0.074], [SHOULDER, 0.066], [0.372, 0.040]], 11, true); });
    s.paint(BRASS).ring([0.0, 0.366 + bob, 0.0], 0.044, 0.0085, 14).within(sized([0.82, 1.0, 1.0]), |s| { s.ring([0.0, HIP + 0.028 + bob, 0.0], 0.065, 0.0060, 12); });
    // A dial on the chest and two bottles behind.
    s.within(moved([0.060, 0.292 + bob, 0.0]), |s| { s.within(turned(2, -PI / 2.0), |s| { s.paint(BRASS).post([0.0; 3], 0.008, 0.021, 10).paint([0.45, 1.0, 0.6, 1.7]).post([0.0, 0.006, 0.0], 0.004, 0.015, 8); }); });
    for z in [-0.026, 0.026] {
        s.paint(COPPER).post([-0.080, 0.215 + bob, z], 0.125, 0.024, 9).dome([-0.080, 0.340 + bob, z], [0.024, 0.017, 0.024], 9);
        s.paint(HIDE).tube([-0.076, 0.352 + bob, z], [-0.030, 0.400 + bob, z * 1.4], 0.0065, 0.0065, 5);
    }
    for (z, a) in [(1.0f32, -swing), (-1.0, swing)] {
        let shoulder = [0.0, 0.338 + bob, z * 0.066];
        let elbow = [a * 0.035, 0.265 + bob, z * 0.090];
        let hand = [a * 0.075 + 0.020, 0.198 + bob, z * 0.084];
        limb(s, [shoulder, elbow, hand], [0.029, 0.025, 0.022], [suit, suit]);
        s.paint(BRASS).ring([shoulder[0], shoulder[1] - 0.012, shoulder[2]], 0.029, 0.0045, 8);
        s.paint(HIDE).ball(add(hand, [0.004, -0.012, 0.0]), [0.021, 0.023, 0.019], 6);
    }
    let y = 0.424 + bob;
    s.paint(BRASS).of(PLATE).ball([-0.004, y, 0.0], [0.056, 0.058, 0.056], 14);
    // Round panes in front and at both sides.
    for (a, r) in [(0.0f32, 0.034f32), (1.25, 0.020), (-1.25, 0.020)] {
        s.within(mul(&moved([-0.004, y + 0.002, 0.0]), &mul(&turned(1, a), &turned(2, -PI / 2.0))), |s| {
            s.paint(COPPER).ring([0.0, 0.050, 0.0], r, 0.0060, 12).paint([0.24, 0.50, 0.47, 1.12]).post([0.0, 0.040, 0.0], 0.0165, r, 12);
        });
    }
}

fn body(s: &mut Shape, level: u8, n: u32, l: &Look, step: f32) {
    let fine = level >= 2;
    let swing = sin(step);
    // The body is highest when a leg stands upright below it.
    let bob = if step == 0.0 { 0.0 } else { 0.007 * cos(step * 2.0) };
    let w = l.wide;
    let up = |y: f32| y + bob;

    for (z, a) in [(0.026f32, swing), (-0.026, -swing)] {
        let z = z * w;
        // The knee bends while the leg comes forward.
        let lift = (cos(step) * z.signum()).max(0.0) * if step == 0.0 { 0.0 } else { 0.030 };
        let foot = [a * 0.070, 0.022 + lift, z];
        let knee = [a * 0.034 + 0.010 + lift * 0.5, 0.115 + lift * 0.5, z];
        if !l.skirt {
            limb(s, [[0.0, up(HIP), z * 0.9], knee, foot], [0.026 * w, 0.020, 0.015], [l.below, if fine { l.below } else { BOOT }]);
        } else {
            s.paint(BOOT).tube([knee[0], 0.10, z], foot, 0.014, 0.014, 5);
        }
        s.paint(BOOT).of(PLAIN).ball([foot[0] + 0.012, foot[1] - 0.006, z], [0.032, 0.015, 0.015], 6);
        s.block([foot[0] - 0.012, foot[1] - 0.021, z], [0.016, 0.014, 0.020]);
    }
    s.within(moved([0.0, bob, 0.0]), |s| {
        s.part([4, n, level.into(), 0, 0], false, |s| trunk(s, fine, l, w));
        tails(s, fine, l, swing, w);
        s.part([5, n, level.into(), 0, 0], false, |s| head(s, fine, l, CHIN));
    });
    for (z, a) in [(1.0f32, -swing), (-1.0, swing)] {
        let shoulder = [0.0, up(SHOULDER - 0.012), z * 0.052 * w];
        let elbow = [a * 0.040 - 0.004, up(0.268), z * 0.072 * w];
        let mut hand = [a * 0.085 + 0.022, up(0.200 + a.abs() * 0.012), z * 0.066 * w];
        if z > 0.0 && fine && l.carries < 3 {
            // This hand holds a stick or a parasol.
            hand = [0.075, up(0.232), 0.074 * w];
        }
        let sleeve = if fine { l.coat } else { LINEN };
        limb(s, [shoulder, elbow, hand], [0.021, 0.0165, 0.013], [sleeve, if fine { l.coat } else { l.skin }]);
        s.paint(sleeve).of(CLOTH).ball(shoulder, [0.024, 0.022, 0.022], 6);
        if fine {
            s.paint(LINEN).tube(mix3(elbow, hand, 0.90), hand, 0.0150, 0.0150, 6);
        } else {
            s.paint(HIDE).tube(mix3(elbow, hand, 0.55), mix3(elbow, hand, 0.95), 0.0165, 0.0175, 6);
        }
        s.paint(l.skin).of(PLAIN).ball(add(hand, [0.004, -0.010, 0.0]), [0.012, 0.016, 0.011], 5);
        if z > 0.0 {
            carry(s, fine, l, hand);
        }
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
fn trunk(s: &mut Shape, fine: bool, l: &Look, w: f32) {
    let flat = |s: &mut Shape, x: f32, y: f32, f: &dyn Fn(&mut Shape)| {
        // Seen from the front a body is wider than from the side.
        s.within(mul(&moved([x, y, 0.0]), &sized([0.74, 1.0, w])), |s| f(s));
    };
    let waist = if l.skirt { 0.041 } else { 0.047 };
    let cloth = if fine { l.coat } else if l.skirt { l.coat } else { LINEN };
    flat(s, 0.0, 0.0, &|s| {
        s.paint(cloth).of(CLOTH).lathe([0.0; 3], &[[HIP - 0.012, 0.050], [HIP + 0.030, waist], [0.285, 0.055], [0.325, 0.060], [SHOULDER, 0.050], [0.368, 0.024], [0.392, 0.019]], 9, true);
    });
    if l.skirt {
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
