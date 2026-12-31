//! Saved games on their way to another place and back. The game does not know
//! any folders but its own: the program around it asks the player for a file
//! and carries the parcel, see `Session::parcel` and `Session::arrived`.

use alloc::string::String;
use alloc::vec::Vec;

use super::act::Window;
use super::session::Session;
use super::shelf::file_name;
use crate::view::plates::{GREEN, RED};

/// Files above this many bytes are not even read.
pub const LARGEST: u64 = 16 << 20;
/// What the files are called, without the dot.
pub const KIND: &str = "anysky";

#[derive(Clone, PartialEq, Debug)]
pub enum Parcel {
    /// Write this into a file, with a proposal for its name.
    Send { name: String, data: Vec<u8> },
    /// Read a file.
    Fetch,
}

impl Parcel {
    pub fn title(&self) -> &'static str {
        crate::words::t(match self {
            Parcel::Send { .. } => "Spielstand exportieren",
            Parcel::Fetch => "Spielstand importieren",
        })
    }
}

/// How it went.
#[derive(Clone, PartialEq, Debug)]
pub enum Reply {
    Cancelled,
    /// This computer has no window to choose files.
    Nowhere,
    Failed,
    /// What the file is called.
    Sent(String),
    Fetched(Vec<u8>),
}

impl Session {
    fn send(&mut self, parcel: Parcel) {
        if self.waits {
            return self.toast(String::from("Das Dateifenster ist schon offen"), RED);
        }
        (self.waits, self.parcel) = (true, Some(parcel));
    }

    pub(super) fn export(&mut self) {
        let Some(id) = self.row else { return };
        // What is played right now goes as it is now.
        if !self.title && self.game == Some(id) && !self.keep() {
            return;
        }
        match self.shelf.export(id) {
            Some((name, data)) => self.send(Parcel::Send { name: file_name(&name), data }),
            None => self.toast(String::from("Dieses Spiel ist nicht lesbar und bleibt, wie es ist"), RED),
        }
    }
    pub(super) fn import(&mut self) {
        self.send(Parcel::Fetch);
    }

    /// The program around the game is done with the parcel.
    pub fn arrived(&mut self, reply: Reply) {
        self.waits = false;
        match reply {
            Reply::Cancelled => {}
            Reply::Nowhere => self.toast(String::from("Hier fehlt das Programm zenity, das nach einer Datei fragt"), RED),
            Reply::Failed => self.toast(String::from("Die Datei kann nicht gelesen oder geschrieben werden"), RED),
            Reply::Sent(name) => self.toast(say!("Exportiert: {}", name), GREEN),
            Reply::Fetched(data) => match self.shelf.import(&data) {
                Ok((id, name)) => {
                    if self.window == Some(Window::Saves) {
                        self.row = Some(id);
                        self.page = self.shelf.cards.iter().position(|c| c.id == id).unwrap_or(0) / super::shelf::PAGE;
                    }
                    self.toast(say!("Importiert: {}", name), GREEN);
                }
                Err(why) => self.toast(String::from(why), RED),
            },
        }
    }
}
