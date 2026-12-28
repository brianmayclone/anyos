//! Sleeping: the eyes fall shut, the night passes, and they open again.
//! Rules only.

/// Milliseconds until the eyes are shut, how long they stay so, and until
/// they are open again.
const SHUTS: u32 = 1500;
const STAYS: u32 = 900;
const OPENS: u32 = 1900;

#[derive(Default)]
pub struct Rest {
    since: Option<u32>,
    passed: bool,
}

impl Rest {
    pub fn begin(&mut self, now: u32) {
        *self = Self { since: Some(now), passed: false };
    }

    pub fn sleeps(&self) -> bool {
        self.since.is_some()
    }

    /// True once: now nobody sees how the night is left out.
    pub fn morning(&mut self, now: u32) -> bool {
        let Some(since) = self.since else { return false };
        let t = now.wrapping_sub(since);
        if t >= SHUTS + STAYS + OPENS {
            self.since = None;
        }
        t >= SHUTS && !core::mem::replace(&mut self.passed, t >= SHUTS)
    }

    /// How far the eyes are shut, 0 to 1.
    pub fn lids(&self, now: u32) -> f32 {
        let Some(since) = self.since else { return 0.0 };
        let t = now.wrapping_sub(since) as f32;
        let (shut, open) = (SHUTS as f32, (SHUTS + STAYS) as f32);
        let k = if t < shut { t / shut } else { 1.0 - (t - open).max(0.0) / OPENS as f32 }.clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    }
}

/// When a night ends that was slept through.
pub const MORNING: f32 = 6.6;

pub type Cell = [i32; 3];

/// Too dark for anything but sleep.
pub fn dark(hour: f32) -> bool {
    !(5.5..18.5).contains(&hour)
}

/// How far a shared night is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Night {
    /// Players in bed, and how many it takes. Both 0 while nobody lies down.
    pub abed: u8,
    pub needed: u8,
    /// The eyes fall shut, now nobody can turn back.
    pub shut: bool,
}

/// Who lies in which bed. Whoever decides over the world keeps it.
pub struct Vigil {
    beds: alloc::vec::Vec<(u32, Cell)>,
    /// Percent of the players that have to sleep.
    pub share: u32,
    /// Seconds until the night is over.
    left: Option<f32>,
}

impl Default for Vigil {
    fn default() -> Self {
        Self { beds: alloc::vec::Vec::new(), share: 100, left: None }
    }
}

impl Vigil {
    /// False if somebody else lies there.
    pub fn lie(&mut self, who: u32, bed: Cell) -> bool {
        if self.beds.iter().any(|(w, b)| *b == bed && *w != who) {
            return false;
        }
        self.beds.retain(|(w, _)| *w != who);
        self.beds.push((who, bed));
        true
    }

    /// Get up. Too late once the eyes are shut.
    pub fn up(&mut self, who: u32) {
        if self.left.is_none() {
            self.beds.retain(|(w, _)| *w != who);
        }
    }

    pub fn bed(&self, who: u32) -> Option<Cell> {
        self.beds.iter().find(|(w, _)| *w == who).map(|(_, b)| *b)
    }

    fn needed(&self, present: usize) -> usize {
        (present * self.share as usize).div_ceil(100).clamp(1, present.max(1))
    }

    pub fn night(&self, present: usize) -> Night {
        if self.beds.is_empty() {
            return Night::default();
        }
        Night { abed: self.beds.len().min(255) as u8, needed: self.needed(present).min(255) as u8, shut: self.left.is_some() }
    }

    /// `whole` tells whether a bed still stands. True once when morning comes.
    pub fn step(&mut self, present: &[u32], dark: bool, whole: impl Fn(Cell) -> bool, dt: f32) -> bool {
        self.beds.retain(|(w, b)| present.contains(w) && whole(*b));
        if let Some(left) = &mut self.left {
            *left -= dt;
            if *left > 0.0 {
                return false;
            }
            self.left = None;
            self.beds.clear();
            return true;
        }
        if !dark {
            self.beds.clear();
        } else if !self.beds.is_empty() && self.beds.len() >= self.needed(present.len()) {
            self.left = Some(SHUTS as f32 / 1000.0);
        }
        false
    }
}
