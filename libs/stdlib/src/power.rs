//! Brightness of the built-in display, sleep, and what the user wants to
//! happen with both.
use crate::raw::*;

fn call(op: u32, value: u32) -> Option<u32> {
    Some(syscall2(SYS_POWER, op as u64, value as u64)).filter(|v| *v != u32::MAX)
}

/// Percent, or none without a built-in display that can be dimmed
pub fn brightness() -> Option<u32> {
    call(0, 0)
}
pub fn set_brightness(percent: u32) -> bool {
    call(1, percent.min(100)).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lid {
    Closed,
    Open,
}
pub fn lid() -> Option<Lid> {
    match call(2, 0) {
        Some(1) => Some(Lid::Closed),
        Some(2) => Some(Lid::Open),
        _ => None,
    }
}
/// Desktop only. The computer sleeps a moment later.
pub fn sleep() -> bool {
    call(3, 0).is_some()
}
/// Desktop only: built-in display dark, or lit as before
pub fn display_rest(dark: bool) -> bool {
    call(4, dark as u32).is_some()
}

/// Whether the touchpad is on. None without one that can be switched.
pub fn touchpad() -> Option<bool> {
    call(9, 0).map(|on| on != 0)
}
/// Desktop only, until the next start. The answer is what it is afterwards.
pub fn switch_touchpad(on: bool) -> Option<bool> {
    call(10, on as u32).map(|on| on != 0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Ask,
    Sleep,
    ShutDown,
    Nothing,
}
impl Action {
    pub fn from_index(n: u32) -> Self {
        [Self::Ask, Self::Sleep, Self::ShutDown, Self::Nothing][n as usize & 3]
    }
}

/// Minutes are 0 for never.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Policy {
    pub button: Action,
    pub lid: Action,
    /// Battery first, then power adapter
    pub display_off: [u8; 2],
    pub sleep: [u8; 2],
    /// Ask for the password after waking.
    pub lock: bool,
}
impl Policy {
    pub const DEFAULT: Self = Self {
        button: Action::Ask,
        lid: Action::Sleep,
        display_off: [5, 15],
        sleep: [15, 0],
        lock: true,
    };
    fn words(self) -> [u32; 2] {
        [
            1 << 30 | self.button as u32 | (self.lid as u32) << 2 | (!self.lock as u32) << 4,
            u32::from_le_bytes([self.display_off[0], self.display_off[1], self.sleep[0], self.sleep[1]]),
        ]
    }
    fn from_words([actions, minutes]: [u32; 2]) -> Self {
        if actions & 1 << 30 == 0 {
            return Self::DEFAULT; // nobody has set it yet
        }
        let [a, b, c, d] = minutes.to_le_bytes();
        Self {
            button: Action::from_index(actions),
            lid: Action::from_index(actions >> 2),
            display_off: [a, b],
            sleep: [c, d],
            lock: actions & 1 << 4 == 0,
        }
    }
    /// What applies now
    pub fn current() -> Self {
        Self::from_words([call(5, 0).unwrap_or(0), call(6, 0).unwrap_or(0)])
    }
    pub fn apply(self) {
        let [actions, minutes] = self.words();
        // The mark in the first word makes the second count.
        call(8, minutes);
        call(7, actions);
    }
}

/// Firmware events that the desktop receives with input type 7
pub mod event {
    pub const POWER_BUTTON: u32 = 1;
    pub const SLEEP_BUTTON: u32 = 2;
    pub const LID: u32 = 3;
    pub const BRIGHTNESS_UP: u32 = 6;
    pub const BRIGHTNESS_DOWN: u32 = 7;
    pub const MIC_MUTE: u32 = 8;
    pub const WIRELESS: u32 = 9;
    pub const DISPLAY: u32 = 10;
    pub const SETTINGS: u32 = 11;
    pub const BLUETOOTH: u32 = 12;
    pub const TOUCHPAD: u32 = 14;
    pub const LOCK: u32 = 16;
    pub const WOKE: u32 = 33;
}
