//! The fixed bed of the Wolkenbote. Dimensions are in points of the printed
//! sheet. The feed roller runs along X, the reader looks towards negative Z.

use super::shape::{Paint, Shape, BRASS, COPPER, STEEL};
use crate::math::{cos, moved, sin, turned, TAU, V3};

const MAHOGANY: Paint = [0.39, 0.16, 0.085, 0.04];
const CAST: Paint = [0.19, 0.165, 0.145, 0.69];
const SHADOW: Paint = [0.065, 0.052, 0.044, 0.24];
const BRONZE: Paint = [0.47, 0.29, 0.15, 0.87];
const POLISHED: Paint = [0.91, 0.68, 0.34, 0.98];
const TYPE: Paint = [0.24, 0.15, 0.105, 0.52];

/// A casting with clipped corners and a light-catching bevel on the face.
/// The centre is on the front face. All depth runs back into the chassis.
fn casting(s: &mut Shape, [x, y, z]: V3, w: f32, h: f32, depth: f32, bevel: f32) {
    let cut = (w.min(h) * 0.22).min(10.0);
    let edge = |inset: f32| {
        let a = w * 0.5 - inset;
        let b = h * 0.5 - inset;
        let c = cut - inset * 0.5;
        [[-a + c, -b], [a - c, -b], [a, -b + c], [a, b - c], [a - c, b], [-a + c, b], [-a, b - c], [-a, -b + c]]
    };
    let front = edge(bevel).map(|[u, v]| [x + u, y + v, z]);
    let lip = edge(0.0).map(|[u, v]| [x + u, y + v, z - bevel]);
    let back = lip.map(|[u, v, _]| [u, v, z - depth]);
    for i in 0..8 {
        let j = (i + 1) % 8;
        s.tri([[x, y, z], front[i], front[j]], [[0.0, 0.0, 1.0]; 3]);
        s.quad([front[i], lip[i], lip[j], front[j]]);
        s.quad([lip[i], back[i], back[j], lip[j]]);
    }
}

/// Dark washer, tapered head, incised slot. The different angles of the slots
/// keep the bolts distinct even along a long straight edge.
fn screw(s: &mut Shape, [x, y, z]: V3, size: f32) {
    // The backs and sides of the washers lie entirely inside the casting.
    // Draw only the three concentric faces that can catch light.
    let outline = |r: f32, h: f32| {
        core::array::from_fn::<_, 8, _>(|i| {
            let angle = TAU * i as f32 / 8.0;
            [x + r * cos(angle), y + r * sin(angle), z + h]
        })
    };
    let rim = outline(size * 1.26, 0.55);
    let head = outline(size, 0.55);
    let face = outline(size * 0.78, 2.2);
    for i in 0..8 {
        let j = (i + 1) % 8;
        s.paint(SHADOW).quad([head[i], rim[i], rim[j], head[j]]);
        s.paint(BRASS).quad([face[i], head[i], head[j], face[j]]);
        s.tri([[x, y, z + 2.2], face[i], face[j]], [[0.0, 0.0, 1.0]; 3]);
    }
    s.within(moved([x, y, z + 2.35]), |s| {
        s.within(turned(2, x * 0.037 + y * 0.052), |s| {
            let a = size * 0.73;
            s.paint(SHADOW).quad([[-a, -0.43, 0.0], [a, -0.43, 0.0], [a, 0.43, 0.0], [-a, 0.43, 0.0]]);
        });
    });
}

fn plinth(s: &mut Shape) {
    // The timber is stepped between a pair of cast shoes. The front lip
    // stops just short of the lowest roller so it can turn freely.
    for (y, width, h, front, paint) in [
        (-207.0, 766.0, 5.0, 5.0, CAST),
        (-202.0, 761.0, 2.0, 4.0, BRASS),
        (-200.0, 756.0, 11.0, 2.0, MAHOGANY),
        (-189.0, 760.0, 2.0, 3.0, BRONZE),
        (-187.0, 756.0, 3.0, 1.0, CAST),
    ] {
        s.paint(paint).block([0.0, y, front - 52.0], [width, h, 104.0]);
    }
    for sign in [-1.0, 1.0] {
        for x in [95.0, 196.0, 291.0, 369.0] {
            screw(s, [x * sign, -194.5, 2.0], 2.1);
        }
        s.paint(BRASS);
        casting(s, [sign * 338.0, -195.0, 5.0], 23.0, 20.0, 6.0, 2.0);
        screw(s, [sign * 338.0, -195.0, 5.0], 3.0);
    }
    // Foundry badge with the winged wheel of the island post.
    s.paint(BRONZE);
    casting(s, [0.0, -195.0, 6.0], 132.0, 19.0, 5.0, 1.8);
    s.paint(CAST);
    casting(s, [0.0, -195.0, 6.6], 118.0, 13.0, 2.0, 0.8);
    for side in [-1.0, 1.0] {
        screw(s, [side * 59.0, -195.0, 6.0], 2.0);
        for j in 0..3 {
            let length = 46.0 - 6.0 * j as f32;
            s.paint(BRASS).block([side * (8.0 + 0.5 * length), -199.0 + j as f32 * 3.0, 7.0], [length, 1.3, 1.3]);
        }
    }
    s.within(moved([0.0, -195.0, 7.5]), |s| {
        s.paint(POLISHED).gear(6.3, 1.6, 9);
    });
}

fn magazine(s: &mut Shape) {
    s.paint(CAST);
    casting(s, [0.0, 195.0, -69.0], 584.0, 82.0, 18.0, 4.0);
    // Each short exposed strip is the head of a full plate nested in the
    // magazine. Its two corner scrolls and pair of rules face the light.
    for i in (0..5).rev() {
        let y = 194.0 + i as f32 * 9.6;
        let z = -13.0 - i as f32 * 12.0;
        let half = 292.0 - i as f32 * 3.0;
        s.paint(if i % 2 == 0 { COPPER } else { BRASS });
        casting(s, [0.0, y - 8.0, z], half * 2.0, 35.0, 5.0, 1.1);
        s.paint(TYPE).block([0.0, y + 5.6, z + 0.1], [half * 2.0 - 22.0, 0.9, 0.4]);
        for side in [-1.0, 1.0] {
            let x = side * (half - 16.0);
            let length = half - 35.0;
            s.paint(TYPE).block([side * (length * 0.5 + 10.0), y + 2.9, z + 0.1], [length, 0.85, 0.4]);
            for a in [-4.0, 0.0, 4.0] {
                s.within(moved([x + a, y + 2.5, z + 0.2]), |s| {
                    s.within(turned(2, 0.7854), |s| {
                        s.block([0.0, -1.15, 0.0], [2.3, 2.3, 0.36]);
                    });
                });
            }
        }
        s.paint(TYPE).tube([0.0, y + 2.7, z + 0.1], [0.0, y + 2.7, z + 0.5], 3.2, 3.2, 12);
        s.paint(POLISHED).tube([0.0, y + 2.7, z + 0.5], [0.0, y + 2.7, z + 0.8], 1.9, 1.9, 8);
    }
    for side in [-1.0, 1.0] {
        let x = side * 297.0;
        s.paint(BRONZE).block([x, 159.0, -44.0], [12.0, 66.0, 58.0]);
        s.paint(BRASS).post([x, 188.0, -37.0], 39.0, 3.5, 10);
        s.post([x, 224.0, -37.0], 5.0, 6.0, 10);
        s.paint(COPPER).ball([x, 231.0, -37.0], [4.6; 3], 10);
    }
}

fn bed(s: &mut Shape) {
    s.paint(SHADOW).block([0.0, -184.0, -62.0], [642.0, 371.0, 34.0]);
    // Behind the raised sheet two flywheels flank the return springs.
    for side in [-1.0, 1.0] {
        let x = 203.0 * side;
        for y in [-99.0, 95.0] {
            s.paint(BRONZE).tube([x, y, -46.0], [x, y, -26.0], 63.0, 63.0, 20);
            s.paint(CAST).tube([x, y, -26.0], [x, y, -24.5], 58.0, 58.0, 20);
            s.within(moved([x, y, -22.0]), |s| {
                s.paint(BRASS).gear(53.0, 7.0, 14);
            });
            s.paint(COPPER).tube([x, y, -20.0], [x, y, -13.0], 13.0, 10.0, 14);
            screw(s, [x, y, -13.0], 5.0);
        }
        let piston = 79.0 * side;
        s.paint(STEEL).post([piston, -180.0, -28.0], 354.0, 8.0, 12);
        for j in 0..17 {
            let y = -83.0 + j as f32 * 10.0;
            s.paint(BRONZE).post([piston, y, -28.0], 4.0, 13.0, 8);
        }
        for y in [-109.0, 81.0] {
            s.paint(COPPER).post([piston, y, -28.0], 29.0, 16.0, 14);
            for dy in [1.0, 24.0] {
                s.paint(BRASS).post([piston, y + dy, -28.0], 4.0, 17.0, 14);
            }
        }
    }
    for y in [-99.0, 95.0] {
        s.paint(BRONZE).tube([-310.0, y, -39.0], [310.0, y, -39.0], 5.0, 5.0, 10);
    }
}

/// The hatch sits in a recess. Each louvre tilts out from the dark opening
/// so its rolled edge catches a thin line of light along the side of the press.
fn hatch(s: &mut Shape, y: f32, count: usize) {
    let height = count as f32 * 10.0 + 22.0;
    s.paint(COPPER);
    casting(s, [0.0, y, 3.0], 64.0, height, 4.0, 2.0);
    s.paint(BRASS);
    casting(s, [0.0, y, 4.2], 57.0, height - 7.0, 2.0, 1.1);
    s.paint(SHADOW);
    casting(s, [0.0, y, 4.7], 48.0, height - 16.0, 1.5, 0.4);
    for i in 0..count {
        let t = y + height * 0.5 - 10.0 - 10.0 * i as f32;
        let a = [-22.0, t - 6.0, 8.0];
        let b = [22.0, t - 6.0, 8.0];
        s.paint(BRONZE).quad([a, b, [22.0, t, 4.6], [-22.0, t, 4.6]]);
        s.paint(POLISHED).quad([[-22.0, t - 7.4, 8.0], [22.0, t - 7.4, 8.0], b, a]);
    }
}

fn side_cover(s: &mut Shape) {
    s.paint(CAST);
    casting(s, [0.0, 0.0, 1.4], 74.0, 366.0, 3.0, 1.3);
    hatch(s, 113.0, 10);
    hatch(s, -146.0, 4);
    // The centres of the two grease caps line up with the drive wheels.
    for (y, r) in [(0.0, 30.0), (-84.0, 23.0)] {
        s.within(moved([0.0, y, 0.0]), |s| {
            s.within(turned(0, TAU * 0.25), |s| {
                s.paint(BRONZE).lathe([0.0; 3], &[[1.0, r], [5.0, r - 2.0], [5.0, r - 4.0]], 14, false);
                s.paint(SHADOW).lathe([0.0; 3], &[[5.0, r - 4.0], [5.0, r - 8.0]], 14, false);
                s.paint(BRASS).lathe([0.0; 3], &[[5.0, r - 8.0], [9.0, r - 11.0], [9.0, 5.0]], 14, false);
            });
        });
        screw(s, [0.0, y, 9.0], 5.7);
    }
    // A pair of external oil pipes with a common clamp between the bearings.
    for x in [-22.0, 22.0] {
        s.paint(COPPER).post([x, -111.0, 4.4], 157.0, 2.5, 6);
        for y in [-110.0, -45.0, 38.0] {
            s.paint(BRASS).post([x, y, 4.4], 6.0, 4.3, 6);
        }
    }
    s.paint(BRONZE).block([0.0, -47.0, 3.5], [61.0, 10.0, 4.0]);
}

fn housing(s: &mut Shape) {
    for side in [-1.0, 1.0] {
        // Machined bearing shelves between the moving parts and the timber.
        let x = 346.0 * side;
        s.paint(BRONZE);
        casting(s, [x, 0.0, -5.0], 69.0, 375.0, 86.0, 4.0);
        s.within(moved([380.5 * side, 0.0, -49.5]), |s| {
            s.within(turned(1, side * TAU * 0.25), side_cover);
        });
        s.paint(CAST);
        casting(s, [x, 0.0, -2.0], 63.0, 367.0, 7.0, 2.0);
        s.paint(SHADOW);
        casting(s, [x, 0.0, 0.0], 53.0, 357.0, 5.0, 2.0);
        for edge in [316.0, 376.0] {
            let x = side * edge;
            s.paint(BRASS).post([x, -181.0, -1.0], 362.0, 3.1, 10);
            for i in -3..=3 {
                screw(s, [x, i as f32 * 55.0, 2.0], 2.2);
            }
        }
        s.paint(MAHOGANY);
        casting(s, [x, 189.0, -11.0], 53.0, 22.0, 72.0, 3.0);
        s.paint(BRASS);
        casting(s, [x, 200.0, -8.0], 59.0, 5.0, 79.0, 1.3);
    }
}

fn rollers(s: &mut Shape) {
    for (y, r, z, paint) in [(196.0, 6.0, -4.0, BRONZE), (-190.5, 4.8, 3.0, STEEL)] {
        s.paint(paint).tube([-319.0, y, z], [319.0, y, z], r, r, 20);
        for side in [-1.0, 1.0] {
            for (x, width, rad, paint) in
                [(311.5, 3.5, 8.5, CAST), (315.0, 5.0, 10.0, BRASS), (320.0, 4.0, 8.0, BRONZE), (324.0, 3.0, 7.0, POLISHED)]
            {
                s.paint(paint).tube([x * side, y, z], [(x + width) * side, y, z], rad, rad, 16);
            }
        }
    }
    // Two hinge straps feed the upper shaft. Their lower jaws stay outside
    // the print so there is room for the full masthead during a turn.
    for side in [-1.0, 1.0] {
        let x = side * 228.0;
        s.paint(BRONZE);
        casting(s, [x, 201.0, -7.0], 21.0, 31.0, 14.0, 2.4);
        s.paint(BRASS).tube([x - 12.0, 196.0, -4.0], [x + 12.0, 195.0, -4.0], 8.0, 8.0, 16);
        screw(s, [x, 208.0, -7.0], 3.6);
    }
}

pub(super) fn body(s: &mut Shape) {
    plinth(s);
    bed(s);
    magazine(s);
    housing(s);
    rollers(s);
}
