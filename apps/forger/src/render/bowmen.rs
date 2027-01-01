//! Bows that bend, strings that go back to the cheek, and arrows on their
//! way, in a wall or in an animal.

use super::flesh::Stand;
use super::movers::Movers;
use crate::archery::{place, Archery};
use crate::block;
use crate::life::Life;
use crate::math::*;
use crate::textures::{DARK, FLAME, METAL, WOOL};

/// Somebody with a bow: eye, direction and how far the string is back.
pub type Bowman = (V3, V3, f32);

/// -z looks along a direction, also a steep one.
pub(super) fn along(way: V3) -> Turn {
    let way = normalize(way);
    let way = if way[0].abs() + way[2].abs() < 0.01 { normalize([0.01, way[1], 0.0]) } else { way };
    let right = normalize(cross(way, [0.0, 1.0, 0.0]));
    Turn([right, cross(right, way), scale(way, -1.0)])
}

impl Movers {
    pub(super) fn archers(&mut self, archery: &Archery, life: &Life, bowmen: &[Bowman]) {
        for a in &archery.arrows {
            if let Some((tip, way)) = place(a, life) {
                let far = length(sub(tip, self.eye));
                // Never thinner than the picture can show.
                self.arrow(tip, &along(way), a.burns, (far * 0.0009).max(0.006));
            }
        }
        for &(eye, look, pull) in bowmen {
            self.longbow(eye, look, pull);
        }
    }

    fn arrow(&mut self, tip: V3, turn: &Turn, burns: bool, thin: f32) {
        let at = |x: f32, y: f32, z: f32| add(tip, turn.apply([x, y, z]));
        let on = Stand { pos: tip, turn: Turn(turn.0), size: 1.0, hurt: false, sides: 6 };
        self.tube(&on, &[([0.0, 0.0, 0.05], thin, thin), ([0.0, 0.0, 0.72], thin, thin)], block::WOOD_PLANKS, 0.0);
        self.tube(&on, &[([0.0, 0.0, 0.0], 0.002, 0.002), ([0.0, 0.0, 0.045], 0.016, 0.007), ([0.0, 0.0, 0.07], 0.008, 0.008)], if burns { FLAME } else { METAL }, 0.0);
        for k in 0..3 {
            let (s, c) = sin_cos(k as f32 * 2.094 + 0.5);
            crate::mesh::beam(&mut self.vertices, at(c * 0.008, s * 0.008, 0.56), at(c * 0.01, s * 0.01, 0.7), 0.0035, 0.007, if k == 0 { DARK } else { WOOL });
        }
    }

    fn longbow(&mut self, eye: V3, look: V3, pull: f32) {
        let turn = along(look);
        // Low beside the body at rest, before the eye when drawn.
        let grip = add(scale([0.3, -0.36, -0.72], 1.0 - pull), scale([0.13, -0.13, -0.78], pull));
        let lean = 0.5 - pull * 0.28;
        let (s, c) = sin_cos(lean);
        // Along the bow, seen by its archer.
        let on = Stand { pos: eye, turn, size: 1.0, hurt: false, sides: 8 };
        let point = |up: f32, back: f32| add(grip, [up * s, up * c, back]);
        let bend = 0.1 + pull * 0.17;
        let reach = 0.62 - pull * 0.05;
        for side in [-1.0f32, 1.0] {
            let limb = |t: f32| (point(side * reach * t, bend * t * t - if t > 0.85 { (t - 0.85) * 0.25 } else { 0.0 }), 0.017 - t * 0.009, 0.02 - t * 0.009);
            self.tube(&on, &[limb(0.05), limb(0.3), limb(0.55), limb(0.78), limb(0.92), limb(1.0)], block::WOOD_PLANKS, 0.0);
            let nock = add(point(0.0, bend + pull * 0.2), [0.0; 3]);
            let (from, to) = (limb(0.97).0, nock);
            let world = |p: V3| add(eye, on.turn.apply(p));
            crate::mesh::beam(&mut self.vertices, world(from), world(to), 0.0018, 0.0036, WOOL);
        }
        self.tube(&on, &[point(-0.075, 0.0), point(-0.04, 0.0), point(0.04, 0.0), point(0.075, 0.0)].map(|p| (p, 0.021, 0.025)), DARK, 0.0);
        if pull > 0.0 {
            // The arrow lies on the string and points where one looks.
            let tip = add(eye, on.turn.apply(add(point(0.0, bend + pull * 0.2 - 0.72), [-0.018, 0.0, 0.0])));
            let turn = Turn(on.turn.0);
            self.arrow(tip, &turn, false, 0.006);
        }
    }
}
