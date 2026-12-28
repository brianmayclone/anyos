//! The mail train: letters for every stop between two ends of a line, by a
//! timetable. Rules only.

/// A round leads from one of the ends to the other.
pub const ENDS: [i32; 2] = [0, 4];
/// Seconds from stop to stop, with the time to brake and to hand over.
pub const LEG: f32 = 420.0;
/// Whoever leaves the engine for longer has given up.
const OFF: f32 = 90.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Round {
    from: i32,
    /// Stops that have their letters.
    pub handed: i32,
    /// Seconds since the train has left.
    pub time: f32,
    left: bool,
    off: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    Loaded,
    /// Letters for a stop, and the seconds that were left for it.
    Handed(i32, u32),
    /// The last stop, in time.
    Done,
    Late,
    GivenUp,
}

impl Round {
    /// The stop that waits for its letters.
    pub fn next(&self) -> i32 {
        let far = if self.from == ENDS[0] { 1 } else { -1 };
        self.from + far * (self.handed + 1)
    }

    /// Seconds left until it is due.
    pub fn due(&self) -> f32 {
        LEG * (self.handed + 1) as f32 - self.time
    }
}

/// `at` is the stop at whose platform the train stands still.
pub fn step(round: &mut Option<Round>, aboard: bool, at: Option<i32>, dt: f32) -> Option<News> {
    let Some(r) = round else {
        let from = at.filter(|k| aboard && ENDS.contains(k))?;
        *round = Some(Round { from, handed: 0, time: 0.0, left: false, off: 0.0 });
        return Some(News::Loaded);
    };
    if !r.left {
        // The clock starts when the wheels turn.
        r.left = aboard && at != Some(r.from);
        return None;
    }
    r.time += dt;
    r.off = if aboard { 0.0 } else { r.off + dt };
    let news = if r.due() < 0.0 {
        News::Late
    } else if r.off > OFF {
        News::GivenUp
    } else if aboard && at == Some(r.next()) {
        let (stop, left) = (r.next(), r.due() as u32);
        if !ENDS.contains(&stop) {
            r.handed += 1;
            return Some(News::Handed(stop, left));
        }
        News::Done
    } else {
        return None;
    };
    *round = None;
    Some(news)
}
