//! What somebody reads who has died: of what, and how often by now.

use anyos_std::i18n::{t, tf};

use crate::paint::{width, wrap, Painter};
use crate::survival::Cause;

/// Below everything else that is still shown.
pub fn shade(p: &Painter) {
    p.fill(0, 0, p.w, p.h, 0, 0x90300808);
}

pub fn draw(p: &Painter, cause: Cause, deaths: u32, ready: bool) {
    let room = (p.w - 72).min(520);
    let lines = wrap(t(cause.words()), 18, room);
    let title = t("You have died");
    let count = tf("Deaths so far: {}", &[&deaths]);
    let hint = t(crate::touch::say("Click or Enter: come back to life"));
    let widths = [width(title, 30), width(&count, 14), width(hint, 13)];
    let wide = lines.iter().map(|l| width(l, 18)).chain(widths).max().unwrap_or(0) + 56;
    let high = 136 + lines.len() as i32 * 25;
    let (cx, mut y) = (p.w / 2, (p.h - high) / 2 - 20);
    p.panel(cx - wide / 2, y, wide, high, 14, 0xE8242B32, 0xF0171C21);
    p.frame(cx - wide / 2, y, wide, high, 14, 1.0, 0x30FFFFFF);
    y += 20;
    p.text_middle(cx, y, 30, 0xFFE8705A, title);
    y += 46;
    for line in &lines {
        p.text_middle(cx, y, 18, 0xFFFFFFFF, line);
        y += 25;
    }
    p.text_middle(cx, y + 2, 14, 0xFFD0D6DA, &count);
    if ready {
        p.text_middle(cx, y + 34, 13, 0xFFA8B0B8, hint);
    }
}
