//! The line being written, and above it what fits to a command.

use alloc::format;
use anyos_std::i18n::t;

use crate::paint::{width, Painter};
use crate::session::console;
use crate::state::GameState;

const ROW: i32 = 19;
const SIZE: u16 = 13;

/// How far above the lower edge the line stands. Health and air are below it.
fn base(s: &GameState) -> i32 {
    if s.vitals.survival { 138 } else { 114 }
}

fn list(rows: usize) -> i32 {
    match rows {
        0 => 0,
        n => n as i32 * ROW + 14,
    }
}

/// Room that all of it needs below the messages.
pub fn tall(s: &GameState) -> i32 {
    if s.chat.is_some() { list(console::hints(s).len()) + base(s) - 114 } else { 0 }
}

pub fn draw(s: &GameState) {
    let Some(line) = &s.chat else { return };
    let (w, h) = (s.canvas_w as i32, s.canvas_h as i32);
    let p = Painter::new(&s.canvas);
    let wide = if line.starts_with('/') { (w - 16).min(620) } else { w / 2 };
    crate::touch::field([8, h - base(s), wide, 24], true, line, crate::net::protocol::CHAT);
    p.fill(8, h - base(s), wide, 24, 6, 0xB0101418);
    p.text(14, h - base(s) + 5, SIZE, 0xFFFFFFFF, &format!("{}_", line));
    let hints = console::hints(s);
    if hints.is_empty() {
        return;
    }
    let height = list(hints.len());
    let mut y = h - base(s) - height;
    p.fill(8, y, wide, height - 4, 6, 0xD0101418);
    y += 5;
    for hint in &hints {
        p.text(14, y, SIZE, 0xFFFFFFFF, &hint.shown);
        let does = t(hint.does);
        // In a narrow window the command itself counts.
        if width(&hint.shown, SIZE) + width(does, SIZE) + 30 < wide {
            p.text_right(8 + wide - 8, y, SIZE, 0xFFB4BCC2, does);
        }
        y += ROW;
    }
}
