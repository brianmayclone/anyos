//! The two gear trains of the plate reader. Dimensions are in plate pixels.
//! Positive turns pull the grip down on the right side of the machine.

use super::shape::*;
use crate::math::*;

const GILT: Paint = [0.89, 0.65, 0.31, 0.97];
const BRONZE: Paint = [0.55, 0.32, 0.15, 0.87];
const GUNMETAL: Paint = [0.20, 0.18, 0.17, 0.83];
const BAKELITE: Paint = [0.105, 0.067, 0.041, 0.14];
const PORCELAIN: Paint = [0.91, 0.78, 0.53, 0.06];
const RED: Paint = [0.58, 0.065, 0.03, 0.28];

const DIAL: V3 = [0.0, 138.0, 2.1];
const LEFT_SPRING: f32 = 64.0;
const RIGHT_SPRING: f32 = -171.0;

// Stationary castings share the chassis buffer for the lifetime of the reader.
pub(super) fn fittings(s: &mut Shape) {
    s.within(moved([-346.0, 0.0, 0.0]), |s| {
        bearings(s, -1.0);
        gauge(s);
        spring_seat(s, LEFT_SPRING - 4.0);
        lamp(s, -1.0, -171.0, 50.0, [0.19, 0.80, 0.97, 1.85]);
    });
    s.within(moved([346.0, 0.0, 0.0]), |s| {
        bearings(s, 1.0);
        lamp(s, -13.0, 59.0, 62.0, [0.25, 0.84, 1.0, 1.86]);
        lamp(s, 15.0, 59.0, 48.0, [1.0, 0.51, 0.12, 1.88]);
        relief(s);
        spring_seat(s, RIGHT_SPRING - 4.0);
    });
}

pub(super) fn drive(s: &mut Shape, turn: f32) {
    let angle = -turn * TAU;
    let pressure = sin(PI * turn).abs();
    s.within(moved([-346.0, 0.0, 0.0]), |s| {
        train(s, -1.0, angle);
        s.within(mul(&moved(DIAL), &turned(2, 0.8 - 2.2 * pressure)), |s| {
            s.paint(BAKELITE).taper([0.0, -6.0, 19.0], [3.6, 24.0, 1.5], 0.18);
        });
        spring(s, LEFT_SPRING, 41.0 - 7.0 * pressure);
    });
    s.within(moved([346.0, 0.0, 0.0]), |s| {
        train(s, 1.0, angle);
        crank(s, angle - 0.46);
        let lift = 5.0 * pressure;
        s.paint(GUNMETAL).post([0.0, 159.0, 13.1], 8.0 + lift, 5.0, 10);
        s.paint(BRASS).post([0.0, 165.0 + lift, 13.1], 3.0, 13.0, 12);
        s.paint(BRONZE).post([0.0, 168.0 + lift, 13.1], 6.0, 6.0, 6);
        spring(s, RIGHT_SPRING, 51.0 - 10.0 * pressure);
    });
}

const MAIN: V3 = [0.0, 0.0, 12.0];
const LOWER: V3 = [0.0, -78.0, 12.0];
const WHEEL: usize = 24;
const PINION: usize = 12;

fn bearings(s: &mut Shape, side: f32) {
    let mut bearing = |[x, y, z]: V3, teeth: usize| {
        let radius = 1.2 * teeth as f32;
        s.paint(GUNMETAL).tube([x, y, z - 11.95], [x, y, z - 4.0], radius * 0.80, radius * 0.76, 12);
    };
    bearing(MAIN, WHEEL);
    bearing(LOWER, WHEEL);
    bearing([14.0 * side, -39.0, 12.0], PINION);
    if side < 0.0 {
        bearing([14.0 * side, 39.0, 12.0], PINION);
    }
}

/// The 24-tooth wheels share a 12-tooth pinion. Align the tooth of one
/// wheel with a gap on its neighbour along the line through their centres.
fn train(s: &mut Shape, side: f32, angle: f32) {
    let offset = 14.0 * side;
    let bearing = atan2(-39.0, offset);
    // Two full pinion turns per plate return both teeth and spokes to rest.
    let pinion = |axis: f32| axis + PI - (1.5 * PI - (axis - angle) * 24.0) / 12.0;
    let lower = angle - 2.0 * bearing * (24.0 + 12.0) / 24.0;
    wheel(s, MAIN, angle, WHEEL, BRASS);
    wheel(s, [offset, -39.0, 12.0], pinion(bearing), PINION, COPPER);
    wheel(s, LOWER, lower, WHEEL, BRONZE);
    if side < 0.0 {
        wheel(s, [offset, 39.0, 12.0], pinion(-bearing), PINION, COPPER);
    }
}

fn wheel(s: &mut Shape, at: V3, angle: f32, teeth: usize, material: Paint) {
    let radius = 1.2 * teeth as f32;
    s.within(mul(&moved(at), &turned(2, angle)), |s| {
        s.paint(material).gear(radius, 7.0, teeth);
        // Raised inner lip and a turned axle with a slotted retaining screw.
        let r = radius * 0.68;
        s.within(turned(0, PI * 0.5), |s| {
            s.paint(GILT).lathe([0.0; 3], &[[3.5, r + 1.5], [4.3, r + 0.8], [4.3, r], [3.5, r - 0.7]], teeth, false);
        });
        s.paint(BRONZE).tube([0.0, 0.0, 3.0], [0.0, 0.0, 6.5], 7.0, 5.8, 10);
        s.paint(GILT).tube([0.0, 0.0, 6.5], [0.0, 0.0, 8.0], 5.2, 4.4, 6);
        s.paint(GUNMETAL).block([0.0, -0.65, 8.0], [6.0, 1.3, 0.4]);
    });
}

/// The grip turns freely on the pin through the end of the crank.
fn crank(s: &mut Shape, angle: f32) {
    s.within(turned(2, angle), |s| {
        s.paint(BRONZE).block([11.0, -5.0, 22.0], [22.0, 10.0, 5.0]);
        s.paint(GILT).block([11.0, -3.0, 25.0], [22.0, 6.0, 2.0]);
        s.paint(GUNMETAL).tube([0.0, 0.0, 19.0], [0.0, 0.0, 26.0], 10.0, 8.0, 12);
        s.paint(GILT).tube([0.0, 0.0, 26.0], [0.0, 0.0, 28.0], 6.0, 5.4, 6);
        s.within(mul(&moved([21.0, 0.0, 19.0]), &turned(0, PI * 0.5)), |s| {
            s.paint(BRASS).post([0.0; 3], 9.0, 6.5, 10);
            s.paint([0.43, 0.16, 0.069, 0.04]).lathe([0.0; 3],
                &[[9.0, 5.0], [11.0, 7.5], [13.0, 8.7], [17.5, 8.8], [20.0, 7.4], [21.0, 5.6]], 12, true);
            s.paint(GILT).post([0.0, 21.0, 0.0], 1.5, 5.7, 10);
            s.paint(BRONZE).post([0.0, 22.5, 0.0], 0.5, 2.6, 6);
        });
    });
}

fn gauge(s: &mut Shape) {
    s.within(moved(DIAL), |s| {
        s.paint(BRONZE).block([0.0, -32.0, 7.0], [17.0, 8.0, 14.0]);
        s.paint(COPPER).post([0.0, -32.0, 9.0], 63.0, 6.0, 8);
        s.paint(GUNMETAL).tube([0.0, 0.0, 0.0], [0.0, 0.0, 17.0], 28.0, 26.5, 16);
        s.within(turned(0, PI * 0.5), |s| {
            s.paint(BRASS).lathe([0.0; 3], &[[12.0, 28.0], [18.0, 28.0], [21.0, 25.0], [21.0, 23.0], [17.0, 22.0]], 20, false);
        });
        s.paint(PORCELAIN).tube([0.0, 0.0, 17.0], [0.0, 0.0, 17.5], 22.2, 22.2, 16);
        for i in 0..=20 {
            s.within(turned(2, (10.0 - i as f32) * PI * 0.075), |s| {
                let length = if i % 4 == 0 { 6.0 } else { 3.0 };
                s.paint(if i >= 16 { RED } else { BAKELITE }).block([0.0, 21.0 - length, 18.0], [1.5, length, 0.7]);
            });
        }
        s.paint(BRONZE).tube([0.0, 0.0, 18.0], [0.0, 0.0, 21.0], 3.8, 2.6, 8);
        for x in [-5.0, 0.0, 5.0] {
            s.paint(BAKELITE).block([x, -11.0, 18.0], [3.0, 1.3, 0.7]);
        }
    });
}

fn lamp(s: &mut Shape, x: f32, y: f32, height: f32, light: Paint) {
    let at = |h| [x, y + h, 14.0];
    s.paint(COPPER).post(at(-3.0), height + 6.0, 6.5, 8);
    s.paint(light).post(at(5.0), height - 10.0, 7.0, 10);
    for h in [0.0, height - 8.0] {
        s.paint(GUNMETAL).block([x, y + h, 6.5], [16.0, 8.0, 13.0]);
        s.paint(BRONZE).post(at(h), 8.0, 11.0, 10);
        s.paint(GILT).post(at(h + 2.0), 3.0, 12.0, 10);
    }
    for dx in [-7.5, 7.5] {
        s.paint(BRASS).post([x + dx, y + 7.0, 16.0], height - 14.0, 1.4, 5);
    }
    s.paint([0.9, 1.0, 1.0, 1.42]).block([x - 3.0, y + 10.0, 20.8], [1.1, height - 20.0, 0.7]);
}

fn relief(s: &mut Shape) {
    let foot = [0.0, 128.0, 13.1];
    s.paint(GUNMETAL).block([0.0, 128.0, 7.0], [19.0, 9.0, 14.0]);
    s.paint(COPPER).lathe(foot, &[[0.0, 8.0], [4.0, 12.0], [8.0, 12.0], [10.0, 8.0], [29.0, 8.0], [32.0, 13.1]], 12, false);
    s.paint(GILT).post([0.0, 141.0, 13.1], 3.0, 10.0, 10);
    s.paint(COPPER).tube([8.0, 152.0, 13.1], [22.0, 152.0, 13.1], 4.0, 4.0, 8);
    s.paint(BRASS).post([22.0, 149.0, 13.1], 14.0, 4.0, 8);
    s.post([22.0, 161.0, 13.1], 3.0, 6.0, 8);
    s.paint(BAKELITE).post([22.0, 164.0, 13.1], 0.5, 3.5, 8);
}

fn spring_seat(s: &mut Shape, y: f32) {
    s.paint(GUNMETAL).block([0.0, y, 6.0], [20.0, 5.0, 12.0]);
    s.paint(BRONZE).post([0.0, y, 14.1], 5.0, 13.0, 10);
    s.paint(GILT).post([0.0, y + 1.0, 14.1], 2.0, 14.0, 10);
}

fn spring(s: &mut Shape, y: f32, height: f32) {
    let axis = |dy| [0.0, y + dy, 14.1];
    s.paint(STEEL).post(axis(0.0), height, 4.0, 8);
    s.paint(COPPER).post(axis(height), 8.0, 3.0, 8);
    spring_seat(s, y + height - 1.0);
    // One continuous eight-turn helix around the sliding piston.
    let section = |i: usize| {
        let fraction = i as f32 / 96.0;
        let angle = fraction * TAU * 8.0;
        let radial = [cos(angle), 0.0, sin(angle)];
        let center = add(axis(height * fraction), scale(radial, 10.0));
        core::array::from_fn::<_, 6, _>(|j| {
            let a = TAU * j as f32 / 6.0;
            let normal = add(scale(radial, cos(a)), [0.0, sin(a), 0.0]);
            (add(center, scale(normal, 1.65)), normal)
        })
    };
    s.paint(BRASS);
    let mut start = section(0);
    for i in 1..=96 {
        let end = section(i);
        for j in 0..6 {
            let next = (j + 1) % 6;
            let corners = [start[j], start[next], end[next], end[j]];
            s.quad_n(corners.map(|v| v.0), corners.map(|v| v.1));
        }
        start = end;
    }
}
