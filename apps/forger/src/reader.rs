//! Reads the book on the stand aloud and turns its pages, and the few words
//! that are heard once, when somebody rests at the lake for the first time.

use alloc::format;
use alloc::string::String;

use crate::math::{length, sub};
use crate::session::{rests, Session};
use crate::state::GameState;
use crate::{tome, ui, voices};

/// Who reads the book, and who is heard from far away.
const TELLER: &str = "Storyteller";
const FAR: &str = "Far";
const REST: &str = "Better with you.";
/// Milliseconds between two parts of the book, and before the first one.
const PAUSE: u32 = 1100;
const OPENS: u32 = 700;
/// How long somebody sits before it is heard.
const SITS: u32 = 3500;
/// A recording that is not there after this time will not come.
const LATE: u32 = 9000;
/// Blocks from the bench, the castle is well within.
const NEAR: f32 = 160.0;

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// Begins at this time.
    Waits(u32),
    /// Asked for at this time, not heard yet.
    Asked(u32),
    Speaks,
}

#[derive(Default)]
pub struct Reader {
    /// Part of the book, 0 is its title.
    part: Option<(usize, Turn)>,
    /// Since when somebody sits on the bench.
    sat: Option<(u32, bool)>,
    /// Whether this player has rested here before, `None` if nobody has looked.
    pub rested: Option<bool>,
}

impl Reader {
    /// Whether the book is being read, also between two of its parts.
    pub fn reads(&self) -> bool {
        self.part.is_some()
    }
}

/// Whether somebody is close enough that the recordings are needed soon.
pub fn near(s: &GameState) -> bool {
    s.in_world && s.settings.speech && s.sim.world.lines.cove().is_some_and(|cove| {
        let (x, y, z) = s.player.position();
        length(sub(cove.pos.map(|v| v as f32), [x, y, z])) < NEAR
    })
}

fn words(part: usize) -> Option<&'static str> {
    if part == 0 { Some(tome::TITLE) } else { tome::STORY.get(part - 1).copied() }
}

/// Begin with a part, a moment from now.
pub fn read(s: &mut GameState, part: usize, pause: u32) {
    let now = anyos_std::sys::uptime_ms();
    s.reader.part = s.settings.speech.then_some((part, Turn::Waits(now.wrapping_add(pause))));
}

pub fn open(s: &mut GameState) {
    read(s, 0, OPENS);
}

/// Go on where the pages begin that somebody has turned to.
pub fn turned(s: &mut GameState, spread: usize) {
    if s.reader.part.is_none() {
        return;
    }
    if let Some(part) = ui::tome::begins(s.canvas_w as i32, s.canvas_h as i32, spread) {
        voices::fade(s);
        read(s, part, OPENS);
    }
}

pub fn close(s: &mut GameState) {
    if s.reader.part.take().is_some() {
        voices::fade(s);
    }
}

pub fn step(s: &mut GameState, now: u32) {
    if s.tome.is_none() {
        close(s);
        return rest(s, now);
    }
    let Some((part, turn)) = s.reader.part else { return };
    if !s.settings.speech {
        return close(s);
    }
    let heard = voices::heard(s);
    let next = match turn {
        Turn::Waits(at) if (now.wrapping_sub(at) as i32) < 0 => return,
        Turn::Waits(_) => {
            let Some(words) = words(part) else {
                s.reader.part = None;
                return;
            };
            voices::speak(s, TELLER, words);
            Turn::Asked(now)
        }
        Turn::Asked(at) if !heard && now.wrapping_sub(at) > LATE => {
            s.reader.part = None;
            return;
        }
        Turn::Asked(_) if !heard => return,
        Turn::Asked(_) => Turn::Speaks,
        Turn::Speaks if heard => {
            // The pages follow the voice.
            let told = voices::told(s);
            let at = ui::tome::holds(s.canvas_w as i32, s.canvas_h as i32, part, told);
            if at.is_some_and(|at| s.tome.is_some_and(|open| at > open)) {
                s.tome = at;
            }
            return;
        }
        Turn::Speaks => {
            s.reader.part = Some((part + 1, Turn::Waits(now.wrapping_add(PAUSE))));
            return;
        }
    };
    s.reader.part = Some((part, next));
}

/// Once in every world for every player.
fn rest(s: &mut GameState, now: u32) {
    if s.reader.rested == Some(true) || !rests(s) {
        s.reader.sat = None;
        return;
    }
    if s.reader.rested.is_none() {
        s.reader.rested = Some(noted(s));
        return;
    }
    let busy = s.called.is_some() || voices::heard(s);
    match s.reader.sat {
        None => s.reader.sat = Some((now, false)),
        Some((since, true)) => {
            if busy {
                s.reader.rested = Some(true);
                note(s);
            } else if now.wrapping_sub(since) > SITS + LATE {
                // Not this time, but whenever they sit down again.
                s.reader.sat = Some((now, true));
                voices::hush(s);
            }
        }
        Some((since, false)) if now.wrapping_sub(since) >= SITS && !busy && s.settings.speech => {
            voices::speak(s, FAR, REST);
            s.reader.sat = Some((since, true));
        }
        _ => {}
    }
}

/// A guest has no save of the world, so it is written down at home.
fn path() -> String {
    format!("{}/rested.txt", crate::save::data_root())
}

fn place(s: &GameState) -> Option<String> {
    let world = &s.sim.world;
    let lake = world.lines.cove()?.pos;
    Some(format!("{} {} {}", world.seed, lake[0], lake[2]))
}

fn guest(s: &GameState) -> bool {
    matches!(s.session, Session::Guest { .. })
}

fn noted(s: &GameState) -> bool {
    guest(s) && place(s).is_some_and(|own| crate::files::read(&path()).is_some_and(|all| all.lines().any(|line| line == own)))
}

fn note(s: &GameState) {
    if let Some(own) = place(s).filter(|_| guest(s)) {
        let mut all = crate::files::read(&path()).unwrap_or_default();
        all.push_str(&own);
        all.push('\n');
        crate::files::replace(&path(), all.as_bytes(), false);
    }
}
