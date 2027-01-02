//! From mouse and keys to commands: tools, windows and the camera. The program
//! around it only hands in what the player does and how much time has passed.

pub mod act;
pub mod cars;
mod control;
pub mod ears;
pub mod panels;
pub mod parcel;
pub mod plants;
pub mod session;
mod sketch;
pub mod settings;
pub mod shelf;
mod showcase;
mod study;
mod title;
mod voyage;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

pub use session::Session;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Char(char),
    Left, Right, Up, Down, Escape, Tab, Space, Delete, Enter, Back,
    /// Shows how many pictures a second there are.
    Rate,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Left, Right, Middle,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// Pixels from the left upper corner.
    Move(f32, f32),
    Press(Button),
    Release(Button),
    /// Positive is away from the player.
    Wheel(f32),
    Key(Key, bool),
    /// A letter as it was typed, for names. Comes beside the key.
    Text(char),
    /// A letter while Alt is held. Comes beside the key as well.
    Chord(char),
    Size(f32, f32),
}

/// A folder that is gone when the program ends.
#[derive(Default)]
pub struct Pocket {
    pub files: BTreeMap<String, Vec<u8>>,
    pub time: u64,
}

impl shelf::Folder for Pocket {
    fn list(&mut self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        self.files.get(name).cloned()
    }
    fn write(&mut self, name: &str, data: &[u8]) -> bool {
        self.files.insert(String::from(name), data.to_vec());
        true
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        let Some(data) = self.files.remove(from) else { return false };
        self.files.insert(String::from(to), data);
        true
    }
    fn remove(&mut self, name: &str) -> bool {
        self.files.remove(name).is_some()
    }
    fn now(&self) -> u64 {
        self.time
    }
}
