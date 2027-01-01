//! What the player prefers. Kept as lines of text, so that older and newer
//! versions of the game understand each other's file.

use alloc::format;
use alloc::string::String;

use crate::words::Tongue;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Setting {
    Sound, Music, Picture, Size, Stock, Speed, Wheel, Keep, Goals, Rate, Tongue,
}
pub const ALL: [Setting; 11] = [Setting::Sound, Setting::Music, Setting::Picture, Setting::Size, Setting::Stock, Setting::Speed, Setting::Wheel, Setting::Keep, Setting::Goals, Setting::Rate, Setting::Tongue];

/// Name in the file, name for the player, what it is about, all values and the usual one.
struct Entry {
    key: &'static str,
    name: &'static str,
    text: &'static str,
    values: &'static [&'static str],
    usual: u8,
}
const LOUD: [&str; 11] = ["aus", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];
static TABLE: [Entry; ALL.len()] = [
    Entry { key: "sound", name: "Klänge", text: "Dampf, Räder, Wind und Glocken", values: &LOUD, usual: 6 },
    Entry { key: "music", name: "Musik", text: "Entsteht beim Spielen, jedes Mal anders", values: &LOUD, usual: 4 },
    Entry { key: "picture", name: "Darstellung", text: "Einfach hilft Rechnern ohne Grafikkarte", values: &["automatisch", "voll", "einfach"], usual: 0 },
    Entry { key: "size", name: "Größe der Tafeln", text: "Schrift und Knöpfe", values: &["automatisch", "100 %", "125 %", "150 %", "200 %", "250 %"], usual: 0 },
    Entry { key: "stock", name: "Lageranzeige", text: "Waren mit oder ohne Namen", values: &["automatisch", "kompakt", "ausführlich"], usual: 0 },
    Entry { key: "speed", name: "Tempo der Kamera", text: "Mit den Tasten über die Insel", values: &["langsam", "normal", "schnell", "sehr schnell"], usual: 1 },
    Entry { key: "wheel", name: "Mausrad", text: "Drehen zum Spieler hin", values: &["entfernt", "nähert"], usual: 0 },
    Entry { key: "keep", name: "Von selbst sichern", text: "Beim Verlassen immer", values: &["nur beim Verlassen", "jede Minute", "alle 5 Minuten", "alle 10 Minuten"], usual: 1 },
    Entry { key: "goals", name: "Nächste Aufgabe", text: "Die Tafel mit dem, was zu tun ist", values: &["verbergen", "zeigen"], usual: 1 },
    Entry { key: "rate", name: "Bilder je Sekunde", text: "Auch mit F3", values: &["verbergen", "zeigen"], usual: 0 },
    Entry { key: "language", name: "Sprache", text: "Automatisch ist die des Rechners", values: &["automatisch", "Deutsch", "English"], usual: 0 },
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
    values: [u8; ALL.len()],
    /// The island of the first version was already taken over.
    pub moved: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { values: core::array::from_fn(|i| TABLE[i].usual), moved: false }
    }
}

impl Setting {
    pub fn name(self) -> &'static str {
        TABLE[self as usize].name
    }
    pub fn text(self) -> &'static str {
        TABLE[self as usize].text
    }
}

impl Settings {
    pub fn get(&self, s: Setting) -> u8 {
        self.values[s as usize]
    }
    pub fn word(&self, s: Setting) -> &'static str {
        TABLE[s as usize].values[usize::from(self.get(s))]
    }
    /// One step up or down. Volumes stop at their ends, all others go round.
    pub fn turn(&mut self, s: Setting, by: i8) {
        let n = TABLE[s as usize].values.len() as i32;
        let v = i32::from(self.get(s)) + i32::from(by);
        self.values[s as usize] = if n > 6 { v.clamp(0, n - 1) } else { v.rem_euclid(n) } as u8;
    }
    /// 0 to 1, louder in even steps for the ear.
    pub fn volume(&self, s: Setting) -> f32 {
        let v = f32::from(self.get(s)) / 10.0;
        v * v
    }
    /// How much larger than usual the plates are, `None` for what fits the window.
    pub fn scale(&self) -> Option<f32> {
        [None, Some(1.0), Some(1.25), Some(1.5), Some(2.0), Some(2.5)][usize::from(self.get(Setting::Size))]
    }
    /// The language of all texts. `system` is the one of the computer.
    pub fn tongue(&self, system: Tongue) -> Tongue {
        [system, Tongue::German, Tongue::English][usize::from(self.get(Setting::Tongue))]
    }
    /// Seconds between two savings, if the game does it by itself.
    pub fn keep(&self) -> Option<f32> {
        [None, Some(60.0), Some(300.0), Some(600.0)][usize::from(self.get(Setting::Keep))]
    }

    pub fn write(&self) -> String {
        let mut out = String::new();
        for (e, v) in TABLE.iter().zip(self.values) {
            out += &format!("{}={v}\n", e.key);
        }
        if self.moved {
            out += "moved=1\n";
        }
        out
    }
    /// Unknown lines and values that make no sense count as if they were not there.
    pub fn read(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            if key == "moved" {
                s.moved = value == "1";
            }
            if let (Some(i), Ok(v)) = (TABLE.iter().position(|e| e.key == key), value.trim().parse::<u8>()) {
                if usize::from(v) < TABLE[i].values.len() {
                    s.values[i] = v;
                }
            }
        }
        s
    }
}
