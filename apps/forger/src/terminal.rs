//! The old computer in the room beside the gate of the castle: four wheels
//! with numbers, a green screen, and a small game about fishing on it.

use alloc::string::String;
use alloc::vec::Vec;

use crate::state::GameState;

#[path = "terminal/angling.rs"]
pub mod angling;
#[path = "terminal/tube.rs"]
pub mod tube;

use angling::Angling;
use tube::Tube;

/// The numbers that switch it on.
const CODE: [u8; 4] = [0, 8, 0, 4];
/// Who has worked on it.
const USER: &str = "Andreas";
/// The tube gets warm, the name is written, then the word nobody sees.
const WARM: u32 = 1100;
const NAMED: u32 = 3000;
const LET_IN: u32 = 4600;

#[derive(Default)]
pub struct Terminal {
    /// Somebody sits before it.
    pub open: bool,
    pub wheels: [u8; 4],
    /// The wheel the next number goes to.
    pub at: usize,
    /// When it was switched on.
    pub since: Option<u32>,
    pub game: Angling,
    last: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Left,
    Right,
    Up,
    Down,
}

impl Terminal {
    fn plays(&self, now: u32) -> bool {
        self.since.is_some_and(|t| now.wrapping_sub(t) >= LET_IN)
    }

    /// Turn a wheel. It switches on by itself as soon as all are right.
    pub fn roll(&mut self, wheel: usize, by: u8, now: u32) {
        if self.since.is_none() {
            self.at = wheel % 4;
            self.set((self.wheels[self.at] + by) % 10, now);
        }
    }

    fn set(&mut self, number: u8, now: u32) {
        self.wheels[self.at] = number;
        if self.wheels == CODE {
            self.since = Some(now);
            self.game = Angling::new(now);
        }
    }

    /// A number on the keyboard.
    pub fn number(&mut self, number: u8, now: u32) {
        if self.since.is_none() {
            self.set(number, now);
            self.at = (self.at + 1) % 4;
        }
    }

    pub fn press(&mut self, press: Press, now: u32) {
        if self.plays(now) {
            self.game.press(press);
        } else if self.since.is_none() {
            match press {
                Press::Left => self.at = (self.at + 3) % 4,
                Press::Right => self.at = (self.at + 1) % 4,
                Press::Up => self.roll(self.at, 1, now),
                Press::Down => self.roll(self.at, 9, now),
            }
        }
    }

    pub fn step(&mut self, now: u32) {
        let passed = now.wrapping_sub(self.last).min(100);
        self.last = now;
        if self.plays(now) {
            self.game.step(passed as f32 * 0.001);
        }
    }

    /// What the tube shows.
    pub fn picture(&self, now: u32) -> Tube {
        let mut tube = Tube::new();
        let Some(since) = self.since else { return tube };
        let age = now.wrapping_sub(since);
        if age >= LET_IN {
            self.game.draw(&mut tube);
            return tube;
        }
        if age < WARM {
            // A line first that opens into a picture.
            let k = age as f32 / WARM as f32;
            let wide = (k * 2.4).min(1.0) * 150.0;
            let high = ((k - 0.42).max(0.0) * 1.7 * 98.0) as i32;
            let light = if high == 0 { 230 } else { (150.0 * (1.0 - k)) as u8 };
            tube.fill(160 - wide as i32, 99 - high, wide as i32 * 2, high * 2 + 2, light);
            return tube;
        }
        let typed = |from: u32, each: u32| (age.saturating_sub(from) / each) as usize;
        let beats = age / 400 % 2 == 0;
        let name: String = USER.chars().take(typed(WARM + 500, 160)).collect();
        let x = tube.text(24, 30, 2, 235, "login: ");
        let x = tube.text(x, 30, 2, 235, &name);
        if age < NAMED {
            if beats {
                tube.fill(x + 1, 30, 9, 14, 200);
            }
            return tube;
        }
        let x = tube.text(24, 54, 2, 235, "password: ");
        let dots: String = core::iter::repeat_n('*', typed(NAMED + 300, 190).min(6)).collect();
        let x = tube.text(x, 54, 2, 235, &dots);
        if beats {
            tube.fill(x + 1, 54, 9, 14, 200);
        }
        tube
    }
}

/// Sit down before it.
pub fn open(s: &mut GameState) {
    s.terminal.open = true;
    crate::input::release_mouse(s);
}

pub fn close(s: &mut GameState) {
    s.terminal.open = false;
    crate::input::capture_mouse(s);
}

/// A key while somebody sits before it. Every one is for the computer.
pub fn key(s: &mut GameState, key: u32, ch: u32) {
    use libanyui_client::{KEY_BACKSPACE, KEY_DOWN, KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_UP};
    let now = anyos_std::sys::uptime_ms();
    match key {
        KEY_ESCAPE => close(s),
        KEY_LEFT | KEY_BACKSPACE => s.terminal.press(Press::Left, now),
        KEY_RIGHT => s.terminal.press(Press::Right, now),
        KEY_UP => s.terminal.press(Press::Up, now),
        KEY_DOWN => s.terminal.press(Press::Down, now),
        _ => match char::from_u32(ch).unwrap_or(' ') {
            c @ '0'..='9' => s.terminal.number(c as u8 - b'0', now),
            'a' | 'A' => s.terminal.press(Press::Left, now),
            'd' | 'D' => s.terminal.press(Press::Right, now),
            'w' | 'W' | ' ' if ch != 0 => s.terminal.press(Press::Up, now),
            's' | 'S' => s.terminal.press(Press::Down, now),
            'e' | 'E' => close(s),
            _ => {}
        },
    }
}

/// Lines and spots of the picture for the screen that is seen in the room:
/// place from the middle, half of the size, both as parts of the picture, and
/// how bright it is.
pub fn glimpse(s: &GameState, now: u32) -> Vec<([f32; 2], [f32; 2], f32)> {
    const STEP: usize = 5;
    let mut spots = Vec::new();
    if s.terminal.since.is_none() {
        return spots;
    }
    let tube = s.terminal.picture(now);
    for row in 0..tube::HIGH / STEP {
        let mut run: Option<(usize, u8)> = None;
        for col in 0..=tube::WIDE / STEP {
            let light = if col < tube::WIDE / STEP { tube.mean(col * STEP, row * STEP, STEP) / 32 } else { 0 };
            if run.is_some_and(|r| r.1 == light) {
                continue;
            }
            if let Some((from, light)) = run.filter(|r| r.1 > 0) {
                let part = |k: usize, all: usize| (k * STEP) as f32 / all as f32 * 2.0 - 1.0;
                let (a, b) = (part(from, tube::WIDE), part(col, tube::WIDE));
                let half = STEP as f32 / tube::HIGH as f32;
                spots.push(([(a + b) * 0.5, -part(row, tube::HIGH) - half], [(b - a) * 0.5, half * 0.8], light as f32 / 7.0));
            }
            run = Some((col, light));
        }
    }
    spots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_numbers_wake_it_up() {
        let mut t = Terminal::default();
        for n in [1, 9, 6, 0, 0, 8, 0] {
            t.number(n, 10);
        }
        assert!(t.since.is_none());
        t.number(4, 20);
        assert_eq!(t.since, Some(20));
        // It stays on.
        t.number(7, 30);
        assert_eq!((t.since, t.wheels), (Some(20), CODE));
    }

    #[test]
    fn wheels_do_it_as_well() {
        let mut t = Terminal::default();
        (0..8).for_each(|_| t.roll(1, 1, 5));
        assert!(t.since.is_none());
        (0..6).for_each(|_| t.roll(3, 9, 5));
        assert_eq!(t.since, Some(5));
        assert!(!t.plays(LET_IN) && t.plays(LET_IN + 5));
        for age in (0..LET_IN + 500).step_by(100) {
            t.step(5 + age);
            t.picture(5 + age);
        }
    }
}
