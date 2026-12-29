//! The island on disk, in `~/.anysky`. The state before the last one is kept
//! too, in case the newest cannot be read.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use anyos_std::{env, fs, sys};
use libanysky::rules::{save, World};

pub struct Store {
    folder: String,
}

/// Seconds since 1970 in UTC.
pub fn now() -> u64 {
    let mut t = [0u8; 8];
    sys::time(&mut t);
    let (mut year, month, day) = (i64::from(u16::from_le_bytes([t[0], t[1]])), i64::from(t[2]), i64::from(t[3]));
    // Days in years that begin in March, so that a leap day is the last one.
    year -= i64::from(month <= 2);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + of_year - 719_468;
    (days * 86_400 + i64::from(t[4]) * 3600 + i64::from(t[5]) * 60 + i64::from(t[6])).max(0) as u64
}

impl Store {
    pub fn new() -> Store {
        let home = env::value("HOME").unwrap_or_default();
        let folder = format!("{}/.anysky", home.trim_end_matches('/'));
        fs::mkdir(&folder);
        Store { folder }
    }
    fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.folder)
    }

    /// The world and how many milliseconds ago it was left.
    pub fn load(&self) -> Option<(World, u64)> {
        for name in ["island", "island.old"] {
            let Ok(data) = fs::read_to_vec(&self.path(name)) else { continue };
            let Some((stamp, rest)) = data.split_first_chunk::<8>() else { continue };
            if let Some(world) = save::read(rest) {
                return Some((world, now().saturating_sub(u64::from_le_bytes(*stamp)).saturating_mul(1000)));
            }
            // Keep what cannot be read, it may be from a later version.
            let _ = fs::write_bytes(&self.path("island.damaged"), &data);
        }
        None
    }

    pub fn save(&self, world: &World) -> bool {
        let mut data: Vec<u8> = now().to_le_bytes().into();
        data.extend_from_slice(&save::write(world));
        if let Ok(last) = fs::read_to_vec(&self.path("island")) {
            if last.len() > 8 && save::read(&last[8..]).is_some() {
                let _ = fs::write_bytes(&self.path("island.old"), &last);
            }
        }
        fs::write_bytes(&self.path("island"), &data).is_ok()
    }
}
