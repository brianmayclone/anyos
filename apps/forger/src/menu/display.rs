//! The settings for the window and the screen.

use anyos_std::i18n::{t, tf};

use super::*;
use crate::display::{changes_modes, points, screens, Mode, Shape, Wish, DOUBT, LIMITS};
use crate::render::size::{scaled, Detail};

fn size(of: [u32; 2]) -> String {
    format!("{} x {}", of[0], of[1])
}

/// Sizes of the screen, each with its best rate, the largest first.
fn modes(all: &[Mode]) -> Vec<Mode> {
    let mut all = all.to_vec();
    all.retain(|m| m.size[0] >= 1024 && m.size[1] >= 720);
    all.sort_by_key(|m| core::cmp::Reverse((m.size[0] * m.size[1], m.size[0], m.hertz)));
    all.dedup_by_key(|m| m.size);
    all
}

/// Draws the rows. True if something has changed.
pub(super) fn draw(v: &mut View, s: &GameState, c: &mut GameSettings, [x, w]: [i32; 2], mut next: impl FnMut() -> i32) -> bool {
    let mut changed = false;
    let all = screens();
    if crate::display::ONE_SWITCH && !crate::touch::on() {
        let mut full = crate::display::is_full(s);
        if v.switch(x, next(), w, t("Full screen"), &mut full) {
            let shape = if full { Shape::Full } else { Shape::Window };
            // Keys of the system may have changed it since.
            if c.window.shape == shape {
                crate::display::set_full(s, full);
            }
            c.window.shape = shape;
            changed = true;
        }
    }
    if let Some(first) = all.first() {
        let names: Vec<_> = Wish::SHAPES.iter().map(|s| String::from(t(s.2))).collect();
        let mut at = Wish::SHAPES.iter().position(|s| s.1 == c.window.shape).unwrap_or(0);
        if v.pick(x, next(), w, t("Window mode"), &names, &mut at) {
            c.window.shape = Wish::SHAPES[at].1;
            changed = true;
        }
        let mut own = all.iter().position(|s| s.key == c.window.screen).unwrap_or(0);
        if all.len() > 1 && c.window.shape != Shape::Window {
            let names: Vec<_> = all.iter().map(|s| s.name.clone()).collect();
            if v.pick(x, next(), w, t("Monitor"), &names, &mut own) {
                c.window.screen = all[own].key.clone();
                // Another screen has other modes.
                c.window.mode = None;
                changed = true;
            }
        }
        if c.window.shape == Shape::Full && changes_modes() {
            let screen = all.get(own).unwrap_or(first);
            let modes = modes(&screen.modes);
            let names: Vec<_> = core::iter::once(format!("{} ({})", t("Monitor"), size(screen.size))).chain(modes.iter().map(|m| format!("{}, {} Hz", size(m.size), m.hertz))).collect();
            let mut at = c.window.mode.and_then(|own| modes.iter().position(|m| m.size == own.size)).map_or(0, |i| i + 1);
            if v.pick(x, next(), w, t("Resolution"), &names, &mut at) {
                c.window.mode = at.checked_sub(1).map(|i| modes[i]);
                changed = true;
            }
        }
        let names = LIMITS.map(|n| if n == 0 { String::from(t("As the monitor")) } else { format!("{}", n) });
        let mut at = LIMITS.iter().position(|n| *n == c.most).unwrap_or(0);
        if v.pick(x, next(), w, t("Frame limit"), &names, &mut at) {
            c.most = LIMITS[at];
            changed = true;
        }
    }
    if s.renderer.smooths() {
        let window = [s.fb_w, s.fb_h];
        let names: Vec<_> = Detail::ALL
            .iter()
            .zip(Detail::KEYS)
            .map(|(d, key)| match d {
                Detail::Auto => format!("{} ({})", t("Auto"), size(s.renderer.drawn(window))),
                _ => format!("{} % ({})", key, size(scaled(window, d.part(window, window, 0)))),
            })
            .collect();
        let mut at = Detail::ALL.iter().position(|d| *d == c.detail).unwrap_or(0);
        if v.pick(x, next(), w, t("3D resolution"), &names, &mut at) {
            c.detail = Detail::ALL[at];
            changed = true;
        }
        v.p.text(x + 24, next() + 1, 12, QUIET, t("Less is faster. Menus and text stay sharp."));
    }
    // As large as the window allows without pages that do not fit.
    let most = (points()[0] / 1000).min(points()[1] / 560).min(4);
    if !crate::display::ONE_SWITCH && most > 1 {
        let names: Vec<_> = (0..=most).map(|n| if n == 0 { String::from(t("Auto")) } else { format!("{} %", n * 100) }).collect();
        let mut at = c.menu_size.min(most) as usize;
        if v.pick(x, next(), w, t("Size of menus"), &names, &mut at) {
            c.menu_size = at as u32;
            changed = true;
        }
    }
    changed |= v.switch(x, next(), w, t("Show frame rate"), &mut c.show_fps);
    let real = points();
    if real[0] > 0 {
        v.p.text(x + 12, next() + 1, 12, QUIET, &tf("The window has {} points.", &[&size(real)]));
    }
    changed
}

/// The question after a new mode. Whoever sees nothing answers nothing.
pub(super) fn doubt(v: &mut View, left: u32) -> Option<Action> {
    let (x, y, w, foot) = page(v, t("Keep this picture?"), 220);
    for (i, line) in wrap(&tf("Without an answer the old one comes back in {} s.", &[&format!("{}", left.min(DOUBT))]), 14, w - 12).iter().enumerate() {
        v.p.text(x, y + i as i32 * 21, 14, QUIET, line);
    }
    // The old one is chosen at first, so a blind enter brings it back.
    let undo = v.button(x, foot, 160, t("Undo"), false);
    let keep = v.button(x + w - 160, foot, 160, t("Keep"), true);
    if undo || left == 0 {
        return Some(Action::Back);
    }
    keep.then_some(Action::Keep)
}
