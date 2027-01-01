//! The shortcuts that were already shown. What the user takes away stays away,
//! so a shortcut without an application is made only once.
use super::{user_dirs, WxeConfig};
use crate::profile;
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;

const FOLDER: &str = "AppData/Local/anyOS";

pub struct Shown {
    file: String,
    text: String,
    names: Vec<String>,
    time: u32,
    drive: String,
}

fn changed(path: &str) -> Option<u32> {
    let mut stat = [0; 7];
    (fs::stat(path, &mut stat) == 0).then_some(stat[6])
}

impl Shown {
    /// An account keeps its lists in its own profile: the folder of WXE itself
    /// is only for administrators. `name` is that of the list there, which
    /// counts until the account has its own.
    pub fn load(config: &WxeConfig, name: &str) -> Self {
        let shared = format!("{}/{name}", config.db);
        let mut file = shared.clone();
        if user_dirs::account().is_some() {
            let folder = format!("{}/{}/{FOLDER}", config.drive_c, profile::folder());
            if crate::rootfs::ensure_dir(&folder) {
                file = format!("{folder}/{name}");
            }
        }
        let from = if changed(&file).is_some() { &file } else { &shared };
        let text = fs::read_to_string(from).unwrap_or_default();
        let names = text.lines().map(String::from).collect();
        Self { time: changed(from).unwrap_or(0), file, text, names, drive: config.drive_c.clone() }
    }

    /// Not for a shortcut that is newer than the list: its program was
    /// installed again, perhaps after another account had removed it.
    pub fn has(&self, link: &str) -> bool {
        self.names.iter().any(|name| name == link) && !self.newer(link)
    }

    fn newer(&self, link: &str) -> bool {
        changed(&format!("{}/{link}", self.drive)).is_some_and(|time| time > self.time)
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Writes also if only the time of the list has to move on.
    pub fn save(&self, names: &[String]) -> bool {
        let text = names.join("\n");
        (text == self.text && !names.iter().any(|link| self.newer(link))) || fs::write_bytes(&self.file, text.as_bytes()).is_ok()
    }
}
