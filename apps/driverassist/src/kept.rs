//! What the session of the visit needs to go on, also after a restart. The
//! kernel keeps it where no other program can read it.
use alloc::{format, string::String};
use anyos_std::driver_visit;
use libassist::{
    end::{hex, unhex},
    pairing::Paired,
};

use crate::relay::Pass;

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
