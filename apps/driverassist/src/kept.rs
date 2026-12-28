//! What the session of the visit needs to go on, also after a restart. The
//! kernel keeps it where no other program can read it.
use alloc::{format, string::String, vec::Vec};
use anyos_std::driver_visit;
use libassist::{
    end::{hex, unhex},
    pairing::Paired,
};

use crate::relay::Pass;

/// A version, three keys and the pass. The name of a driver can follow.
const WORDS: usize = 5;

pub struct Kept {
    pub own: [u8; 32],
    pub paired: Paired,
    pub pass: Pass,
}

impl Kept {
    /// The desktop signs out as soon as this is kept.
    pub fn begin(&self) -> bool {
        let keys = [hex(&self.own), hex(&self.paired.theirs), hex(&self.paired.place)].join(" ");
        driver_visit::begin(format!("1 {keys} {}", self.pass.lasting()).as_bytes())
    }

    /// Remember on the disk which driver is tried now, or that none is.
    pub fn trying(name: Option<&str>) -> bool {
        let Some(text) = driver_visit::data().and_then(|d| String::from_utf8(d).ok()) else { return false };
        let mut words: Vec<&str> = text.split(' ').take(WORDS).collect();
        words.extend(name);
        driver_visit::keep(words.join(" ").as_bytes())
    }
    /// The driver that was being tried when the computer stopped.
    pub fn tried() -> Option<String> {
        String::from_utf8(driver_visit::data()?).ok()?.split(' ').nth(WORDS).map(String::from)
    }

    pub fn read() -> Option<Self> {
        let text = String::from_utf8(driver_visit::data()?).ok()?;
        let mut words = text.split(' ');
        if words.next() != Some("1") {
            return None;
        }
        let mut word = || words.next();
        Some(Self {
            own: unhex(word()?)?,
            paired: Paired { theirs: unhex(word()?)?, place: unhex(word()?)? },
            pass: Pass::again(word()?)?,
        })
    }
}
