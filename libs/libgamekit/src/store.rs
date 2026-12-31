//! One JSON file per game in the home folder of the user. It keeps the game
//! that is not finished, the options and the statistics.

use anyos_std::json::Value;
use anyos_std::{env, format, fs, String};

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

    /// The old file stays until the new one is complete.
    pub fn save(&self) {
        if self.path.is_empty() {
            return;
        }
        let new = format!("{}.new", self.path);
        if fs::write_bytes(&new, self.data.to_json_string().as_bytes()).is_ok() && fs::rename(&new, &self.path) != 0 {
            fs::unlink(&self.path);
            fs::rename(&new, &self.path);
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
