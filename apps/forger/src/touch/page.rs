//! The functions that the page calls, always between two steps of the game.
//! Their names are those in web/worker.js of the version for browsers.

use core::sync::atomic::Ordering::Relaxed;

use super::detail::DETAIL;
use super::situation::{answers, situation};
use super::{row_at, ON};
use crate::state::{AppMode, GameState, STATE};
use crate::{game, ui};

#[no_mangle]
pub extern "C" fn forger_touch(on: u32) {
    ON.store(on != 0, Relaxed);
}

/// A finger moved the supplies by so many rows.
#[no_mangle]
pub extern "C" fn forger_scroll(rows: i32) {
    ui::table::roll(rows);
}

/// The page has found out how much this phone can do, see web/pace.js. What
/// the player has chosen is kept, it only shows less of it.
#[no_mangle]
pub extern "C" fn forger_detail(level: u32) {
    DETAIL.store(level as usize, Relaxed);
    // SAFETY: the page only calls between two steps of the game.
    if let Some(s) = unsafe { (*core::ptr::addr_of_mut!(STATE)).as_mut() } {
        crate::state::apply_settings(s);
    }
}

/// Pictures per second at most, and 256 more if details may be left out.
#[no_mangle]
pub extern "C" fn forger_pace() -> u32 {
    // SAFETY: as above.
    unsafe { (*core::ptr::addr_of!(STATE)).as_ref() }.map_or(0, |s| s.settings.pace + s.settings.sparing as u32 * 256)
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
    if s.app_mode != AppMode::InGame || s.lab.is_some() {
        return 0;
    }
    if s.vitals.dead.is_some() {
        crate::death::end(s);
        return 1;
    }
    if s.terminal.open {
        crate::ui::terminal::click(s, x, y);
        return 1;
    }
    if s.tome.is_some() {
        crate::ui::tome::click(s, x, y);
        return 1;
    }
    if !s.backpack && answers(s) > 0 {
        // The keys with numbers do the same.
        return row_at(x, y).filter(|i| *i < answers(s)).is_some_and(|i| crate::input::typed(s, 0, '1' as u32 + i)) as u32;
    }
    if !crate::theatre::reads(s) && s.lessons.next().is_some_and(|(_, lesson)| !s.backpack && ui::lesson::inside(s.canvas_w, lesson, x, y)) {
        s.lessons.done = crate::lessons::ALL;
        s.settings.keep_lessons(s.lessons.done);
        return 1;
    }
    if let Some(slot) = ui::place::slot_at(s.canvas_w as i32, s.canvas_h as i32, x, y) {
        s.inventory.set_selected_slot(slot);
        game::sync_selected_block(&s.inventory, &mut s.player);
        return 1;
    }
    0
}

/// Left, top, width, height, selected, byte limit, then UTF-8 widths.
/// Zero ends each list of widths and a zero field width ends the fields.
#[no_mangle]
pub extern "C" fn forger_field(index: usize, part: usize) -> i32 {
    if index >= super::COUNT.load(Relaxed) {
        return 0;
    }
    match part {
        0..=4 => super::FIELDS[index][part].load(Relaxed),
        5 => super::LIMITS[index].load(Relaxed),
        _ => super::WIDTHS[index].get(part - 6).map_or(0, |v| v.load(Relaxed) as i32),
    }
}
