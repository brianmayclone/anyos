//! What fades over the picture: the name of the chosen thing above the bar,
//! and the lids of somebody who falls asleep.

use anyos_std::i18n::t;

use crate::block::{self, Id};
use crate::paint::Painter;

fn faded(color: u32, k: f32) -> u32 {
    let a = ((color >> 24) as f32 * k) as u32;
    a << 24 | color & 0xFF_FFFF
}

/// `low` is the edge the name stands on.
pub fn name(p: &Painter, cx: i32, low: i32, id: Id, k: f32) {
    if k < 0.03 {
        return;
    }
    let text = t(block::name(id));
    let w = libanyui_client::measure_text(text, 1, 14).0 as i32;
    p.fill(cx - w / 2 - 13, low - 26, w + 26, 26, 8, faded(0xB0161A1E, k));
    p.canvas.draw_text(cx - w / 2 + 1, low - 20, faded(0xC0101418, k), 1, 14, text);
    p.canvas.draw_text(cx - w / 2, low - 21, faded(0xFFFFFFFF, k), 1, 14, text);
}

/// A line in the lower half of the picture.
pub fn line(p: &Painter, text: &str) {
    let w = libanyui_client::measure_text(text, 1, 16).0 as i32;
    let (x, y) = (p.w / 2 - w / 2, p.h * 2 / 3);
    p.fill(x - 18, y - 9, w + 36, 36, 10, 0xB0161A1E);
    p.canvas.draw_text(x, y, 0xFFFFFFFF, 1, 16, text);
}

/// Two dark lids that meet in the middle, `k` from open to shut.
pub fn lids(p: &Painter, k: f32) {
    if k <= 0.0 {
        return;
    }
    const EDGE: i32 = 90;
    let shut = (k * (p.h / 2 + EDGE) as f32) as i32;
    p.panel(0, 0, p.w, shut - EDGE, 0, 0xFF04050A, 0xFF04050A);
    p.panel(0, shut - EDGE, p.w, EDGE, 0, 0xFF04050A, 0x0004050A);
    p.panel(0, p.h - shut, p.w, EDGE, 0, 0x0004050A, 0xFF04050A);
    p.panel(0, p.h - shut + EDGE, p.w, shut - EDGE, 0, 0xFF04050A, 0xFF04050A);
}
