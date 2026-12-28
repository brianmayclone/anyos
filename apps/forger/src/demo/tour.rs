//! The regions of the land one after the other, and the weather of a year.

use super::{Demo, Scene, Stop};
use crate::state::GameState;

impl Demo {
    pub fn year() -> Demo {
        Demo::of(Scene::always(|demo, s, beat| demo.show_year(s, beat.second)))
    }

    pub fn tour(s: &GameState) -> Demo {
        use crate::land::{self, Kind, Region};
        let seed = s.sim.world.seed;
        let (x0, z0) = s.sim.world.start;
        let mut stops = alloc::vec::Vec::new();
        for kind in [Kind::Village, Kind::Temple, Kind::Tower] {
            let near = (0..13 * 13).map(|i| (i % 13 - 6, i / 13 - 6));
            let site = near.filter_map(|(x, z)| s.sim.world.site(x0 + x * 192, z0 + z * 192)).filter(|p| p.kind == kind);
            if let Some(p) = site.min_by_key(|p| (p.pos[0] - x0).abs() + (p.pos[2] - z0).abs()) {
                let [x, y, z] = p.pos.map(|v| v as f32);
                let far = if kind == Kind::Village { 30.0 } else { 19.0 };
                stops.push(Stop { from: [x + far * 0.55, y + far * 0.42, z + far], to: [x, y + 3.0, z] });
                if kind == Kind::Village {
                    stops.push(Stop { from: [x + 1.0, y + 2.7, z + 21.0], to: [x, y + 2.5, z] });
                }
            }
        }
        for region in [Region::North, Region::Mountains, Region::Desert, Region::Forest, Region::Meadow] {
            let spot = (0..4000i32).find_map(|i| {
                let (sin, cos) = crate::math::sin_cos(i as f32 * 0.37 % 6.283);
                let (x, z) = (x0 + (sin * i as f32 * 0.25) as i32, z0 + (cos * i as f32 * 0.25) as i32);
                let all = [(0, 0), (30, 0), (-30, 0), (0, -30), (0, -60)];
                let same = all.iter().all(|&(dx, dz)| land::column(seed, x + dx, z + dz, None, None).region == region);
                (same && s.sim.world.height(x, z) > 67).then_some((x, z))
            });
            if let Some((x, z)) = spot {
                let highest = (0..24).map(|i| s.sim.world.height(x, z - i)).max().unwrap_or(80);
                let y = highest as f32 + 8.0;
                stops.push(Stop { from: [x as f32 + 0.5, y, z as f32 + 0.5], to: [x as f32 + 6.0, y - 8.0, z as f32 - 32.0] });
            }
        }
        Demo::of(Scene::Tour(stops))
    }

    /// Every four seconds another season or weather.
    pub(super) fn show_year(&mut self, s: &mut GameState, second: u32) {
        use crate::weather::Kind::*;
        let days = [(0.5, Clear, 0.0, 0.0), (2.5, Clear, 0.0, 0.0), (2.6, Rain, 1.0, 0.0), (1.5, Storm, 1.0, 0.0), (3.5, Rain, 0.0, 0.8), (3.6, Clear, 0.0, 1.0)];
        let stage = second / 4 % days.len() as u32;
        if stage != self.stage {
            self.stage = stage;
            let (season, kind, wet, snow) = days[stage as usize];
            s.sim.weather.set(season, kind, wet, snow);
            s.sim.weather.settle();
        }
    }
}
