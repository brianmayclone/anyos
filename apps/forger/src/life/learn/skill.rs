//! Practice makes the hands of a helper faster: much at first, less later.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Skill {
    Gathering = 0,
    Building = 1,
    Fighting = 2,
}

impl Skill {
    pub const ALL: [Skill; 3] = [Self::Gathering, Self::Building, Self::Fighting];
    pub fn from_u8(v: u8) -> Option<Self> {
        Self::ALL.get(v as usize).copied()
    }
    pub fn name(self) -> &'static str {
        ["Gathering", "Building", "Fighting"][self as usize]
    }
    /// How much one deed teaches.
    fn worth(self) -> f32 {
        match self {
            Self::Gathering => 2.0,
            Self::Building => 0.5,
            Self::Fighting => 3.0,
        }
    }
}

/// Practice needed for each level.
const LEVELS: [f32; 5] = [12.0, 35.0, 80.0, 160.0, 320.0];
const MOST: f32 = 1000.0;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Skills(pub [f32; 3]);

impl Skills {
    pub fn level(&self, of: Skill) -> u8 {
        LEVELS.iter().filter(|l| self.0[of as usize] >= **l).count() as u8
    }

    /// Speed and strength, from one up to two and a half.
    pub fn pace(&self, of: Skill) -> f32 {
        let done = self.0[of as usize];
        1.0 + 1.5 * done / (done + 90.0)
    }

    /// One more deed. The level if that was the step to it.
    pub fn practise(&mut self, of: Skill) -> Option<u8> {
        let old = self.level(of);
        self.0[of as usize] = (self.0[of as usize] + of.worth()).min(MOST);
        Some(self.level(of)).filter(|new| *new > old)
    }
}
