//! What helpers and night walkers learn: from watching, from practice, from
//! pain and from what worked. Rules only, kept with the world.

#[path = "learn/lesson.rs"]
pub mod lesson;
#[path = "learn/places.rs"]
pub mod places;
#[path = "learn/skill.rs"]
pub mod skill;
#[path = "learn/tactics.rs"]
pub mod tactics;
#[path = "learn/taste.rs"]
pub mod taste;

use alloc::collections::BTreeMap;

use super::{Life, Order, Species};
use crate::block;
use crate::math::*;
use crate::physics::Cell;

/// How far a helper sees what its master does.
const SIGHT: f32 = 24.0;

/// Something a helper has to say.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Word {
    /// It could build this as well now.
    Watched,
    /// It has not seen anything to copy.
    Nothing,
    /// Material and number that are missing.
    Lacks(block::Id, u16),
    Done,
    Better(skill::Skill, u8),
    /// Somebody of a village, by the number of the name, saw a house break.
    Wronged(u8),
    /// The track wagon stands still.
    Halt(crate::physics::layer::Halt),
}

/// What one helper knows. It stays when the helper dies and a new one comes.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Apprentice {
    pub works: lesson::Watch,
    pub skills: skill::Skills,
    pub taste: taste::Taste,
    pub fears: places::Places,
    /// Buildings it has finished: middle and number of parts.
    pub built: alloc::vec::Vec<(Cell, usize)>,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Lore {
    /// By master.
    pub helpers: BTreeMap<u32, Apprentice>,
    pub tactics: tactics::Tactics,
    /// Nights this world has seen. The first ones are quiet.
    pub nights: u16,
}

impl Lore {
    pub fn of(&mut self, master: u32) -> &mut Apprentice {
        self.helpers.entry(master).or_default()
    }
}

/// What a player does before the eyes of a helper.
#[derive(Clone, Copy)]
pub enum Act {
    /// A material put down from a direction, by somebody who looks there.
    Put { id: block::Id, side: u8, faces: u8 },
    Dug(block::Id),
}

impl Life {
    /// A player has changed a cell. The own helper learns if it sees that.
    pub fn saw(&mut self, person: u32, at: Cell, act: Act) -> Option<Word> {
        let middle = crate::physics::centre(at);
        let own = |c: &&super::Creature| c.species == Species::Helper && c.master == person;
        let helper = self.creatures.iter().find(own)?;
        if length(sub(helper.pos, middle)) > SIGHT {
            return None;
        }
        let known = self.lore.of(person);
        match act {
            Act::Put { id, side, faces } => {
                let news = !block::is_vehicle(id) && known.works.put(lesson::Part { at, id: block::item(id), side }, faces);
                return news.then_some(Word::Watched);
            }
            Act::Dug(id) => {
                known.works.dug(at);
                known.taste.saw(block::item(id));
            }
        }
        None
    }

    /// The answer to a helper that asked for material.
    pub fn supply(&mut self, helper: u32, id: block::Id, count: u16) {
        let Some(c) = self.creatures.iter_mut().find(|c| c.id == helper) else { return };
        if count > 0 {
            c.load = Some((id, count + c.load.filter(|l| l.0 == id).map_or(0, |l| l.1)));
        } else if let Some(job) = &mut c.mind.job {
            job.lacks.push(id);
        }
    }

    /// A helper that gathers picks up `id`, if that fits what it carries.
    pub fn pick_up(&mut self, helper: u32, id: block::Id) -> bool {
        let Some(c) = self.creatures.iter_mut().find(|c| c.id == helper && c.order == Order::Gather) else { return false };
        let (has, count) = c.load.unwrap_or((id, 0));
        let fits = has == id && count < taste::CARRIES;
        if fits {
            c.load = Some((id, count + 1));
        }
        fits
    }
}
