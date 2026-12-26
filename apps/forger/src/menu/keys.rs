//! The page with all keys, in two columns.

use anyos_std::i18n::t;

use super::view::View;
use super::{page_of, Action};
use crate::keys::COLUMNS;
use crate::paint::*;
use crate::touch::say;

const LINE: i32 = 27;
const HEAD: i32 = 30;
const GAP: i32 = 12;

fn tall() -> i32 {
    let column = |groups: &&[crate::keys::Group]| groups.iter().map(|g| HEAD + GAP + g.lines.len() as i32 * LINE).sum::<i32>();
    COLUMNS.iter().map(column).max().unwrap_or(0)
}

/// With fingers there are no keys: the steps of the introduction say it all.
fn fingers(v: &mut View) -> Option<Action> {
    let (x, mut y, w, foot) = page_of(v, t(say("Keys and mouse")), 540, 460);
    for lesson in &crate::lessons::LESSONS[..7] {
        v.p.text(x, y, 13, ACCENT, t(lesson.name));
        for line in wrap(t(say(lesson.hint)), 13, w - 110) {
            v.p.text(x + 110, y, 13, 0xFFE0E4E8, &line);
            y += 18;
        }
        y += 8;
    }
    buttons(v, x, foot)
}

pub(super) fn draw(v: &mut View) -> Option<Action> {
    if crate::touch::on() {
        return fingers(v);
    }
    let (x, top, w, foot) = page_of(v, t("Keys and mouse"), 800, 74 + tall() + 60);
    let half = w / 2;
    for (i, groups) in COLUMNS.iter().enumerate() {
        let x = x + i as i32 * (half + 8);
        let room = half - 8;
        let mut y = top;
        for group in groups.iter() {
            v.p.text(x, y, 14, ACCENT, t(group.name));
            y += HEAD;
            for line in group.lines {
                let mut at = x;
                for key in line.keys {
                    at += v.p.key(at, y - 3, t(key)) + 4;
                }
                let at = (at + 8).max(x + 124);
                // A long translation becomes smaller before it leaves the column.
                let text = t(line.does);
                let size = [13, 12, 11, 10].into_iter().find(|size| at + width(text, *size) <= x + room).unwrap_or(9);
                v.p.text(at, y + (14 - size as i32) / 2, size, 0xFFE0E4E8, text);
                y += LINE;
            }
            y += GAP;
        }
    }
    buttons(v, x, foot)
}

fn buttons(v: &mut View, x: i32, foot: i32) -> Option<Action> {
    let mut out = None;
    if v.button(x, foot, 120, t("Back"), true) {
        out = Some(Action::Back);
    }
    if v.button(x + 132, foot, 250, t("Show the introduction again"), false) {
        out = Some(Action::Lessons);
    }
    out
}
