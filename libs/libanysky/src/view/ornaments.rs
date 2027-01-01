//! Brass street furniture. Only the hands of the clock have to be drawn anew.

use super::shape::*;
use super::tanks::WATER;
use crate::math::*;

pub fn lamp(s: &mut Shape) {
    s.paint(IRON).lathe([0.0; 3], &[[0.10, 0.24], [0.21, 0.24], [0.29, 0.14], [0.51, 0.12], [0.58, 0.065], [1.28, 0.055]], 10, false);
    s.paint(BRASS).post([0.0, 0.19, 0.0], 0.045, 0.25, 10).post([0.0, 0.51, 0.0], 0.06, 0.14, 10);
    // Two gas lines branch off the riser to the smaller lights.
    for side in [-1.0, 1.0] {
        let x = side * 0.325;
        s.paint(BRASS).tube([0.0, 0.66, 0.0], [x, 0.91, 0.0], 0.045, 0.032, 6).post([x, 0.90, 0.0], 0.09, 0.035, 6);
        if !s.far() {
            s.paint(COPPER).tube([0.0, 0.96, 0.0], [x, 0.91, 0.0], 0.018, 0.018, 5);
        }
        s.within(mul(&moved([x, 0.98, 0.0]), &sized([0.65; 3])), lantern);
    }
    s.within(moved([0.0, 1.20, 0.0]), lantern);
    if !s.far() {
        s.paint(BRASS).rivets([0.0, 0.23, 0.0], 0.21, 0.028, 8);
        super::buildings::gauge(s, 0, [0.0, 0.39, 0.115], 0.088);
    }
}

fn lantern(s: &mut Shape) {
    s.paint(BRASS).tube([0.0; 3], [0.0, 0.11, 0.0], 0.065, 0.16, 8);
    s.paint(LAMP).tube([0.0, 0.11, 0.0], [0.0, 0.46, 0.0], 0.135, 0.185, 8);
    s.paint(VERDIGRIS).tube([0.0, 0.46, 0.0], [0.0, 0.61, 0.0], 0.25, 0.05, 8);
    s.paint(BRASS).post([0.0, 0.43, 0.0], 0.04, 0.245, 8).ball([0.0, 0.62, 0.0], [0.05, 0.075, 0.05], 6);
    if !s.far() {
        for i in 0..4 {
            s.within(turned(1, i as f32 * PI / 2.0), |s| {
                s.paint(IRON).tube([0.0, 0.10, 0.136], [0.0, 0.44, 0.185], 0.014, 0.018, 4);
            });
        }
    }
}

pub fn fountain(s: &mut Shape) {
    // A cast basin with a rolled lip and a little steam boiler in the centre.
    s.paint(VERDIGRIS).lathe([0.0; 3], &[[0.10, 0.89], [0.18, 0.89], [0.22, 0.80], [0.36, 0.93], [0.36, 0.78], [0.23, 0.70], [0.23, 0.0]], 20, false);
    s.paint(BRASS).ring([0.0, 0.36, 0.0], 0.885, 0.058, 20);
    s.paint(WATER).post([0.0, 0.25, 0.0], 0.07, 0.78, 20);
    s.paint(COPPER).lathe([0.0; 3], &[[0.28, 0.30], [0.42, 0.19], [0.82, 0.15], [0.96, 0.31], [1.19, 0.29], [1.31, 0.10], [1.48, 0.10]], 14, false);
    s.paint(BRASS).post([0.0, 0.94, 0.0], 0.055, 0.33, 14).post([0.0, 1.16, 0.0], 0.05, 0.31, 14);
    s.paint(IRON).post([0.0, 1.45, 0.0], 0.06, 0.145, 10);
    s.paint(COAL).post([0.0, 1.51, 0.0], 0.01, 0.085, 10);
    if !s.far() {
        s.paint(BRASS).rivets([0.0, 0.36, 0.0], 0.83, 0.045, 16);
        s.paint(IRON).within(turned(0, PI / 2.0), |s| { s.gear(0.44, 0.075, 14); });
    }
    for i in 0..4 {
        s.within(turned(1, i as f32 * PI / 2.0), |s| {
            s.paint(BRASS).tube([0.0, 1.05, 0.25], [0.0, 1.05, 0.42], 0.06, 0.085, 8);
            s.paint(WATER);
            let steps = if s.far() { 3 } else { 6 };
            let arc = |j: usize| {
                let a = j as f32 / steps as f32;
                [0.0, 1.05 + a * (0.22 - 0.96 * a), 0.42 + a * 0.25]
            };
            for j in 0..steps {
                s.tube(arc(j), arc(j + 1), 0.032, 0.032, 4);
            }
            if !s.far() {
                s.paint([0.54, 0.87, 0.91, 1.08]).ring([0.0, 0.33, 0.67], 0.08, 0.009, 10);
            }
        });
    }
}

const DIAL_HEIGHT: f32 = 1.56;

pub fn clock(s: &mut Shape) {
    s.paint(IRON).taper([0.0, 0.10, 0.0], [0.75, 0.26, 0.75], 0.72);
    s.paint(VERDIGRIS).taper([0.0, 0.36, 0.0], [0.43, 0.83, 0.43], 0.72);
    s.paint(BRASS).block([0.0, 0.33, 0.0], [0.62, 0.07, 0.62]).taper([0.0, 1.08, 0.0], [0.48, 0.13, 0.48], 1.55);
    s.paint(IRON).block([0.0, 1.21, 0.0], [0.67, 0.70, 0.67]);
    s.paint(BRASS).block([0.0, 1.90, 0.0], [0.78, 0.07, 0.78]);
    s.paint(VERDIGRIS).taper([0.0, 1.97, 0.0], [0.80, 0.27, 0.80], 0.26);
    s.paint(BRASS).post([0.0, 2.24, 0.0], 0.12, 0.06, 8).ball([0.0, 2.36, 0.0], [0.093; 3], 8);
    for side in 0..4 {
        s.within(turned(1, side as f32 * PI / 2.0), |s| {
            s.paint(COPPER).post([0.20, 0.40, 0.20], 0.73, 0.046, 6);
            s.paint(BRASS).tube([0.0, DIAL_HEIGHT, 0.33], [0.0, DIAL_HEIGHT, 0.39], 0.33, 0.33, 16);
            s.paint([1.0, 0.84, 0.52, 2.55]).tube([0.0, DIAL_HEIGHT, 0.39], [0.0, DIAL_HEIGHT, 0.40], 0.28, 0.28, 16);
            if s.far() {
                return;
            }
            s.within(moved([0.0, DIAL_HEIGHT, 0.405]), |s| {
                for i in 0..12 {
                    let h = if i % 3 == 0 { 0.068 } else { 0.038 };
                    s.within(turned(2, i as f32 * TAU / 12.0), |s| {
                        s.paint(COAL).block([0.0, 0.26 - h, 0.0], [0.024, h, 0.012]);
                    });
                }
                s.paint(BRASS).tube([0.0; 3], [0.0, 0.0, 0.04], 0.036, 0.026, 6);
            });
            s.within(moved([0.0, 0.79, 0.22]), |s| { s.paint(BRASS).gear(0.14, 0.05, 10); });
        });
    }
}

/// The island wakes up at six. One turn of the hour hand takes half a day.
pub fn hands(s: &mut Shape, seconds: f32) {
    let hour = seconds * 2000.0 / crate::rules::weather::DAY as f32 + 0.5;
    for side in 0..4 {
        s.within(mul(&turned(1, side as f32 * PI / 2.0), &moved([0.0, DIAL_HEIGHT, 0.42])), |s| {
            for (turn, width, length) in [(hour, 0.043, 0.16), (hour * 12.0, 0.028, 0.235)] {
                s.within(turned(2, -TAU * turn), |s| {
                    s.paint(COAL);
                    if s.far() {
                        let r = width * 0.5;
                        s.quad([[-r, -0.036, 0.0], [r, -0.036, 0.0], [r, length, 0.0], [-r, length, 0.0]]);
                    } else {
                        s.block([0.0, -0.036, 0.0], [width, length + 0.036, 0.018]);
                    }
                });
            }
        });
    }
}
