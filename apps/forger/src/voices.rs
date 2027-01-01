//! Reads aloud what people of the story say, in the language of the player.
//! The recordings are a part of the game that may be missing: then everything
//! goes on without them, the words always stand on the picture.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use crate::audio::lips::{Lips, Mouth};
use crate::audio::Sound;
use crate::audio::recording::Recording;
use anyos_std::i18n::{self, t};

use crate::campaign::{Campaign, Speaker};
use crate::state::{AppMode, GameState};
use crate::story::curtain::{self, Part};
use crate::story::prologue::TELLER;
use crate::story::voices::{key, lasts, villager};

const FOLDER: &str = "/Applications/Forger.app/voices";
/// Milliseconds between two lines.
const PAUSE: u32 = 1200;
/// Milliseconds until a recording that is still on its way is looked for again.
const AGAIN: u32 = 400;
/// The chapter of what is read at the lake, far behind those of the story.
const LAKE: u32 = 90;

type Words = (&'static str, &'static str);

/// What the sound of the game remembers of a voice.
#[derive(Default)]
pub struct Talk {
    decoder: Option<Recording>,
    lips: Lips,
    /// The words of the story on the picture that had their turn.
    told: Option<Words>,
    /// Somebody else has asked for what is heard now.
    apart: bool,
    /// A recording that could not be read yet, and when that was.
    late: Option<(String, u32)>,
    /// Chapter and language that were announced.
    ahead: Option<(u8, &'static str)>,
    /// The same for what is read at the lake and in its castle.
    near: Option<&'static str>,
    turn: u32,
    /// Milliseconds of the recording that is heard.
    long: u32,
}

impl Talk {
    fn stop(&mut self) {
        (self.decoder, self.late, self.apart) = (None, None, false);
    }
}

fn path(who: &str, english: &str) -> String {
    format!("{}/{}/{:016x}.ogg", FOLDER, i18n::lang(), key(who, t(english)))
}

/// Read a text of the game aloud. What was said before ends. Gives back how
/// many milliseconds it takes, None if nobody can be heard.
pub fn speak(s: &mut GameState, who: &str, english: &str) -> Option<u32> {
    let long = begin(s, who, english);
    if let Some(a) = &mut s.sound {
        a.talk.apart = long.is_some();
    }
    long
}

/// A line somebody calls out, for a while on the picture.
pub struct Called {
    pub who: &'static str,
    pub words: String,
    /// Where it leads to, never read aloud.
    pub way: String,
    from: u32,
    long: u32,
}

/// Somebody calls out a line that stays as long as it is heard, and long
/// enough to read it.
pub fn tell(s: &mut GameState, who: &'static str, english: &str, way: String) {
    let voice = speak(s, who, english).unwrap_or(0);
    let words = String::from(t(english));
    let read = 3000 + 60 * (words.chars().count() + way.chars().count()) as u32;
    s.called = Some(Called { who, words, way, from: anyos_std::sys::uptime_ms(), long: read.max(voice + 1500) });
}

/// The share of the words that was heard, if somebody speaks.
pub fn told(s: &GameState) -> f32 {
    let Some(a) = s.sound.as_ref().filter(|a| a.talk.long > 0) else { return 0.0 };
    (a.mixer.borrow_mut().speech.told() as f32 / a.talk.long as f32).min(1.0)
}

/// The mouth of whoever speaks now, closed if nobody does.
pub fn mouth(s: &GameState) -> Mouth {
    let Some(a) = &s.sound else { return Mouth::default() };
    let speech = &a.mixer.borrow_mut().speech;
    if speech.speaks() { a.talk.lips.at(speech.told()) } else { Mouth::default() }
}

/// Counts everything that was to be read, so one can tell the own words
/// from those of somebody else.
pub fn turn(s: &GameState) -> u32 {
    s.sound.as_ref().map_or(0, |a| a.talk.turn)
}

/// Whether somebody speaks now.
pub fn heard(s: &GameState) -> bool {
    s.sound.as_ref().is_some_and(|a| a.mixer.borrow_mut().speech.speaks())
}

fn begin(s: &mut GameState, who: &str, english: &str) -> Option<u32> {
    hush(s);
    if !s.settings.speech {
        return None;
    }
    let a = s.sound.as_mut()?;
    a.talk.turn = a.talk.turn.wrapping_add(1);
    let path = path(who, english);
    let Ok(file) = anyos_std::fs::read_to_vec(&path) else {
        a.talk.late = Some((path, anyos_std::sys::uptime_ms()));
        return None;
    };
    play(a, file)
}

fn play(a: &mut Sound, file: Vec<u8>) -> Option<u32> {
    let long = lasts(&file)?;
    a.talk.decoder = Some(Recording::new(file, false)?);
    a.talk.long = long;
    a.talk.lips = Lips::default();
    a.mixer.borrow_mut().speech.begin();
    Some(long)
}

/// Fall silent.
pub fn hush(s: &mut GameState) {
    if let Some(a) = &mut s.sound {
        a.talk.stop();
        a.mixer.borrow_mut().speech.hush();
    }
}

/// Fall silent softly.
pub fn fade(s: &mut GameState) {
    if let Some(a) = &mut s.sound {
        a.talk.stop();
        a.mixer.borrow_mut().speech.fade();
    }
}

/// Whose words of the story are on the picture.
fn shown(c: &Campaign) -> Option<Words> {
    if let Some(end) = &c.sun.finale {
        let Some((Part::Line(i), _)) = end.part() else { return None };
        return end.lines.get(i).map(|line| (TELLER, *line));
    }
    let tale = c.tale.as_ref()?;
    let who = match tale.who {
        Speaker::Letter => TELLER,
        Speaker::Cast(who) => who.name(),
        Speaker::Local(name, _) => villager(name),
        Speaker::Page(_) | Speaker::Sheet(_) => return None,
    };
    crate::ui::tale::said(tale).map(|words| (who, words))
}

/// Whether what is on the picture now has a voice.
pub fn reads(s: &GameState) -> bool {
    s.settings.speech && s.campaign.as_ref().and_then(shown).is_some_and(|(who, words)| {
        anyos_std::fs::stat(&path(who, words), &mut [0; 7]) == 0
    })
}

/// The end waits until each of its lines was read.
fn stretch(s: &mut GameState) {
    let on = s.settings.speech && s.sound.is_some();
    let Some(end) = s.campaign.as_mut().and_then(|c| c.sun.finale.as_mut()) else { return };
    if !on || end.times.iter().any(|t| *t != curtain::LINE) || end.age() > 2000 {
        return;
    }
    for (line, time) in end.lines.iter().zip(&mut end.times) {
        let long = anyos_std::fs::read_to_vec(&path(TELLER, line)).ok().and_then(|f| lasts(&f)).unwrap_or(0);
        // One more than before, so this is done once.
        *time = (long + PAUSE).max(curtain::LINE + 1);
    }
}

/// In a browser the recordings come chapter by chapter while the game runs.
/// The question for a folder of that name tells it which one is needed soon.
/// Elsewhere there is no such folder and all of them are there.
fn announce(s: &mut GameState) {
    let chapter = match &s.campaign {
        Some(c) if s.in_world => Some(c.story.chapter()),
        _ if s.app_mode == AppMode::Campaign => Some(1),
        _ => None,
    };
    let wanted = chapter.filter(|_| s.settings.speech).map(|c| (c, i18n::lang()));
    let near = crate::reader::near(s).then(i18n::lang);
    let Some(a) = &mut s.sound else { return };
    if near.is_some() && a.talk.near != near {
        a.talk.near = near;
        near.inspect(|lang| _ = anyos_std::fs::stat(&format!("{FOLDER}/{lang}/{LAKE}"), &mut [0; 7]));
    }
    if a.talk.ahead == wanted {
        return;
    }
    a.talk.ahead = wanted;
    if let Some((chapter, lang)) = wanted {
        anyos_std::fs::stat(&format!("{FOLDER}/{lang}/{chapter}"), &mut [0; 7]);
    }
}

/// Words whose recording arrives while they are on the picture are still read.
fn catch_up(s: &mut GameState, now: u32) {
    let Some(a) = &mut s.sound else { return };
    let Some((path, tried)) = &mut a.talk.late else { return };
    if now.wrapping_sub(*tried) < AGAIN {
        return;
    }
    *tried = now;
    if let Ok(file) = anyos_std::fs::read_to_vec(path) {
        a.talk.late = None;
        play(a, file);
    }
}

/// Once for every picture: begin and end with the words, and decode ahead.
pub fn tick(s: &mut GameState) {
    stretch(s);
    let now = anyos_std::sys::uptime_ms();
    announce(s);
    catch_up(s, now);
    if s.called.is_some() && heard(s) {
        if let Some(c) = &mut s.called {
            c.long = c.long.max(now.wrapping_sub(c.from) + 1500);
        }
    }
    if s.called.as_ref().is_some_and(|c| now.wrapping_sub(c.from) >= c.long) || s.campaign.as_ref().is_some_and(|c| c.tale.is_some()) {
        s.called = None;
    }
    let words = s.campaign.as_ref().filter(|_| s.in_world).and_then(shown);
    let Some(a) = &mut s.sound else { return };
    if a.talk.told != words {
        a.talk.told = words;
        let apart = a.talk.apart;
        match words {
            Some((who, text)) => _ = begin(s, who, text),
            None if !apart => hush(s),
            None => {}
        }
    }
    let on = s.settings.speech && s.in_world;
    if !on && s.sound.as_ref().is_some_and(|a| a.mixer.borrow_mut().speech.speaks()) {
        hush(s);
    }
    let loud = s.settings.speech_volume as f32 / 100.0 * (s.settings.volume as f32 / 100.0) * 1.2;
    let held = s.app_mode != AppMode::InGame && !s.session.online();
    let reads = on && s.reader.reads();
    let Some(a) = &mut s.sound else { return };
    let waiting = {
        let speech = &mut a.mixer.borrow_mut().speech;
        speech.volume = loud;
        speech.held = held;
        speech.reads = reads;
        speech.left()
    };
    let Some(decoder) = &mut a.talk.decoder else { return };
    if !decoder.fill(waiting, |pcm| {
        a.talk.lips.hear(pcm);
        a.mixer.borrow_mut().speech.add(pcm.iter().step_by(2).copied());
    }) {
        a.mixer.borrow_mut().speech.more = false;
        a.talk.decoder = None;
    }
}
