//! A shared calendar, independent of which island the player is looking at.
//! House consumption is in thousandths of an item per half minute.
use super::{Good, Kind, World};
use super::people::needs;

pub const LENGTH: u64 = 600_000;
pub const NAMES: [&str; 4] = ["Frühling", "Sommer", "Herbst", "Winter"];

pub fn demand(index: u64, good: Good, base: u32, people: u16) -> u32 {
    let amount = u32::from(people) * base;
    match (index % 4, good) {
        (1, Good::Water) => amount * 11 / 10,
        (3, Good::Briquette) => (amount * 5).div_ceil(4),
        _ => amount,
    }
}

impl World {
    pub fn season_index(&self) -> u64 {
        self.now.saturating_sub(self.season_origin) / LENGTH
    }

    pub fn season_elapsed(&self) -> u64 {
        self.now.saturating_sub(self.season_origin) % LENGTH
    }

    pub fn season_speed(&self) -> u16 {
        [1150, 1000, 1100, 1000][self.season_index() as usize % 4]
    }

    /// Current production and consumption at today's staffing, in thousandths
    /// per minute. All depots on an island draw from a single inventory.
    pub fn forecast(&self, good: Good, season: u64) -> (u64, u64) {
        let (mut made, mut used) = (0, 0);
        for (n, b) in self.all() {
            if b.kind == Kind::House {
                if let Some(&(_, base)) = needs(b.level).iter().find(|t| t.0 == good) {
                    used += 2 * u64::from(demand(season, good, base, b.people));
                }
            } else if let Some(work) = b.work.filter(|_| b.on) {
                let Some(r) = self.recipe(n) else { continue };
                let rate = |items: &[(Good, u16)]| {
                    let count = items.iter().find(|t| t.0 == good).map_or(0, |t| u64::from(t.1));
                    count * 60_000 * u64::from(work.rate) / u64::from(r.ms.max(1))
                };
                made += rate(r.gives);
                used += rate(r.takes);
            }
        }
        (made, used)
    }
}
