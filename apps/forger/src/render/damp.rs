//! How wet each figure is. Rain reaches nobody below a roof, and whoever comes
//! in from it or out of the water dries slowly.

use alloc::collections::BTreeMap;

use super::motion::Whose;
use crate::block;
use crate::math::*;
use crate::world::World;

/// Parts of its wetness a figure loses in a second, and gets in the rain.
const DRIES: f32 = 0.025;
const SOAKS: f32 = 0.2;

#[derive(Default)]
pub struct Damp {
    of: BTreeMap<Whose, (f32, bool)>,
    /// How wet the land is, for everybody nothing is known about.
    pub land: f32,
    /// And the one who looks, for the own hands.
    pub own: f32,
}

impl Damp {
    pub fn of(&self, whose: Whose) -> f32 {
        self.of.get(&whose).map_or(self.land, |d| d.0)
    }

    /// Call it once for each figure in a picture, and then `done`.
    pub fn step(&mut self, whose: Whose, open: bool, swims: bool, dt: f32) {
        let aim = if swims { 1.0 } else if open { self.land } else { 0.0 };
        let was = self.of.get(&whose).map_or(aim, |d| d.0);
        let now = if swims { 1.0 } else if was < aim { (was + SOAKS * dt).min(aim) } else { (was - DRIES * dt).max(aim) };
        self.of.insert(whose, (now, true));
    }

    /// Forget who is gone.
    pub fn done(&mut self) {
        self.of.retain(|_, d| core::mem::replace(&mut d.1, false));
    }
}

/// Whether rain falls on a head here. Leaves let it through.
pub fn open(world: &World, at: V3, tall: f32) -> bool {
    let [x, y, z] = cell([at[0], at[1] + tall, at[2]]);
    !(y..=world.top(x, z)).any(|y| {
        let id = world.get_block(x, y, z);
        block::is_solid(id) && !block::is_leaves(id) && !block::is_furniture(id)
    })
}

/// Whether the water reaches up to the middle of a body.
pub fn soaked(world: &World, at: V3, tall: f32) -> bool {
    let [x, y, z] = cell([at[0], at[1] + tall * 0.5, at[2]]);
    world.get_block(x, y, z) == block::WATER
}

#[test]
fn whoever_comes_in_from_the_rain_dries_slowly() {
    let (me, other) = (Whose::Person(1), Whose::Creature(2));
    let mut damp = Damp { land: 0.8, ..Damp::default() };
    damp.step(me, true, false, 0.1);
    damp.step(other, false, false, 0.1);
    damp.done();
    assert_eq!([damp.of(me), damp.of(other), damp.of(Whose::Still)], [0.8, 0.0, 0.8]);
    for _ in 0..100 {
        damp.step(me, false, false, 0.1);
        damp.done();
    }
    assert!((0.5..0.6).contains(&damp.of(me)), "{}", damp.of(me));
    assert_eq!(damp.of(other), 0.8, "forgotten");
    damp.land = 0.0;
    damp.step(me, true, true, 0.1);
    assert_eq!(damp.of(me), 1.0);
    for _ in 0..500 {
        damp.step(me, true, false, 0.1);
    }
    assert_eq!(damp.of(me), 0.0);
}
