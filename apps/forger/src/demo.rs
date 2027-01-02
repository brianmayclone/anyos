//! Scenes of the showcase, for pictures and measurements.

use crate::state::GameState;

/// The game itself, for scenes that need a server or more guests.
#[cfg(feature = "scenes")]
pub const FORGER: &str = "/Applications/Forger.app/Forger";

mod camera;
pub mod express;
pub mod lastrail;
pub mod rails;
mod rigging;
pub mod scenes;
pub mod study;
mod pasture;
pub mod worth;

// Only for pictures and tests, not in the game people get.
#[cfg(feature = "scenes")]
pub mod apprentice;
#[cfg(feature = "scenes")]
pub mod bedside;
#[cfg(feature = "scenes")]
pub mod blaze;
#[cfg(feature = "scenes")]
mod builder;
#[cfg(feature = "scenes")]
pub mod burrow;
#[cfg(feature = "scenes")]
pub mod cape;
#[cfg(feature = "scenes")]
pub mod casting;
#[cfg(feature = "scenes")]
pub mod cave;
#[cfg(feature = "scenes")]
pub mod chapel;
#[cfg(feature = "scenes")]
pub mod karst;
#[cfg(feature = "scenes")]
pub mod checks;
#[cfg(feature = "scenes")]
pub mod chemistry;
#[cfg(feature = "scenes")]
pub mod coal;
#[cfg(feature = "scenes")]
pub mod coal_yard;
#[cfg(feature = "scenes")]
pub mod collapse;
#[cfg(feature = "scenes")]
pub mod crowd;
#[cfg(feature = "scenes")]
pub mod crypt;
#[cfg(feature = "scenes")]
pub mod debts;
#[cfg(feature = "scenes")]
pub mod diving;
#[cfg(feature = "scenes")]
pub mod errands;
#[cfg(feature = "scenes")]
pub mod farm;
#[cfg(feature = "scenes")]
pub mod fishing;
#[cfg(feature = "scenes")]
#[path = "demo/cove.rs"]
pub mod cove;
#[cfg(feature = "scenes")]
pub mod flood;
#[cfg(feature = "scenes")]
pub mod fog;
#[cfg(feature = "scenes")]
pub mod garden;
#[cfg(feature = "scenes")]
pub mod meadow;
#[cfg(feature = "scenes")]
pub mod glasshouse;
#[cfg(feature = "scenes")]
pub mod guests;
#[cfg(feature = "scenes")]
pub mod hands;
pub mod samples;
pub mod wade;
pub mod tread;
pub mod veil;
pub mod treesnow;
#[cfg(feature = "scenes")]
pub mod home;
#[cfg(feature = "scenes")]
pub mod hull;
#[cfg(feature = "scenes")]
pub mod hunt;
#[cfg(feature = "scenes")]
pub mod ice;
#[cfg(feature = "scenes")]
pub mod light;
#[cfg(feature = "scenes")]
pub mod line;
#[cfg(feature = "scenes")]
pub mod litter;
#[cfg(feature = "scenes")]
pub mod mine;
#[cfg(feature = "scenes")]
pub mod night;
#[cfg(feature = "scenes")]
pub mod northway;
#[cfg(feature = "scenes")]
pub mod peaks;
#[cfg(feature = "scenes")]
pub mod skyline;
#[cfg(feature = "scenes")]
pub mod places;
#[cfg(feature = "scenes")]
pub mod plant;
#[cfg(feature = "scenes")]
mod plant_yard;
#[cfg(feature = "scenes")]
pub mod portraits;
#[cfg(feature = "scenes")]
pub mod prints;
#[cfg(feature = "scenes")]
pub mod ride;
#[cfg(feature = "scenes")]
pub mod ring;
#[cfg(feature = "scenes")]
mod ring_yard;
#[cfg(feature = "scenes")]
pub mod rolling;
#[cfg(feature = "scenes")]
pub mod sandbox;
#[cfg(feature = "scenes")]
pub mod second;
#[cfg(feature = "scenes")]
pub mod shadows;
#[cfg(feature = "scenes")]
pub mod siege;
#[cfg(feature = "scenes")]
pub mod spiders;
#[cfg(feature = "scenes")]
pub mod stone;
#[cfg(feature = "scenes")]
pub mod storm;
#[cfg(feature = "scenes")]
pub mod sun;
#[cfg(feature = "scenes")]
pub mod together;
#[cfg(feature = "scenes")]
pub mod tour;
#[cfg(feature = "scenes")]
pub mod village;
#[cfg(feature = "scenes")]
pub mod way;
#[cfg(feature = "scenes")]
pub mod volcano;
#[cfg(feature = "scenes")]
pub mod wildfire;
#[cfg(feature = "scenes")]
pub mod wolves;
#[cfg(feature = "scenes")]
pub mod works;
#[cfg(feature = "scenes")]
pub mod yards;
#[cfg(feature = "scenes")]
pub mod more;

/// A scene and how far it is.
pub struct Demo {
    tower: [i32; 3],
    begin: u32,
    stage: u32,
    scene: Scene,
    /// Only set the scene. Mouse and keys do the rest.
    pub by_hand: bool,
    /// Happens once after so many seconds, in place of a picture's work.
    after: Option<(u32, fn(&mut GameState))>,
    /// What happens on arrival at a stop of the tour, and where.
    arrive: Option<(fn(&mut GameState, [i32; 3], u32), [i32; 3])>,
    /// Goes on beside the scene.
    beside: Option<fn(&mut GameState, u32)>,
}

/// What happens in a scene.
enum Scene {
    /// From one place to the next.
    Tour(alloc::vec::Vec<Stop>),
    /// Nothing happens here.
    Look,
    /// Somebody acts.
    Acts(alloc::boxed::Box<dyn FnMut(&mut Demo, &mut GameState, Beat)>),
}

/// When a picture is drawn.
#[derive(Clone, Copy)]
struct Beat {
    now: u32,
    /// Since the scene began.
    ms: u32,
    second: u32,
}

impl Scene {
    /// At every picture.
    fn always(work: impl FnMut(&mut Demo, &mut GameState, Beat) + 'static) -> Scene {
        Scene::Acts(alloc::boxed::Box::new(work))
    }

    /// At every picture, and told whether the second is a new one. Seconds
    /// that passed without a picture are made up for.
    fn each(mut work: impl FnMut(&mut GameState, u32, bool) + 'static) -> Scene {
        Scene::always(move |demo, s, beat| demo.each(beat.second, |second, new| work(s, second, new)))
    }

    /// Once in every second, none left out.
    fn steps(mut work: impl FnMut(&mut GameState, u32) + 'static) -> Scene {
        Scene::always(move |demo, s, beat| {
            if beat.second != demo.stage {
                demo.missed(beat.second).for_each(|second| work(s, second));
            }
        })
    }

    /// Like `each`, but seconds without a picture are gone.
    fn fresh(mut work: impl FnMut(&mut GameState, u32, bool) + 'static) -> Scene {
        Scene::always(move |demo, s, beat| {
            work(s, beat.second, beat.second != demo.stage);
            demo.stage = beat.second;
        })
    }
}

/// Where to stand and what to look at.
#[derive(PartialEq, Clone, Copy)]
pub struct Stop {
    from: [f32; 3],
    to: [f32; 3],
}

impl Demo {
    fn of(scene: Scene) -> Demo {
        Demo { tower: [0; 3], begin: anyos_std::sys::uptime_ms(), stage: u32::MAX, scene, by_hand: false, after: None, arrive: None, beside: None }
    }

    /// Begin at a later stop of a tour.
    pub fn skip(&mut self, stops: u32) {
        self.begin = self.begin.wrapping_sub(stops * 4000);
    }

    /// Four seconds at every stop.
    fn travel(&mut self, s: &mut GameState, stops: &[Stop], second: u32) {
        let stage = second / 4 % stops.len().max(1) as u32;
        let Some(&stop) = stops.get(stage as usize).filter(|_| stage != self.stage) else { return };
        self.stage = stage;
        if let Some((arrive, place)) = self.arrive {
            arrive(s, place, stage);
        }
        s.player.set_flying(true);
        s.player.move_to(stop.from[0], stop.from[1], stop.from[2]);
        let way = crate::math::sub(stop.to, stop.from);
        let level = crate::math::length([way[0], 0.0, way[2]]);
        s.player.yaw = crate::math::atan2(way[0], -way[2]);
        s.player.pitch = crate::math::atan2(-way[1], level);
    }

    /// The seconds since the last picture. A slow one takes longer than a
    /// second, and no step of a scene may be left out then.
    fn missed(&mut self, second: u32) -> core::ops::RangeInclusive<u32> {
        let first = self.stage.wrapping_add(1);
        self.stage = second;
        first..=second
    }

    /// Work on every second since the last picture, or once more on the same.
    fn each(&mut self, second: u32, mut work: impl FnMut(u32, bool)) {
        if second == self.stage {
            return work(second, false);
        }
        self.missed(second).for_each(|second| work(second, true));
    }

    pub fn play(&mut self, s: &mut GameState, now: u32) {
        let second = now.wrapping_sub(self.begin) / 1000;
        if let Some(beside) = self.beside {
            beside(s, second);
        }
        if let Some((_, work)) = self.after.filter(|(at, _)| second >= *at) {
            self.after = None;
            return work(s);
        }
        // It works on the rest of the scene meanwhile.
        let mut scene = core::mem::replace(&mut self.scene, Scene::Look);
        match &mut scene {
            Scene::Tour(stops) => self.travel(s, stops, second),
            Scene::Look => {}
            Scene::Acts(work) => work(self, s, Beat { now, ms: now.wrapping_sub(self.begin), second }),
        }
        self.scene = scene;
    }

}
