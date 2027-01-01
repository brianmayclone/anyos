//! What people work with, and the lanterns they carry at night.

use super::motion::{Deed, Joints, Pose};
use super::shape::*;
use super::skin::PLAIN;
use crate::math::*;

const SEED: Paint = [0.72, 0.58, 0.26, 0.0];
const SACK: Paint = [0.52, 0.44, 0.31, 0.0];
const TWIGS: Paint = [0.47, 0.36, 0.17, 0.0];
const BEER: Paint = [0.85, 0.50, 0.14, 1.15];

pub fn draw(s: &mut Shape, pose: &Pose, j: &Joints) {
    let [butt, tip] = j.tool;
    let handle = |s: &mut Shape, a: V3, b: V3| { s.paint(WOOD).tube(a, b, 0.0050, 0.0050, 5); };
    match pose.deed {
        Deed::Hoe => {
            handle(s, butt, tip);
            hoe(s, butt, tip);
        }
        Deed::Mow => {
            handle(s, butt, tip);
            for k in [0.06, 0.30] {
                let p = mix3(butt, tip, k);
                s.tube(p, add(p, [0.012, 0.030, 0.0]), 0.0045, 0.0040, 4);
            }
            scythe(s, butt, tip);
        }
        Deed::Sweep => {
            handle(s, butt, mix3(butt, tip, 0.74));
            s.paint(TWIGS).tube(mix3(butt, tip, 0.72), tip, 0.0100, 0.0300, 7);
            s.paint(DARK_WOOD).tube(mix3(butt, tip, 0.76), mix3(butt, tip, 0.79), 0.0135, 0.0145, 7);
        }
        Deed::Rest(long) | Deed::Shoulder(long) => {
            handle(s, butt, tip);
            if long { scythe(s, butt, tip) } else { hoe(s, butt, tip) }
        }
        Deed::Sow => {
            // A sack on the belly, and what flies from the hand.
            s.within(j.trunk, |s| {
                s.paint(SACK).of(super::skin::CLOTH).ball([0.052, 0.214, -0.018], [0.034, 0.042, 0.050], 7);
                s.paint(SEED).of(PLAIN).ball([0.056, 0.242, -0.018], [0.024, 0.012, 0.036], 6);
                s.paint(SACK).tube([0.040, 0.250, -0.050], [0.0, 0.366, 0.030], 0.0060, 0.0060, 4);
            });
            // The hand opens while it swings out.
            let k = fract((pose.time * 2.6 - 0.2) / TAU);
            if k < 0.45 && !s.far() {
                let f = k / 0.45;
                for i in 0..7 {
                    let a = i as f32 / 7.0;
                    let p = [0.11 + 0.16 * f + 0.05 * sin(i as f32 * 2.4), (0.25 + 0.04 * f - 0.29 * f * f) * (1.0 - 0.12 * a), 0.16 * (a - 0.25) + 0.12 * f];
                    s.paint(SEED).of(PLAIN).ball(p, [0.0045; 3], 4);
                }
            }
        }
        Deed::Drink => {
            let at = add(j.hands[0], [0.012, -0.018, -0.002]);
            s.paint(BRASS).post(at, 0.036, 0.0135, 7).paint(BEER).of(PLAIN).post(add(at, [0.0, 0.034, 0.0]), 0.004, 0.0120, 7);
        }
        Deed::Tinker => {
            let at = mix3(j.hands[0], j.hands[1], 0.5);
            s.within(mul(&moved(add(at, [0.014, 0.006, 0.0])), &turned(2, pose.time * 0.8)), |s| { s.paint(BRASS).gear(0.024, 0.008, 8); });
            s.paint(STEEL).tube(j.hands[0], add(at, [0.020, 0.008, 0.008]), 0.0035, 0.0025, 4);
        }
        _ => {}
    }
    if pose.lantern {
        lantern(s, j.hands[1]);
    }
}

/// The blade stands across the handle and looks back to the feet.
fn hoe(s: &mut Shape, butt: V3, tip: V3) {
    let d = normalize(sub(tip, butt));
    s.paint(STEEL).tube(tip, add(tip, scale([d[1], -d[0], d[2]], 0.040)), 0.0070, 0.0200, 4);
}

/// A long blade, bent and pointed, that lies flat above the ground.
fn scythe(s: &mut Shape, butt: V3, tip: V3) {
    let d = normalize([tip[0] - butt[0], 0.0, tip[2] - butt[2]]);
    let left = [d[2], 0.0, -d[0]];
    let at = |a: f32, b: f32| add(add(tip, scale(left, a)), scale(d, b));
    s.paint(STEEL).tube(at(0.0, 0.0), at(0.10, 0.012), 0.0085, 0.0070, 4).tube(at(0.10, 0.012), at(0.20, -0.022), 0.0070, 0.0015, 4);
}

/// Hangs upright from a hand.
fn lantern(s: &mut Shape, hand: V3) {
    let [x, y, z] = add(hand, [0.016, -0.014, 0.0]);
    s.paint(IRON).tube([x - 0.012, y - 0.022, z], [x, y, z], 0.0022, 0.0022, 4).tube([x, y, z], [x + 0.012, y - 0.022, z], 0.0022, 0.0022, 4);
    s.paint(BRASS).tube([x, y - 0.032, z], [x, y - 0.016, z], 0.0200, 0.0060, 7).post([x, y - 0.074, z], 0.009, 0.0190, 7);
    s.paint([1.0, 0.74, 0.34, 1.95]).tube([x, y - 0.066, z], [x, y - 0.031, z], 0.0135, 0.0155, 7);
    if !s.far() {
        for (a, b) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let p = [x + a * 0.0165, y - 0.068, z + b * 0.0165];
            s.paint(IRON).tube(p, [p[0], y - 0.030, p[2]], 0.0018, 0.0018, 3);
        }
    }
}

pub fn stick(s: &mut Shape, [x, y, z]: V3) {
    s.paint(DARK_WOOD).tube([x + 0.012, 0.004, z], [x, y + 0.010, z], 0.0045, 0.0055, 5);
    s.tube([x + 0.012, y + 0.016, z], [x - 0.018, y + 0.012, z], 0.0060, 0.0055, 5);
}
