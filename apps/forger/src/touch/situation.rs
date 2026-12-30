//! What is on the picture, so that the page shows the right buttons.

use crate::state::{AppMode, GameState};
use crate::{life, session, theatre};

// What `forger_situation` tells, the same as in web/touch.js.
const WORLD: u32 = 1;
const BAG: u32 = 1 << 1;
const WRITES: u32 = 1 << 2;
/// Something to read is open that Escape closes.
const READS: u32 = 1 << 3;
const SEAT: u32 = 1 << 4;
const ENGINE: u32 = 1 << 5;
const MAY_FLY: u32 = 1 << 6;
const DIARY: u32 = 1 << 7;
const ONLINE: u32 = 1 << 8;
const CAPTURED: u32 = 1 << 9;
/// Somebody speaks. Another touch hands over what they wait for.
const TALKS: u32 = 1 << 10;
/// A machine or a bench is open, which needs a large picture.
const MACHINE: u32 = 1 << 11;
/// The list of worlds, where the page offers to keep them as a file.
const WORLDS: u32 = 1 << 12;
/// The film at the beginning, with a button in the corner of the picture.
const FILM: u32 = 1 << 13;

/// How many rows of a list there are to choose from.
pub fn answers(s: &GameState) -> u32 {
    if let Some(choice) = theatre::asks(s) {
        return crate::story::choices::CHOICES[choice as usize].ways.len() as u32;
    }
    s.orders as u32 * (life::Order::ALL.len() as u32 + 1)
}

pub fn situation(s: &GameState) -> u32 {
    let flag = |on: bool, bit: u32| on as u32 * bit;
    if s.intro.is_some() { return FILM; }
    if s.app_mode != AppMode::InGame {
        return flag(s.menu.writes(), WRITES) | flag(s.app_mode == AppMode::WorldSelect, WORLDS);
    }
    let talks = s.sheet.is_none() && s.campaign.as_ref().is_some_and(|c| c.tale.is_some());
    WORLD
        | flag(s.backpack, BAG)
        | flag(s.chat.is_some() || s.backpack && s.lab.is_none() && s.seek.writes, WRITES)
        | flag(s.terminal.open || s.tome.is_some() || s.sheet.is_some() || s.diary.is_some() || talks || s.orders, READS)
        | flag(s.player.seat.is_some(), SEAT)
        | flag(session::engine(s).is_some(), ENGINE)
        | flag(!s.vitals.survival, MAY_FLY)
        | flag(s.campaign.is_some(), DIARY)
        | flag(s.session.online(), ONLINE)
        | flag(s.mouse_captured, CAPTURED)
        | flag(talks, TALKS)
        | flag(s.lab.is_some(), MACHINE)
}
