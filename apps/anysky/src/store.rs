//! The folder `~/.anysky` with the saved games, for `libanysky::play::shelf`.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use anyos_std::{env, fs, sys};
use libanysky::play::shelf::Folder;

pub struct Disk {
    folder: String,
}

/// Seconds since 1970 in UTC.
fn now() -> u64 {
    let mut t = [0u8; 8];
    sys::time(&mut t);
    let (mut year, month, day) = (i64::from(u16::from_le_bytes([t[0], t[1]])), i64::from(t[2]), i64::from(t[3]));
    // Days in years that begin in March, so that a leap day is the last one.
    year -= i64::from(month <= 2);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + of_year - 719_468;
    (days * 86_400 + i64::from(t[4]) * 3600 + i64::from(t[5]) * 60 + i64::from(t[6])).max(0) as u64
}

impl Disk {
    pub fn new() -> Disk {
        let home = env::value("HOME").unwrap_or_default();
        let folder = format!("{}/.anysky", home.trim_end_matches('/'));
        fs::mkdir(&folder);
        Disk { folder }
    }
    fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.folder)
    }
}

impl Folder for Disk {
    fn list(&mut self) -> Vec<String> {
        fs::read_dir(&self.folder).map_or_else(|_| Vec::new(), |d| d.filter(|e| e.is_file()).map(|e| e.name.to_string()).collect())
    }
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        fs::read_to_vec(&self.path(name)).ok()
    }
    fn write(&mut self, name: &str, data: &[u8]) -> bool {
        fs::write_bytes(&self.path(name), data).is_ok()
    }
    fn rename(&mut self, from: &str, to: &str) -> bool {
        // Not every file system lets one file take the place of another.
        let (from, to) = (self.path(from), self.path(to));
        fs::rename(&from, &to) == 0 || (fs::unlink(&to) == 0 && fs::rename(&from, &to) == 0)
    }
    fn remove(&mut self, name: &str) -> bool {
        fs::unlink(&self.path(name)) == 0
    }
    fn now(&self) -> u64 {
        now()
    }
    /// The first version kept one island, behind the time it was left.
    fn first(&mut self) -> Option<(u64, Vec<u8>)> {
        ["island", "island.old"].into_iter().find_map(|name| {
            let data = self.read(name)?;
            let (stamp, rest) = data.split_first_chunk::<8>()?;
            libanysky::rules::save::read(rest).map(|_| (u64::from_le_bytes(*stamp), rest.to_vec()))
        })
    }
}
