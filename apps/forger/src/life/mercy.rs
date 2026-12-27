//! Who has just been struck down gets a moment to get away: nobody hunts
//! them, and the walkers go.

use alloc::vec::Vec;

use super::{Life, Person};

/// Seconds somebody is left alone.
const SPARED: f32 = 30.0;

/// Who is left alone, and for how many seconds more.
#[derive(Default)]
pub struct Mercy(Vec<(u32, f32)>);

impl Mercy {
    /// Everybody, but who is left alone is no prey.
    pub(super) fn step(&mut self, people: &[Person], dt: f32) -> Vec<Person> {
        self.0.iter_mut().for_each(|s| s.1 -= dt);
        self.0.retain(|s| s.1 > 0.0);
        people.iter().map(|p| Person { mortal: p.mortal && !self.0.iter().any(|s| s.0 == p.id), ..*p }).collect()
    }
}

impl Life {
    /// Somebody woke up again after they were struck down.
    pub fn spare(&mut self, person: u32) {
        self.mercy.0.retain(|s| s.0 != person);
        self.mercy.0.push((person, SPARED));
        self.creatures.iter_mut().for_each(|c| c.mind.dread.tire());
    }
}
