//! The page about the game.

use anyos_std::i18n::{t, tf};

use super::view::View;
use super::{page, Action};
use crate::credits::{self, Line};
use crate::paint::*;

const HEAD: i32 = 26;
const LINE: i32 = 19;
const GAP: i32 = 12;

pub(super) fn draw(v: &mut View) -> Option<Action> {
    let wide = super::PANEL_W.min(v.p.w - 24) - 48;
    // Every line with its height, so the page is as tall as what it says.
    let mut rows = alloc::vec::Vec::new();
    for line in credits::lines() {
        match line {
            Line::Head(head) => rows.push((14, ACCENT, HEAD, alloc::string::String::from(head))),
            Line::Text(text) => {
                rows.extend(wrap(text, 13, wide - 8).into_iter().map(|l| (13, TEXT, LINE, l)));
                if let Some(last) = rows.last_mut() {
                    last.2 += GAP;
                }
            }
        }
    }
    let tall: i32 = rows.iter().map(|r| r.2).sum();
    let (x, mut y, _, foot) = page(v, t("About Forger"), 74 + HEAD + tall + 62);
    v.p.text(x, y, 13, QUIET, &tf("Version {}", &[&credits::VERSION]));
    y += HEAD + 4;
    for (size, color, high, text) in &rows {
        v.p.text(x, y, *size, *color, text);
        y += high;
    }
    v.button(x, foot, 120, t("Back"), true).then_some(Action::Back)
}
