//! The settings for the picture, the game and sound.

use alloc::vec::Vec;
use anyos_std::i18n::t;

use super::view::{View, ROW};
use super::{page, Action, Menu};
use crate::settings::{DayLength, DepthBlur, Sight, Smoothing};
use crate::state::{AppMode, GameState};

/// Rows of the larger part, so the page keeps its size.
const ROWS: i32 = 10;
const TABS: i32 = 46;

pub(super) fn draw(m: &mut Menu, v: &mut View, s: &GameState) -> Option<Action> {
    let (x, top, w, foot) = page(v, t("Settings"), 74 + TABS + ROWS * ROW + 70);
    // Only a strong card has effects to choose from.
    let mut parts: Vec<(u8, &str)> = [(0, "Picture"), (4, "Display"), (3, "Effects"), (1, "Game"), (2, "Sound")].into();
    parts.retain(|p| p.0 != 3 || s.renderer.splendour.is_some());
    let many = parts.len() as i32;
    for (at, (part, name)) in parts.into_iter().enumerate() {
        if v.button(x + at as i32 * ((w + 8) / many), top, (w + 8) / many - 8, t(name), m.part == part) {
            m.part = part;
        }
    }
    let mut y = top + TABS;
    // Low pictures have the rows closer together, above the buttons.
    let rows = if m.part == 4 {
        9
    } else if m.part == 0 { ROWS - 1 - !s.renderer.rays_available() as i32 } else { 7 + 2 * crate::touch::on() as i32 };
    let step = ((foot - 6 - y) / rows).clamp(30, ROW);
    let mut next = || {
        y += step;
        y - step
    };
    let mut c = s.settings.clone();
    let mut changed = false;
    let mut out = None;
    if m.part == 0 {
        let mut quality = c.graphics_quality_index();
        if v.choice(x, next(), w, t("Graphics quality"), t("Fast|Normal|High"), &mut quality) {
            c.set_graphics_quality_from_index(quality);
            changed = true;
        }
        changed |= v.switch(x, next(), w, t("Shadows"), &mut c.shadows_enabled);
        let mut shadow = c.shadow_quality_index();
        if v.choice(x, next(), w, t("Shadow quality"), t("Soft|Normal|Sharp"), &mut shadow) {
            c.set_shadow_quality_from_index(shadow);
            changed = true;
        }
        changed |= v.switch(x, next(), w, t("Water reflections"), &mut c.reflections);
        // Only the picture of a graphics card has edges to smooth and a depth.
        if s.renderer.smooths() {
            let mut sight = c.sight as u32;
            if v.choice(x, next(), w, t("Exact view"), t("Auto|200 m|320 m|500 m"), &mut sight) {
                c.sight = Sight::ALL[sight as usize % 4];
                changed = true;
            }
            // Only what this card can do.
            let ways: Vec<_> = Smoothing::ALL.into_iter().filter(|way| s.renderer.can(*way)).collect();
            let mut at = ways.iter().position(|way| *way == c.smoothing).unwrap_or(0);
            let names: Vec<_> = ways
                .iter()
                .map(|way| match way {
                    Smoothing::Auto => alloc::format!("{} ({})", t("Auto"), t(s.renderer.suits(*way).name())),
                    _ => t(way.name()).into(),
                })
                .collect();
            if v.pick(x, next(), w, t("Antialiasing"), &names, &mut at) {
                c.smoothing = ways[at];
                changed = true;
            }
            v.p.text(x + 24, next() + 1, 12, crate::paint::QUIET, t(ways[at].effect()));
            let mut depth = c.depth as u32;
            if v.choice(x, next(), w, t("Depth of field"), t("Off|Light|Strong"), &mut depth) {
                c.depth = DepthBlur::ALL[depth as usize % 3];
                changed = true;
            }
        }
        if s.renderer.rays_available() {
            changed |= v.switch(x, next(), w, t("Ray tracing"), &mut c.rays);
        }
    } else if m.part == 4 {
        changed |= super::display::draw(v, s, &mut c, [x, w], &mut next);
    } else if m.part == 3 {
        let all = crate::render::splendour::ALL;
        // Two columns, one alone would be too long for most windows.
        let half = all.len().div_ceil(2);
        let wide = (w - 12) / 2;
        let room = foot - 6 - top - TABS;
        // Where there is no room below each line, the chosen one tells.
        let roomy = room / half as i32 >= 76;
        let high = if roomy { 2 * ROW } else { (room - 20) / half as i32 }.min(room / half as i32).max(30);
        let first = v.count;
        for (at, (bit, name, about)) in all.into_iter().enumerate() {
            let (left, y) = (x + (at / half) as i32 * (wide + 12), top + TABS + (at % half) as i32 * high);
            let mut on = c.effects_off & bit == 0;
            if v.switch(left, y, wide, t(name), &mut on) {
                c.effects_off ^= bit;
                changed = true;
            }
            if roomy {
                for (k, line) in crate::paint::wrap(t(about), 12, wide - 20).iter().enumerate() {
                    v.p.text(left + 12, y + 31 + k as i32 * 15, 12, crate::paint::QUIET, line);
                }
            }
        }
        // The mouse may have chosen another line meanwhile.
        if let Some((_, _, about)) = v.focus.checked_sub(first).and_then(|at| all.get(at)).filter(|_| !roomy) {
            v.p.text(x + 12, foot - 24, 12, crate::paint::QUIET, t(about));
        }
    } else if m.part == 1 {
        let mut day = c.day_length as u32;
        if v.choice(x, next(), w, t("Day length"), t("Short|Normal|Long"), &mut day) {
            c.day_length = [DayLength::Short, DayLength::Normal, DayLength::Long][day as usize % 3];
            changed = true;
        }
        changed |= v.switch(x, next(), w, t("Weather and seasons"), &mut c.weather);
        changed |= v.switch(x, next(), w, t("Show tasks"), &mut c.tasks);
        changed |= v.switch(x, next(), w, t("Hints"), &mut c.hints);
        changed |= v.slider(x, next(), w, t(crate::touch::say("Mouse speed")), &mut c.mouse_speed);
        if crate::touch::on() {
            changed |= v.switch(x, next(), w, t("Adapt to this phone"), &mut c.sparing);
            let mut fast = (c.pace > 30) as u32;
            if v.choice(x, next(), w, t("Pictures per second"), "30|60", &mut fast) {
                c.pace = 30 + 30 * (fast & 1);
                changed = true;
            }
        }
        if crate::update::possible() {
            changed |= v.switch(x, next(), w, t("Automatic updates"), &mut c.updates);
        }
        if s.in_world && !s.vitals.survival {
            let mut on = s.player.is_flying();
            if v.switch(x, next(), w, t("Fly"), &mut on) {
                out = Some(Action::Fly(on));
            }
        }
    } else {
        changed |= v.slider(x, next(), w, t("Volume"), &mut c.volume);
        changed |= v.switch(x, next(), w, t("Speech output"), &mut c.speech);
        if c.speech {
            changed |= v.slider(x, next(), w, t("Volume of the voices"), &mut c.speech_volume);
        }
        changed |= v.switch(x, next(), w, t("Music"), &mut c.music);
        if c.music {
            changed |= v.slider(x, next(), w, t("Music volume"), &mut c.music_volume);
        }
    }
    if changed {
        out = Some(Action::Settings(c));
    }
    if v.button(x + 132, foot, 180, t(crate::touch::say("Keys and mouse")), false) {
        out = Some(Action::Go(AppMode::Keys));
    }
    if v.button(x, foot, 120, t("Back"), false) {
        out = Some(Action::Back);
    }
    out
}
