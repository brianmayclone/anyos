//! What there is to do for somebody new: one task after the other, from the
//! first tree to a lamp that burns by a circuit.

use crate::block;

/// What the tasks look at.
pub struct Facts<'a> {
    pub count: &'a dyn Fn(block::Id) -> u16,
    /// A workbench stands close by.
    pub bench: bool,
    /// Kind of the place somebody stands in.
    pub place: Option<crate::land::Kind>,
    pub height: f32,
    /// Favours done for people of the villages.
    pub favours: u16,
    /// Places of a map somebody has gone to.
    pub places: u16,
    /// A lamp under power is near.
    pub lamp: bool,
    /// A water wheel turns close by.
    pub wheel: bool,
    /// Drives a steam engine.
    pub steam: bool,
    /// On a craft.
    pub rides: bool,
    /// Topics found out.
    pub known: u32,
    /// A village has electric light, and a reactor gives power.
    pub town: bool,
    pub reactor: bool,
    /// Kilowatts of the best Tokamak, and villages with light.
    pub ring: f32,
    pub towns: usize,
}

pub struct Goal {
    pub name: &'static str,
    pub hint: &'static str,
    reached: fn(&Facts) -> bool,
}

pub static GOALS: [Goal; 23] = [
    Goal { name: "The first tree", hint: "Hold the left button on a trunk and collect a log.", reached: |f| (f.count)(block::WOOD_LOG) > 0 },
    Goal { name: "Planks", hint: "Open the supplies with E and make planks from a log.", reached: |f| (f.count)(block::WOOD_PLANKS) > 0 },
    Goal { name: "A workbench", hint: "Make a workbench from planks and put it down with the right button.", reached: |f| f.bench },
    Goal { name: "Light for the night", hint: "Make a torch. Husks keep away from light at night.", reached: |f| (f.count)(block::TORCH) > 0 },
    Goal { name: "Bricks", hint: "Dig stone and make bricks beside the workbench.", reached: |f| (f.count)(block::BRICK) > 0 },
    Goal { name: "Neighbours", hint: "Find a village. Its lanterns can be seen from afar at night.", reached: |f| f.place == Some(crate::land::Kind::Village) },
    Goal { name: "A favour", hint: "Speak to somebody in a village with the right button and bring what they ask for.", reached: |f| f.favours > 0 },
    Goal { name: "Iron", hint: "Look for iron in caves and on bare slopes.", reached: |f| (f.count)(block::IRON_ORE) > 0 },
    Goal { name: "Old walls", hint: "Find a ruined tower or a temple in the desert.", reached: |f| matches!(f.place, Some(crate::land::Kind::Tower | crate::land::Kind::Temple)) },
    Goal { name: "Electric light", hint: "Join a power cell, cables and a lamp.", reached: |f| f.lamp },
    Goal { name: "All aboard", hint: "Build a raft of planks on the water, put a helm on it and use it with the right button.", reached: |f| f.rides },
    Goal { name: "The summit", hint: "Climb a mountain up to the snow.", reached: |f| f.height > 118.0 },
    Goal { name: "A good friend", hint: "Do five favours in the villages.", reached: |f| f.favours >= 5 },
    Goal { name: "Full steam", hint: "Lay rails, put a steam engine on them, give it coal and drive it.", reached: |f| f.steam },
    Goal { name: "The old map", hint: "Friends in the villages and old chests have maps. Open yours with M and go to a cross.", reached: |f| f.places > 0 },
    Goal { name: "The force of the river", hint: "Hang a water wheel over a river, beside its bank. A cable or a mast at its axle takes the power.", reached: |f| f.wheel },
    Goal { name: "First insight", hint: "Make a research desk and find out something about metals.", reached: |f| f.known > 0 },
    Goal { name: "The glowing stone", hint: "Make a radiation counter. Deep below it clicks faster where something hides in the rock.", reached: |f| (f.count)(block::PITCH) > 0 },
    Goal { name: "Light for the neighbours", hint: "Lead a line to a village and give it more power than your own lamps need.", reached: |f| f.town },
    Goal { name: "The chain", hint: "Build a reactor: core, control panel, pumps in the water, turbines and a thick hull of concrete.", reached: |f| f.reactor },
    Goal { name: "All that can be known", hint: "Finish every topic at the research desk.", reached: |f| f.known.count_ones() >= 16 },
    Goal { name: "A sun in a ring", hint: "Build a Tokamak: a ring of vessels around its heart, coils on it, coolers, heaters and water. Light it.", reached: |f| f.ring > 1000.0 },
    Goal { name: "Light for the whole land", hint: "Give five villages electric light at the same time.", reached: |f| f.towns >= 5 },
];

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Goals {
    /// One bit each.
    pub done: u32,
    pub favours: u16,
    pub places: u16,
}

impl Goals {
    /// The task on the picture, `None` when all are done.
    pub fn next(&self) -> Option<&'static Goal> {
        (0..GOALS.len()).find(|i| self.done >> i & 1 == 0).map(|i| &GOALS[i])
    }

    /// Note what has been reached. The names of the new ones come out.
    pub fn check(&mut self, facts: &Facts) -> impl Iterator<Item = &'static str> {
        let before = self.done;
        for (i, goal) in GOALS.iter().enumerate() {
            if (goal.reached)(facts) {
                self.done |= 1 << i;
            }
        }
        let new = self.done & !before;
        (0..GOALS.len()).filter(move |i| new >> i & 1 == 1).map(|i| GOALS[i].name)
    }
}
