//! The step of the introduction that comes next, in the upper middle.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::lessons::{Lesson, LESSONS};
use crate::paint::{wrap, Painter, ACCENT, QUIET, TEXT};
use crate::touch::say;
use super::place::{self, Place, LINE, WIDE};

fn lines(lesson: &Lesson) -> Vec<String> {
    wrap(t(say(lesson.hint)), 13, WIDE - 36)
}

/// Whether this place of the picture belongs to the step.
#[cfg(target_family = "wasm")]
pub fn inside(w: u32, lesson: &Lesson, x: i32, y: i32) -> bool {
    place::lesson(w as i32, lines(lesson).len(), crate::touch::buttons()).contains(x, y)
}

pub fn draw(canvas: &libanyui_client::Canvas, number: usize, lesson: &Lesson) {
    let p = Painter::new(canvas);
    let lines = lines(lesson);
    let Place { x, y, h, .. } = place::lesson(p.w, lines.len(), crate::touch::buttons());
    p.panel(x, y, WIDE, h, 12, 0xD8242B32, 0xE4171C21);
    p.frame(x, y, WIDE, h, 12, 1.0, 0x30FFFFFF);
    p.text(x + 18, y + 14, 17, TEXT, t(lesson.name));
    let keys = if crate::touch::on() { &[] } else { lesson.keys };
    // From the right, so that the caps end at the edge.
    let all: i32 = keys.iter().map(|key| p.key_width(t(key)) + 5).sum();
    let mut at = x + WIDE - 13 - all;
    for key in keys {
        at += p.key(at, y + 13, t(key)) + 5;
    }
    for (i, line) in lines.iter().enumerate() {
        p.text(x + 18, y + 44 + i as i32 * LINE, 13, 0xFFE0E4E8, line);
    }
    let foot = y + h - 28;
    for i in 0..LESSONS.len() {
        let color = if i <= number { ACCENT } else { 0x50FFFFFF };
        p.fill(x + 18 + i as i32 * 14, foot + 5, if i == number { 10 } else { 7 }, 7, 3, color);
    }
    p.text_right(x + WIDE - 18, foot, 12, QUIET, t(say("Enter: skip the introduction")));
}
