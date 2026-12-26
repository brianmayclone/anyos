//! A ride against the clock from one platform to the next, with a train that
//! takes its power from the wire. Rules only.

/// What there is to see of the ride just now.
pub struct Moment {
    /// The stop the engine is at.
    pub stop: Option<i32>,
    /// In the cab of a power car, coaches behind it.
    pub aboard: bool,
    /// Kilometres per hour.
    pub speed: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum News {
    /// At the start with a train that may go.
    Ready,
    /// The clock runs.
    Off,
    /// There within the time, or too late. Seconds.
    Won(u32),
    Late(u32),
    /// Nobody is in the cab any more.
    GivenUp,
}

/// From here to there.
pub const FROM: i32 = 0;
pub const TO: i32 = 1;
/// Whoever leaves the cab for longer has given up.
const OFF: f32 = 30.0;

#[derive(Default)]
pub struct Dash {
    pub time: Option<f32>,
    ready: bool,
    off: f32,
}

impl Dash {
    pub fn step(&mut self, now: &Moment, limit: u32, dt: f32) -> Option<News> {
        let Some(time) = &mut self.time else {
            if now.stop == Some(FROM) && now.aboard {
                return (!core::mem::replace(&mut self.ready, true)).then_some(News::Ready);
            }
            // The clock begins where the station ends.
            let goes = core::mem::take(&mut self.ready) && now.aboard && now.speed > 1.0;
            (self.time, self.off) = (goes.then_some(0.0), 0.0);
            return goes.then_some(News::Off);
        };
        *time += dt;
        let seconds = *time as u32;
        self.off = if now.aboard { 0.0 } else { self.off + dt };
        let news = if now.aboard && now.stop == Some(TO) {
            if seconds <= limit { News::Won(seconds) } else { News::Late(seconds) }
        } else if self.off > OFF {
            News::GivenUp
        } else if now.aboard && now.stop == Some(FROM) {
            // Back at the start, another try.
            self.ready = true;
            News::Ready
        } else {
            return None;
        };
        self.time = None;
        Some(news)
    }
}
