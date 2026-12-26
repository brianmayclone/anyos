//! Playing with fingers, only in browsers. The page draws the stick and the
//! buttons and sends the usual keys. Here it learns what it has to offer, and
//! which part of the picture was touched.

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::Relaxed};

use crate::settings::{DepthBlur, GameSettings, Sight};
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

/// What hints about keys say to fingers.
const WORDS: [(&str, &str); 16] = [
    ("Mouse speed", "Speed of the view"),
    ("Click into the picture, then move the mouse.", "Swipe over the picture to look around."),
    ("Walk a few steps with these keys.", "Push the stick on the left. Push it far to run."),
    ("Jump over a step. In water the same key brings you up.", "Tap the arrow to jump over a step. In water it brings you up."),
    ("Aim at the ground or a trunk and hold the button until the block comes loose.", "Aim at the ground or a trunk and rest your finger until the block comes loose."),
    ("The bar below shows what you carry. Choose something else to hold.", "The bar below shows what you carry. Tap something else to hold it."),
    ("Hold a block and aim at the ground to put it down. The same button opens doors and speaks to people.", "Hold a block and tap the picture to put it down at the cross. This also opens doors and speaks to people."),
    ("Open your supplies. There you also make tools and everything else.", "Tap the bag to open your supplies. There you also make tools and everything else."),
    ("Look at the list of all keys. You also find it in the pause.", "The pause has a list of all that you can do."),
    ("Enter: skip the introduction", "Tap here: skip the introduction"),
    ("Keys and mouse", "Playing with fingers"),
    ("Esc closes this.", "The cross closes this."),
    ("Choose with the number keys. It cannot be taken back.", "Tap your choice. It cannot be taken back."),
    ("Right-click once more to hand over what you carry.", "Tap here once more to hand over what you carry."),
    ("1–9   Choose a slot     Click   Put material on slot {}", "Tap something to put it on slot {}. Swipe for more."),
    ("E   Close", ""),
];

pub fn say(text: &'static str) -> &'static str {
    let found = WORDS.iter().find(|(keys, _)| on() && *keys == text);
    found.map_or(text, |(_, fingers)| fingers)
}

/// Rows of a list to choose from, where they were drawn last: x, y, width and
/// height.
static ROWS: [[AtomicI32; 4]; 9] = [const { [const { AtomicI32::new(0) }; 4] }; 9];

pub fn row(number: usize, place: [i32; 4]) {
    if let Some(row) = ROWS.get(number) {
        row.iter().zip(place).for_each(|(old, new)| old.store(new, Relaxed));
    }
}

fn row_at(x: i32, y: i32) -> Option<u32> {
    let inside = |row: &[AtomicI32; 4]| {
        let [left, top, wide, high] = [0, 1, 2, 3].map(|i| row[i].load(Relaxed));
        (left..left + wide).contains(&x) && (top..top + high).contains(&y)
    };
    ROWS.iter().position(inside).map(|i| i as u32)
}

/// The first row in view of supplies that are longer than the picture.
static FIRST: AtomicI32 = AtomicI32::new(0);

/// `rows` in all, `room` of them at once.
pub fn first(rows: i32, room: i32) -> i32 {
    let at = FIRST.load(Relaxed).clamp(0, (rows - room).max(0));
    FIRST.store(at, Relaxed);
    at
}

/// A finger moved the supplies by so many rows.
#[no_mangle]
pub extern "C" fn forger_scroll(rows: i32) {
    FIRST.fetch_add(rows, Relaxed);
}

/// What a phone gets that has to be spared, from little to everything.
struct Detail {
    /// Size of the drawn picture in hundredths.
    size: u32,
    blur: bool,
    reflections: bool,
    shadows: bool,
    /// Blocks to see.
    sight: f32,
}

const DETAILS: [Detail; 6] = [
    Detail { size: 50, blur: false, reflections: false, shadows: false, sight: 56.0 },
    Detail { size: 60, blur: false, reflections: false, shadows: false, sight: 80.0 },
    Detail { size: 70, blur: false, reflections: false, shadows: true, sight: 96.0 },
    Detail { size: 70, blur: false, reflections: true, shadows: true, sight: 112.0 },
    Detail { size: 85, blur: true, reflections: true, shadows: true, sight: 128.0 },
    Detail { size: 100, blur: true, reflections: true, shadows: true, sight: 128.0 },
];

static DETAIL: AtomicUsize = AtomicUsize::new(DETAILS.len() - 1);

fn detail() -> &'static Detail {
    &DETAILS[DETAIL.load(Relaxed).min(DETAILS.len() - 1)]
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

pub fn spared(chosen: &GameSettings) -> GameSettings {
    let mut set = chosen.clone();
    if on() {
        let less = detail();
        set.shadows_enabled &= less.shadows;
        set.reflections &= less.reflections;
        if !less.blur {
            set.depth = DepthBlur::Off;
        }
    }
    set
}

/// The sight does not follow the pictures per second here, which have a limit.
pub fn sight(set: &GameSettings) -> Option<f32> {
    if !on() {
        return set.sight.blocks();
    }
    let most = detail().sight;
    let full = DETAIL.load(Relaxed) + 1 >= DETAILS.len();
    Some(if set.sight == Sight::Auto { most } else { set.sight.blocks().filter(|_| full).unwrap_or(most) })
}

pub fn shrunk(size: u32) -> u32 {
    if on() { size * detail().size / 100 } else { size }
}

/// Makes a smaller picture as large as the canvas, with soft steps between
/// its points. False if nothing was done.
pub fn enlarged(src: &[u32], [sw, sh]: [usize; 2], out: &mut [u32], [w, h]: [usize; 2]) -> bool {
    if !on() || sw < 2 || sh < 2 || w < 2 || h < 2 {
        return false;
    }
    // Two colours at a time, `part` of 256 from `a` to `b`.
    let mix = |a: u32, b: u32, part: u32| {
        let two = |a: u32, b: u32| ((a * (256 - part) + b * part) >> 8) & 0x00FF_00FF;
        two(a & 0x00FF_00FF, b & 0x00FF_00FF) | two(a >> 8 & 0x00FF_00FF, b >> 8 & 0x00FF_00FF) << 8
    };
    // The middle of every point, in parts of 256.
    let place = |i: usize, small: usize, large: usize| {
        let at = (((2 * i + 1) * small * 128 / large) as i32 - 128).clamp(0, (small as i32 - 1) * 256) as usize;
        let first = (at / 256).min(small - 2);
        (first, (at - first * 256) as u32)
    };
    let across: alloc::vec::Vec<(usize, u32)> = (0..w).map(|x| place(x, sw, w)).collect();
    let widen = |row: usize, line: &mut [u32]| {
        let from = &src[row * sw..(row + 1) * sw];
        line.iter_mut().zip(&across).for_each(|(to, &(x, part))| *to = mix(from[x], from[x + 1], part));
    };
    let (mut above, mut below) = (alloc::vec![0; w], alloc::vec![0; w]);
    let mut there = usize::MAX;
    for (y, line) in out.chunks_exact_mut(w).take(h).enumerate() {
        let (row, part) = place(y, sh, h);
        if row != there {
            if there != usize::MAX && row == there + 1 {
                core::mem::swap(&mut above, &mut below);
            } else {
                widen(row, &mut above);
            }
            widen(row + 1, &mut below);
            there = row;
        }
        line.iter_mut().zip(above.iter().zip(&below)).for_each(|(to, (&a, &b))| *to = mix(a, b, part));
    }
    true
}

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

/// How many rows of a list there are to choose from.
fn answers(s: &GameState) -> u32 {
    if let Some(choice) = campaign::asks(s) {
        return crate::story::choices::CHOICES[choice as usize].ways.len() as u32;
    }
    s.orders as u32 * (life::Order::ALL.len() as u32 + 1)
}

fn situation(s: &GameState) -> u32 {
    let flag = |on: bool, bit: u32| on as u32 * bit;
    if s.app_mode != AppMode::InGame {
        return flag(s.menu.writes(), WRITES) | flag(s.app_mode == AppMode::WorldSelect, WORLDS);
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
        | flag(talks, TALKS)
        | flag(s.lab.is_some(), MACHINE)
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
    if !s.backpack && answers(s) > 0 {
        // The keys with numbers do the same.
        return row_at(x, y).filter(|i| *i < answers(s)).is_some_and(|i| crate::typed(s, 0, '1' as u32 + i)) as u32;
    }
    if !s.backpack && s.lessons.next().is_some() && ui::lesson::inside(s.canvas_w, x, y) {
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
