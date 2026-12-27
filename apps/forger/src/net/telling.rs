//! What a server tells its guests of the story: lines to read, sounds, and a
//! board with everything there is to do. Texts of the game travel as they
//! stand in the program, so everybody reads them in their own language.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use super::protocol::{In, Out};
use crate::math::V3;

type Text = Cow<'static, str>;

/// Longest text, and most of everything on one board.
const TEXT: usize = 255;
const PARTS: usize = 6;
const PACK: usize = 4000;
const ROWS: usize = 400;
const MARKS: usize = 60;

/// A part of a line that is put in where it says `{}`.
#[derive(Clone, PartialEq, Debug)]
pub enum Part {
    /// A text of the game, everybody reads it in their language.
    Text(Text),
    Number(u32),
    /// A name, the same in every language.
    Name(String),
}

/// Something that is told, not translated yet.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub text: Text,
    pub parts: Vec<Part>,
}

/// A line that is told; `{}` in it is a place for a part.
pub fn line(text: &'static str) -> Line {
    Line { text: Cow::Borrowed(text), parts: Vec::new() }
}

impl Line {
    fn with(mut self, part: Part) -> Self {
        self.parts.push(part);
        self
    }

    pub fn text(self, text: &'static str) -> Self {
        self.with(Part::Text(Cow::Borrowed(text)))
    }

    pub fn number(self, n: u32) -> Self {
        self.with(Part::Number(n))
    }

    pub fn name(self, name: String) -> Self {
        self.with(Part::Name(name))
    }
}

/// Sounds the story makes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    PickUp = 0,
    Voice = 1,
    Saw = 2,
    Splash = 3,
}

/// What players see and hear of the story.
#[derive(Clone, PartialEq, Debug)]
pub enum Cue {
    /// Who says it, nobody if empty.
    Say(Text, Line),
    /// Beside the player, and how loud.
    Near(Tone, f32),
    /// In the world: how loud, and where it has half of that.
    At(Tone, V3, f32, f32),
    /// The sun goes to this hour.
    Hour(f32),
}

/// Whose words somebody reads.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Voice {
    Letter,
    /// Somebody of the story, by number.
    Cast(u8),
    /// Somebody at a stop: number of the name, and the stop.
    Local(u8, i8),
    Page(u8),
    Sheet(u8),
}

/// How far a need of an open task is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Row {
    pub task: u8,
    pub need: u8,
    pub has: u32,
    pub all: u32,
}

/// The story as one guest sees it.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Board {
    /// The story itself, as in a save.
    pub story: Vec<u8>,
    pub rows: Vec<Row>,
    /// Places the tasks lead to.
    pub marks: Vec<([i32; 2], Text)>,
    /// Seconds of the own races, and the next stop of the mail with the
    /// seconds left for it.
    pub record: Option<u16>,
    pub dash: Option<u16>,
    pub mail: Option<(i8, i16)>,
    /// Who talks to this guest, and about which task.
    pub tale: Option<(Voice, Option<u8>)>,
}

impl Cue {
    pub(super) fn write(&self, o: &mut Out) {
        match self {
            Self::Say(who, line) => {
                o.u8(0).text(who, TEXT).text(&line.text, TEXT).u8(line.parts.len().min(PARTS) as u8);
                for part in line.parts.iter().take(PARTS) {
                    match part {
                        Part::Text(text) => o.u8(0).text(text, TEXT),
                        Part::Number(n) => o.u8(1).u32(*n),
                        Part::Name(name) => o.u8(2).text(name, TEXT),
                    };
                }
            }
            Self::Near(tone, volume) => drop(o.u8(1).u8(*tone as u8).f32(*volume)),
            Self::At(tone, pos, volume, reach) => drop(o.u8(2).u8(*tone as u8).v3(*pos).f32(*volume).f32(*reach)),
            Self::Hour(hour) => drop(o.u8(3).f32(*hour)),
        }
    }

    pub(super) fn read(r: &mut In) -> Option<Self> {
        fn tone(r: &mut In) -> Option<Tone> {
            [Tone::PickUp, Tone::Voice, Tone::Saw, Tone::Splash].get(r.u8()? as usize).copied()
        }
        Some(match r.u8()? {
            0 => {
                let (who, text, count) = (r.text(TEXT)?, r.text(TEXT)?, r.u8()? as usize);
                if count > PARTS {
                    return None;
                }
                let parts = (0..count).map(|_| Some(match r.u8()? {
                    0 => Part::Text(Cow::Owned(r.text(TEXT)?)),
                    1 => Part::Number(r.u32()?),
                    2 => Part::Name(r.text(TEXT)?),
                    _ => return None,
                })).collect::<Option<_>>()?;
                Self::Say(Cow::Owned(who), Line { text: Cow::Owned(text), parts })
            }
            1 => Self::Near(tone(r)?, r.f32()?.clamp(0.0, 2.0)),
            2 => Self::At(tone(r)?, r.place()?, r.f32()?.clamp(0.0, 2.0), r.f32()?.clamp(1.0, 500.0)),
            3 => Self::Hour(r.f32()?.clamp(0.0, 24.0)),
            _ => return None,
        })
    }
}

impl Board {
    pub(super) fn write(&self, o: &mut Out) {
        let story = &self.story[..self.story.len().min(PACK)];
        o.u16(story.len() as u16);
        story.iter().for_each(|b| drop(o.u8(*b)));
        let rows = &self.rows[..self.rows.len().min(ROWS)];
        o.u16(rows.len() as u16);
        rows.iter().for_each(|r| drop(o.u8(r.task).u8(r.need).u32(r.has).u32(r.all)));
        let marks = &self.marks[..self.marks.len().min(MARKS)];
        o.u8(marks.len() as u8);
        marks.iter().for_each(|(at, name)| drop(o.u32(at[0] as u32).u32(at[1] as u32).text(name, TEXT)));
        for time in [self.record, self.dash] {
            o.u8(time.is_some() as u8).u16(time.unwrap_or(0));
        }
        let (stop, left) = self.mail.unwrap_or_default();
        o.u8(self.mail.is_some() as u8).u8(stop as u8).u16(left as u16);
        let (kind, a, b) = match self.tale.map(|t| t.0) {
            None => (0, 0, 0),
            Some(Voice::Letter) => (1, 0, 0),
            Some(Voice::Cast(who)) => (2, who, 0),
            Some(Voice::Local(name, stop)) => (3, name, stop as u8),
            Some(Voice::Page(n)) => (4, n, 0),
            Some(Voice::Sheet(n)) => (5, n, 0),
        };
        let task = self.tale.and_then(|t| t.1);
        o.u8(kind).u8(a).u8(b).u8(task.is_some() as u8).u8(task.unwrap_or(0));
    }

    pub(super) fn read(r: &mut In) -> Option<Self> {
        fn time(r: &mut In) -> Option<Option<u16>> {
            let (is, time) = (r.u8()? == 1, r.u16()?);
            Some(is.then_some(time))
        }
        let count = r.u16()? as usize;
        if count > PACK {
            return None;
        }
        let story = (0..count).map(|_| r.u8()).collect::<Option<_>>()?;
        let count = r.u16()? as usize;
        if count > ROWS {
            return None;
        }
        let rows = (0..count).map(|_| Some(Row { task: r.u8()?, need: r.u8()?, has: r.u32()?, all: r.u32()? })).collect::<Option<_>>()?;
        let count = r.u8()? as usize;
        if count > MARKS {
            return None;
        }
        let marks = (0..count).map(|_| {
            let at = [r.u32()? as i32, r.u32()? as i32];
            let inside = at.iter().all(|v| v.unsigned_abs() < 1_000_000);
            Some((at, Cow::Owned(r.text(TEXT)?))).filter(|_| inside)
        }).collect::<Option<_>>()?;
        let (record, dash) = (time(r)?, time(r)?);
        let mail = (r.u8()? == 1, r.u8()? as i8, r.u16()? as i16);
        let (kind, a, b, about, task) = (r.u8()?, r.u8()?, r.u8()?, r.u8()? == 1, r.u8()?);
        let voice = match kind {
            0 => None,
            1 => Some(Voice::Letter),
            2 => Some(Voice::Cast(a)),
            3 => Some(Voice::Local(a, b as i8)),
            4 => Some(Voice::Page(a)),
            5 => Some(Voice::Sheet(a)),
            _ => return None,
        };
        Some(Self { story, rows, marks, record, dash, mail: mail.0.then_some((mail.1, mail.2)), tale: voice.map(|v| (v, about.then_some(task))) })
    }
}
