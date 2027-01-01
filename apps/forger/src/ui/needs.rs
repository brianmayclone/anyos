//! What a recipe takes and how much of it is there, beside the mouse. Below it
//! how to put the product on a slot, once there is one.

use alloc::format;
use anyos_std::i18n::{t, tf};

use crate::block;
use crate::icons::{self, Icons};
use crate::inventory::{Inventory, Recipe};
use crate::paint::{width, Painter, QUIET, TEXT};

const LINE: i32 = 34;
const HEAD: i32 = 52;
const FOOT: i32 = 22;
const GAP: i32 = 14;
const ENOUGH: u32 = 0xFF9BD88A;
const SHORT: u32 = 0xFFF08C78;

pub fn draw(p: &Painter, mouse: (i32, i32), recipe: &Recipe, inventory: &Inventory, icons: &Icons) {
    let name = t(block::name(recipe.product));
    let (needed, there) = (t("Needed"), t("In the bag"));
    let (a, b) = (width(needed, 11).max(28), width(there, 11).max(36));
    let names = recipe.needs.iter().map(|(id, _)| width(t(block::name(*id)), 12)).max().unwrap_or(0);
    let left = 10 + icons::SIZE as i32 + 6;
    let hint = (inventory.count(recipe.product) > 0).then(|| tf("Right click   Put on slot {}", &[&format!("{}", inventory.selected_slot() + 1)]));
    let below = hint.as_ref().map_or(0, |text| width(text, 11) + 24);
    let wide = (left + names + GAP + a + GAP + b + 12).max(width(name, 14) + 24).max(below);
    let list = HEAD + recipe.needs.len() as i32 * LINE;
    let high = list + 6 + if hint.is_some() { FOOT } else { 0 };
    // Beside the mouse, on the other side where there is no room.
    let x = if mouse.0 + 16 + wide <= p.w { mouse.0 + 16 } else { (mouse.0 - 10 - wide).max(0) };
    let y = (mouse.1 + 16).min(p.h - high - 4).max(0);
    p.panel(x, y, wide, high, 9, 0xFC2C343C, 0xFC1B2126);
    p.frame(x, y, wide, high, 9, 1.0, 0x50FFFFFF);
    p.canvas.draw_text(x + 12, y + 9, TEXT, 1, 14, name);
    if let Some(text) = &hint {
        p.canvas.draw_text(x + 12, y + list + 6, QUIET, 1, 11, text);
    }
    let right = |end: i32, y: i32, size: u16, color: u32, text: &str| p.canvas.draw_text(end - width(text, size), y, color, 1, size, text);
    let (second, first) = (x + wide - 12, x + wide - 12 - b - GAP);
    right(first, y + 33, 11, QUIET, needed);
    right(second, y + 33, 11, QUIET, there);
    for (i, &(id, count)) in recipe.needs.iter().enumerate() {
        let line = y + HEAD + i as i32 * LINE;
        let have = inventory.count(id);
        p.image(x + 10, line + (LINE - icons::SIZE as i32) / 2, icons::SIZE, icons.get(id), have == 0);
        p.canvas.draw_text(x + left, line + 9, TEXT, 1, 12, t(block::name(id)));
        right(first, line + 9, 12, TEXT, &format!("{}", count));
        right(second, line + 9, 12, if have >= count { ENOUGH } else { SHORT }, &format!("{}", have));
    }
}
