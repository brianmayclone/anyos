//! The open press yard and the newspaper behind the brass frame in the street.

use super::*;

const PAPER: Paint = [0.90, 0.80, 0.57, 0.08];
const INK: Paint = [0.12, 0.13, 0.16, 0.0];
const RED: Paint = [0.65, 0.16, 0.10, 0.35];

/// A front page, also used as the print shop's sign.
fn page(s: &mut Shape, at: V3, width: f32) {
    s.within(mul(&moved(at), &sized([width; 3])), |s| {
        s.paint(PAPER).block([0.0; 3], [1.0, 0.94, 0.03]);
        s.paint(INK).block([0.0, 0.73, 0.021], [0.86, 0.10, 0.02]);
        s.paint(RED).block([-0.22, 0.34, 0.021], [0.40, 0.31, 0.02]);
        if s.fine {
            for i in 0..7 {
                let y = 0.12 + i as f32 * 0.08;
                s.paint(INK).block([0.22, y, 0.021], [0.40, 0.027, 0.02]);
                if i < 3 {
                    s.block([-0.22, y, 0.021], [0.40, 0.027, 0.02]);
                }
            }
        }
    });
}

pub(super) fn reading_box(s: &mut Shape) {
    // The morning edition faces both sides of the street.
    s.paint(VERDIGRIS).taper([0.0, 0.11, 0.0], [0.69, 0.34, 0.46], 0.83);
    s.paint(BRASS).block([0.0, 0.44, 0.0], [0.84, 0.055, 0.44]);
    s.paint(DARK_WOOD).block([0.0, 0.49, 0.0], [0.76, 0.71, 0.22]);
    for x in [-0.36, 0.36] {
        s.paint(BRASS).post([x, 0.46, 0.0], 0.75, 0.054, 6);
    }
    for angle in [0.0, PI] {
        s.within(turned(1, angle), |s| {
            s.paint(DARK_WOOD).block([0.0, 0.52, 0.117], [0.65, 0.62, 0.03]);
            s.paint(BRASS).block([0.0, 0.25, 0.20], [0.46, 0.085, 0.05]);
            s.paint(COAL).block([0.0, 0.27, 0.23], [0.38, 0.04, 0.01]);
            s.paint(LAMP).block([0.0, 1.14, 0.15], [0.42, 0.04, 0.05]);
        });
    }
    s.paint(COPPER_ROOF).gable([0.0, 1.21, 0.0], [0.94, 0.22, 0.66]);
    s.paint(BRASS).tube([-0.47, 1.43, 0.0], [0.47, 1.43, 0.0], 0.025, 0.025, 6);
}

/// A raised red pennant is visible even when the frame is edge on.
pub(crate) fn delivered(s: &mut Shape) {
    s.paint(BRASS).block([0.0, 1.42, 0.0], [0.045, 0.43, 0.045]);
    s.paint(RED).block([0.15, 1.61, 0.0], [0.30, 0.22, 0.05]);
    for angle in [0.0, PI] {
        s.within(turned(1, angle), |s| page(s, [0.0, 0.56, 0.15], 0.60));
    }
}

pub(super) fn printworks(s: &mut Shape) {
    // The composing room has a skylight over each row of cases.
    hall(s, [0.0, 0.11, -0.46], [2.70, 1.15, 0.82], SOOT_BRICK, IRON);
    saw_roof(s, [0.0, 1.26, -0.46], [2.84, 0.38, 1.00], 3);
    windows(s, 2, [0.0, 0.42, -0.87], 5, 0.49, [0.30, 0.49]);
    windows(s, 1, [1.35, 0.44, -0.46], 2, 0.34, [0.21, 0.42]);
    door(s, 0, [1.08, 0.12, -0.05]);
    stack(s, [-1.13, 1.18, -0.56], 0.76, 0.11, BRICK);
    s.paint(BRASS).block([0.95, 0.90, 0.01], [0.70, 0.75, 0.08]);
    page(s, [0.95, 0.97, 0.06], 0.59);

    // Pressure vessel, feed pipe and open iron frame.
    kettle(s, [-1.10, 0.12, 0.31], 0.24, 0.97, COPPER);
    gauge(s, 0, [-1.10, 0.72, 0.54], 0.11);
    s.paint(BRASS).tube([-1.10, 1.10, 0.31], [-1.10, 1.36, 0.31], 0.045, 0.045, 7)
        .tube([-1.10, 1.36, 0.31], [-0.06, 1.36, 0.31], 0.045, 0.045, 7);
    s.paint(IRON).block([-0.06, 0.12, 0.35], [1.45, 0.28, 0.66])
        .block([-0.06, 1.16, 0.35], [1.28, 0.13, 0.55]);
    s.paint(BRASS).block([-0.06, 0.4, 0.35], [1.48, 0.055, 0.70]);
    for x in [-0.63, 0.51] {
        s.paint(VERDIGRIS).block([x, 0.45, 0.35], [0.12, 0.71, 0.45]);
        s.paint(BRASS).post([x, 0.45, 0.62], 0.71, 0.031, 7);
    }
    // The proof sheet, ink rollers and bundles waiting on the dispatch table.
    s.paint(PAPER).block([-0.06, 0.455, 0.35], [0.85, 0.025, 0.59]);
    for z in [0.22, 0.47] {
        s.paint(INK).tube([-0.53, 1.11, z], [0.41, 1.11, z], 0.068, 0.068, 8);
    }
    s.paint(DARK_WOOD).block([1.0, 0.12, 0.60], [0.58, 0.29, 0.60]);
    s.paint(PAPER).block([1.0, 0.41, 0.60], [0.50, 0.23, 0.44]);
    s.paint(LEATHER).block([1.0, 0.41, 0.60], [0.04, 0.24, 0.45]).block([1.0, 0.41, 0.60], [0.51, 0.24, 0.04]);
}

pub(super) fn moving(s: &mut Shape, t: f32) {
    // The eccentric pin, connecting rod and type bed share a single stroke.
    let angle = t * 4.0;
    let pin = [-0.63 + 0.16 * cos(angle), 0.83 + 0.16 * sin(angle), 0.86];
    let y = pin[1] - sqrt(0.34 * 0.34 - (pin[0] + 0.63) * (pin[0] + 0.63));
    s.within(mul(&moved([-0.63, 0.83, 0.77]), &turned(2, angle)), |s| {
        s.paint(BRASS).wheel(0.39, 0.067, 6);
    });
    s.paint(STEEL).tube(pin, [-0.63, y, 0.86], 0.025, 0.025, 5);
    s.paint(COPPER).block([-0.06, y + 0.16, 0.35], [0.94, 0.10, 0.54]);
    s.paint(BRASS).tube([-0.06, y + 0.26, 0.35], [-0.06, 1.34, 0.35], 0.067, 0.067, 7);
    if s.fine {
        s.paint(IRON).tube([-0.63, y, 0.86], [-0.45, y + 0.19, 0.56], 0.03, 0.03, 6);
        for i in 0..7 {
            s.paint(INK).block([-0.42 + i as f32 * 0.12, y + 0.15, 0.35], [0.08, 0.02, 0.49]);
        }
    }
}
