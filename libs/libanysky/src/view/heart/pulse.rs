//! What lives in the hover core. It beats like a heart, and everything follows
//! from the time, nothing is remembered.

use super::super::shape::*;
use super::super::sprites::{Face, Sprites};
use super::*;

const WHITE_HOT: Paint = [1.0, 0.94, 0.80, 1.99];

/// Two beats, the second one weaker, then a rest. 0 to 1.
fn beat(t: f32) -> f32 {
    let p = fract(t * 0.75);
    let hit = |at: f32, wide: f32| { let k = (1.0 - ((p - at) / wide).abs()).max(0.0); k * k * (3.0 - 2.0 * k) };
    hit(0.14, 0.13).max(0.62 * hit(0.38, 0.15))
}

/// A way for lightning from a to b that is another one every moment.
fn bolt(s: &mut Shape, a: V3, b: V3, wild: f32, r: f32, seed: u32, steps: usize) {
    let mut from = a;
    for i in 1..=steps {
        let k = i as f32 / steps as f32;
        let off = |n: u32| (unit(hash(seed ^ (i as u32 * 97 + n * 7919))) - 0.5) * wild * if i == steps { 0.0 } else { 1.0 };
        let to = add(mix3(a, b, k), [off(1), off(2), off(3)]);
        s.tube(from, to, r, r * 0.8, 4);
        from = to;
    }
}

/// A place in the galaxy: its arms lie aslant and turn.
fn star(arm: usize, arms: usize, way: f32, h: u32, t: f32) -> V3 {
    let (e, f) = (normalize([1.0, 0.16, 0.0]), normalize([-0.03, 0.16, 1.0]));
    let a = arm as f32 * TAU / arms as f32 + way * 3.4 - t * 0.9;
    let r = 0.06 + 0.37 * way + 0.012 * (unit(hash(h)) - 0.5);
    add([0.0, 0.035 * (unit(hash(h ^ 99)) - 0.5), 0.0], add(scale(e, cos(a) * r), scale(f, sin(a) * r)))
}

pub(in crate::view) fn moving(s: &mut Shape, t: f32) {
    let beat = beat(t);
    let near = !s.far();
    s.within(moved([0.0, MID, 0.0]), |s| {
        s.paint(WHITE_HOT).ball([0.0; 3], [0.085 + 0.03 * beat; 3], 12);
        // Gold that turns around it, in arms.
        let (arms, long) = if near { (5, 11) } else { (4, 5) };
        for arm in 0..arms {
            let mut from = star(arm, arms, 0.0, arm as u32 * 50, t);
            for i in 1..=long {
                let way = i as f32 / long as f32;
                let to = star(arm, arms, way, (arm * 50 + i) as u32, t);
                let r = 0.022 * (1.0 - way) + 0.005;
                s.paint(lit(mix3([1.0, 0.76, 0.30], [0.95, 0.22, 0.04], way), 1.80 - 0.20 * way)).tube(from, to, r * 1.15, r, 5);
                from = to;
            }
        }
        // The rings around it, each about an axis of its own.
        for (n, (r, axis, speed, lean)) in [(0.55f32, 0, 0.55, 0.4), (0.635, 2, -0.42, 1.1), (0.72, 0, 0.31, 2.2)].into_iter().enumerate() {
            s.within(mul(&turned(1, lean + t * 0.13 * speed), &turned(axis, t * speed + lean)), |s| {
                s.paint(GOLD).part([6, n as u32, 0, 0, 0], true, |s| {
                    let w = 0.030 + 0.006 * n as f32;
                    s.lathe([0.0; 3], &[[-w, r - 0.022], [-w, r], [w, r], [w, r - 0.022], [-w, r - 0.022]], 36, false);
                    s.paint([0.20, 0.13, 0.07, 0.3]).of(PLAIN);
                    for k in 0..if s.far() { 0 } else { 36 } {
                        s.within(turned(1, k as f32 * TAU / 36.0), |s| { s.block([r, -w * 0.6, 0.0], [0.006, w * if k % 3 == 0 { 1.2 } else { 0.6 }, 0.010]); });
                    }
                    s.paint(BRASS).ball([r, 0.0, 0.0], [0.035; 3], 8).ball([-r, 0.0, 0.0], [0.035; 3], 8);
                });
            });
        }
        // Lightning along the glass.
        let tick = floor(t * 11.0) as i32 as u32;
        for k in 0..if near { 8u32 } else { 4 } {
            let h = hash(tick ^ (k * 7907 + 11));
            let way = |h: u32| { let (y, a) = (unit(h) * 1.8 - 0.9, unit(hash(h ^ 5)) * TAU); let f = sqrt(1.0 - y * y); [cos(a) * f, y, sin(a) * f] };
            let (a, b) = (way(h), way(hash(h ^ 77)));
            s.paint([0.62, 0.86, 1.0, 1.95]);
            let mut from = scale(a, 0.44);
            for i in 1..=6u32 {
                let off = way(hash(h ^ (i * 131)));
                let to = scale(normalize(add(mix3(a, mix3(a, b, 0.6), i as f32 / 6.0), scale(off, 0.11))), 0.44);
                s.tube(from, to, 0.007, 0.005, 4);
                from = to;
            }
        }
    });
    // The beam from plate to plate.
    s.paint([0.60, 0.85, 1.0, 1.85]);
    let thin = 0.014 + 0.016 * beat;
    s.tube([0.0, 1.20, 0.0], [0.0, MID - 0.10, 0.0], thin * 1.6, thin, 6).tube([0.0, MID + 0.10, 0.0], [0.0, 2.68, 0.0], thin, thin * 1.6, 6);
    // Wheels below the ball on every side.
    for k in 0..4 {
        s.within(mul(&side(k), &mul(&moved([1.06, 1.27, 0.0]), &turned(1, PI / 2.0))), |s| {
            s.paint(BRASS).within(mul(&moved([-0.17, 0.0, 0.0]), &turned(2, t * 0.7)), |s| { s.gear(0.20, 0.045, 12); });
            s.paint(COPPER).within(mul(&moved([0.17, 0.03, 0.0]), &turned(2, -t * 0.7 * 1.2)), |s| { s.gear(0.165, 0.045, 10); });
        });
    }
    // Now and then a spark jumps from the head to a tube.
    let tick = floor(t * 9.0) as i32 as u32;
    for k in 0..2u32 {
        let h = hash(floor(t * 1.3 + k as f32 * 0.5) as i32 as u32 ^ (k * 991 + 3));
        if fract(t * 1.3 + k as f32 * 0.5) < 0.30 {
            s.within(side(h as usize % 4), |s| {
                s.paint([0.66, 0.84, 1.0, 1.95]);
                let to = arc(0.25 + 0.4 * unit(hash(h)));
                bolt(s, [0.07, 4.22, 0.0], [0.56, 3.72, 0.0], 0.14, 0.008, tick ^ h, 4);
                bolt(s, [0.56, 3.72, 0.0], to, 0.20, 0.008, tick ^ h ^ 1, 6);
            });
        }
    }
}

/// Its light in front of it all. `m` is the place of the building, `warm` 0
/// by day and 1 at night.
pub(in crate::view) fn shine(out: &mut Sprites, face: Face, eye: V3, m: &M4, t: f32, warm: f32, simple: bool) {
    let c = point(m, [0.0, MID, 0.0]);
    let to_eye = normalize(sub(eye, c));
    let beat = beat(t);
    let k = 0.80 + 0.20 * beat;
    // The cloud of fire: blue outside, gold, white in the middle.
    out.dot(face, c, 1.25, [0.10, 0.34, 1.0, 0.42 * k]);
    out.dot(face, c, 0.92, [1.0, 0.34, 0.04, 0.55 * k]);
    // Before the white ball, or it would cut through its own light.
    out.dot(face, add(c, scale(to_eye, 0.16)), 0.36 + 0.12 * beat, [1.0, 0.78, 0.44, 0.85 * k]);
    let long = if simple { 6 } else { 16 };
    for i in 0..3 * long {
        let way = ((i % long) as f32 + 0.5) / long as f32;
        let p = point(m, add([0.0, MID, 0.0], star(i / long, 3, way, i as u32 + 500, t)));
        let color = mix3([1.0, 0.50, 0.12], [1.0, 0.20, 0.03], way);
        out.dot(face, p, 0.17 - 0.06 * way, [color[0], color[1], color[2], 0.45 * (1.0 - 0.4 * way)]);
    }
    // The beam, and the plates it comes from.
    let wide = (face.0, [0.0, 1.0, 0.0]);
    for (y, high) in [(1.52, 0.90), (2.38, 0.80)] {
        out.card(wide, point(m, [0.0, y, 0.0]), [0.18, high], super::super::letters::DOT, [0.20, 0.52, 1.0, 0.60 * k]);
    }
    out.dot(face, point(m, [0.0, 1.24, 0.0]), 0.70, [0.18, 0.50, 1.0, 0.35]);
    // Plasma that runs up through the glass.
    for n in 0..4 {
        let color = if n % 2 == 0 { [0.30, 0.66, 1.0] } else { [1.0, 0.50, 0.14] };
        for i in 0..3 {
            let way = fract(t * 0.35 + i as f32 / 3.0 + n as f32 * 0.17);
            let p = point(&mul(m, &side(n)), arc(way));
            let fade = smooth(0.0, 0.1, way) * (1.0 - smooth(0.9, 1.0, way));
            let p = add(p, scale(normalize(sub(eye, p)), 0.12));
            out.dot(face, p, 0.24, [color[0], color[1], color[2], 0.70 * fade]);
        }
    }
    let top = add(point(m, [0.0, 4.25, 0.0]), scale(to_eye, 0.12));
    out.dot(face, top, 0.50 + 0.25 * beat, [0.35, 0.68, 1.0, 0.35 + 0.35 * beat]);
    // The glow around it, and its light on the ground.
    let front = add(c, scale(to_eye, 1.5));
    out.dot(face, front, 2.6, [0.34, 0.58, 1.0, (0.10 + 0.16 * warm) * k]);
    out.dot(face, front, 6.0, [0.22, 0.46, 1.0, (0.02 + 0.13 * warm) * k]);
    let flat = ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
    for (y, size) in [(0.125, 4.6), (0.04, 8.0)] {
        out.dot(flat, [c[0], y, c[2]], size, [0.28, 0.52, 1.0, (0.03 + 0.30 * warm) * k]);
    }
}
