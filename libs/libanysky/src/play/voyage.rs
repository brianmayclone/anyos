//! The way from one isle to another: the camera follows an airship into a
//! bank of clouds and leaves it above the other isle. Nobody sees through the
//! clouds how the world is exchanged. The station is reached by rocket.

use super::session::Session;
use crate::math::*;
use crate::rules::ships::Class;
use crate::rules::sites::Site;
use crate::rules::World;
use crate::sound::Effect;
use crate::view::camera::Camera;
use crate::view::letters::{Font, Letters};
use crate::view::light::Light;
use crate::view::plates::{Area, Plates, INK};
use crate::view::scene::Craft;
use crate::view::ship;
use crate::view::voyage::Passage;

/// Seconds until the clouds are all around, and from there to the end.
const OUT: f32 = 1.6;
const IN: f32 = 2.2;
/// From an isle to the thick of the clouds, in fields.
const FAR: f32 = 105.0;
/// A slow picture must not swallow the flight, and the first one of another
/// isle is slow.
const STEP: f32 = 0.05;

pub struct Voyage {
    to: u8,
    site: Site,
    craft: Craft,
    /// The way of the ship, and a place on it beside the isle.
    dir: V3,
    base: V3,
    /// How the camera looks at the ship: turn, tilt, distance.
    behind: [f32; 3],
    /// Where the camera was: place, turn, tilt, distance.
    from: (V3, f32, f32, f32),
    age: f32,
    /// The colour of the clouds, `None` before the first picture.
    mist: Option<V3>,
}

/// The angle next to `to` that `from` reaches on the shorter way round.
fn nearest(from: f32, to: f32) -> f32 {
    from + (fract((to - from) / TAU + 0.5) - 0.5) * TAU
}

impl Voyage {
    fn new(world: &World, cam: &Camera, to: u8) -> Voyage {
        let site = world.site_of(to);
        let (a, b) = (world.site.place().at, site.place().at);
        let mid = SIDE_MID;
        let rocket = site == Site::Orbit || world.site == Site::Orbit;
        let (craft, dir, base, behind) = if rocket {
            let up = if site == Site::Orbit { 1.0 } else { -1.0 };
            // Beside the isle, seen from outside.
            (Craft::Rocket, [0.0, up, 0.0], [mid + 22.0, 0.0, mid], [PI / 2.0, 0.10, 13.0])
        } else {
            let dir = normalize([(b[0] - a[0]) as f32, 0.0, (b[1] - a[1]) as f32]);
            // The ship that serves this line, if there is one.
            let own = world.ships.iter().flatten().find(|s| s.class != Class::Ferry && !s.new && s.ends.contains(&world.here) && s.ends.contains(&to));
            (Craft::Ship(own.map_or(0, ship::look)), dir, [mid, 10.5, mid], [atan2(-dir[0], -dir[2]) + 0.45, 0.20, 16.0])
        };
        Voyage { to, site, craft, dir, base, behind, from: (cam.at, cam.turn, cam.tilt, cam.far), age: 0.0, mist: None }
    }
    pub(super) fn site(&self) -> Site {
        self.site
    }
    /// 0 to 1 on the way out and on the way in.
    fn parts(&self) -> (f32, f32) {
        ((self.age / OUT).min(1.0), ((self.age - OUT) / IN).clamp(0.0, 1.0))
    }
    /// How far the ship is beyond the isle; before it the number is negative.
    fn along(&self) -> f32 {
        let (a, b) = self.parts();
        if b <= 0.0 {
            // A rocket is slower to get going.
            2.0 + (FAR - 2.0) * a * a * if self.craft == Craft::Rocket { a } else { 1.0 }
        } else {
            // It flies on while the camera stays with the isle.
            self.led() + 60.0 * smooth(0.15, 1.0, b)
        }
    }
    /// Where the camera would like to have the ship on the way in.
    fn led(&self) -> f32 {
        let left = 1.0 - self.parts().1;
        -FAR * left * left * left
    }
    fn place(&self, along: f32) -> V3 {
        add(self.base, scale(self.dir, along))
    }
    /// `home` is where the camera comes to rest over the new isle.
    fn look(&self, cam: &mut Camera, home: (V3, f32, f32, f32)) {
        let (a, b) = self.parts();
        let [turn, tilt, far] = self.behind;
        let heart = if self.craft == Craft::Rocket { 0.0 } else { 1.4 };
        let lift = |p: V3| [p[0], p[1] + heart, p[2]];
        let blend = |x: (V3, f32, f32, f32), y: (V3, f32, f32, f32), k: f32| (mix3(x.0, y.0, k), mix(x.1, nearest(x.1, y.1), k), mix(x.2, y.2, k), mix(x.3, y.3, k));
        let goal = if b <= 0.0 {
            blend(self.from, (lift(self.place(self.along())), turn, tilt, far), smooth(0.0, if self.craft == Craft::Rocket { 0.45 } else { 0.75 }, a))
        } else {
            blend((lift(self.place(self.led())), turn, tilt, far), home, smooth(0.12, 1.0, b))
        };
        cam.goal = goal;
        (cam.at, cam.turn, cam.tilt, cam.far) = goal;
    }
    /// 1 where nothing but cloud is to be seen.
    pub(super) fn veil(&self) -> f32 {
        let (a, b) = self.parts();
        if b <= 0.0 { smooth(0.70, 0.97, a) } else { 1.0 - smooth(0.03, 0.34, b) }
    }
    /// How near the engine of the airship is and how hard it works. A rocket
    /// has its own noise.
    pub(super) fn engine(&self) -> [f32; 2] {
        if self.craft == Craft::Rocket {
            return [0.0; 2];
        }
        let (a, b) = self.parts();
        // The camera comes up to it, stays close in the clouds and lets it go.
        let near = (0.45 + 0.55 * smooth(0.0, 0.6, a)) * (1.0 - smooth(0.25, 1.0, b));
        [near, smooth(0.0, 0.7, a) * (1.0 - 0.6 * smooth(0.05, 0.5, b))]
    }
    /// How much there is of the plates around the picture.
    pub(super) fn plates(&self) -> f32 {
        let (a, b) = self.parts();
        (1.0 - smooth(0.0, 0.18, a)).max(smooth(0.84, 1.0, b))
    }
    pub(super) fn passage(&self, world: &World, time: f32) -> Passage {
        let (_, b) = self.parts();
        Passage { craft: self.craft, dir: self.dir, base: self.base, along: self.along(), before: b > 0.0, clouds: world.site != Site::Orbit, time }
    }

    /// The clouds in front of everything and the name of the isle ahead.
    pub(super) fn draw(&self, letters: &Letters, p: &mut Plates, signal: bool) {
        let [w, h] = p.size;
        let c = if signal { [0.01, 0.06, 0.035] } else { self.mist.unwrap_or([0.5; 3]) };
        p.fill(Area::new(0.0, 0.0, w, h), [c[0], c[1], c[2], self.veil()]);
        let (a, b) = self.parts();
        let much = smooth(0.35, 0.60, a) * (1.0 - smooth(0.66, 0.84, b));
        if much <= 0.0 {
            return;
        }
        let begin = p.v.len();
        let (k, name) = (p.scale, self.site.place().name);
        let wide = letters.width(Font::Title, crate::words::t(name));
        let high = letters.height[Font::Title as usize];
        let plate = Area::new((w - wide) / 2.0 - 34.0 * k, h * 0.80, wide + 68.0 * k, high + 20.0 * k);
        p.name(plate);
        p.text(letters, Font::Title, [(w - wide) / 2.0, plate.y + 10.0 * k], INK, name);
        p.dim(begin, much);
    }
}

const SIDE_MID: f32 = crate::rules::island::SIDE as f32 / 2.0;

impl Session {
    /// Set out for another isle.
    pub(super) fn sail(&mut self, to: u8) {
        (self.chosen, self.tool, self.window, self.sought) = (None, None, None, None);
        if to == self.world.here || usize::from(to) >= self.world.isles.len() {
            return self.look_home();
        }
        let v = Voyage::new(&self.world, &self.cam, to);
        self.sound.play(if v.craft == Craft::Rocket { Effect::Rocket } else { Effect::Horn });
        self.voyage = Some(v);
    }
    /// Whether the player is between two isles.
    pub fn sails(&self) -> bool {
        self.voyage.is_some()
    }
    /// Be there at once.
    pub(super) fn land(&mut self) {
        let Some(v) = self.voyage.take() else { return };
        if self.world.here != v.to {
            self.world.visit(v.to);
        }
        self.look_home();
    }
    pub(super) fn fly(&mut self, dt: f32) {
        let Some(mut v) = self.voyage.take() else { return };
        let before = v.age;
        v.age += dt.min(STEP);
        if before < OUT && v.age >= OUT {
            // The last picture before the exchange shows nothing but cloud.
            v.age = OUT + 0.001;
            self.world.visit(v.to);
        }
        if v.age >= OUT + IN {
            return self.look_home();
        }
        // It may be night or storm over there, the clouds change softly.
        let light = Light::now(&self.world, false).steam(false);
        // In space there are none, those of the way fade into black.
        let light = if self.world.site == Site::Orbit { scale(light, 0.15) } else { light };
        v.mist = Some(v.mist.map_or(light, |m| mix3(m, light, (dt * 5.0).min(1.0))));
        let mut home = Camera::new();
        home.follow(&self.world);
        v.look(&mut self.cam, home.goal);
        self.voyage = Some(v);
    }
}
