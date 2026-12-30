//! Keep at most two recordings, including the one fading away.
use super::recording::Recording;
use crate::math::{length, sub};
use crate::music::{Plan, Scene, Theme};
use crate::player::floor;
use crate::state::GameState;
use super::output::Output;

/// Milliseconds until a missing recording is looked for again. A browser
/// fetches it when it is asked for.
const AGAIN: u32 = 2000;

#[derive(Default)]
pub(super) struct Score {
    plan: Plan,
    selected: Option<Theme>,
    /// When a recording was looked for that is not there, or not yet.
    missing: Option<u32>,
    current: usize,
    tracks: [Option<Recording>; 2],
}

fn theme(s: &GameState, now: u32) -> Theme {
    if !s.in_world {
        return Theme::Menu;
    }
    let (x, y, z) = s.player.position();
    let w = &s.sim.world;
    let weather = &s.sim.weather;
    let town = w.site(floor(x), floor(z)).is_some_and(|site| {
        let [a, _, b] = site.pos;
        matches!(site.kind, crate::land::Kind::Village)
            && (x - a as f32).abs().max((z - b as f32).abs()) < 36.
    });
    Scene {
        menu: false,
        danger: s.shake > 0.1 || (s.vitals.survival && s.vitals.health < 20.),
        underground: w.natural(floor(x), floor(z)) > floor(y) + 4,
        snow: s.settings.weather && (weather.flakes > 0.3 || weather.snow > 0.35),
        rain: s.settings.weather && weather.fall > 0.2,
        village: town,
        train: s
            .sim
            .rails
            .seen
            .iter()
            .any(|car| car.speed.abs() > 0.25 && length(sub(car.pos, [x, y, z])) < 8.),
        dark: crate::rest::dark(crate::clock::hour(now)),
    }
    .theme()
}

/// The music steps back at the still lake.
fn hush(s: &GameState) -> f32 {
    let (x, y, z) = s.player.position();
    let Some(cove) = s.sim.world.lines.cove() else { return 1. };
    let far = length(sub(cove.pos.map(|v| v as f32), [x, y, z]));
    let t = ((far - 16.) / 50.).clamp(0., 1.);
    0.22 + 0.78 * t * t * (3. - 2. * t)
}

impl Score {
    pub fn tick(&mut self, s: &GameState, now: u32, available: bool, output: &Output) {
        if !available || !s.settings.music || s.settings.music_volume == 0 || s.settings.volume == 0
        {
            if self.selected.is_some() || self.tracks.iter().any(Option::is_some) {
                output.borrow_mut().music.stop();
                *self = Self::default();
            }
            return;
        }
        output.borrow_mut().music.volume = s.settings.music_volume as f32 / 100. * hush(s);
        let next = self.plan.select(now, theme(s, now));
        let again = self.missing.is_some_and(|tried| now.wrapping_sub(tried) >= AGAIN);
        if next != self.selected || again {
            self.selected = next;
            let file = next.and_then(|t| {
                let path = alloc::format!("/Applications/Forger.app/music/{}.ogg", t.file());
                Recording::new(anyos_std::fs::read_to_vec(&path).ok()?, true)
            });
            self.missing = (next.is_some() && file.is_none()).then_some(now);
            if let Some(recording) = file {
                self.current ^= 1;
                self.tracks[self.current] = Some(recording);
                output.borrow_mut().music.select(Some(self.current));
            } else {
                output.borrow_mut().music.select(None);
            }
        }
        for (i, track) in self.tracks.iter_mut().enumerate() {
            if !output.borrow_mut().music.active(i) {
                *track = None;
            } else if let Some(r) = track {
                let waiting = output.borrow_mut().music.left(i);
                if !r.fill(waiting, |pcm| output.borrow_mut().music.add(i, pcm)) {
                    *track = None;
                    if i == self.current {
                        output.borrow_mut().music.select(None);
                    }
                }
            }
        }
    }
}
