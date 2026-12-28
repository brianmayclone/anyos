//! Which drivers the owner of this computer installed for development, and what
//! became of them. One line each: name, SHA-256, state and a reason.
//!
//! A driver is on trial from before it starts until the system has proved to
//! work with it. Whatever is still on trial at the next start has probably
//! crashed the computer. It stays blocked until it is installed again.
use alloc::{format, string::String, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Trial,
    Blocked,
    /// From a visit. It does not load before the person has agreed to keep it.
    Offered,
}
const STATES: [(State, &str); 4] = [(State::On, "on"), (State::Trial, "trial"), (State::Blocked, "blocked"), (State::Offered, "offered")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub sum: String,
    pub state: State,
    pub why: String,
}

pub fn valid(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Damaged lines are left out, so their drivers are not loaded.
pub fn parse(text: &str) -> Vec<Entry> {
    // The end of a file that was not written completely has no line break.
    let whole = text.rfind('\n').map_or("", |end| &text[..end]);
    let entry = |line: &str| {
        let mut words = line.splitn(4, ' ');
        let (name, sum, state) = (words.next()?, words.next()?, words.next()?);
        let state = STATES.iter().find(|s| s.1 == state)?.0;
        let good = valid(name) && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        good.then(|| Entry { name: name.into(), sum: sum.into(), state, why: words.next().unwrap_or("").into() })
    };
    let mut list: Vec<Entry> = Vec::new();
    for entry in whole.lines().filter_map(entry) {
        if !list.iter().any(|e| e.name == entry.name) {
            list.push(entry);
        }
    }
    list
}

pub fn text(list: &[Entry]) -> String {
    let state = |state| STATES.iter().find(|s| s.0 == state).map_or("", |s| s.1);
    list.iter().map(|e| format!("{} {} {} {}\n", e.name, e.sum, state(e.state), e.why.replace('\n', " "))).collect()
}

/// Judges the last start. With several drivers on trial nobody knows which one
/// it was. True if something changed.
pub fn after_start(list: &mut [Entry]) -> bool {
    let mut changed = false;
    for entry in list.iter_mut().filter(|e| e.state == State::Trial) {
        entry.state = State::Blocked;
        entry.why = "The computer stopped unexpectedly while this driver was new".into();
        changed = true;
    }
    changed
}

/// What the running system knows about a driver on trial.
pub enum Outcome {
    Running,
    Starting,
    Failed(String),
}

/// Ends the trial. `leaving` is an orderly shutdown, which may come so early
/// that a driver has not finished its start. It is not to blame for that.
pub fn finish(entry: &mut Entry, outcome: Outcome, leaving: bool) {
    if entry.state != State::Trial {
        return;
    }
    (entry.state, entry.why) = match outcome {
        Outcome::Failed(why) => (State::Blocked, why),
        Outcome::Starting if !leaving => (State::Blocked, "It did not finish starting".into()),
        _ => (State::On, String::new()),
    };
}
