//! The campaign on the picture: what somebody says and asks, the letter at
//! the start, and what there is to do.

use crate::block;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};

use super::ACCENT;
use crate::block::name;
use crate::paint::{wrap, Painter};
use crate::campaign::{Speaker, Tale};
use crate::state::GameState;
use crate::story::choices::{CHOICES, NORTH};
use crate::story::pages::PAGES;
use crate::story::sheets::SHEETS;
use crate::story::tasks::{Need, Task, CHAPTERS};
use crate::story::{Facts, Story, Taker};

const W: i32 = 520;
pub(super) const SOFT: u32 = 0xFFD0D6DA;
pub(super) const QUIET: u32 = 0xFFB8C2C9;

const LETTER: &str = "Eikdal. The train stops, the engine sighs once more, and behind the platform the rails simply end. Nobody can tell you who took them. Speak to the people: Mara lives here, and Jorin beside his cold engine.";

/// What people say who wait for the train, one line for each stop.
const LOCALS: [&str; 3] = [
    "So the train really brings something? We had stopped waiting for it.",
    "Set it down there. My children have never seen a wagon this full.",
    "You are the one with the engine. We have made a list, it is not a short one.",
];
/// Words somebody says themselves. What is only a note about a task, or
/// written on a page, is not among them.
pub fn said(tale: &Tale) -> Option<&'static str> {
    match tale.who {
        Speaker::Letter => Some(LETTER),
        Speaker::Local(_, stop) => Some(LOCALS[stop as usize % LOCALS.len()]),
        Speaker::Cast(who) => tale.task?.told.filter(|(by, _)| *by == who).map(|t| t.1),
        Speaker::Page(_) | Speaker::Sheet(_) => None,
    }
}

/// Rows a list has at most.
const ROWS: usize = 6;

/// What is needed, how much there is and what it takes.
fn need(n: &Need, (has, all): (u32, u32)) -> (String, String) {
    let count = format!("{} / {}", has, all);
    let mark = |has: u32| String::from(if has > 0 { "✓" } else { "" });
    match n {
        Need::Bring(who, id, _) => (tf("{} for {}", &[&t(name(*id)), &who.name()]), count),
        Need::Supply(_, id, _) => (String::from(t(name(*id))), count),
        Need::Carry(id, _) => (String::from(t(name(*id))), count),
        Need::Stand(id, _) => (tf("{}, put down", &[&t(name(*id))]), count),
        Need::Join(_) => (String::from(t("Stops joined by rails")), count),
        Need::Reach(_) => (String::from(t("Reach the village")), mark(has)),
        Need::Depth(_) => (String::from(t("Metres below the ground")), count),
        Need::Ride => (String::from(t("Drive the engine")), mark(has)),
        Need::Decide(_) => (String::from(t("Decide")), mark(has)),
        Need::Homes(_) => (String::from(t("Finished houses")), count),
        Need::Water(_) => (String::from(t("Water in the village")), mark(has)),
        Need::Works(id, _) => (tf("{}, running", &[&t(name(*id))]), count),
        Need::Power(_) => (String::from(t("Kilowatts on the line")), count),
        Need::Lit(_) => (String::from(t("Villages with electric light")), count),
        Need::Catch => (String::from(t("Catch who cuts the line")), mark(has)),
        Need::Places(_) => (String::from(t("Old places visited")), count),
        Need::Survey(way) => (String::from(t(CHOICES[NORTH as usize].ways[*way as usize].name)), count),
        Need::Line(_) => (String::from(t("Marks reached by the rails")), count),
        Need::Station(which) => (String::from(t(crate::campaign::stations::name(*which))), count),
        Need::Read => (String::from(t("Diaries read")), count),
        Need::Known(topic) => (tf("Found out: {}", &[&t(crate::research::STUDIES[*topic as usize].name)]), mark(has)),
        Need::Chain(_) => (String::from(t("Reactor without alarm (kW)")), count),
        Need::Seal(_) => (String::from(t("Core shut in (%)")), count),
        Need::Leaks => (String::from(t("Leaks closed")), count),
        Need::Spring => (String::from(t("A fountain in the last village")), mark(has)),
        Need::Dams => (String::from(t("Lower houses behind a dam")), count),
        Need::Flood => (String::from(t("Get through the flood")), mark(has)),
        Need::Ring(part, _) => {
            use crate::story::tasks::Part::*;
            let id = match part {
                Vessel => block::VESSEL,
                Coil => block::COIL,
                Cooler => block::COOLER,
                Heater => block::HEATER,
                Pump => block::PUMP,
                Turbine => block::TURBINE,
                Tank => return (String::from(t("Heavy water in the tank")), format!("{} %", (has * 100 / all.max(1)).min(100))),
            };
            (String::from(t(name(id))), count)
        }
        Need::Burns(_) => (String::from(t("Kilowatts from the ring")), count),
        Need::Pages(_) => (String::from(t("Pages found")), count),
        Need::Temples(_) => (String::from(t("Temples reached")), count),
        Need::Smuggle(_) => (String::from(t("Loads past the guards")), count),
        Need::Copied(_) => (String::from(t("Houses by your helper")), count),
        Need::Street(_) => (String::from(t("Houses in the street")), count),
        Need::Skilled(_) => (String::from(t("Your helper's skill")), count),
        Need::Branch => (String::from(t("By train to a new village")), mark(has)),
        Need::Cargo(_) => (String::from(t("Coal in goods wagons there")), count),
        Need::Shed => (String::from(t("Rubble cleared away")), mark(has)),
        Need::Second => (String::from(t("Number Two in Eikdal")), mark(has)),
        Need::Post(_) => (String::from(t("Rounds in time")), count),
        Need::Glass(_) => (String::from(t("Ripe wheat under glass")), count),
        Need::Swift(_) => (String::from(t("Kilometres per hour")), count),
        Need::Dash(all) => (tf("Under {} minutes", &[&(all / 60)]), mark(has)),
        Need::Record(all) => (tf("Under {} minutes", &[&(all / 60)]), mark(has)),
        Need::Trail(_) => (String::from(t("Places on the trail")), count),
        Need::Cull(_) => (String::from(t("Wolves shot")), count),
        Need::Raids(_) => (String::from(t("Raids without loss")), count),
        Need::Lead(_) => (String::from(t("Baits on the way")), count),
        Need::Rescue(_) => (String::from(t("People saved")), count),
        Need::Fed(_) => (String::from(t("Coal from the belt")), count),
        Need::Beacon => (String::from(t("The light burns")), mark(has)),
        Need::Voyage(_) => (String::from(t("Metres out, then home")), count),
        Need::IceFish(_) => (String::from(t("Fish through the ice")), count),
        Need::Frozen(_) => (String::from(t("Metres on the ice")), count),
        Need::Quench(_) => (String::from(t("Flames put out")), count),
        Need::Sail(_) => (String::from(t("Metres on the water")), count),
        Need::Under(n) => (tf("Dive {} metres deep", &[n]), mark(has)),
        Need::Above(_) => (String::from(t("Height")), count),
        Need::Herd(_) => (String::from(t("Animals in the yard")), count),
        Need::Kinds(_) => (String::from(t("Kinds of machines")), count),
        Need::Cities(_) => (String::from(t("Towns with enough power")), count),
        Need::Lower(_) => (String::from(t("Homes at the river")), count),
        Need::Tell(_) => (String::new(), mark(has)),
        Need::Storm => (String::from(t("Get through the storm")), mark(has)),
    }
}

/// The rows of a task that are shown: what one taker waits for, or all of
/// it. Long lists show what is left.
fn rows(story: &Story, task: &Task, of: Option<Taker>) -> Vec<usize> {
    let mut all: Vec<usize> = (0..task.needs.len()).filter(|&i| of.is_none_or(|of| task.needs[i].goods().is_some_and(|g| g.0 == of))).collect();
    if all.len() > ROWS {
        let done = |i: &usize| task.needs[*i].goods().is_some_and(|g| story.handed(task.number, *i) >= g.2);
        all.sort_by_key(done);
        all.truncate(ROWS);
    }
    all
}

/// Lines with the needs of a task. Returns the place below them.
#[allow(clippy::too_many_arguments)]
fn needs(p: &Painter, x: i32, mut y: i32, w: i32, s: &GameState, story: &Story, task: &Task, rows: &[usize], f: &Facts) -> i32 {
    for &i in rows {
        let n = &task.needs[i];
        let told = s.campaign.as_ref().and_then(|c| crate::campaign::board::told(c, task.number, i));
        let (has, all) = told.unwrap_or_else(|| story.progress(task, i, f));
        let (mut what, mut count) = need(n, (has, all));
        // Who takes it, where the list holds more than one village.
        if let (Need::Supply(stop, id, _), true) = (n, rows.len() > 2) {
            what = tf("{} for {}", &[&t(name(*id)), &place(s, *stop)]);
        }
        if let Need::Water(stop) = n {
            what = tf("A fountain in {}", &[&place(s, *stop)]);
        }
        if let Need::Tell(stop) = n {
            what = place(s, *stop);
        }
        // The clock of the race.
        let clocks = s.campaign.as_ref().map(crate::campaign::board::clocks).unwrap_or_default();
        let clock = match n {
            Need::Record(all) => clocks.record.map(|time| (all, time)),
            Need::Dash(all) => clocks.dash.map(|time| (all, time)),
            _ => None,
        };
        if let Some((all, time)) = clock {
            let left = (*all as i32 - time as i32).max(0);
            (what, count) = (String::from(t("Time left")), format!("{}:{:02}", left / 60, left % 60));
        }
        if let (Need::Post(_), Some((stop, due))) = (n, clocks.mail) {
            let left = due.max(0) as i32;
            (what, count) = (tf("Due in {}", &[&place(s, stop as i32)]), format!("{}:{:02}", left / 60, left % 60));
        }
        p.fill(x, y + 5, 6, 6, 3, if has >= all { ACCENT } else { 0x50FFFFFF });
        p.text(x + 14, y, 12, if has >= all { QUIET } else { 0xFFFFFFFF }, &what);
        p.text_right(x + w, y, 12, QUIET, &count);
        y += 18;
    }
    y
}

/// Everything a task needs, as a list. Returns the place below it.
pub(super) fn list(p: &Painter, x: i32, y: i32, w: i32, s: &GameState, story: &Story, task: &Task) -> i32 {
    crate::theatre::with_facts(s, |f| needs(p, x, y, w, s, story, task, &rows(story, task, None), f))
}

/// Name of the village at a stop.
fn place(s: &GameState, stop: i32) -> String {
    let lines = &s.sim.world.lines;
    let [x, _, z] = lines.village(stop).unwrap_or_default();
    lines.called([x, z]).unwrap_or_default()
}

const WIDE: i32 = 252;

pub(super) fn task_left(width: i32) -> i32 {
    width - WIDE - 14
}

/// Draw open tasks and return the lower edge for messages below them.
pub fn tasks(s: &GameState) -> i32 {
    let Some(c) = s.campaign.as_ref() else { return 0 };
    let open: Vec<&Task> = c.story.open().collect();
    let kept = c.pinned.and_then(|n| open.iter().position(|t| t.number == n)).unwrap_or(0);
    let Some(first) = open.get(kept) else { return 0 };
    let p = Painter::new(&s.canvas);
    let hint = wrap(t(first.hint), 12, WIDE - 28);
    let shown = rows(&c.story, first, None);
    let more: Vec<&&Task> = open.iter().filter(|t| t.number != first.number).take(3).collect();
    let h = 56 + (hint.len() + shown.len()) as i32 * 18 + if more.is_empty() { 0 } else { 10 + more.len() as i32 * 18 };
    let (x, y) = (task_left(s.canvas_w as i32), 14);
    p.panel(x, y, WIDE, h, 10, 0xC0242B32, 0xCC171C21);
    p.text(x + 14, y + 9, 11, QUIET, t(CHAPTERS[first.chapter as usize - 1]));
    p.fill(x + 12, y + 28, 3, 13, 1, ACCENT);
    p.text(x + 21, y + 26, 14, 0xFFFFFFFF, t(first.name));
    let mut at = y + 47;
    for line in &hint {
        p.text(x + 14, at, 12, SOFT, line);
        at += 18;
    }
    at = crate::theatre::with_facts(s, |f| needs(&p, x + 14, at, WIDE - 28, s, &c.story, first, &shown, f));
    if !more.is_empty() {
        p.fill(x + 14, at + 3, WIDE - 28, 1, 0, 0x30FFFFFF);
        at += 10;
    }
    for task in more {
        p.text(x + 14, at, 12, QUIET, t(task.name));
        at += 18;
    }
    y + h
}

/// Somebody's words, what they wait for, and the ways of a question. The
/// upper edge comes back, if there is something.
pub fn draw(s: &GameState) -> Option<i32> {
    let c = s.campaign.as_ref()?;
    let tale = c.tale.as_ref().filter(|_| !s.orders)?;
    let w = W.min(s.canvas_w as i32 - 28);
    let inner = w - 40;
    let shown = tale.task.map_or(Vec::new(), |t| rows(&c.story, t, if matches!(tale.who, Speaker::Local(..)) { tale.who.taker() } else { None }));
    let words = said(tale).unwrap_or_else(|| match tale.who {
        Speaker::Page(n) => PAGES[n as usize % PAGES.len()],
        Speaker::Sheet(n) => SHEETS[n as usize % SHEETS.len()],
        _ => tale.task.map_or(LETTER, |t| t.hint),
    });
    let words = wrap(t(words), 14, inner);
    let asked = crate::theatre::asks(s).map(|c| &crate::story::choices::CHOICES[c as usize]);
    let ways: Vec<(&str, Vec<String>)> = asked.map_or(Vec::new(), |c| c.ways.iter().map(|w| (t(w.name), wrap(t(w.means), 12, inner - 44))).collect());
    let count = shown.len() as i32;
    let high_ways: i32 = ways.iter().map(|w| 34 + w.1.len() as i32 * 16).sum();
    let below = if asked.is_some() { 26 + high_ways } else { count * 18 };
    let h = 48 + words.len() as i32 * 20 + 10 + below + 30;
    let (x, y) = ((s.canvas_w as i32 - w) / 2, (s.canvas_h as i32 - 112 - h).max(8));
    let p = Painter::new(&s.canvas);
    p.panel(x, y, w, h, 14, 0xEC242B32, 0xF2171C21);
    p.frame(x, y, w, h, 14, 1.0, 0x30FFFFFF);
    let page = if let Speaker::Page(n) = tale.who { tf("Diary {} of {}", &[&(n + 1), &(PAGES.len() as u32)]) } else { String::new() };
    p.text(x + 20, y + 14, 17, 0xFFFFFFFF, match tale.who {
        Speaker::Page(_) => &page,
        Speaker::Sheet(_) => t("The pages of the drawer"),
        Speaker::Letter => t("The last rail"),
        Speaker::Cast(w) => w.name(),
        Speaker::Local(name, _) => name,
    });
    let mut at = y + 44;
    for line in &words {
        p.text(x + 20, at, 14, 0xFFE8ECEE, line);
        at += 20;
    }
    at += 10;
    let foot = if let Some(c) = asked {
        p.text(x + 20, at, 14, 0xFFFFFFFF, t(c.ask));
        at += 26;
        for (i, (name, means)) in ways.iter().enumerate() {
            let tall = 28 + means.len() as i32 * 16;
            crate::touch::row(i, [x + 16, at, w - 32, tall]);
            p.fill(x + 16, at, w - 32, tall, 8, 0x24FFFFFF);
            p.fill(x + 24, at + 6, 20, 18, 5, 0x40FFFFFF);
            p.text_middle(x + 34, at + 7, 13, 0xFFFFFFFF, &format!("{}", i + 1));
            p.text(x + 54, at + 6, 14, 0xFFFFFFFF, name);
            for (k, line) in means.iter().enumerate() {
                p.text(x + 54, at + 25 + k as i32 * 16, 12, SOFT, line);
            }
            at += tall + 6;
        }
        "Choose with the number keys. It cannot be taken back."
    } else if let Some(task) = tale.task {
        at = crate::theatre::with_facts(s, |f| needs(&p, x + 20, at, inner, s, &c.story, task, &shown, f));
        let hands = task.needs.iter().any(|n| n.goods().is_some_and(|(to, id, _)| tale.who.taker() == Some(to) && s.inventory.count(id) > 0));
        if hands { "Right-click once more to hand over what you carry." } else { "Esc closes this." }
    } else {
        "Esc closes this."
    };
    p.text(x + 20, at + 6, 12, QUIET, t(crate::touch::say(foot)));
    Some(y)
}

/// What somebody calls out from afar. The upper edge comes back.
pub fn called(s: &GameState) -> Option<i32> {
    let c = s.called.as_ref().filter(|_| !s.orders && s.chat.is_none())?;
    let w = W.min(s.canvas_w as i32 - 28);
    let words = wrap(&c.words, 14, w - 40);
    let h = 44 + words.len() as i32 * 20 + if c.way.is_empty() { 0 } else { 22 };
    let (x, y) = ((s.canvas_w as i32 - w) / 2, (s.canvas_h as i32 - 112 - h).max(8));
    let p = Painter::new(&s.canvas);
    p.panel(x, y, w, h, 12, 0xD8242B32, 0xE0171C21);
    p.text(x + 20, y + 10, 13, SOFT, t(c.who));
    let mut at = y + 31;
    for line in &words {
        p.text(x + 20, at, 14, 0xFFE8ECEE, line);
        at += 20;
    }
    if !c.way.is_empty() {
        p.text(x + 20, at + 3, 13, 0xFFFFFFFF, &c.way);
    }
    Some(y)
}
