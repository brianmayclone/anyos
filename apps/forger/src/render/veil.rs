//! Light high in the sky on a few clear nights of the cold months. Everybody
//! in a world sees it at the same time, since it follows from the season.

use crate::math::*;

/// Parts of a year that are chosen on their own, and one of how many has it.
const PARTS: f32 = 96.0;
const ONE_OF: u32 = 4;
/// Around the still lake the night stays as it is.
const QUIET: f32 = 700.0;
/// Seconds until it has come or gone.
const COMES: f32 = 14.0;

pub struct Night {
    pub seed: u32,
    pub season: f32,
    pub hour: f32,
    pub cold: f32,
    pub cloud: f32,
    /// How far the lake is, if there is one.
    pub lake: Option<f32>,
}

/// Whether it can be seen in this part of the year.
pub fn chosen(seed: u32, season: f32) -> bool {
    let part = (season * PARTS * 0.25) as u32;
    crate::land::mix(seed ^ part.wrapping_mul(0x9E37_79B1)) % ONE_OF == 0
}

impl Night {
    /// How bright it gets, 0 to 1.
    pub fn goal(&self) -> f32 {
        if !chosen(self.seed, self.season) || self.lake.is_some_and(|far| far < QUIET) {
            return 0.0;
        }
        // From nine in the evening to four, brightest around midnight.
        let since = (self.hour + 24.0 - 21.0) % 24.0;
        let dark = (since.min(7.0 - since) * 0.8).clamp(0.0, 1.0);
        let clear = ((0.5 - self.cloud) * 4.0).clamp(0.0, 1.0);
        dark * clear * ((self.cold - 0.4) * 2.5).clamp(0.0, 1.0)
    }
}

pub fn step(shown: &mut f32, night: &Night, dt: f32) {
    // Whoever comes to the lake at once must not bring it along.
    if night.lake.is_some_and(|far| far < QUIET * 0.8) {
        *shown = 0.0;
        return;
    }
    *shown += (night.goal() - *shown).clamp(-dt / COMES, dt / COMES);
}

/// Strength and time for the shader, see `SKY_LINEAR`. The time begins anew
/// where all its waves do.
pub fn light(shown: f32, now: u32) -> [f32; 2] {
    [smooth(shown), (now % 125_664) as f32 * (core::f32::consts::TAU / 125_664.0)]
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

/// Where a walk of this way from the lake ends.
pub fn away(lake: Option<[i32; 3]>, eye: V3) -> Option<f32> {
    lake.map(|p| length([p[0] as f32 - eye[0], 0.0, p[2] as f32 - eye[2]]))
}

#[test]
fn it_is_rare_and_never_at_the_lake() {
    let night = |season, lake| Night { seed: 7, season, hour: 0.5, cold: 1.0, cloud: 0.1, lake };
    let all: [f32; 24] = core::array::from_fn(|i| 3.0 + (i as f32 + 0.5) / 24.0);
    let some = all.iter().filter(|s| chosen(7, **s)).count();
    let many: usize = (0..200).map(|seed| all.iter().filter(|s| chosen(seed, **s)).count()).sum();
    assert!(some < 14 && (900..1500).contains(&many), "{some} {many}");
    let season = (0..24).map(|i| all[i]).find(|s| chosen(7, *s)).unwrap();
    assert_eq!(night(season, None).goal(), 1.0);
    assert_eq!(night(season, Some(300.0)).goal(), 0.0);
    assert!(Night { hour: 13.0, ..night(season, None) }.goal() == 0.0 && Night { cold: 0.0, ..night(season, None) }.goal() == 0.0);
    let mut shown = 0.0;
    (0..600).for_each(|_| step(&mut shown, &night(season, Some(2000.0)), 1.0 / 30.0));
    assert_eq!(shown, 1.0);
    step(&mut shown, &night(season, Some(100.0)), 1.0 / 30.0);
    assert_eq!(shown, 0.0);
    assert_eq!(away(Some([3, 50, 4]), [0.0; 3]), Some(5.0));
}
