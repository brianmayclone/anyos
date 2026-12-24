//! The blinking text cursor of every control with text input.
//!
//! Controls draw it with `draw`, which remembers its place. The event loop
//! lets it blink and repaints only this place, not the whole control.
use core::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

/// How long the cursor is shown and then hidden.
pub const HALF_MS: u32 = 530;

static SHOWN: AtomicBool = AtomicBool::new(true);
/// x, y, width and height on the surface. Without a width it is unknown.
static PLACE: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];

/// Draw the cursor of the focused control, if it is its turn.
pub fn draw(s: &crate::draw::Surface, x: i32, y: i32, w: u32, h: u32, color: u32) {
    for (place, value) in PLACE.iter().zip([x, y, w as i32, h as i32]) {
        place.store(value, Relaxed);
    }
    if SHOWN.load(Relaxed) {
        crate::draw::fill_rect(s, x, y, w, h, color);
    }
}

/// The place last drawn, in unscaled coordinates of the window.
pub fn area() -> Option<(i32, i32, u32, u32)> {
    let [x, y, w, h] = [0, 1, 2, 3].map(|i| PLACE[i].load(Relaxed));
    if w <= 0 || h <= 0 {
        return None;
    }
    let scale = crate::theme::scale_factor().max(1) as i32;
    let start = |v: i32| (v * 100).div_euclid(scale);
    let end = |v: i32| (v * 100 + scale - 1).div_euclid(scale);
    let (left, top) = (start(x), start(y));
    Some((left, top, (end(x + w) - left) as u32, (end(y + h) - top) as u32))
}

#[derive(Default)]
pub struct Clock {
    owner: Option<u32>,
    since: u32,
    /// Another window has the keys.
    away: bool,
}

impl Clock {
    /// A key or a click: the cursor is visible at once.
    pub fn wake(&mut self, now: u32) {
        self.since = now;
        self.away = false;
    }

    pub fn leave(&mut self) {
        self.away = true;
    }

    /// Follow the focus to `owner`, a control with a text cursor. True if the
    /// cursor has to be painted again.
    pub fn update(&mut self, now: u32, owner: Option<u32>) -> bool {
        let moved = owner != self.owner;
        if moved {
            self.owner = owner;
            self.wake(now);
            PLACE[2].store(0, Relaxed);
        }
        let shown = owner.is_none()
            || !self.away && now.wrapping_sub(self.since) / HALF_MS % 2 == 0;
        (SHOWN.swap(shown, Relaxed) != shown || moved) && owner.is_some()
    }

    /// Time until the next change. Nothing wakes the program without a cursor.
    pub fn wait_ms(&self, now: u32) -> Option<u32> {
        (self.owner.is_some() && !self.away)
            .then(|| HALF_MS - now.wrapping_sub(self.since) % HALF_MS)
    }
}
