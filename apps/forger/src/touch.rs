//! Playing with fingers, only in browsers. The page draws the stick and the
//! buttons and sends the usual keys. Here it learns what it has to offer, and
//! which part of the picture was touched.

use core::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

#[path = "touch/words.rs"]
mod words;
#[path = "touch/detail.rs"]
mod detail;
#[path = "touch/situation.rs"]
mod situation;
#[path = "touch/page.rs"]
mod page;

pub use detail::{leaves, shrunk, sight, spared};
pub use words::say;

static ON: AtomicBool = AtomicBool::new(false);

/// Whether hints speak of fingers instead of keys.
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// Where messages begin, and how wide their lines may be if they have to be
/// folded: beside the stick, and clear of the gauge.
pub fn messages(wide: i32) -> (i32, i32) {
    if !on() {
        return (14, 0);
    }
    // Upright phones have smaller points, so the stick covers more of them.
    let stick = if wide < 600 { 184 } else { 158 };
    (stick, (wide - stick - 108).clamp(140, 420))
}

/// How far the buttons of the page reach from the left and from above, on the
/// smallest phones that play.
pub fn buttons() -> Option<(i32, i32)> {
    on().then_some((200, 88))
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

/// Text fields on the current picture. The browser needs the rectangles
/// before the next gesture, since a worker reply is too late to focus.
static FIELDS: [[AtomicI32; 5]; 8] = [const { [const { AtomicI32::new(0) }; 5] }; 8];
static COUNT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

pub fn clear_fields() {
    COUNT.store(0, Relaxed);
}

// Keep the game text private. The keyboard only needs the space taken
// by each existing character to give that space back on Backspace.
const LONGEST: usize = 160;
static WIDTHS: [[core::sync::atomic::AtomicU8; LONGEST]; 8] =
    [const { [const { core::sync::atomic::AtomicU8::new(0) }; LONGEST] }; 8];
static LIMITS: [AtomicI32; 8] = [const { AtomicI32::new(0) }; 8];

pub fn field([x, y, w, h]: [i32; 4], chosen: bool, text: &str, most: usize) {
    if !on() || w <= 0 || h <= 0 {
        return;
    }
    let i = COUNT.load(Relaxed);
    if let Some(field) = FIELDS.get(i) {
        for (slot, value) in field.iter().zip([x, y, w, h, chosen as i32]) {
            slot.store(value, Relaxed);
        }
        let mut widths = WIDTHS[i].iter();
        for (c, slot) in text.chars().zip(&mut widths) {
            slot.store(c.len_utf8() as u8, Relaxed);
        }
        if let Some(end) = widths.next() {
            end.store(0, Relaxed);
        }
        LIMITS[i].store(if most <= LONGEST { most as i32 } else { 0 }, Relaxed);
        COUNT.store(i + 1, Relaxed);
    }
}
