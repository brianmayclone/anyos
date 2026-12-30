//! Monuments cast in bronze and brass, facing the front of the plinth.

use super::shape::*;
use crate::math::*;

const BRONZE: Paint = [0.49, 0.31, 0.17, 0.86];
const PATINA: Paint = [0.19, 0.36, 0.31, 0.52];
const ENAMEL: Paint = [0.10, 0.19, 0.20, 0.68];

/// Two steps of stone, a brass dedication plate and a ring of bolts.
fn pedestal(s: &mut Shape) {
    s.paint(STONE).lathe([0.0; 3], &[[0.11, 0.93], [0.20, 0.93], [0.28, 0.75], [0.48, 0.71]], 12, false);
    s.paint(BRONZE).post([0.0, 0.46, 0.0], 0.09, 0.79, 12);
    s.paint(BRASS).block([0.0, 0.26, 0.725], [0.42, 0.18, 0.038]);
    if !s.far() {
        s.rivets([0.0, 0.55, 0.0], 0.72, 0.044, 12);
        for y in [0.31, 0.37] {
            s.paint(BRONZE).block([0.0, y, 0.749], [0.28, 0.012, 0.012]);
        }
    }
}

/// The captain holds a model of the first airship up against the sky.
pub fn aviator(s: &mut Shape) {
    pedestal(s);
    s.within(moved([-0.24, 0.55, 0.0]), |s| {
        // One boot ahead of the other, the coat flaring over the knees.
        for side in [-1.0, 1.0] {
            let x = side * 0.15;
            let z = side * 0.16;
            s.paint(BRONZE).block([x, 0.0, z + 0.055], [0.21, 0.115, 0.36]);
            s.tube([x, 0.08, z], [x, 0.50, z], 0.078, 0.115, 7);
            s.paint(BRASS).post([x, 0.42, z], 0.056, 0.128, 7);
            s.paint(BRONZE).tube([x, 0.48, z], [side * 0.11, 0.88, 0.0], 0.113, 0.14, 7);
        }
        s.within(sized([1.0, 1.0, 0.76]), |s| {
            s.paint(PATINA).lathe([0.0; 3], &[[0.55, 0.0], [0.55, 0.335], [0.97, 0.21], [1.31, 0.30], [1.39, 0.13]], 10, false);
            s.paint(BRONZE).post([0.0, 0.91, 0.0], 0.085, 0.246, 10);
            s.paint(BRASS).post([0.0, 0.55, 0.0], 0.036, 0.34, 10);
        });
        if !s.far() {
            for side in [-1.0, 1.0] {
                s.paint(BRASS).tube([side * 0.18, 1.34, 0.15], [0.0, 1.04, 0.19], 0.04, 0.008, 5);
                for i in 0..3 {
                    s.ball([side * 0.064, 1.045 + i as f32 * 0.085, 0.175 + i as f32 * 0.014], [0.018; 3], 4);
                }
            }
            s.paint(BRASS).block([0.0, 0.90, 0.19], [0.13, 0.10, 0.04]);
        }
        // One hand on the hip, the other cupped below the gondola.
        let hip = [-0.245, 0.94, 0.135];
        let palm = [0.75, 1.925, 0.08];
        for (side, elbow, hand) in [(-1.0, [-0.46, 1.03, -0.04], hip), (1.0, [0.53, 1.52, 0.02], palm)] {
            let shoulder = [side * 0.235, 1.29, 0.0];
            s.paint(PATINA).ball(shoulder, [0.128; 3], 6).tube(shoulder, elbow, 0.125, 0.095, 7);
            s.ball(elbow, [0.10; 3], 6).tube(elbow, hand, 0.10, 0.068, 7);
            s.paint(BRASS).tube(mix3(elbow, hand, 0.75), mix3(elbow, hand, 0.91), 0.092, 0.089, 7);
        }
        s.paint(BRONZE).ball(hip, [0.085, 0.10, 0.08], 6).ball(palm, [0.146, 0.066, 0.085], 7);
        s.paint(BRASS).post([0.0, 1.36, 0.0], 0.13, 0.185, 10);
        // A scarf caught by the wind.
        s.paint(PATINA).tube([0.0, 1.43, -0.10], [-0.32, 1.55, -0.29], 0.082, 0.075, 5);
        s.tube([-0.32, 1.55, -0.29], [-0.63, 1.43, -0.42], 0.075, 0.039, 5);
        s.within(mul(&moved([0.0, 1.615, 0.035]), &mul(&turned(1, 0.53), &turned(0, -0.25))), flying_cap);
    });
    s.within(mul(&moved([0.51, 2.79, 0.08]), &turned(1, 0.53)), zeppelin);
}

fn flying_cap(s: &mut Shape) {
    s.paint(BRASS).ball([0.0; 3], [0.172, 0.213, 0.19], 9);
    s.paint(BRONZE).dome([0.0, 0.035, -0.016], [0.205, 0.22, 0.218], 10);
    s.paint(ENAMEL).post([0.0, 0.015, -0.016], 0.062, 0.211, 10);
    s.paint(BRONZE).taper([0.0, -0.081, 0.19], [0.071, 0.094, 0.076], 0.35);
    for side in [-1.0, 1.0] {
        let x = side * 0.089;
        s.paint(BRONZE).tube([x, 0.037, 0.122], [x, 0.037, 0.232], 0.09, 0.085, 10);
        s.paint(ENAMEL).tube([x, 0.037, 0.23], [x, 0.037, 0.246], 0.065, 0.064, 10);
        s.paint(BRONZE).tube([side * 0.135, 0.0, 0.0], [side * 0.217, 0.0, 0.0], 0.104, 0.095, 8);
        if !s.far() {
            s.paint(BRASS).tube([side * 0.215, 0.0, 0.0], [side * 0.24, 0.0, 0.0], 0.066, 0.066, 7);
            s.paint([0.36, 0.70, 0.65, 0.87]).ball([x - 0.018, 0.063, 0.245], [0.019, 0.012, 0.008], 5);
        }
    }
}

/// A little cigar with a gondola, fins and hoops across the envelope.
fn zeppelin(s: &mut Shape) {
    s.paint(BRASS).ball([0.0; 3], [0.445, 0.173, 0.173], 12);
    s.paint(BRONZE).taper([0.0, -0.275, 0.0], [0.21, 0.126, 0.13], 1.30);
    s.paint(PATINA).taper([-0.346, 0.06, 0.0], [0.17, 0.20, 0.042], 0.49);
    s.block([-0.345, -0.018, 0.0], [0.133, 0.038, 0.50]);
    if !s.far() {
        s.within(turned(2, PI / 2.0), |s| {
            for x in [-0.28, -0.10, 0.10, 0.28] {
                let r = 0.173 * sqrt(1.0 - x * x / (0.445 * 0.445));
                s.paint(BRONZE).ring([0.0, x, 0.0], r, 0.011, 10);
            }
        });
        for x in [-0.08, 0.0, 0.08] {
            s.paint(ENAMEL).block([x, -0.236, 0.0], [0.046, 0.044, 0.16]);
        }
    }
}

/// A watchman in a boiler suit, with two chimneys behind his shoulders.
pub fn automaton(s: &mut Shape) {
    pedestal(s);
    for side in [-1.0, 1.0] {
        let x = side * 0.284;
        s.paint(IRON).taper([x, 0.55, 0.07], [0.475, 0.17, 0.62], 0.80);
        s.paint(BRASS).post([x, 0.71, 0.0], 0.39, 0.17, 9);
        s.paint(BRONZE).post([x, 1.10, 0.0], 0.32, 0.107, 8);
        s.paint(IRON).ball([x, 1.12, 0.0], [0.16; 3], 7);
        s.paint(COPPER).tube([x, 1.12, 0.10], [x, 1.12, 0.19], 0.11, 0.09, 7);

        // Exhausts with flared mouths, each fed by its own copper line.
        let stack = [side * 0.36, 1.56, -0.32];
        s.paint(BRONZE).lathe(stack, &[[0.0, 0.12], [0.94, 0.085], [1.04, 0.135], [1.12, 0.135], [1.12, 0.08], [1.04, 0.08]], 8, false);
        s.paint(COAL).post([stack[0], 2.56, stack[2]], 0.05, 0.081, 8);
        s.paint(BRASS).post([stack[0], 2.57, stack[2]], 0.04, 0.145, 8);

        let shoulder = [side * 0.57, 2.03, 0.0];
        let elbow = [side * 0.74, 1.63, 0.045];
        let wrist = [side * 0.72, 1.32, 0.26];
        s.paint(IRON).tube(shoulder, elbow, 0.145, 0.13, 8).ball(elbow, [0.17; 3], 7);
        s.paint(BRASS).ball(shoulder, [0.245, 0.226, 0.245], 9);
        s.paint(BRONZE).tube(elbow, wrist, 0.175, 0.215, 8);
        s.paint(BRASS).tube(mix3(elbow, wrist, 0.79), wrist, 0.23, 0.23, 8);
        s.paint(IRON).block([wrist[0], 1.08, 0.30], [0.30, 0.245, 0.28]);
        if !s.far() {
            s.paint(BRONZE).rivets(shoulder, 0.243, 0.045, 10);
            s.paint(COPPER).tube([x, 0.70, 0.18], [x, 1.05, 0.16], 0.032, 0.032, 5);
            for i in [-1.0, 0.0, 1.0] {
                s.paint(BRASS).block([wrist[0] + i * 0.10, 1.06, 0.432], [0.083, 0.18, 0.09]);
            }
        }
    }
    // A furnace door with a cog for a latch.
    s.paint(IRON).post([0.0, 1.30, 0.0], 0.21, 0.395, 12);
    s.paint(BRASS).lathe([0.0; 3], &[[1.42, 0.38], [1.49, 0.44], [2.04, 0.49], [2.20, 0.31], [2.20, 0.0]], 14, false);
    s.paint(BRONZE).post([0.0, 1.43, 0.0], 0.074, 0.46, 14).post([0.0, 2.01, 0.0], 0.065, 0.50, 14);
    s.paint(ENAMEL).tube([0.0, 1.76, 0.33], [0.0, 1.76, 0.49], 0.29, 0.29, 14);
    s.within(moved([0.0, 1.76, 0.51]), |s| {
        s.paint(BRASS).gear(0.26, 0.054, 12);
        s.paint(FIRE).tube([0.0, 0.0, 0.036], [0.0, 0.0, 0.07], 0.074, 0.063, 8);
    });
    if !s.far() {
        s.paint(IRON).rivets([0.0, 1.53, 0.0], 0.446, 0.046, 16).rivets([0.0, 1.99, 0.0], 0.48, 0.046, 16);
    }
    // The slotted grille and two amber eyes under a heavy brow.
    s.paint(BRONZE).post([0.0, 2.20, 0.0], 0.32, 0.28, 12);
    s.paint(BRASS).dome([0.0, 2.52, 0.0], [0.315, 0.23, 0.315], 12);
    s.paint(IRON).post([0.0, 2.49, 0.0], 0.048, 0.349, 12);
    for x in [-0.125, 0.125] {
        s.paint(ENAMEL).tube([x, 2.405, 0.17], [x, 2.405, 0.31], 0.113, 0.106, 10);
        s.paint(LAMP).tube([x, 2.405, 0.31], [x, 2.405, 0.335], 0.078, 0.075, 10);
    }
    if !s.far() {
        for i in -2..=2 {
            s.paint(COAL).block([i as f32 * 0.047, 2.235, 0.266], [0.023, 0.082, 0.033]);
        }
        s.paint(BRONZE).rivets([0.0, 2.54, 0.0], 0.326, 0.036, 12);
    }
}
