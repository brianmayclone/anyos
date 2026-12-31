// SPDX-License-Identifier: MIT
//! What fingers on a touchpad mean: pointer, wheel and buttons. For touchpads
//! that name positions and the number of fingers in packets of their own.

pub(crate) const LEFT: u8 = 1;
pub(crate) const RIGHT: u8 = 2;
pub(crate) const MIDDLE: u8 = 4;
/// Units by which a resting finger trembles
const TREMBLE: i32 = 6;
const TAP_MS: u32 = 180;

/// Right, down, wheel, buttons
pub(crate) type Event = (i32, i32, i32, u8);

#[derive(Clone, Copy, Debug)]
struct Touch {
    began: u32,
    /// Position without the trembling, and the one where it began
    at: (i32, i32),
    start: (i32, i32),
    fingers: u8,
    most: u8,
    moved: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hand {
    /// Units of the surface, right and down
    size: (i32, i32),
    /// The whole surface is the button.
    clickpad: bool,
    touch: Option<Touch>,
    rest: i32,
    surface: u8,
}

impl Hand {
    pub fn new(size: (i32, i32), clickpad: bool) -> Self {
        Self { size, clickpad, touch: None, rest: 0, surface: 0 }
    }
    pub fn touching(&self) -> bool {
        self.touch.is_some()
    }
    /// The buttons of the surface
    pub fn surface(&self) -> u8 {
        self.surface
    }
    /// What was on the surface is no tap and no movement.
    pub fn forget(&mut self) {
        self.touch = None;
    }

    /// `here` counts from the upper left corner. `pressed` are the buttons of
    /// the touchpad, of a clickpad anything but 0. `others` are held elsewhere.
    /// At most two events, because a tap is a button that goes down and up.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        fingers: u8,
        here: (i32, i32),
        pressed: u8,
        others: u8,
        now: u32,
        screen: (u32, u32),
        mut event: impl FnMut(Event),
    ) {
        let size = self.size;
        self.surface = match () {
            _ if pressed == 0 => 0,
            _ if !self.clickpad => pressed,
            // It stays what it was when the surface went down.
            _ if self.surface != 0 => self.surface,
            _ if fingers >= 2 => RIGHT,
            _ if fingers == 1 && here.1 > size.1 * 85 / 100 && here.0 > size.0 / 2 => RIGHT,
            _ => LEFT,
        };
        let (pressed, buttons) = (pressed != 0, self.surface | others);

        let old = self.touch.take();
        if fingers == 0 {
            self.rest = 0;
            let tap = old.filter(|t| !t.moved && !pressed && now.wrapping_sub(t.began) <= TAP_MS);
            if let Some(t) = tap {
                let button = [LEFT, RIGHT, MIDDLE][usize::from(t.most.clamp(1, 3)) - 1];
                event((0, 0, 0, buttons | button));
            }
            return event((0, 0, 0, buttons));
        }
        let mut t = old.unwrap_or(Touch { began: now, at: here, start: here, fingers, most: fingers, moved: false });
        t.most = t.most.max(fingers);
        t.moved |= pressed;
        let (mut right, mut down, mut wheel) = (0, 0, 0);
        if t.fingers != fingers {
            // The position may now be that of another finger.
            (t.fingers, t.at, t.start) = (fingers, here, here);
            self.rest = 0;
        } else {
            let calm = |old: i32, new: i32| old + (new - old - TREMBLE).max(0) + (new - old + TREMBLE).min(0);
            let next = (calm(t.at.0, here.0), calm(t.at.1, here.1));
            t.moved |= (next.0 - t.start.0).abs() > size.0 / 40 || (next.1 - t.start.1).abs() > size.1 / 25;
            // From the edge, so that nothing is lost between the pixels.
            let pixel = |at: (i32, i32)| {
                let of = |at: i32, size: i32, pixels: u32| (i64::from(at) * i64::from(pixels) / i64::from(size)) as i32;
                (of(at.0, size.0, screen.0), of(at.1, size.1, screen.1))
            };
            let (from, to) = (pixel(t.at), pixel(next));
            t.at = next;
            if fingers == 1 || pressed {
                (right, down) = (to.0 - from.0, to.1 - from.1);
            } else if fingers == 2 {
                let step = (screen.1 / 32).clamp(8, 128) as i32;
                let way = to.1 - from.1 + self.rest;
                wheel = (way / step).clamp(-8, 8);
                self.rest = way % step;
            }
        }
        self.touch = Some(t);
        event((right, down, wheel, buttons));
    }
}
