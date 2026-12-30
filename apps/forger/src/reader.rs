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
/// How often the pages look for the voice.
const FOLLOW: u32 = 250;
/// Blocks from the bench, the castle is well within.
const NEAR: f32 = 160.0;

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    /// Begins at this time.
    Waits(u32),
    /// Asked for at this time, not heard yet, and which words those are.
    Asked(u32, u32),
    Speaks(u32),
}

#[derive(Clone, Copy)]
enum Rest {
    Sits,
    /// The same as with the book.
    Asked(u32),
    /// Not this time, but when they sit down again.
    Over,
}

#[derive(Default)]
pub struct Reader {
    /// Part of the book, 0 is its title.
    part: Option<(usize, Turn)>,
    /// Since when somebody sits on the bench.
    sat: Option<(u32, Rest)>,
    /// Size of the picture the open pages were set for, and when the voice
    /// was last followed.
    set: ([u32; 2], u32),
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
    s.reader.set.0 = [s.canvas_w, s.canvas_h];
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
    let Some(open) = s.tome else {
        close(s);
        return rest(s, now);
    };
    let size = [s.canvas_w, s.canvas_h];
    let turned = s.reader.set.0 != size;
    if turned && s.reader.part.is_none() {
        s.tome = Some(open.min(ui::tome::spreads(size[0] as i32, size[1] as i32) - 1));
        s.reader.set = (size, now);
    }
    let Some((part, turn)) = s.reader.part else { return };
    if !s.settings.speech {
        return close(s);
    }
    let heard = voices::heard(s);
    let again = Turn::Waits(now.wrapping_add(PAUSE));
    let next = match turn {
        Turn::Waits(at) if heard || (now.wrapping_sub(at) as i32) < 0 => return,
        Turn::Waits(_) => {
            let Some(words) = words(part) else {
                s.reader.part = None;
                return;
            };
            voices::speak(s, TELLER, words);
            Turn::Asked(now, voices::turn(s))
        }
        // Somebody else had something to say. This part is read again after it.
        Turn::Asked(_, own) | Turn::Speaks(own) if own != voices::turn(s) => again,
        // Whatever comes later is not wanted any more.
        Turn::Asked(at, _) if !heard && now.wrapping_sub(at) > LATE => return close(s),
        Turn::Asked(..) if !heard => return,
        Turn::Asked(_, own) => Turn::Speaks(own),
        Turn::Speaks(_) if heard => {
            // The pages follow the voice, and never go back unless they are
            // set anew for another size.
            if turned || now.wrapping_sub(s.reader.set.1) >= FOLLOW {
                s.reader.set = (size, now);
                let at = ui::tome::holds(size[0] as i32, size[1] as i32, part, voices::told(s));
                s.tome = at.filter(|at| turned || *at > open).or(s.tome);
            }
            return;
        }
        Turn::Speaks(_) => {
            s.reader.part = Some((part + 1, again));
            return;
        }
    };
    s.reader.part = Some((part, next));
}

/// Once in every world for every player.
fn rest(s: &mut GameState, now: u32) {
    if s.reader.rested == Some(true) || !rests(s) {
        // Whoever gets up before it was heard does not hear it elsewhere.
        if let (Some((_, Rest::Asked(own))), false) = (s.reader.sat.take(), s.reader.rested == Some(true)) {
            if own == voices::turn(s) {
                voices::hush(s);
            }
        }
        return;
    }
    if s.reader.rested.is_none() {
        s.reader.rested = Some(noted(s));
        return;
    }
    let heard = voices::heard(s);
    let Some((since, how)) = s.reader.sat else {
        s.reader.sat = Some((now, Rest::Sits));
        return;
    };
    let long = now.wrapping_sub(since);
    match how {
        Rest::Sits if long >= SITS && !heard && s.called.is_none() && s.settings.speech => {
            voices::speak(s, FAR, REST);
            s.reader.sat = Some((now, Rest::Asked(voices::turn(s))));
        }
        Rest::Asked(own) if own != voices::turn(s) => s.reader.sat = Some((now, Rest::Sits)),
        Rest::Asked(_) if heard => {
            s.reader.rested = Some(true);
            note(s);
        }
        Rest::Asked(_) if long > LATE => {
            voices::hush(s);
            s.reader.sat = Some((now, Rest::Over));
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
        // What cannot be read now is still there and must not be lost.
        let Ok(old) = crate::files::read_optional(&path()) else { return };
        let mut all = old.unwrap_or_default();
        all.push_str(&own);
        all.push('\n');
        crate::files::replace(&path(), all.as_bytes(), false);
    }
}
