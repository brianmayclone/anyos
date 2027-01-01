//! Goods, carts and the steam roller. All look to +x. Larger machines have
//! files of their own: `tractor`, `loco`, `ship`.

use super::shape::*;
use crate::math::*;
use crate::rules::Good;

pub fn good_paint(good: Good) -> Paint {
    match good {
        Good::Water => [0.25, 0.50, 0.70, 0.7],
        Good::Algae => [0.25, 0.60, 0.25, 0.1],
        Good::Food => [0.85, 0.62, 0.30, 0.0],
        Good::Briquette => [0.21, 0.20, 0.20, 0.1],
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
        Good::Grain => [0.80, 0.62, 0.24, 0.0],
        Good::Bread => [0.66, 0.40, 0.18, 0.0],
        Good::Radio => [0.40, 0.24, 0.14, 0.1],
        Good::Herb => [0.36, 0.56, 0.26, 0.0],
        Good::Medicine => [0.78, 0.24, 0.30, 1.2],
        Good::Suit => LEATHER,
        Good::Hull => [0.58, 0.60, 0.64, 0.85],
        Good::Fuel => [0.95, 0.62, 0.16, 1.3],
        Good::Iridium => [0.62, 0.66, 0.86, 0.95],
        Good::Crystal => [0.45, 0.85, 1.0, 1.6],
        Good::Spoil => [0.33, 0.25, 0.18, 0.0],
    }
}

/// One piece, as it lies on a belt or a cart. About a quarter field large.
pub fn piece(s: &mut Shape, good: Good) {
    s.paint(good_paint(good));
    match good {
        Good::Algae => { s.paint([0.30, 0.80, 0.20, 1.15]).post([0.0, 0.03, 0.0], 0.13, 0.075, 8).paint(BRASS).post([0.0; 3], 0.03, 0.09, 8).post([0.0, 0.16, 0.0], 0.03, 0.09, 8).post([0.0, 0.19, 0.0], 0.03, 0.03, 6); }
        Good::Spoil => { s.of(super::skin::ROUGH).dome([0.0; 3], [0.14, 0.11, 0.12], 8).paint([0.42, 0.40, 0.37, 0.0]).of(super::skin::ROUGH).ball([0.08, 0.05, 0.05], [0.05, 0.04, 0.05], 6).ball([-0.05, 0.10, 0.02], [0.04, 0.03, 0.04], 6); }
        Good::Food => { s.paint([0.62, 0.38, 0.18, 0.0]).ball([0.0, 0.06, 0.0], [0.13, 0.075, 0.08], 8).paint([0.85, 0.66, 0.40, 0.0]).within(turned(1, 0.5), |s| { s.block([-0.05, 0.11, 0.0], [0.022, 0.018, 0.09]).block([0.0, 0.115, 0.0], [0.022, 0.018, 0.10]).block([0.05, 0.11, 0.0], [0.022, 0.018, 0.09]); }); }
        Good::Cloth => { s.tube([-0.12, 0.05, -0.05], [0.12, 0.05, -0.05], 0.05, 0.05, 8).paint([0.30, 0.34, 0.42, 0.0]).tube([-0.12, 0.05, 0.055], [0.12, 0.05, 0.055], 0.05, 0.05, 8).paint([0.66, 0.54, 0.34, 0.0]).tube([-0.12, 0.135, 0.0], [0.12, 0.135, 0.0], 0.05, 0.05, 8); }
        Good::Water => { s.paint(WOOD).post([0.0; 3], 0.17, 0.09, 8).paint(BRASS).ring([0.0, 0.05, 0.0], 0.092, 0.01, 8).ring([0.0, 0.13, 0.0], 0.092, 0.01, 8).paint(good_paint(good)).post([0.0, 0.165, 0.0], 0.01, 0.075, 8); }
        Good::Gear => { s.within(mul(&moved([0.0, 0.05, 0.0]), &turned(0, PI / 2.0)), |s| { s.gear(0.13, 0.07, 8); }); }
        Good::Tube => { s.dome([0.0, 0.12, 0.0], [0.06, 0.07, 0.06], 8).post([0.0, 0.05, 0.0], 0.07, 0.06, 8).paint(BRASS).post([0.0; 3], 0.05, 0.065, 8); }
        Good::Glass => { s.ball([0.0, 0.08, 0.0], [0.07, 0.08, 0.07], 8).post([0.0, 0.14, 0.0], 0.07, 0.025, 6); }
        Good::Brass | Good::Steel | Good::Alloy => { s.taper([0.0; 3], [0.24, 0.09, 0.13], 0.75); }
        Good::Quartz => { s.tube([0.0; 3], [0.02, 0.2, 0.0], 0.07, 0.0, 6).tube([0.06, 0.0, 0.03], [0.1, 0.12, 0.05], 0.04, 0.0, 5); }
        Good::Grain => {
            for k in 0..5 {
                let a = k as f32 * TAU / 5.0;
                let (x, z) = (cos(a) * 0.05, sin(a) * 0.05);
                s.paint([0.72, 0.56, 0.24, 0.0]).tube([x * 0.5, 0.0, z * 0.5], [x * 1.6, 0.16, z * 1.6], 0.012, 0.012, 4).paint([0.86, 0.68, 0.28, 0.0]).ball([x * 1.8, 0.19, z * 1.8], [0.024, 0.05, 0.024], 5);
            }
            s.paint(LEATHER).ring([0.0, 0.07, 0.0], 0.055, 0.014, 8);
        }
        Good::Bread => {
            s.dome([0.0; 3], [0.13, 0.12, 0.13], 10).paint([0.86, 0.70, 0.46, 0.0]);
            for a in [0.6, 2.2] {
                s.within(turned(1, a), |s| { s.block([0.0, 0.108, 0.0], [0.13, 0.014, 0.022]); });
            }
        }
        Good::Radio => {
            s.block([0.0; 3], [0.24, 0.17, 0.11]).paint([1.0, 0.75, 0.35, 1.7]).block([0.0, 0.095, 0.005], [0.18, 0.045, 0.11]).paint(BRASS);
            for x in [-0.06, 0.06] {
                s.tube([x, 0.05, 0.05], [x, 0.05, 0.075], 0.026, 0.026, 8);
            }
            s.tube([0.08, 0.17, 0.0], [0.13, 0.30, 0.0], 0.006, 0.006, 4);
        }
        Good::Herb => {
            s.paint(CLAY).tube([0.0; 3], [0.0, 0.09, 0.0], 0.055, 0.075, 8).paint(good_paint(good));
            for k in 0..6 {
                let a = k as f32 * TAU / 6.0;
                s.tube([0.0, 0.08, 0.0], [cos(a) * 0.10, 0.20, sin(a) * 0.10], 0.024, 0.004, 4);
            }
        }
        Good::Medicine => { s.post([0.0; 3], 0.12, 0.062, 8).paint(good_paint(Good::Glass)).post([0.0, 0.12, 0.0], 0.05, 0.028, 6).paint(BRASS).post([0.0, 0.165, 0.0], 0.03, 0.036, 6); }
        Good::Suit => {
            s.taper([0.0; 3], [0.17, 0.13, 0.11], 0.8).paint(BRASS).ring([0.0, 0.14, 0.0], 0.055, 0.014, 8).ball([0.0, 0.19, 0.0], [0.065; 3], 8);
            s.paint([0.40, 0.85, 0.80, 1.4]).ball([0.0, 0.195, 0.03], [0.045; 3], 8);
        }
        Good::Hull => {
            s.within(mul(&moved([0.0, 0.0, -0.06]), &turned(0, 0.25)), |s| { s.block([0.0; 3], [0.26, 0.20, 0.025]).paint(BRASS).block([0.0, 0.19, 0.0], [0.27, 0.018, 0.035]).block([0.0, 0.0, 0.0], [0.27, 0.018, 0.035]); });
            s.paint(IRON).block([0.0, 0.0, 0.03], [0.22, 0.04, 0.10]);
        }
        Good::Fuel => { s.post([0.0, 0.02, 0.0], 0.17, 0.07, 10).paint(STEEL).post([0.0; 3], 0.03, 0.082, 10).post([0.0, 0.18, 0.0], 0.03, 0.082, 10).ring([0.0, 0.105, 0.0], 0.074, 0.010, 10); }
        Good::Iridium => { s.ball([-0.03, 0.07, 0.0], [0.09, 0.07, 0.075], 5).ball([0.07, 0.045, 0.04], [0.05, 0.045, 0.05], 5); }
        Good::Crystal => { s.tube([0.0; 3], [0.0, 0.15, 0.0], 0.045, 0.055, 6).tube([0.0, 0.15, 0.0], [0.0, 0.25, 0.0], 0.055, 0.0, 6).tube([0.05, 0.0, 0.03], [0.12, 0.13, 0.06], 0.03, 0.0, 5).tube([-0.05, 0.0, -0.02], [-0.11, 0.11, -0.04], 0.028, 0.0, 5); }
        Good::Core => { s.paint(IRON).block([0.0; 3], [0.2, 0.07, 0.2]).paint(good_paint(good)).block([0.0, 0.07, 0.0], [0.11, 0.05, 0.11]); }
        Good::Scrap => { s.block([-0.03, 0.0, 0.0], [0.13, 0.09, 0.1]).paint(STEEL).block([0.05, 0.0, 0.04], [0.09, 0.13, 0.05]); }
        Good::Tool => { s.block([0.0; 3], [0.22, 0.04, 0.04]).paint(STEEL).block([0.09, 0.0, 0.0], [0.06, 0.07, 0.14]); }
        Good::Briquette => { s.taper([-0.06, 0.0, 0.0], [0.11, 0.08, 0.17], 0.8).taper([0.06, 0.0, 0.0], [0.11, 0.08, 0.17], 0.8).taper([0.0, 0.08, 0.0], [0.11, 0.08, 0.17], 0.8); }
    }
}

/// A little flyer with a kettle of brass and four propellers.
pub fn drone(s: &mut Shape, load: Option<Good>, t: f32) {
    s.paint(BRASS).ball([0.0, 0.10, 0.0], [0.13, 0.085, 0.10], 10).paint(COPPER).ring([0.0, 0.10, 0.0], 0.115, 0.012, 12);
    s.paint(GREEN_LIGHT).ball([0.12, 0.10, 0.0], [0.028; 3], 6);
    for (k, (x, z)) in [(0.16, 0.16), (-0.16, 0.16), (0.16, -0.16), (-0.16, -0.16)].into_iter().enumerate() {
        s.paint(IRON).tube([x * 0.4, 0.12, z * 0.4], [x, 0.16, z], 0.012, 0.012, 4);
        s.paint(BRASS).ring([x, 0.17, z], 0.085, 0.008, 10);
        s.within(mul(&moved([x, 0.175, z]), &turned(1, t * 24.0 + k as f32)), |s| { s.paint(WOOD).block([0.0; 3], [0.15, 0.006, 0.02]); });
    }
    if let Some(good) = load {
        s.paint(COAL).tube([0.0, 0.05, 0.0], [0.0, -0.03, 0.0], 0.006, 0.006, 4);
        s.within(moved([0.0, -0.22, 0.0]), |s| piece(s, good));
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

/// The steam roller that keeps the roads flat.
pub fn roller(s: &mut Shape, roll: f32) {
    s.within(mul(&moved([0.36, 0.13, 0.0]), &turned(2, -roll / 0.13)), |s| {
        s.paint(STEEL).tube([0.0, 0.0, -0.15], [0.0, 0.0, 0.15], 0.13, 0.13, 14);
        s.paint(IRON).block([0.0, -0.1, 0.0], [0.03, 0.2, 0.31]);
    });
    axle(s, -0.16, 0.19, 0.17, 0.08, 8, roll, IRON);
    s.within(mul(&moved([0.14, 0.33, 0.0]), &turned(2, PI / 2.0)), |s| {
        s.paint(IRON).post([0.0, -0.26, 0.0], 0.46, 0.11, 12);
        s.paint(BRASS).ring([0.0, -0.26, 0.0], 0.11, 0.015, 12).ring([0.0, 0.0, 0.0], 0.11, 0.012, 12);
    });
    s.paint(IRON).tube([0.36, 0.4, 0.0], [0.36, 0.7, 0.0], 0.035, 0.05, 8).tube([0.36, 0.13, 0.18], [0.34, 0.3, 0.05], 0.015, 0.015, 4).tube([0.36, 0.13, -0.18], [0.34, 0.3, -0.05], 0.015, 0.015, 4);
    s.within(mul(&moved([0.1, 0.48, 0.1]), &turned(2, -roll * 8.0)), |s| { s.paint(BRASS).wheel(0.1, 0.03, 5); });
    s.paint(DARK_WOOD).block([-0.2, 0.2, 0.0], [0.26, 0.16, 0.24]);
    s.paint(SHEET_ROOF).block([-0.14, 0.75, 0.0], [0.48, 0.025, 0.36]);
    s.paint(BRASS);
    for (x, z) in [(-0.34, -0.15), (-0.34, 0.15), (0.06, -0.15), (0.06, 0.15)] {
        s.post([x, 0.34, z], 0.41, 0.01, 4);
    }
    s.within(mul(&moved([-0.22, 0.3, 0.0]), &sized([0.85; 3])), |s| super::actors::person(s, 1, 300, 0.0));
}
