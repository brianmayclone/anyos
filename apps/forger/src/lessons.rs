//! The first steps of somebody who has never played: one thing to try after
//! the other. A step is over once it was done, in whatever order.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deed {
    Look,
    Walk,
    Jump,
    Dig,
    Choose,
    Put,
    Supplies,
    Keys,
}

pub struct Lesson {
    pub deed: Deed,
    pub name: &'static str,
    pub hint: &'static str,
    pub keys: &'static [&'static str],
    /// How much of it is enough: radians, blocks or times.
    enough: f32,
}

const fn lesson(deed: Deed, name: &'static str, hint: &'static str, keys: &'static [&'static str], enough: f32) -> Lesson {
    Lesson { deed, name, hint, keys, enough }
}

pub const LESSONS: [Lesson; 8] = [
    lesson(Deed::Look, "Look around", "Click into the picture, then move the mouse.", &["Mouse"], 1.5),
    lesson(Deed::Walk, "Walk", "Walk a few steps with these keys.", &["W", "A", "S", "D"], 6.0),
    lesson(Deed::Jump, "Jump", "Jump over a step. In water the same key brings you up.", &["Space"], 1.0),
    lesson(Deed::Dig, "Dig", "Aim at the ground or a trunk and hold the button until the block comes loose.", &["Left button"], 1.0),
    lesson(Deed::Choose, "Choose", "The bar below shows what you carry. Choose something else to hold.", &["1–9", "Mouse wheel"], 1.0),
    lesson(Deed::Put, "Build", "Hold a block and aim at the ground to put it down. The same button opens doors and speaks to people.", &["Right button"], 1.0),
    lesson(Deed::Supplies, "Supplies", "Open your supplies. There you also make tools and everything else.", &["E"], 1.0),
    lesson(Deed::Keys, "All keys", "Look at the list of all keys. You also find it in the pause.", &["F1"], 1.0),
];

pub const ALL: u8 = u8::MAX;

/// What a player looks like from one moment to the next.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub place: [f32; 3],
    pub gaze: [f32; 2],
    pub slot: usize,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Lessons {
    /// One bit each, in the order of `LESSONS`.
    pub done: u8,
    part: [f32; LESSONS.len()],
    before: Option<Pose>,
}

impl Lessons {
    pub fn new(done: u8) -> Self {
        Self { done, ..Self::default() }
    }

    /// Number and text of the step on the picture, `None` when all are done.
    pub fn next(&self) -> Option<(usize, &'static Lesson)> {
        LESSONS.iter().enumerate().find(|(i, _)| self.done >> i & 1 == 0)
    }

    /// Somebody did `much` of this. True if a step is over by that.
    pub fn did(&mut self, deed: Deed, much: f32) -> bool {
        let Some(i) = LESSONS.iter().position(|l| l.deed == deed) else { return false };
        if self.done >> i & 1 == 1 {
            return false;
        }
        self.part[i] += much;
        let over = self.part[i] >= LESSONS[i].enough;
        self.done |= (over as u8) << i;
        over
    }

    /// Compare with the moment before. True if a step is over by that.
    pub fn watch(&mut self, now: Pose) -> bool {
        let Some(old) = self.before.replace(now) else { return false };
        // Larger leaps are a rescue, a new world or a full turn of the angle.
        let small = |a: f32, b: f32| Some((a - b).abs()).filter(|d| *d < 1.0).unwrap_or(0.0);
        let turned = small(now.gaze[0], old.gaze[0]) + small(now.gaze[1], old.gaze[1]);
        let walked = small(now.place[0], old.place[0]).max(small(now.place[2], old.place[2]));
        let mut over = self.did(Deed::Look, turned);
        over |= self.did(Deed::Walk, walked);
        over | self.did(Deed::Choose, (now.slot != old.slot) as u8 as f32)
    }
}
