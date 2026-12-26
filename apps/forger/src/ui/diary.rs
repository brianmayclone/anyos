//! The diary: a list of tasks, finds and people on the left, and what there
//! is to know about the chosen one on the right.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use super::tale::{list, SOFT, QUIET};
use super::ACCENT;
use crate::paint::{wrap, Painter};
use crate::state::GameState;
use crate::story::choices::CHOICES;
use crate::story::diary::{entries, thinks, Entry, PARTS};
use crate::story::pages::PAGES;
use crate::story::sheets::SHEETS;
use crate::story::tasks::CHAPTERS;

const WIDE: i32 = 700;
const HIGH: i32 = 440;
const LEFT: i32 = 236;
const ROW: i32 = 22;

/// Move the choice up or down.
pub fn step(s: &mut GameState, by: i32) {
    let Some(n) = s.campaign.as_ref().map(|c| entries(&c.story).len() as i32).filter(|n| *n > 0) else { return };
    if let Some(row) = &mut s.diary {
        *row = (*row as i32 + by).clamp(0, n - 1) as usize;
    }
}

/// Keep the chosen task in the corner of the picture, or let it go.
pub fn pin(s: &mut GameState) {
    let Some(c) = &mut s.campaign else { return };
    if let Some(Entry::Task(task)) = s.diary.and_then(|row| entries(&c.story).get(row).copied()) {
        c.pinned = (c.pinned != Some(task.number)).then_some(task.number);
    }
}

fn title(entry: &Entry) -> String {
    match entry {
        Entry::Task(task) => String::from(t(task.name)),
        Entry::Page(n) => tf("Diary {} of {}", &[&(n + 1), &(PAGES.len() as u32)]),
        Entry::Sheet(n) => tf("Page {} of {}", &[&(n + 1), &(SHEETS.len() as u32)]),
        Entry::Person(who) => String::from(who.name()),
        Entry::Decisions => String::from(t("Your decisions")),
    }
}

/// The longest beginning of a text that fits.
fn fit(text: &str, size: u16, wide: i32) -> String {
    if crate::paint::width(text, size) <= wide {
        return String::from(text);
    }
    let mut out = String::from(text);
    while out.pop().is_some() && crate::paint::width(&out, size) > wide - 10 {}
    format!("{}…", out.trim_end())
}

pub fn draw(s: &GameState) {
    let (Some(row), Some(c)) = (s.diary, s.campaign.as_ref()) else { return };
    let all = entries(&c.story);
    let row = row.min(all.len().saturating_sub(1));
    let p = Painter::new(&s.canvas);
    let (w, h) = (WIDE.min(s.canvas_w as i32 - 24), HIGH.min(s.canvas_h as i32 - 124));
    let (x, y) = ((s.canvas_w as i32 - w) / 2, ((s.canvas_h as i32 - 116 - h) / 2).max(8));
    p.panel(x, y, w, h, 14, 0xF0242B32, 0xF6171C21);
    p.frame(x, y, w, h, 14, 1.0, 0x30FFFFFF);
    p.fill(x + LEFT, y + 16, 1, h - 32, 0, 0x28FFFFFF);
    // The list with its headings; it moves along with the choice.
    let mut lines: Vec<Option<usize>> = Vec::new();
    let mut heads: Vec<usize> = Vec::new();
    for (i, e) in all.iter().enumerate() {
        if i == 0 || all[i - 1].part() != e.part() {
            heads.push(lines.len());
            lines.push(None);
        }
        lines.push(Some(i));
    }
    let fits = ((h - 32) / ROW) as usize;
    let chosen = lines.iter().position(|l| *l == Some(row)).unwrap_or(0);
    let first = (chosen + 3).saturating_sub(fits).min(lines.len().saturating_sub(fits));
    for (k, line) in lines.iter().enumerate().skip(first).take(fits) {
        let at = y + 16 + (k - first) as i32 * ROW;
        let Some(i) = *line else {
            let part = lines.get(k + 1).copied().flatten().map_or(0, |i| all[i].part());
            p.text(x + 16, at + 5, 11, QUIET, t(PARTS[part]));
            continue;
        };
        if i == row {
            p.fill(x + 10, at, LEFT - 20, ROW, 6, 0x30FFFFFF);
        }
        if matches!(all[i], Entry::Task(task) if c.pinned == Some(task.number)) {
            p.fill(x + 13, at + 5, 3, 12, 1, ACCENT);
        }
        p.text(x + 22, at + 3, 13, if i == row { 0xFFFFFFFF } else { SOFT }, &fit(&title(&all[i]), 13, LEFT - 40));
    }
    let Some(entry) = all.get(row) else { return };
    let (x, w) = (x + LEFT + 20, w - LEFT - 40);
    let mut at = y + 18;
    let mut write = |size: u16, color: u32, text: &str, gap: i32| {
        for line in wrap(text, size, w) {
            p.text(x, at, size, color, &line);
            at += size as i32 + 6;
        }
        at += gap;
        at
    };
    write(17, 0xFFFFFFFF, &title(entry), 6);
    let mut foot = t("Arrow keys choose, J closes.");
    match entry {
        Entry::Task(task) => {
            write(11, QUIET, t(CHAPTERS[task.chapter as usize - 1]), 2);
            let below = write(13, SOFT, t(task.hint), 6);
            let below = list(&p, x, below, w, s, &c.story, task) + 10;
            if let Some((who, words)) = task.told {
                let lines = wrap(t(words), 12, w - 14);
                let room = ((y + h - 56 - below) / 17).max(0) as usize;
                if room > 1 {
                    p.text(x + 14, below, 12, QUIET, who.name());
                }
                for (k, line) in lines.iter().take(room.saturating_sub(1)).enumerate() {
                    p.text(x + 14, below + 18 + k as i32 * 17, 12, SOFT, line);
                }
                p.fill(x, below, 2, (lines.len() as i32 + 1).min(room as i32) * 17, 1, 0x40FFFFFF);
            }
            foot = t("Enter keeps this task on the picture, J closes.");
        }
        Entry::Page(n) => drop(write(14, SOFT, t(PAGES[*n as usize]), 0)),
        Entry::Sheet(n) => drop(write(14, SOFT, t(SHEETS[*n as usize]), 0)),
        Entry::Person(who) => {
            write(14, SOFT, t(thinks(c.story.trust(*who))), 8);
            for task in c.story.open().filter(|k| k.told.is_some_and(|(by, _)| by == *who)) {
                write(12, QUIET, &tf("Waits for you: {}", &[&t(task.name)]), 0);
            }
        }
        Entry::Decisions => {
            for (i, choice) in CHOICES.iter().enumerate() {
                if let Some(way) = c.story.way(i as u8).and_then(|w| choice.ways.get(w as usize)) {
                    write(11, QUIET, t(choice.ask), -2);
                    write(13, 0xFFFFFFFF, t(way.name), 4);
                }
            }
        }
    }
    p.text(x, y + h - 28, 12, QUIET, foot);
}
