//! Animate the portrait mesh from the same pose on the host and the client.

use super::{detail, movers::Movers, skin::Stand, stag::Deer, stance::Ground};
use crate::life::Creature;
use crate::math::{dot, length, sub};

impl Movers {
    /// Grounded, upright deer only. The caller supplies the visible floor.
    pub(super) fn live_stag(
        &mut self,
        c: &Creature,
        now: u32,
        height: &dyn Fn(f32, f32) -> f32,
        turf: bool,
        tight: bool,
    ) {
        let growth = c.growth();
        let size = growth * if c.farm.genes.female { 1.0 } else { 1.08 };
        let (pos, turn) = c.frame();
        let distance = length(sub(pos, self.eye)) / size;
        let on = Stand {
            pos,
            turn,
            size,
            hurt: c.hurt < 0.25,
            sides: detail::sides(distance),
        };
        let mut ground = Ground::sample(&on, height);
        ground.turf = turf;
        if tight {
            ground.grade = [0.; 2];
        }
        let deer = Deer {
            antlers: !c.farm.genes.female && c.farm.young <= 0.0,
            young: 2.0 * (1.0 - growth),
            alert: c.farm.alert,
        };
        let clock = (now % 628_318) as f32 * 0.001 + (c.id % 997) as f32 * 1.7;
        let walking = self.footing.swing(super::footing::Walker::Creature(c.id), c.stride, now);
        let wet = if self.sky.falls { 1.0 } else { 0.0 };
        let wind = dot(turn.0[0], [self.wind[0], 0.0, self.wind[1]]);
        // Stride is cumulative horizontal travel. Never rescale the whole
        // history by today's slope, or crossing a triangle would skip steps.
        self.deer_model(
            &on,
            clock,
            c.stride / size,
            walking,
            c.nod,
            wet,
            wind,
            &ground,
            deer,
        );
    }
}

#[test]
fn live_hooves_on_a_bank() {
    use crate::{
        life::{farm::YOUNG, Species},
        math::sub,
    };
    let mut m = Movers::default();
    let mut c = Creature::shown(3, Species::Deer, [1.5, 2., 2.5]);
    c.still = 1.;
    c.ahead = [0., 0., -1.];
    c.hurt = 1.;
    for young in [0., YOUNG] {
        c.farm.young = young;
        for degrees in [-40.0_f32, -25., -10., 10., 25., 40.] {
            let t = degrees.to_radians().tan();
            for (dx, dz) in [(t, 0.), (0., t)] {
                let height = |x: f32, z: f32| 2. + dx * (x - 1.5) + dz * (z - 2.5);
                m.vertices.clear();
                m.grains.clear();
                m.live_stag(&c, 500, &height, false, false);
                let mut low = [f32::INFINITY; 4];
                for (p, g) in m
                    .vertices
                    .chunks_exact(10)
                    .zip(m.grains.list.chunks_exact(super::living::GRAIN))
                {
                    if g[4..7] != [0.12, 0.08, 0.06] {
                        continue;
                    }
                    let [x, _, z] = sub([p[0], p[1], p[2]], c.pos);
                    if z < -0.55 * c.growth() {
                        continue;
                    }
                    let i = usize::from(x > 0.) + 2 * usize::from(z > 0.);
                    low[i] = low[i].min(p[1] - height(p[0], p[2]));
                }
                assert!(
                    low.iter().all(|l| l.abs() < 0.001),
                    "{degrees} {young} {low:?}"
                );
            }
        }
    }
}
