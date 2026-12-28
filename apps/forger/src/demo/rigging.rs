//! An overhead line, its power and a train, built from the bag: every part is
//! made, taken in hand and put down where the player looks.

use alloc::vec::Vec;

use crate::block::*;
use crate::inventory::RECIPES;
use crate::math::*;
use crate::physics::{rail, Cell};
use crate::state::GameState;

/// Things done in a second.
const HASTE: usize = 5;
/// How long all of it takes at most, in seconds.
pub const TAKES: u32 = 24;

enum Job {
    /// Put this into a free cell.
    Put(Id, Cell),
    /// A vehicle for these rails, looking towards the first side.
    Car(Id, Cell, [i32; 2]),
    Stoke(Cell),
}

/// Everything in the order somebody would do it.
fn jobs(feet: &[Cell], [x, y, z]: Cell, generators: i32) -> Vec<Job> {
    let mut out: Vec<Job> = feet.iter().map(|c| Job::Put(GANTRY, *c)).collect();
    out.push(Job::Put(SUBSTATION, [x + 30, y, z - 6]));
    for i in 1..=generators + 1 {
        out.push(Job::Put(CABLE, [x + 30 + i, y, z - 6]));
        if i > 1 {
            out.push(Job::Put(GENERATOR, [x + 30 + i, y, z - 7]));
            out.push(Job::Stoke([x + 30 + i, y, z - 7]));
        }
    }
    for (i, kind) in [EXPRESS, SALOON, SALOON, SALOON, EXPRESS].into_iter().enumerate() {
        out.push(Job::Car(kind, [x + 22 - i as i32 * 4, y, z], if i == 4 { [-1, 0] } else { [1, 0] }));
    }
    out
}

/// Make enough of something from what the recipe asks for.
fn make(s: &mut GameState, id: Id, count: u16) {
    let Some(index) = RECIPES.iter().position(|r| r.product == id) else { return };
    while s.inventory.count(id) < count {
        RECIPES[index].needs.iter().for_each(|&(need, n)| s.inventory.gain(need, n));
        if !s.inventory.craft(index, true, u32::MAX) {
            return anyos_std::println!("forger: rigging cannot make {}", name(id));
        }
    }
}

/// Take something in hand and use it on the middle of a cell's face.
fn on(s: &mut GameState, id: Id, from: V3, to: V3) {
    s.inventory.bind(id);
    crate::game::sync_selected_block(&s.inventory, &mut s.player);
    super::errands::look(s, from, to);
    crate::input::place_targeted_block(s);
}

/// Do it. True if it is there afterwards.
fn work(s: &mut GameState, job: &Job) -> bool {
    let top = |[x, y, z]: Cell| [x as f32 + 0.5, y as f32 - 0.02, z as f32 + 0.5];
    let is = |s: &GameState, [x, y, z]: Cell| item(s.sim.world.get_block(x, y, z));
    match *job {
        Job::Put(id, at) => {
            make(s, id, 1);
            on(s, id, add(top(at), [0.0, 1.3, 1.3]), top(at));
            is(s, at) == id
        }
        Job::Stoke(at) => {
            s.inventory.gain(COAL_ORE, 8);
            on(s, COAL_ORE, add(top(at), [0.0, 1.3, 1.3]), add(top(at), [0.0, 0.5, 0.0]));
            fuel(s.sim.world.get_block(at[0], at[1], at[2])) == Some(TANK)
        }
        Job::Car(kind, at, [dx, dz]) => {
            make(s, kind, 1);
            let cars = |s: &GameState| s.sim.rails.trains.iter().map(|t| t.cars.len()).sum::<usize>();
            let before = cars(s);
            // A player tries a rail further if the next car does not couple.
            for back in 0..3 {
                let Some(at) = Some([at[0] - back, at[1], at[2]]).filter(|c| rail::shape(&s.sim.world, *c).is_some()) else { continue };
                let on_rail = [at[0] as f32 + 0.5, at[1] as f32 + 0.05, at[2] as f32 + 0.5];
                let kept = s.sim.rails.trains.clone();
                on(s, kind, add(on_rail, [-1.2 * dx as f32, 1.0, -1.2 * dz as f32]), on_rail);
                if cars(s) > before && s.sim.rails.trains.len() == 1 {
                    return true;
                }
                if cars(s) > before {
                    s.inventory.gain(kind, 1);
                }
                s.sim.rails.trains = kept;
            }
            false
        }
    }
}

/// Go on with the work of one second.
pub fn act(s: &mut GameState, feet: &[Cell], home: Cell, generators: i32, second: u32) {
    let all = jobs(feet, home, generators);
    for job in all.iter().skip(second as usize * HASTE).take(HASTE) {
        if !work(s, job) {
            let (what, at) = match job {
                Job::Put(id, at) | Job::Car(id, at, _) => (name(*id), at),
                Job::Stoke(at) => ("Coal", at),
            };
            anyos_std::println!("forger: rigging failed: {} at {:?}", what, at);
        }
    }
    if second + 1 == TAKES {
        let w = &s.sim.world;
        anyos_std::println!("forger: rigging done of {} parts: {} masts, {} substations, {} trains", all.len(), w.gantries.len(), w.feeders.len(), s.sim.rails.trains.len());
    }
}
