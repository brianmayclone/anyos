//! A helper builds what its master has shown, with material from the master.

use alloc::vec::Vec;

use super::learn::lesson::{aim, Part};
use super::learn::skill::Skill;
use super::learn::{Apprentice, Word};
use super::mind::{follow, go, hand_over, Others};
use super::{Creature, Deed, Order, Person, Wish};
use crate::block;
use crate::math::*;
use crate::physics::{centre, step, Cell, SIDES};
use crate::world::World;

const TRIES: u8 = 3;
/// Most it carries from the master at once.
const BUNDLE: u16 = 24;
/// Seconds it tries to come close to a part.
const PATIENCE: f32 = 7.0;
/// Seconds between two questions for the same thing.
const ASKS: f32 = 6.0;

/// A building on its way.
#[derive(Clone, Default)]
pub struct Job {
    parts: Vec<(Part, u8)>,
    low: Cell,
    high: Cell,
    /// Materials the master did not have.
    pub(super) lacks: Vec<block::Id>,
    asked: f32,
    told: f32,
    walks: f32,
}

impl Job {
    /// In front of the master, on the highest ground below it.
    fn plan(world: &World, who: Person, known: &Apprentice) -> Option<Job> {
        let faces = aim(who.ahead);
        let lesson = known.works.lesson()?.facing(faces);
        let (low, high) = lesson.bounds()?;
        let ahead = crate::physics::rail::AHEAD[faces as usize];
        let deep = if ahead[0] != 0 { high[0] - low[0] } else { high[2] - low[2] };
        let far = 4 + (deep + 1) / 2;
        let at = cell(who.pos);
        let (x, z) = (at[0] + ahead[0] * far, at[2] + ahead[2] * far);
        let ground = |p: &Part| super::ground(world, x + p.at[0], z + p.at[2]);
        let y = lesson.parts.iter().filter(|p| p.at[1] == 0).filter_map(ground).max()?;
        let put = |c: Cell| [c[0] + x, c[1] + y, c[2] + z];
        let parts = lesson.parts.iter().map(|p| (Part { at: put(p.at), ..*p }, 0)).collect();
        Some(Job { parts, low: put(low), high: put(high), ..Job::default() })
    }

    /// Next to the building, as near to a part as possible.
    fn stand(&self, at: Cell, from: V3) -> (i32, i32) {
        let [x, _, z] = at;
        let sides = [(self.low[0] - 2, z), (self.high[0] + 2, z), (x, self.low[2] - 2), (x, self.high[2] + 2)];
        let price = |&(sx, sz): &(i32, i32)| {
            let way = length([sx as f32 + 0.5 - from[0], 0.0, sz as f32 + 0.5 - from[2]]);
            ((sx - x).abs() + (sz - z).abs()) as f32 * 2.0 + way
        };
        sides.into_iter().min_by(|a, b| price(a).total_cmp(&price(b))).unwrap_or((x, z))
    }
}

fn is_there(world: &World, p: &Part) -> bool {
    block::item(world.get_block(p.at[0], p.at[1], p.at[2])) == p.id
}

fn holds(world: &World, at: Cell) -> bool {
    SIDES.iter().any(|s| {
        let [x, y, z] = step(at, *s);
        world.is_solid(x, y, z)
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn copy(c: &mut Creature, world: &World, who: Person, people: &[Person], others: Others, known: &mut Apprentice, deeds: &mut Vec<Deed>, dt: f32) -> Wish {
    let mut job = match c.mind.job.take() {
        Some(job) => job,
        None => match Job::plan(world, who, known) {
            Some(job) => job,
            None => {
                deeds.push(Deed::Say(who.id, Word::Nothing));
                c.order = Order::Follow;
                return Wish::default();
            }
        },
    };
    let wish = work(c, &mut job, world, who, people, others, known, deeds, dt);
    if let Some(wish) = wish {
        c.mind.job = Some(job);
        return wish;
    }
    let stands = job.parts.iter().filter(|(p, _)| is_there(world, p)).count();
    // Something that was left half done is no building.
    if stands * 10 >= job.parts.len() * 9 && known.built.len() < 8 {
        known.built.push((core::array::from_fn(|i| (job.low[i] + job.high[i]) / 2), stands));
    }
    deeds.push(Deed::Say(who.id, Word::Done));
    c.order = Order::Follow;
    Wish::default()
}

/// None when nothing is left to do.
#[allow(clippy::too_many_arguments)]
fn work(c: &mut Creature, job: &mut Job, world: &World, who: Person, people: &[Person], others: Others, known: &mut Apprentice, deeds: &mut Vec<Deed>, dt: f32) -> Option<Wish> {
    job.asked -= dt;
    job.told -= dt;
    let open = |(p, tries): &&(Part, u8)| *tries < TRIES && !is_there(world, p);
    let mut left = job.parts.iter().filter(open).map(|(p, _)| *p).peekable();
    left.peek()?;
    let left: Vec<Part> = left.collect();
    // What the master did not have is asked for again later.
    if job.asked <= 0.0 {
        job.lacks.clear();
        job.asked = ASKS;
    }
    let ready: Vec<Part> = left.iter().filter(|p| holds(world, p.at) || p.at[1] == job.low[1]).copied().collect();
    if ready.is_empty() {
        // The rest would hang in the air.
        return None;
    }
    let carried = c.load.map(|l| l.0);
    let next = ready.iter().find(|p| Some(p.id) == carried).or_else(|| ready.iter().find(|p| !job.lacks.contains(&p.id)));
    let Some(&part) = next else {
        if job.told <= 0.0 {
            job.told = 25.0;
            let id = ready[0].id;
            deeds.push(Deed::Say(who.id, Word::Lacks(id, left.iter().filter(|p| p.id == id).count() as u16)));
        }
        return Some(follow(c, world, who, 3.0, dt));
    };
    if carried != Some(part.id) {
        if length(sub(who.pos, c.pos)) > 3.5 {
            return Some(follow(c, world, who, 3.0, dt));
        }
        hand_over(c, who, deeds);
        if c.mind.work <= 0.0 {
            c.mind.work = 0.4;
            let count = left.iter().filter(|p| p.id == part.id).count().min(BUNDLE as usize) as u16;
            deeds.push(Deed::Ask { helper: c.id, person: who.id, id: part.id, count });
        }
        return Some(Wish { look: Some(sub(who.pos, c.pos)), ..Wish::default() });
    }
    let middle = centre(part.at);
    let to = sub(middle, c.pos);
    let (sx, sz) = job.stand(part.at, c.pos);
    let gap = length([sx as f32 + 0.5 - c.pos[0], 0.0, sz as f32 + 0.5 - c.pos[2]]);
    job.walks += dt;
    if gap > 2.6 && job.walks < PATIENCE {
        let y = super::ground(world, sx, sz).unwrap_or(job.low[1]);
        return Some(go(c, world, [sx, y, sz], 1, 1.1, dt));
    }
    c.mind.way.clear();
    let in_the_way = |pos: V3, wide: f32| {
        let gap = sub(middle, pos);
        gap[0].abs() < wide && gap[2].abs() < wide && (-0.6..2.4).contains(&gap[1])
    };
    if in_the_way(c.pos, 0.9) {
        let away = normalize([to[0] * -1.0 + 0.01, 0.0, -to[2]]);
        return Some(Wish { go: away, jump: false, look: Some(to) });
    }
    let taken = people.iter().any(|p| in_the_way(p.pos, 0.85)) || others.iter().any(|o| o.0 != c.id && in_the_way(o.2, 0.85));
    if c.mind.work <= 0.0 && !taken {
        c.mind.work = 0.55 / known.skills.pace(Skill::Building);
        job.walks = 0.0;
        let [x, y, z] = part.at;
        // A slope below the first layer is filled up.
        let mut low = y;
        while y == job.low[1] && low > y - 6 && world.can_place(x, low - 1, z) {
            low -= 1;
        }
        if low < y {
            deeds.push(Deed::Place([x, low, z], block::COBBLESTONE));
        } else {
            if let Some((_, tries)) = job.parts.iter_mut().find(|(p, _)| p.at == part.at) {
                *tries += 1;
            }
            if world.can_place(x, y, z) {
                c.load = c.load.map(|(id, n)| (id, n - 1)).filter(|l| l.1 > 0);
                deeds.push(Deed::Copy(part));
                if let Some(level) = known.skills.practise(Skill::Building) {
                    deeds.push(Deed::Say(who.id, Word::Better(Skill::Building, level)));
                }
            } else if matches!(world.get_block(x, y, z), block::LEAVES | block::NEEDLES | block::WOOD_LOG) || block::is_plant(world.get_block(x, y, z)) {
                deeds.push(Deed::Break(part.at));
            }
        }
    }
    Some(Wish { look: Some(to), ..Wish::default() })
}
