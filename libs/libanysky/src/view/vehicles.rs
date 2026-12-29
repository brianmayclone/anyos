//! Carts, tractors, rollers and airships. All look to +x.

use super::shape::*;
use crate::math::*;
use crate::rules::Good;

pub fn good_paint(good: Good) -> Paint {
    match good {
        Good::Water => [0.25, 0.50, 0.70, 0.7],
        Good::Algae => [0.25, 0.60, 0.25, 0.1],
        Good::Food => [0.85, 0.62, 0.30, 0.0],
        Good::Briquette => COAL,
        Good::Scrap => [0.42, 0.33, 0.28, 0.3],
        Good::Steel => STEEL,
        Good::Alloy => [0.62, 0.44, 0.30, 0.5],
        Good::Brass => BRASS,
        Good::Gear => [0.86, 0.66, 0.30, 0.95],
        Good::Tool => [0.50, 0.36, 0.26, 0.3],
        Good::Cloth => [0.65, 0.20, 0.18, 0.0],
        Good::Quartz => [0.86, 0.84, 0.92, 0.6],
        Good::Glass => [0.45, 0.75, 0.80, 0.9],
        Good::Tube => [1.0, 0.65, 0.35, 1.4],
        Good::Core => [0.30, 0.95, 0.50, 1.6],
    }
}

/// One piece, as it lies on a belt or a cart. About a quarter field large.
pub fn piece(s: &mut Shape, good: Good) {
    s.paint(good_paint(good));
    match good {
        Good::Water => { s.paint(WOOD).post([0.0; 3], 0.17, 0.09, 8).paint(BRASS).ring([0.0, 0.05, 0.0], 0.092, 0.01, 8).ring([0.0, 0.13, 0.0], 0.092, 0.01, 8).paint(good_paint(good)).post([0.0, 0.165, 0.0], 0.01, 0.075, 8); }
        Good::Gear => { s.within(mul(&moved([0.0, 0.05, 0.0]), &turned(0, PI / 2.0)), |s| { s.gear(0.13, 0.07, 8); }); }
        Good::Tube => { s.dome([0.0, 0.12, 0.0], [0.06, 0.07, 0.06], 8).post([0.0, 0.05, 0.0], 0.07, 0.06, 8).paint(BRASS).post([0.0; 3], 0.05, 0.065, 8); }
        Good::Glass => { s.ball([0.0, 0.08, 0.0], [0.07, 0.08, 0.07], 8).post([0.0, 0.14, 0.0], 0.07, 0.025, 6); }
        Good::Brass | Good::Steel | Good::Alloy => { s.taper([0.0; 3], [0.24, 0.09, 0.13], 0.75); }
        Good::Quartz => { s.tube([0.0; 3], [0.02, 0.2, 0.0], 0.07, 0.0, 6).tube([0.06, 0.0, 0.03], [0.1, 0.12, 0.05], 0.04, 0.0, 5); }
        Good::Algae | Good::Food | Good::Cloth => { s.ball([0.0, 0.07, 0.0], [0.11, 0.08, 0.09], 8); }
        Good::Core => { s.paint(IRON).block([0.0; 3], [0.2, 0.07, 0.2]).paint(good_paint(good)).block([0.0, 0.07, 0.0], [0.11, 0.05, 0.11]); }
        Good::Scrap => { s.block([-0.03, 0.0, 0.0], [0.13, 0.09, 0.1]).paint(STEEL).block([0.05, 0.0, 0.04], [0.09, 0.13, 0.05]); }
        Good::Tool => { s.block([0.0; 3], [0.22, 0.04, 0.04]).paint(STEEL).block([0.09, 0.0, 0.0], [0.06, 0.07, 0.14]); }
        Good::Briquette => { s.block([0.0; 3], [0.2, 0.1, 0.13]); }
    }
}

/// Wheels on both sides.
fn axle(s: &mut Shape, x: f32, r: f32, z: f32, thick: f32, spokes: usize, roll: f32, paint: Paint) {
    for z in [-z, z] {
        s.within(mul(&moved([x, r, z]), &turned(2, -roll / r)), |s| { s.paint(paint).wheel(r, thick, spokes); });
    }
}

/// The small steam cart of the depot.
pub fn cart(s: &mut Shape, load: Option<Good>, roll: f32) {
    axle(s, 0.2, 0.09, 0.14, 0.035, 6, roll, BRASS);
    axle(s, -0.2, 0.09, 0.14, 0.035, 6, roll, BRASS);
    s.paint(DARK_WOOD).block([0.0, 0.11, 0.0], [0.62, 0.04, 0.24]);
    s.within(mul(&moved([0.21, 0.24, 0.0]), &turned(2, PI / 2.0)), |s| { s.paint(IRON).post([0.0, -0.1, 0.0], 0.2, 0.085, 10).paint(BRASS).ring([0.0, -0.1, 0.0], 0.085, 0.012, 10); });
    s.paint(IRON).tube([0.28, 0.3, 0.0], [0.28, 0.46, 0.0], 0.022, 0.032, 8);
    s.paint(FIRE).block([0.1, 0.19, 0.0], [0.02, 0.07, 0.08]);
    s.paint(WOOD).block([-0.18, 0.15, 0.115], [0.26, 0.09, 0.02]).block([-0.18, 0.15, -0.115], [0.26, 0.09, 0.02]).block([-0.31, 0.15, 0.0], [0.02, 0.09, 0.23]);
    if let Some(good) = load {
        s.within(moved([-0.2, 0.16, 0.0]), |s| piece(s, good));
    }
}

/// A tractor with one large cylinder lying in front and huge rear wheels,
/// with a trailer. Its engine shakes the whole machine.
pub fn tractor(s: &mut Shape, load: Option<Good>, roll: f32) {
    let shake = 0.006 * sin(roll * 26.0);
    axle(s, 0.12, 0.17, 0.15, 0.07, 8, roll, [0.62, 0.16, 0.11, 0.2]);
    axle(s, 0.47, 0.095, 0.12, 0.05, 6, roll, [0.62, 0.16, 0.11, 0.2]);
    s.within(moved([0.0, shake, 0.0]), |s| {
        s.paint([0.24, 0.33, 0.36, 0.35]).block([0.3, 0.14, 0.0], [0.46, 0.16, 0.17]);
        s.paint(IRON).tube([0.5, 0.21, 0.0], [0.6, 0.21, 0.0], 0.085, 0.075, 10);
        s.paint(FIRE).tube([0.6, 0.21, 0.0], [0.625, 0.21, 0.0], 0.04, 0.03, 8);
        s.paint(IRON).tube([0.38, 0.3, 0.0], [0.38, 0.52, 0.0], 0.03, 0.03, 8).tube([0.38, 0.52, 0.0], [0.38, 0.55, 0.0], 0.045, 0.02, 8);
        s.within(mul(&moved([0.28, 0.2, 0.115]), &turned(2, -roll * 9.0)), |s| { s.paint(BRASS).wheel(0.09, 0.03, 5); });
        s.paint(LEATHER).block([0.06, 0.3, 0.0], [0.1, 0.03, 0.12]);
        s.paint(IRON).tube([0.18, 0.3, 0.0], [0.13, 0.4, 0.0], 0.01, 0.01, 4);
        s.within(mul(&moved([0.125, 0.41, 0.0]), &turned(2, 0.5)), |s| { s.paint(BRASS).ring([0.0; 3], 0.045, 0.009, 10); });
        s.within(mul(&moved([0.05, 0.22, 0.0]), &sized([0.8; 3])), |s| super::actors::person(s, 1, 77, 0.0));
    });
    s.paint(IRON).tube([-0.02, 0.12, 0.0], [-0.2, 0.12, 0.0], 0.015, 0.015, 4);
    axle(s, -0.42, 0.1, 0.16, 0.04, 6, roll, BRASS);
    s.paint(WOOD).block([-0.42, 0.12, 0.0], [0.46, 0.03, 0.28]).block([-0.42, 0.15, 0.13], [0.46, 0.08, 0.02]).block([-0.42, 0.15, -0.13], [0.46, 0.08, 0.02]);
    if let Some(good) = load {
        for x in [-0.53, -0.31] {
            s.within(moved([x, 0.15, 0.0]), |s| piece(s, good));
        }
    }
}

/// The steam roller that keeps the roads flat.
pub fn roller(s: &mut Shape, roll: f32) {
    s.within(mul(&moved([0.36, 0.13, 0.0]), &turned(2, -roll / 0.13)), |s| {
        s.paint(STEEL).tube([0.0, 0.0, -0.15], [0.0, 0.0, 0.15], 0.13, 0.13, 14);
        s.paint(IRON).block([0.0, -0.1, 0.0], [0.03, 0.2, 0.31]);
    });
    axle(s, -0.16, 0.19, 0.17, 0.08, 8, roll, IRON);
    s.within(mul(&moved([0.14, 0.33, 0.0]), &turned(2, PI / 2.0)), |s| {
        s.paint(VERDIGRIS).post([0.0, -0.26, 0.0], 0.46, 0.11, 12);
        s.paint(BRASS).ring([0.0, -0.26, 0.0], 0.11, 0.015, 12).ring([0.0, 0.0, 0.0], 0.11, 0.012, 12);
    });
    s.paint(IRON).tube([0.36, 0.4, 0.0], [0.36, 0.7, 0.0], 0.035, 0.05, 8).tube([0.36, 0.13, 0.18], [0.34, 0.3, 0.05], 0.015, 0.015, 4).tube([0.36, 0.13, -0.18], [0.34, 0.3, -0.05], 0.015, 0.015, 4);
    s.within(mul(&moved([0.1, 0.48, 0.1]), &turned(2, -roll * 8.0)), |s| { s.paint(BRASS).wheel(0.1, 0.03, 5); });
    s.paint(DARK_WOOD).block([-0.2, 0.2, 0.0], [0.26, 0.16, 0.24]);
    s.paint([0.42, 0.18, 0.13, 0.0]).block([-0.14, 0.75, 0.0], [0.48, 0.025, 0.36]);
    s.paint(BRASS);
    for (x, z) in [(-0.34, -0.15), (-0.34, 0.15), (0.06, -0.15), (0.06, 0.15)] {
        s.post([x, 0.34, z], 0.41, 0.01, 4);
    }
    s.within(mul(&moved([-0.22, 0.3, 0.0]), &sized([0.85; 3])), |s| super::actors::person(s, 1, 300, 0.0));
}

/// An airship, about six fields long. `look` gives its colours, `t` turns the
/// propellers.
pub fn airship(s: &mut Shape, look: u32, t: f32) {
    let hull: Paint = [CANVAS, [0.55, 0.16, 0.13, 0.05], [0.20, 0.30, 0.34, 0.05], [0.62, 0.50, 0.30, 0.05]][look as usize % 4];
    let band: Paint = [[0.55, 0.16, 0.13, 0.05], CANVAS, CANVAS, [0.24, 0.34, 0.28, 0.05]][look as usize % 4];
    s.within(mul(&moved([0.0, 1.9, 0.0]), &turned(2, -PI / 2.0)), |s| {
        // Lying along x: the pole of the ellipsoid is the bow.
        const R: V3 = [0.98, 3.0, 0.98];
        let row = |s: &mut Shape, paint, low, high, rows| { s.paint(paint).cap([0.0; 3], R, 18, rows, low, high); };
        row(s, BRASS, 0.86, 1.0, 1);
        row(s, hull, 0.24, 0.86, 3);
        row(s, band, -0.24, 0.24, 2);
        row(s, hull, -0.92, -0.24, 3);
        row(s, BRASS, -1.0, -0.92, 1);
        s.paint(BRASS);
        for k in [-0.62f32, -0.24, 0.24, 0.62] {
            let y = sin(k * PI / 2.0);
            s.ring([0.0, y * R[1], 0.0], sqrt(1.0 - y * y) * R[0] + 0.005, 0.03, 18);
        }
    });
    for k in 0..4 {
        s.within(mul(&moved([-2.45, 1.9, 0.0]), &turned(0, k as f32 * PI / 2.0 + PI / 4.0)), |s| {
            let (a, b, c, d) = ([0.75, 0.35, 0.0], [0.0, 0.2, 0.0], [-0.55, 1.0, 0.0], [0.1, 1.05, 0.0]);
            s.paint(band).quad([a, d, c, b]).quad([b, c, d, a]);
            s.paint(BRASS).tube(a, d, 0.025, 0.025, 4).tube(d, c, 0.025, 0.025, 4).tube(c, b, 0.025, 0.025, 4);
        });
    }
    // The gondola hangs on ropes like a small ship.
    s.paint(WOOD).taper([0.1, 0.12, 0.0], [2.1, 0.34, 0.5], 1.16);
    s.paint(DARK_WOOD).taper([0.1, 0.04, 0.0], [1.8, 0.1, 0.2], 1.4);
    s.paint(BRASS).block([0.1, 0.45, 0.0], [2.5, 0.05, 0.62]);
    s.paint(WOOD).tube([1.18, 0.28, 0.0], [1.62, 0.52, 0.0], 0.13, 0.03, 6);
    s.paint(PLASTER).block([-0.55, 0.5, 0.0], [0.8, 0.32, 0.46]);
    s.paint(VERDIGRIS).block([-0.55, 0.82, 0.0], [0.92, 0.05, 0.56]);
    for x in [-0.78f32, -0.55, -0.32] {
        s.paint(WINDOW).block([x, 0.58, 0.0], [0.13, 0.15, 0.48]);
    }
    for i in 0..5 {
        s.paint(BRASS).tube([-0.6 + i as f32 * 0.36, 0.3, -0.31], [-0.6 + i as f32 * 0.36, 0.3, 0.31], 0.065, 0.065, 8);
        s.paint(WINDOW).tube([-0.6 + i as f32 * 0.36, 0.3, -0.315], [-0.6 + i as f32 * 0.36, 0.3, 0.315], 0.045, 0.045, 8);
    }
    s.paint(DARK_WOOD);
    for (x, u) in [(-0.95, -1.4), (-0.3, -0.4), (0.4, 0.5), (1.15, 1.5)] {
        for z in [-1.0, 1.0] {
            s.tube([x, 0.48, 0.29 * z], [u, 1.25, 0.62 * z], 0.012, 0.012, 3);
        }
    }
    s.paint(IRON).post([0.35, 0.48, 0.0], 0.26, 0.13, 10).tube([0.35, 0.74, 0.0], [0.35, 0.74, 0.55], 0.04, 0.04, 6);
    s.paint(FIRE).block([0.22, 0.52, 0.0], [0.03, 0.1, 0.12]);
    for z in [-1.0, 1.0] {
        s.paint(BRASS).tube([-0.35, 0.55, 0.3 * z], [-0.35, 0.62, 0.95 * z], 0.03, 0.03, 5);
        s.paint(IRON).tube([-0.62, 0.62, 0.98 * z], [-0.12, 0.62, 0.98 * z], 0.09, 0.12, 8);
        s.within(mul(&moved([-0.68, 0.62, 0.98 * z]), &turned(0, t * 9.0 * z)), |s| {
            s.paint(BRASS).ball([0.0; 3], [0.07, 0.05, 0.05], 6);
            for k in 0..3 {
                s.within(turned(0, k as f32 * TAU / 3.0), |s| { s.within(mul(&moved([0.0, 0.25, 0.0]), &turned(1, 0.5)), |s| { s.paint(DARK_WOOD).block([0.0, -0.2, 0.0], [0.03, 0.42, 0.13]); }); });
            }
        });
    }
}
