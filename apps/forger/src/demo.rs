//! Scenes of the showcase, for pictures and measurements.

use crate::state::GameState;

/// The game itself, for scenes that need a server or more guests.
pub const FORGER: &str = "/Applications/Forger.app/Forger";

#[path = "demo/scenes.rs"]
pub mod scenes;
pub mod lastrail;
pub mod light;
#[path = "demo/siege.rs"]
pub mod siege;
#[path = "demo/shadows.rs"]
pub mod shadows;
#[path = "demo/night.rs"]
pub mod night;
#[path = "demo/together.rs"]
pub mod together;
#[path = "demo/crowd.rs"]
pub mod crowd;
#[path = "demo/fog.rs"]
pub mod fog;
#[path = "demo/bedside.rs"]
pub mod bedside;
#[path = "demo/flood.rs"]
pub mod flood;
#[path = "demo/stone.rs"]
pub mod stone;
#[path = "demo/northway.rs"]
pub mod northway;
#[path = "demo/worth.rs"]
pub mod worth;
pub mod home;
#[path = "demo/farm.rs"]
pub mod farm;
#[path = "demo/blaze.rs"]
pub mod blaze;
#[path = "demo/fishing.rs"]
pub mod fishing;
#[path = "demo/garden.rs"]
pub mod garden;
#[path = "demo/diving.rs"]
pub mod diving;
#[path = "demo/rolling.rs"]
pub mod rolling;
#[path = "demo/casting.rs"]
pub mod casting;
#[path = "demo/apprentice.rs"]
pub mod apprentice;
#[path = "demo/ring.rs"]
pub mod ring;
#[path = "demo/ring_yard.rs"]
mod ring_yard;
#[path = "demo/builder.rs"]
mod builder;
#[path = "demo/plant_yard.rs"]
mod plant_yard;
#[path = "demo/way.rs"]
pub mod way;
#[path = "demo/plant.rs"]
pub mod plant;
#[path = "demo/works.rs"]
pub mod works;
#[path = "demo/crypt.rs"]
pub mod crypt;
#[path = "demo/portraits.rs"]
pub mod portraits;
#[path = "demo/sandbox.rs"]
pub mod sandbox;
#[path = "demo/cave.rs"]
pub mod cave;
#[path = "demo/burrow.rs"]
pub mod burrow;
#[path = "demo/peaks.rs"]
pub mod peaks;
#[path = "demo/storm.rs"]
pub mod storm;
#[path = "demo/chapel.rs"]
pub mod chapel;
#[path = "demo/chemistry.rs"]
pub mod chemistry;
#[path = "demo/ice.rs"]
pub mod ice;
#[path = "demo/glasshouse.rs"]
pub mod glasshouse;
#[path = "demo/second.rs"]
pub mod second;
#[path = "demo/wolves.rs"]
pub mod wolves;
#[path = "demo/debts.rs"]
pub mod debts;
#[path = "demo/mine.rs"]
pub mod mine;
#[path = "demo/wildfire.rs"]
pub mod wildfire;
#[path = "demo/errands.rs"]
pub mod errands;
#[path = "demo/coal.rs"]
pub mod coal;
#[path = "demo/rigging.rs"]
mod rigging;
#[path = "demo/express.rs"]
pub mod express;
#[path = "demo/coal_yard.rs"]
pub mod coal_yard;
#[path = "demo/cape.rs"]
pub mod cape;
#[path = "demo/sun.rs"]
pub mod sun;
#[path = "demo/hunt.rs"]
pub mod hunt;
#[path = "demo/line.rs"]
pub mod line;
mod camera;
pub mod checks;
pub mod collapse;
pub mod guests;
pub mod hull;
pub mod litter;
pub mod prints;
pub mod rails;
pub mod ride;
pub mod tour;
pub mod village;
pub mod yards;

/// A scene and how far it is.
pub struct Demo {
    tower: [i32; 3],
    begin: u32,
    stage: u32,
    scene: Scene,
    /// Only set the scene. Mouse and keys do the rest.
    pub by_hand: bool,
    /// Save and load the world after so many seconds.
    pub reload_at: Option<u32>,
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
        Demo { tower: [0; 3], begin: anyos_std::sys::uptime_ms(), stage: u32::MAX, scene, by_hand: false, reload_at: None, arrive: None, beside: None }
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
        if self.reload_at.is_some_and(|at| second >= at) {
            self.reload_at = None;
            return Self::check_reload(s);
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

