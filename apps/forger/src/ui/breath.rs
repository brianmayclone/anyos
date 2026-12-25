//! How much air is left: bubbles for the lungs, a gauge for the bottle.

use alloc::format;
use anyos_std::i18n::t;

use super::{bar, BAR_W};
use crate::diving::{Breath, BOTTLE, LUNGS};
use crate::paint::Painter;

const COUNT: i32 = 10;

/// `x` and `y` are those of the bar for the health, on the other side.
pub fn draw(c: &libanyui_client::Canvas, x: i32, y: i32, breath: &Breath, submerged: bool, now: u32) {
    if breath.worn && (submerged || breath.bottle < BOTTLE) {
        let left = breath.bottle as u32;
        let name = format!("{}  {}:{:02}", t("Air bottle"), left / 60, left % 60);
        bar(c, x, y - 34, &name, breath.bottle / BOTTLE, 0xFFF2C84A);
    }
    if !submerged && breath.air >= LUNGS {
        return;
    }
    let p = Painter::new(c);
    let share = breath.air / LUNGS * COUNT as f32;
    let step = BAR_W / COUNT;
    for i in 0..COUNT {
        // They burst one after the other, the next one shrinks.
        let left = (share - i as f32).clamp(0.0, 1.0);
        let shake = if share < 3.5 { ((now / 60 + i as u32 * 3) % 3) as i32 - 1 } else { 0 };
        let size = 6 + (left * 7.0) as i32;
        let (bx, by) = (x + i * step + (step - size) / 2, y - 2 + (13 - size) / 2 + shake);
        if left <= 0.0 {
            p.frame(x + i * step + step / 2 - 3, y + 1, 6, 6, 3, 1.0, 0x60FFFFFF);
            continue;
        }
        p.fill(bx, by, size, size, size / 2, 0xB06CC8F0);
        p.frame(bx, by, size, size, size / 2, 1.2, 0xF0E4F6FF);
        p.fill(bx + size / 4, by + size / 5, 3, 3, 1, 0xF0FFFFFF);
    }
}
