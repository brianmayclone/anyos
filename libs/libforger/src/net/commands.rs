//! What players type after a slash. The line is read twice: by the game of
//! whoever types, which knows the names of things in their language, and by
//! the side that decides, which trusts nobody and asks who may do it.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::orders::{self, Order};
use super::protocol::NAME;
use super::server::{Server, HOST};
use super::telling::{line, Line};
use crate::block;
use crate::inventory::MATERIALS;
use crate::math::{floor, V3};
use crate::sim::Sim;
use crate::weather::{Kind, APPROACH};
use crate::world::World;

/// Most of one thing at once.
pub const MOST: u16 = 999;
/// Nobody is sent further out than this.
const FAR: f32 = 100_000.0;
/// Blocks within which a volcano is looked for.
const SEARCH: f32 = 4000.0;
/// Seconds the weather stays that somebody asked for.
const STAYS: f32 = 300.0;

/// Who may use a command.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Rank {
    Anybody,
    /// Players the owner trusts.
    Trusted,
    Owner,
}

/// A command as the list shows it: the word, what follows it, what it does.
pub struct Entry {
    pub word: &'static str,
    pub rest: &'static str,
    pub does: &'static str,
    pub rank: Rank,
}

const fn entry(word: &'static str, rest: &'static str, does: &'static str, rank: Rank) -> Entry {
    Entry { word, rest, does, rank }
}

pub const LIST: [Entry; 17] = [
    entry("time", "7:30 | morning | noon | evening | night", "Set the time of day", Rank::Trusted),
    entry("season", "spring | summer | autumn | winter", "Change the season", Rank::Trusted),
    entry("weather", "clear | cloudy | rain | storm", "Change the weather", Rank::Trusted),
    entry("tp", "X Z | X Y Z | NAME | start | volcano", "Go to a place or a player", Rank::Trusted),
    entry("erupt", "", "Wake the nearest volcano", Rank::Trusted),
    entry("give", "THING [COUNT] [NAME]", "Get things, or give them to a player", Rank::Trusted),
    entry("who", "", "Who is here", Rank::Anybody),
    entry("say", "TEXT", "Write to everybody", Rank::Trusted),
    entry("save", "", "Save the world", Rank::Trusted),
    entry("kick", "NAME", "Send a player away", Rank::Trusted),
    entry("ban", "NAME", "Keep a player out", Rank::Trusted),
    entry("pardon", "NAME", "Let a player in again", Rank::Trusted),
    entry("forget", "NAME", "Free the name of a player", Rank::Trusted),
    entry("trust", "NAME", "Let a player use commands", Rank::Owner),
    entry("distrust", "NAME", "Take that back", Rank::Owner),
    entry("stop", "", "End the server", Rank::Owner),
    entry("help", "", "Show all commands", Rank::Anybody),
];

#[derive(Clone, PartialEq, Debug)]
pub enum Goal {
    /// Without a height it is the surface.
    Spot { x: f32, y: Option<f32>, z: f32 },
    Player(String),
    Start,
    /// Beside the nearest one.
    Volcano,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    Help,
    Time(f32),
    Season(usize),
    Weather(Kind),
    Erupt,
    Go(Goal),
    Give { id: block::Id, count: u16, to: Option<String> },
    Order(Order),
}

/// The entries that begin with what is typed, without the slash.
pub fn fitting(typed: &str) -> impl Iterator<Item = &'static Entry> + '_ {
    let (word, more) = typed.split_once(' ').map_or((typed, false), |(word, _)| (word, true));
    LIST.iter().filter(move |e| if more { e.word == word } else { e.word.starts_with(word) })
}

/// Item names that Tab can insert after `/give `, in inventory order.
/// Prefer an exact spelling over longer names with the same prefix.
pub fn fitting_items(typed: &str, translate: impl Fn(&'static str) -> &'static str, limit: usize) -> Vec<&'static str> {
    let mut prefix = typed.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if prefix.is_empty() {
        return MATERIALS.iter().take(limit).map(|&id| translate(block::name(id))).collect();
    }
    if typed.ends_with(char::is_whitespace) {
        prefix.push(' ');
    }
    let mut names = Vec::new();
    'items: for &id in &MATERIALS {
        let english = block::name(id);
        let local = translate(english);
        let mut partial = None;
        for name in [local, english] {
            let mut letters = name.chars().flat_map(char::to_lowercase);
            if prefix.chars().all(|c| letters.next() == Some(c)) {
                if letters.next().is_none() {
                    names.insert(0, name);
                    names.truncate(limit);
                    continue 'items;
                }
                partial.get_or_insert(name);
            }
            if local == english { break; }
        }
        if names.len() < limit {
            names.extend(partial);
        }
    }
    names
}

const SKY: [(&str, Kind); 4] = [("clear", Kind::Clear), ("cloudy", Kind::Cloudy), ("rain", Kind::Rain), ("storm", Kind::Storm)];
const HOURS: [(&str, f32); 4] = [("morning", 7.0), ("noon", 12.0), ("evening", 18.0), ("night", 22.0)];
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];

fn season(text: &str) -> Option<usize> {
    match text.as_bytes() {
        [digit @ b'0'..=b'3'] => Some((digit - b'0') as usize),
        _ => SEASONS.iter().position(|&name| name == text),
    }
}

fn hour(text: &str) -> Option<f32> {
    if let Some((_, hour)) = HOURS.iter().find(|h| h.0 == text) {
        return Some(*hour);
    }
    let (hours, minutes) = text.split_once(':').unwrap_or((text, "0"));
    let short = |s: &str| (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !short(hours) || !short(minutes) {
        return None;
    }
    let (hours, minutes): (u32, u32) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours as f32 + minutes as f32 / 60.0)
}

fn name(text: &str) -> Option<String> {
    (!text.is_empty() && text.len() <= NAME && !text.chars().any(char::is_control)).then(|| String::from(text))
}

fn goal(rest: &str) -> Option<Goal> {
    if rest == "start" {
        return Some(Goal::Start);
    }
    if rest == "volcano" {
        return Some(Goal::Volcano);
    }
    let numbers: Option<Vec<f32>> = rest.split_whitespace().map(|w| w.parse().ok()).collect();
    let near = |v: f32| v.is_finite() && v.abs() <= FAR;
    match numbers.as_deref() {
        Some(&[x, z]) => (near(x) && near(z)).then_some(Goal::Spot { x, y: None, z }),
        Some(&[x, y, z]) => (near(x) && near(z) && (1.0..250.0).contains(&y)).then_some(Goal::Spot { x, y: Some(y), z }),
        _ => name(rest).map(Goal::Player),
    }
}

/// `#12`, as it travels between games.
fn numbered(text: &str) -> Option<block::Id> {
    text.strip_prefix('#')?.parse().ok().filter(|id| MATERIALS.contains(id))
}

/// The thing may have several words, and so may the player after the count.
fn give(rest: &str, thing: &dyn Fn(&str) -> Option<block::Id>) -> Option<Command> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let (id, used) = (1..=words.len()).rev().find_map(|n| {
        let text = words[..n].join(" ");
        Some((numbered(&text).or_else(|| thing(&text))?, n))
    })?;
    let count = match words.get(used) {
        Some(n) => n.parse().ok().filter(|n| (1..=MOST).contains(n))?,
        None => 1,
    };
    let to = words.get(used + 1..).unwrap_or(&[]).join(" ");
    let to = if to.is_empty() { None } else { Some(name(&to)?) };
    Some(Command::Give { id, count, to })
}

/// Read a line without its slash. `thing` finds a material by its name.
pub fn read(text: &str, thing: &dyn Fn(&str) -> Option<block::Id>) -> Result<Command, Line> {
    let text = text.trim();
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let rest = rest.trim();
    let Some(entry) = LIST.iter().find(|e| e.word == word) else {
        return Err(line("There is no such command. /help shows all of them."));
    };
    let command = match word {
        "help" => rest.is_empty().then_some(Command::Help),
        "time" => hour(rest).map(Command::Time),
        "season" => season(rest).map(Command::Season),
        "weather" => SKY.iter().find(|s| s.0 == rest).map(|s| Command::Weather(s.1)),
        "erupt" => rest.is_empty().then_some(Command::Erupt),
        "tp" => goal(rest).map(Command::Go),
        "give" => give(rest, thing),
        _ => orders::read(text).map(Command::Order),
    };
    command.ok_or_else(|| line("Write it like this: /{} {}").name(String::from(entry.word)).text(entry.rest))
}

impl Command {
    /// As every game understands it, whatever language was typed.
    pub fn write(&self) -> String {
        match self {
            Self::Help => String::from("help"),
            Self::Time(hour) => format!("time {}", clock(*hour)),
            Self::Season(index) => format!("season {}", SEASONS[*index]),
            Self::Weather(kind) => format!("weather {}", SKY[*kind as usize].0),
            Self::Erupt => String::from("erupt"),
            Self::Go(Goal::Start) => String::from("tp start"),
            Self::Go(Goal::Volcano) => String::from("tp volcano"),
            Self::Go(Goal::Player(name)) => format!("tp {}", name),
            Self::Go(Goal::Spot { x, y: Some(y), z }) => format!("tp {} {} {}", x, y, z),
            Self::Go(Goal::Spot { x, y: None, z }) => format!("tp {} {}", x, z),
            Self::Give { id, count, to } => format!("give #{} {} {}", id, count, to.as_deref().unwrap_or("")),
            Self::Order(order) => order.write(),
        }
    }

    pub fn rank(&self) -> Rank {
        let text = self.write();
        let word = text.split(' ').next().unwrap_or("");
        // What the list does not know nobody but the owner may do.
        LIST.iter().find(|e| e.word == word).map_or(Rank::Owner, |e| e.rank)
    }
}

fn clock(hour: f32) -> String {
    let minutes = floor(hour * 60.0 + 0.5) as u32 % 1440;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// What is left to do for the program around the world.
#[derive(Clone, PartialEq, Debug)]
pub enum Deed {
    Hour(f32),
    /// The player at this machine goes there, or gets something.
    Goes(V3),
    Gets(block::Id, u16),
}

/// The player at the hosting machine.
pub struct Host<'a> {
    pub name: &'a str,
    pub at: V3,
    /// Lies in bed.
    pub lies: bool,
}

/// Free room for somebody at a place or above it.
fn stand(world: &World, x: i32, y: i32, z: i32) -> Option<i32> {
    (y.max(1)..254).find(|&y| !world.is_solid(x, y, z) && !world.is_solid(x, y + 1, z))
}

/// Do what belongs to the world. `who` has been asked whether they may. The
/// answer is for them. Orders are not for here.
pub fn carry_out(command: &Command, who: u32, host: Option<Host>, sim: &mut Sim, mut server: Option<&mut Server>) -> (Line, Option<Deed>) {
    let nobody = || (line("There is no player by that name."), None);
    match command {
        Command::Time(hour) => {
            if let Some(server) = server {
                server.hurry();
            }
            (line("It is {} now.").name(clock(*hour)), Some(Deed::Hour(*hour)))
        }
        Command::Season(index) => {
            sim.weather.change_season(*index);
            if let Some(server) = server {
                server.hurry();
            }
            (line("The season is now {}.").text(sim.weather.season_name()), None)
        }
        Command::Weather(kind) => {
            sim.weather.brew(*kind, STAYS + if *kind == Kind::Storm { APPROACH } else { 0.0 });
            if let Some(server) = server {
                server.hurry();
            }
            (line(if *kind == Kind::Storm { "A storm is coming up." } else { "The weather is changing." }), None)
        }
        Command::Erupt => {
            let guest = server.as_ref().and_then(|s| s.guests.iter().find(|g| g.id == who)).map(|g| g.pos);
            let Some(at) = guest.or_else(|| host.as_ref().map(|h| h.at)) else { return nobody() };
            let woken = sim.volcanoes.call(&sim.world, at).is_some();
            (line(if woken { "The volcano wakes up." } else { "There is no volcano nearby." }), None)
        }
        Command::Go(goal) => {
            if sim.riding(who).is_some() {
                return (line("Get off first."), None);
            }
            let lies = server.as_ref().is_some_and(|s| s.vigil.bed(who).is_some());
            if lies || who == HOST && host.as_ref().is_some_and(|h| h.lies) {
                return (line("Get up first."), None);
            }
            let to = match goal {
                Goal::Start => {
                    sim.world.load_start();
                    sim.world.spawn().into()
                }
                Goal::Volcano => {
                    let guest = server.as_ref().and_then(|s| s.guests.iter().find(|g| g.id == who)).map(|g| g.pos);
                    let Some(at) = guest.or_else(|| host.as_ref().map(|h| h.at)) else { return nobody() };
                    let Some(v) = crate::sim::volcano::around(&sim.world, at, SEARCH).first().copied() else { return (line("There is no volcano nearby."), None) };
                    sim.lookout(&v)
                }
                Goal::Player(name) => {
                    let guest = server.as_ref().and_then(|s| s.find(name)).map(|g| g.pos);
                    let Some(at) = guest.or_else(|| host.as_ref().filter(|h| super::access::same(h.name, name)).map(|h| h.at)) else { return nobody() };
                    at
                }
                &Goal::Spot { x, y, z } => {
                    let (cx, cz) = (floor(x), floor(z));
                    sim.world.ensure_chunks_around(cx, cz, 2);
                    let from = y.map_or_else(|| sim.world.top(cx, cz) + 1, floor);
                    let Some(y) = stand(&sim.world, cx, from, cz) else { return (line("There is no room at this place."), None) };
                    [cx as f32 + 0.5, y as f32 + 0.1, cz as f32 + 0.5]
                }
            };
            let answer = line("You are at {}, {}, {} now.").name(format!("{}", floor(to[0]))).name(format!("{}", floor(to[1]))).name(format!("{}", floor(to[2])));
            if who == HOST {
                return (answer, Some(Deed::Goes(to)));
            }
            if let Some(server) = server {
                server.send_to(who, to);
            }
            (answer, None)
        }
        Command::Give { id, count, to } => {
            let host_named = |name: &str| host.as_ref().is_some_and(|h| super::access::same(h.name, name));
            let whom = match to {
                None => who,
                Some(name) if host_named(name) => HOST,
                Some(name) => match server.as_ref().and_then(|s| s.find(name)) {
                    Some(guest) => guest.id,
                    None => return nobody(),
                },
            };
            let deed = if whom == HOST {
                Some(Deed::Gets(*id, *count))
            } else {
                if let Some(guest) = server.as_mut().and_then(|s| s.guests.iter_mut().find(|g| g.id == whom)) {
                    guest.inventory.gain(*id, *count);
                }
                None
            };
            let answer = match to {
                Some(name) => line("{} gets {} × {}.").name(name.clone()).number(*count as u32).text(block::name(*id)),
                None => line("You get {} × {}.").number(*count as u32).text(block::name(*id)),
            };
            (answer, deed)
        }
        Command::Help | Command::Order(_) => (line("There is no such command. /help shows all of them."), None),
    }
}
