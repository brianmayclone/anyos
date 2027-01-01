//! Cards that run with the driver of their maker, and what they have really
//! done with it. Only the kernel says that a card runs, the notes add its full
//! name and the version of the driver.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use libgpu::adapters::{get, stats, MAKER, UNKNOWN};

/// Written by the system at each start of such a driver
const NOTES: &str = "/System/Drivers/nt.running";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AtWork {
    /// PCI bus, device and function
    pub place: [u8; 3],
    pub name: String,
    /// Empty if it is not known
    pub version: String,
    /// Work of programs that the card itself has reported as done
    pub done: u64,
}

/// Name and version of the card with this place and kind, such as `01:00.0 10de:2b85`
fn noted(text: &str, card: &str) -> Option<(String, String)> {
    let mut lines = text.lines().skip_while(|l| l.strip_prefix("card=") != Some(card)).skip(1);
    let (mut name, mut version) = (String::new(), String::new());
    for (key, value) in lines.by_ref().take_while(|l| !l.starts_with("card=")).filter_map(|l| l.split_once('=')) {
        match key {
            "name" => name = value.into(),
            "version" => version = value.into(),
            _ => {}
        }
    }
    (!name.is_empty()).then_some((name, version))
}

pub fn all() -> Vec<AtWork> {
    let cards: Vec<_> = (0..=u16::MAX).map_while(get).filter(|c| c.flags & MAKER != 0).collect();
    if cards.is_empty() {
        return Vec::new();
    }
    let notes = fs::read_to_vec(NOTES).unwrap_or_default();
    let notes = core::str::from_utf8(&notes).unwrap_or("");
    let about = |card: libgpu::adapters::AdapterInfo| {
        let place = [(card.bdf >> 8) as u8, (card.bdf >> 3 & 31) as u8, (card.bdf & 7) as u8];
        let [bus, slot, function] = place;
        let key = format!("{bus:02x}:{slot:02x}.{function} {:04x}:{:04x}", card.vendor, card.device);
        let short = || core::str::from_utf8(&card.driver).unwrap_or("").trim_end_matches('\0').into();
        let (name, version) = noted(notes, &key).unwrap_or_else(|| (short(), String::new()));
        let done = stats(card.bdf).map_or(0, |s| s.submissions);
        AtWork { place, name, version, done: if done == UNKNOWN { 0 } else { done } }
    };
    cards.into_iter().map(about).collect()
}

pub fn at(place: [u8; 3]) -> Option<AtWork> {
    all().into_iter().find(|c| c.place == place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_of_one_card_do_not_answer_for_another() {
        let text = "card=01:00.0 10de:2b85\nname=One = 1\nversion=32.0\nvulkan=/x\ncard=02:00.0 1002:744c\nversion=3\n";
        assert_eq!(noted(text, "01:00.0 10de:2b85"), Some(("One = 1".into(), "32.0".into())));
        assert_eq!(noted(text, "02:00.0 1002:744c"), None);
        assert_eq!(noted(text, "01:00.0 10de:2b86"), None);
        assert_eq!(noted("", "01:00.0 10de:2b85"), None);
    }
}
