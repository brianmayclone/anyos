//! Saved games. The program around the game only knows how to read and write
//! files in one folder; which files there are and what is in them is decided
//! here, so that both programs keep games in the same way.
//!
//! Each game is a file `N.anysky`. Before a new state takes its place the last
//! one becomes `N.old`, so that there is always one that can be read.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::settings::Settings;
use crate::rules::sites::Site;
use crate::rules::{save, World};

/// A folder of the player. Names are plain, without a path.
pub trait Folder {
    fn list(&mut self) -> Vec<String>;
    fn read(&mut self, name: &str) -> Option<Vec<u8>>;
    fn write(&mut self, name: &str, data: &[u8]) -> bool;
    /// Takes the place of a file that is already there.
    fn rename(&mut self, from: &str, to: &str) -> bool;
    fn remove(&mut self, name: &str) -> bool;
    /// Seconds since 1970.
    fn now(&self) -> u64;
    /// The one island of the first version: when it was left, and the save.
    fn first(&mut self) -> Option<(u64, Vec<u8>)> {
        None
    }
}

const MAGIC: &[u8; 8] = b"ANYSKY\x00\x01";
const SETTINGS: &str = "settings.txt";
pub const LONGEST: usize = 28;
/// So many games are seen at once.
pub const PAGE: usize = 6;

/// What the list shows about a game.
#[derive(Clone, PartialEq, Debug)]
pub struct Card {
    pub id: u32,
    pub name: String,
    pub stamp: u64,
    pub played: u64,
    pub crowns: i64,
    pub people: u32,
    pub isles: u8,
    /// Damaged, or from a later version.
    pub broken: bool,
}

pub struct Shelf {
    folder: Box<dyn Folder>,
    pub cards: Vec<Card>,
}

fn number(d: &[u8], at: usize, n: usize) -> Option<u64> {
    Some(d.get(at..at + n)?.iter().rev().fold(0, |a, b| a << 8 | u64::from(*b)))
}

fn pack(name: &str, stamp: u64, world: &mut World) -> Vec<u8> {
    let mut d = MAGIC.to_vec();
    d.extend_from_slice(&stamp.to_le_bytes());
    d.extend_from_slice(&world.now.to_le_bytes());
    d.extend_from_slice(&world.crowns.to_le_bytes());
    d.extend_from_slice(&world.settlers(1).to_le_bytes());
    d.push(world.isles.len() as u8);
    d.push(name.len() as u8);
    d.extend_from_slice(name.as_bytes());
    d.extend_from_slice(&save::write(world));
    d
}

/// The card of a file and where the island begins in it.
fn unpack(id: u32, d: &[u8]) -> Option<(Card, usize)> {
    if d.get(..8)? != MAGIC {
        return None;
    }
    let long = number(d, 37, 1)? as usize;
    let name = core::str::from_utf8(d.get(38..38 + long)?).ok()?;
    let card = Card {
        id, name: clean(name), stamp: number(d, 8, 8)?, played: number(d, 16, 8)?, crowns: number(d, 24, 8)? as i64,
        people: number(d, 32, 4)? as u32, isles: number(d, 36, 1)? as u8, broken: false,
    };
    Some((card, 38 + long))
}

/// Only what our letters can show, and not too long.
pub fn clean(name: &str) -> String {
    name.chars().filter(|c| fits(*c)).take(LONGEST).collect()
}
pub fn fits(c: char) -> bool {
    (' '..='~').contains(&c) || "äöüÄÖÜß".contains(c)
}

/// What a file outside of our folder is called: no signs that lead elsewhere.
pub fn file_name(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect();
    let plain = plain.trim_matches([' ', '-']);
    format!("{}.anysky", if plain.is_empty() { "anySky" } else { plain })
}

impl Shelf {
    pub fn new(folder: Box<dyn Folder>) -> Shelf {
        Shelf { folder, cards: Vec::new() }
    }
    pub fn into_folder(self) -> Box<dyn Folder> {
        self.folder
    }
    pub fn now(&self) -> u64 {
        self.folder.now()
    }
    pub fn settings(&mut self) -> Settings {
        self.folder.read(SETTINGS).and_then(|d| String::from_utf8(d).ok()).map_or_else(Settings::default, |t| Settings::read(&t))
    }
    pub fn keep_settings(&mut self, s: &Settings) -> bool {
        self.folder.write(SETTINGS, s.write().as_bytes())
    }

    /// Take over the island of the first version once. Its file stays as it is.
    pub fn move_in(&mut self, settings: &mut Settings) {
        if settings.moved {
            return;
        }
        if let Some((stamp, mut world)) = self.folder.first().and_then(|(t, d)| Some((t, save::read(&d)?))) {
            if self.store(self.free(), "Meine erste Insel", stamp, &mut world).is_none() {
                return;
            }
        }
        settings.moved = true;
        self.keep_settings(settings);
        self.look();
    }

    fn free(&self) -> u32 {
        self.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1
    }

    /// See again what is there, the latest first.
    pub fn look(&mut self) {
        let mut ids: Vec<u32> = self.folder.list().iter().filter_map(|n| n.strip_suffix(".anysky").or_else(|| n.strip_suffix(".old"))?.parse().ok()).collect();
        ids.sort_unstable();
        ids.dedup();
        self.cards = ids.into_iter().map(|id| {
            let mut found = [".anysky", ".old"].into_iter().filter_map(|end| self.folder.read(&format!("{id}{end}"))).filter_map(|d| {
                let (card, at) = unpack(id, &d)?;
                save::read(&d[at..]).map(|_| card)
            });
            found.next().unwrap_or_else(|| Card { id, name: String::from("Nicht lesbar"), stamp: 0, played: 0, crowns: 0, people: 0, isles: 0, broken: true })
        }).collect();
        self.cards.sort_by(|a, b| (b.stamp, b.id).cmp(&(a.stamp, a.id)));
    }

    /// The world and how many milliseconds ago it was left.
    pub fn load(&mut self, id: u32) -> Option<(World, u64)> {
        let now = self.now();
        [".anysky", ".old"].into_iter().filter_map(|end| self.folder.read(&format!("{id}{end}"))).find_map(|d| {
            let (card, at) = unpack(id, &d)?;
            Some((save::read(&d[at..])?, now.saturating_sub(card.stamp).saturating_mul(1000)))
        })
    }

    fn store(&mut self, id: u32, name: &str, stamp: u64, world: &mut World) -> Option<u32> {
        let (new, file, old) = (format!("{id}.new"), format!("{id}.anysky"), format!("{id}.old"));
        let data = pack(name, stamp, world);
        // Only what has arrived as a whole may push the last state aside.
        if !self.folder.write(&new, &data) || self.folder.read(&new).as_ref() != Some(&data) {
            return None;
        }
        self.folder.rename(&file, &old);
        self.folder.rename(&new, &file).then_some(id)
    }

    /// Save as this game, or as a new one. Returns its number.
    pub fn save(&mut self, id: Option<u32>, name: &str, world: &mut World) -> Option<u32> {
        let id = id.unwrap_or_else(|| self.free());
        let now = self.now();
        let name = clean(name);
        let done = self.store(id, &name, now, world);
        if done.is_some() {
            let card = Card { id, name, stamp: now, played: world.now, crowns: world.crowns, people: world.settlers(1), isles: world.isles.len() as u8, broken: false };
            self.cards.retain(|c| c.id != id);
            self.cards.insert(0, card);
        }
        done
    }

    /// The time it was left stays the same, so that nothing is lost or won.
    pub fn rename(&mut self, id: u32, name: &str) -> bool {
        let Some((mut world, _)) = self.load(id) else { return false };
        let stamp = self.cards.iter().find(|c| c.id == id).map_or(0, |c| c.stamp);
        let done = self.store(id, &clean(name), stamp, &mut world).is_some();
        self.look();
        done
    }
    pub fn remove(&mut self, id: u32) {
        for end in [".anysky", ".old", ".new"] {
            self.folder.remove(&format!("{id}{end}"));
        }
        self.look();
    }

    /// The file of a game that can be read, and its name.
    pub fn export(&mut self, id: u32) -> Option<(String, Vec<u8>)> {
        [".anysky", ".old"].into_iter().filter_map(|end| self.folder.read(&format!("{id}{end}"))).find_map(|d| {
            let (card, at) = unpack(id, &d)?;
            save::read(&d[at..])?;
            Some((card.name, d))
        })
    }

    /// Take in a file from elsewhere as a game of its own. Nothing that is here
    /// already makes room for it.
    pub fn import(&mut self, data: &[u8]) -> Result<(u32, String), &'static str> {
        // Somebody may have put files here in the meantime.
        self.look();
        let id = self.free();
        let Some((card, mut world)) = unpack(id, data).and_then(|(c, at)| Some((c, save::read(&data[at..])?))) else {
            return Err("Kein Spielstand, beschädigt oder aus einer neueren Version");
        };
        // The clock of the other computer may be ahead.
        let stamp = card.stamp.min(self.now());
        let name = self.unused(&card.name);
        if self.store(id, &name, stamp, &mut world).is_none() {
            self.folder.remove(&format!("{id}.new"));
            return Err("Der Spielstand kann nicht gesichert werden");
        }
        self.look();
        Ok((id, name))
    }

    /// This name, with a number behind it if another game has it.
    pub(super) fn unused(&self, name: &str) -> String {
        let used = |n: &str| self.cards.iter().any(|c| c.name == n);
        let mut out = String::from(name);
        let mut n = 2;
        while used(&out) {
            let end = format!(" {n}");
            out = name.chars().take(LONGEST - end.len()).collect::<String>() + &end;
            n += 1;
        }
        out
    }

    /// A name nobody has yet.
    pub fn name(&self) -> String {
        const NAMES: [&str; 8] = ["Morgenwerk", "Wolkenschmiede", "Kesselheim", "Zahnrad am Himmel", "Dampfhafen", "Neue Werkstatt", "Hohe Esse", "Messingau"];
        let used = |n: &str| self.cards.iter().any(|c| c.name == n);
        NAMES.iter().find(|n| !used(n)).map_or_else(|| say!("Insel {}", self.free()), ToString::to_string)
    }
}

/// How long ago something was, in words.
pub fn ago(seconds: u64) -> String {
    let some = |n: u64, one: &str, many: &str| if n == 1 { say!("vor 1 {}", one) } else { say!("vor {} {}", n, many) };
    match seconds {
        0..=89 => String::from("gerade eben"),
        90..=5399 => some((seconds + 30) / 60, "Minute", "Minuten"),
        5400..=86_399 => some((seconds + 1800) / 3600, "Stunde", "Stunden"),
        _ => some(seconds / 86_400, "Tag", "Tagen"),
    }
}

/// The places where a world has settled, for the card.
pub fn places(isles: u8) -> String {
    if isles == 1 { String::from(Site::Home.place().name) } else { say!("{} Inseln", isles) }
}
