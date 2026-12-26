//! Playing with fingers, only in browsers. The page draws the stick and the
//! buttons and sends the usual keys. Here it learns what it has to offer, and
//! which part of the picture was touched.

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::state::{AppMode, GameState, STATE};
use crate::{campaign, game, life, session, ui};

static ON: AtomicBool = AtomicBool::new(false);

/// Whether hints speak of fingers instead of keys.
pub fn on() -> bool {
    ON.load(Relaxed)
}

#[no_mangle]
pub extern "C" fn forger_touch(on: u32) {
    ON.store(on != 0, Relaxed);
}

/// How the steps of `lessons.rs` go with fingers, in the same order.
pub const HINTS: [&str; crate::lessons::LESSONS.len()] = [
    "Swipe over the picture to look around.",
    "Push the stick on the left. Push it far to run.",
    "Tap the arrow to jump over a step. In water it brings you up.",
    "Aim at the ground or a trunk and rest your finger until the block comes loose.",
    "The bar below shows what you carry. Tap something else to hold it.",
    "Hold a block and tap the picture to put it down at the cross. This also opens doors and speaks to people.",
    "Tap the bag to open your supplies. There you also make tools and everything else.",
    "The pause has a list of all that you can do.",
];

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
/// From here on the number of answers to choose from.
const ANSWERS: u32 = 12;

fn answers(s: &GameState) -> u32 {
    if let Some(choice) = campaign::asks(s) {
        return crate::story::choices::CHOICES[choice as usize].ways.len() as u32;
    }
    s.orders as u32 * (life::Order::ALL.len() as u32 + 1)
}

fn situation(s: &GameState) -> u32 {
    let flag = |on: bool, bit: u32| on as u32 * bit;
    if s.app_mode != AppMode::InGame {
        return flag(s.menu.writes(), WRITES);
    }
    let talks = s.campaign.as_ref().is_some_and(|c| c.tale.is_some());
    WORLD
        | flag(s.backpack, BAG)
        | flag(s.chat.is_some(), WRITES)
        | flag(s.sheet.is_some() || s.diary.is_some() || talks || s.orders, READS)
        | flag(s.player.seat.is_some(), SEAT)
        | flag(session::engine(s).is_some(), ENGINE)
        | flag(!s.vitals.survival, MAY_FLY)
        | flag(s.campaign.is_some(), DIARY)
        | flag(s.session.online(), ONLINE)
        | flag(s.mouse_captured, CAPTURED)
        | answers(s) << ANSWERS
}

/// Asked after every picture.
#[no_mangle]
pub extern "C" fn forger_situation() -> u32 {
    // SAFETY: the page only calls between two steps of the game.
    unsafe { (*core::ptr::addr_of!(STATE)).as_ref() }.map_or(0, situation)
}

/// A short touch in the world, in points of the picture. False if nothing
/// lies there but the world.
#[no_mangle]
pub extern "C" fn forger_tap(x: i32, y: i32) -> u32 {
    // SAFETY: as above.
    let Some(s) = (unsafe { (*core::ptr::addr_of_mut!(STATE)).as_mut() }) else { return 0 };
    if s.app_mode != AppMode::InGame || s.backpack {
        return 0;
    }
    if s.lessons.next().is_some() && ui::lesson::inside(s.canvas_w, x, y) {
        s.lessons.done = crate::lessons::ALL;
        s.settings.keep_lessons(s.lessons.done);
        return 1;
    }
    if let Some(slot) = ui::hotbar_slot(s.canvas_w, s.canvas_h, x, y) {
        s.inventory.set_selected_slot(slot);
        game::sync_selected_block(&s.inventory, &mut s.player);
        return 1;
    }
    0
}
