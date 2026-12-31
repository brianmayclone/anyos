//! One JSON file per game in the home folder of the user. It keeps the game
//! that is not finished, the options and the statistics.

use anyos_std::json::Value;
use anyos_std::lock::Lock;
use anyos_std::{env, format, fs, String};

use crate::worker::Worker;

/// Path and text of the file that is to be written next. A slow drive must not
/// hold up the window.
static NEXT: Lock<Option<(String, String)>> = Lock::new(None);
static WRITER: Worker = Worker::new("saved game", write_all);

fn write_all() {
    WRITER.run(|| NEXT.with(|next| next.is_some()), write_next);
}

/// The old file stays until the new one is complete.
fn write_next() {
    let Some((path, text)) = NEXT.with(Option::take) else { return };
    let new = format!("{path}.new");
    if fs::write_bytes(&new, text.as_bytes()).is_ok() && fs::rename(&new, &path) != 0 {
        fs::unlink(&path);
        fs::rename(&new, &path);
    }
}

/// A larger file is not from us.
const LARGEST: usize = 1 << 20;

pub struct Store {
    /// Empty if there is no protected place. Then nothing is kept.
    path: String,
    pub data: Value,
}

impl Store {
    /// `name` is a plain word, such as `solitaire`.
    pub fn open(name: &str) -> Self {
        let mut buf = [0u8; 256];
        let len = env::get("HOME", &mut buf) as usize;
        let home = buf.get(..len).and_then(|home| core::str::from_utf8(home).ok()).filter(|home| !home.is_empty());
        let folder = match home {
            Some(home) => Some(format!("{home}/.games")),
            None => anyos_std::user_dirs::private_temp(),
        };
        let path = folder.map_or(String::new(), |folder| {
            fs::mkdir(&folder);
            format!("{folder}/{name}.json")
        });
        let data = fs::read_to_vec(&path)
            .ok()
            .filter(|bytes| bytes.len() <= LARGEST)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| Value::parse(&text).ok())
            .filter(|value| value.as_object().is_some())
            .unwrap_or_else(Value::new_object);
        Self { path, data }
    }

    /// Returns at once. A newer save replaces one that still waits.
    pub fn save(&self) {
        if self.path.is_empty() {
            return;
        }
        let file = (self.path.clone(), self.data.to_json_string());
        NEXT.with(|next| *next = Some(file));
        if !WRITER.wake() {
            write_next();
        }
    }

    /// Before the program ends: wait until everything is on the drive.
    pub fn finish(&self) {
        while WRITER.runs() {
            anyos_std::process::sleep(5);
        }
    }

    pub fn flag(&self, key: &str, usual: bool) -> bool {
        self.data[key].as_bool().unwrap_or(usual)
    }

    pub fn number(&self, key: &str) -> u64 {
        self.data[key].as_u64().unwrap_or(0)
    }

    pub fn text(&self, key: &str) -> &str {
        self.data[key].as_str().unwrap_or("")
    }

    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.data.set(key, value.into());
    }
}
