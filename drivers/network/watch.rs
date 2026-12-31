//! Finds out that a network chip has stopped, and when to start it anew.

/// How long a chip may keep a frame. Its partner can make it pause, but not
/// for this long.
const PATIENCE: u32 = 5_000;
/// Time between two starts at first. It doubles, up to about five minutes.
const APART: u32 = 10_000;
const MOST_DOUBLINGS: u32 = 5;
/// Without another stop for this long, the next one counts as the first.
const FORGET: u32 = 1_200_000;

/// What can be seen from outside
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    /// Nothing to do, or no link
    Idle,
    /// The chip has yet to send the frame in this entry.
    Sending(usize),
    /// It switched itself off.
    Off,
    /// Received frames stay inside.
    Deaf,
}

#[derive(Default)]
pub(super) struct Watch {
    /// Last sign, and since when
    seen: Option<(Sign, u32)>,
    /// Last start, and how many there were in a row
    last: Option<(u32, u32)>,
}

impl Watch {
    /// Look at a time in milliseconds, which may wrap. True if the chip has to
    /// be started anew now.
    pub fn look(&mut self, sign: Sign, now: u32) -> bool {
        let since = match self.seen {
            Some((before, since)) if before == sign && sign != Sign::Idle => since,
            _ => {
                self.seen = Some((sign, now));
                now
            }
        };
        let row = match self.last {
            Some((at, row)) => {
                let passed = now.wrapping_sub(at);
                if passed >= FORGET {
                    self.last = None;
                    0
                } else if passed < APART << (row - 1).min(MOST_DOUBLINGS) {
                    return false;
                } else {
                    row
                }
            }
            None => 0,
        };
        if sign == Sign::Idle || now.wrapping_sub(since) < PATIENCE {
            return false;
        }
        self.seen = None;
        self.last = Some((now, row + 1));
        true
    }
}
