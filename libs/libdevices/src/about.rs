//! What is known about the graphics package that is stored for a card, for
//! programs that show it.
use super::{
    cards,
    windows::{choice, folder},
};
use alloc::{format, string::String};
use anyos_std::{fs, sys};
use libwindrivers::attempts::{self, Answer, Kept, Rule, State};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub name: String,
    pub provider: String,
    pub version: String,
    pub date: String,
}
/// Read the notes that `display::notes` wrote.
fn read(text: &str) -> Option<About> {
    text.lines().find(|l| *l == "class=display")?;
    let mut all = About::default();
    for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
        let field = match key {
            "name" => &mut all.name,
            "provider" => &mut all.provider,
            "version" => &mut all.version,
            "date" => &mut all.date,
            _ => continue,
        };
        *field = value.into();
    }
    Some(all)
}
pub fn about(id: [u16; 2]) -> Option<About> {
    read(core::str::from_utf8(&choice(&folder(id))).ok()?)
}

/// Whether a driver starts right after its installation. The others are only stored
/// or wait for an answer, so the screen cannot turn dark. `id` as in `10DE:2B85`.
pub fn starts_at_once(id: &str) -> bool {
    let number = |text| u16::from_str_radix(text, 16).ok();
    id.split_once(':')
        .and_then(|(vendor, device)| Some([number(vendor)?, number(device)?]))
        .is_some_and(|id| attempts::rule(id) == Rule::Itself)
}

/// What programs say about the stored driver
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// anyOS cannot start it on this card.
    Stored,
    /// It waits for a yes.
    Ready,
    On,
    Off,
    Failed,
}
/// Without reading the driver, which has up to 256 MiB. `display::card` decides
/// before anything starts.
pub fn shown(at: [u8; 3], id: [u16; 2]) -> Shown {
    let rule = attempts::rule(id);
    if rule == Rule::Never || !sys::windows_display_usable(at) {
        return Shown::Stored;
    }
    let changed = |path: &str| {
        let mut about = [0; 7];
        (fs::stat(path, &mut about) == 0).then_some(about[6])
    };
    let kept = cards::read(at).about(id);
    // A record that is older than the package is about another version.
    let old = changed(&format!("{}/install.conf", folder(id))) > changed(&cards::file(at));
    state(rule, &kept, old)
}
fn state(rule: Rule, kept: &Kept, old: bool) -> Shown {
    match kept {
        Kept::Known(r) if !old => match (r.state, r.answer) {
            (State::Failed, _) => Shown::Failed,
            (_, Answer::No) => Shown::Off,
            (_, Answer::Yes) => Shown::On,
            (_, Answer::Open) if rule == Rule::Itself => Shown::On,
            _ => Shown::Ready,
        },
        Kept::Nothing if rule == Rule::Itself => Shown::On,
        _ => Shown::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use attempts::Record;

    #[test]
    fn only_some_drivers_start_at_once() {
        assert!(starts_at_once("1AF4:1050"));
        assert!(["1002:744C", "8086:46A6", "", "1af4", "1af4:x"].iter().all(|id| !starts_at_once(id)));
    }
    #[test]
    fn the_record_decides_unless_it_is_about_another_version() {
        let known = |answer, state| Kept::Known(Record::new([0x1002, 0x744c], [1; 32], answer).with(state));
        assert_eq!(state(Rule::Asked, &Kept::Nothing, false), Shown::Ready);
        assert_eq!(state(Rule::Itself, &Kept::Nothing, false), Shown::On);
        assert_eq!(state(Rule::Itself, &Kept::Broken, false), Shown::Ready);
        assert_eq!(state(Rule::Asked, &known(Answer::Yes, State::Good), false), Shown::On);
        assert_eq!(state(Rule::Asked, &known(Answer::No, State::Good), false), Shown::Off);
        assert_eq!(state(Rule::Asked, &known(Answer::Yes, State::Failed), false), Shown::Failed);
        assert_eq!(state(Rule::Asked, &known(Answer::Yes, State::Failed), true), Shown::Ready);
    }

    #[test]
    fn only_graphics_packages_are_described() {
        let all = read("device=1002:744C\nclass=display\nname=Card = 1\nprovider=Maker\nversion=1.2\ndate=\n").unwrap();
        assert_eq!((all.name.as_str(), all.provider.as_str(), all.version.as_str()), ("Card = 1", "Maker", "1.2"));
        assert!(all.date.is_empty());
        assert_eq!(read("name=Network\nversion=1\n"), None);
    }
}
