//! Whether anyOS starts the graphics driver of a card, and what became of it.
//! A driver starts unless the user switched it off or it failed. Only its picture is
//! asked about, once, see `waits`. One file per slot with one line:
//! `vvvv:dddd sha256 answer state`.
//!
//! `Trying` is written before the driver starts. If the computer stops at that,
//! the next start finds it, and this version never starts by itself again. Only
//! a driver that draws and stays for a while has passed.
use alloc::{format, string::String};

/// What holds for a kind of card
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// The driver starts by itself.
    Itself,
    /// Drivers are only stored.
    Never,
}
/// Cards that only exist in virtual machines. A real card that a machine was
/// given keeps the number of its maker.
pub fn virtual_card(vendor: u16) -> bool {
    matches!(vendor, 0x1234 | 0x1414 | 0x15ad | 0x1af4 | 0x1b36 | 0x80ee)
}
/// The one place that decides which cards start by themselves. The kernel has the same
/// makers in `abi::may_start`.
pub fn rule([vendor, _]: [u16; 2]) -> Rule {
    match vendor {
        _ if virtual_card(vendor) => Rule::Itself,
        0x10de | 0x1002 | 0x8086 => Rule::Itself,
        _ => Rule::Never,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    /// The user has not chosen. The rule holds.
    Open,
    /// Switched on in Device Manager
    Yes,
    /// Switched off there. That holds for later versions too.
    No,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// It never started.
    New,
    Trying,
    /// It has passed, and the computer still runs with it.
    Works,
    /// It has passed, and the computer was switched off in order, or it ran for long.
    Good,
    /// It had passed, but the computer did not end in order. Or the computer was
    /// switched off during the try. One more try.
    Unsure,
    TryingAgain,
    WorksAgain,
    Failed,
}
const ANSWERS: [(Answer, &str); 3] = [
    (Answer::Open, "open"),
    (Answer::Yes, "yes"),
    (Answer::No, "no"),
];
const STATES: [(State, &str); 8] = [
    (State::New, "new"),
    (State::Trying, "trying"),
    (State::Works, "works"),
    (State::Good, "good"),
    (State::Unsure, "unsure"),
    (State::TryingAgain, "trying-again"),
    (State::WorksAgain, "works-again"),
    (State::Failed, "failed"),
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record {
    pub card: [u16; 2],
    pub sum: [u8; 32],
    pub answer: Answer,
    pub state: State,
}
/// The file of a slot
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kept {
    /// There is none.
    Nothing,
    /// It is there, but says nothing that can be trusted.
    Broken,
    Known(Record),
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    /// It may start once this is safely stored.
    Start(Record),
    /// The user does not want it.
    Off,
    /// This version did not work, or what is known about it cannot be read.
    GivenUp,
    /// anyOS starts no driver on such a card.
    Never,
}

impl Record {
    pub fn new(card: [u16; 2], sum: [u8; 32], answer: Answer) -> Self {
        Self { card, sum, answer, state: State::New }
    }
    pub fn with(&self, state: State) -> Self {
        Self { state, ..self.clone() }
    }
    pub fn text(&self) -> String {
        let mut text = format!("{:04x}:{:04x} ", self.card[0], self.card[1]);
        for byte in self.sum {
            text.push_str(&format!("{byte:02x}"));
        }
        let answer = ANSWERS.iter().find(|(a, _)| *a == self.answer).map_or("", |(_, t)| t);
        let state = STATES.iter().find(|(s, _)| *s == self.state).map_or("", |(_, t)| t);
        text.push_str(&format!(" {answer} {state}\n"));
        text
    }
    fn parse(text: &str) -> Option<Self> {
        // The end of the line shows that all of it was written.
        let mut words = text.strip_suffix('\n')?.split(' ');
        let number = |t: &str| (t.len() == 4).then(|| u16::from_str_radix(t, 16).ok()).flatten();
        let (vendor, device) = words.next()?.split_once(':')?;
        let card = [number(vendor)?, number(device)?];
        let digits = words.next()?;
        if digits.len() != 64 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut sum = [0; 32];
        for (i, byte) in sum.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&digits[i * 2..i * 2 + 2], 16).ok()?;
        }
        let (answer, state) = (words.next()?, words.next()?);
        let state = STATES.iter().find(|(_, t)| *t == state)?.0;
        let (answer, state) = match (answer, state) {
            // anyOS used to ask. This was written when the computer was switched
            // off during a try.
            ("ask", State::New) => (Answer::Open, State::Unsure),
            ("ask" | "later", state) => (Answer::Open, state),
            _ => (ANSWERS.iter().find(|(_, t)| *t == answer)?.0, state),
        };
        words.next().is_none().then_some(Self { card, sum, answer, state })
    }
    /// It had its try and did not pass, or nobody knows yet.
    fn open_try(&self) -> bool {
        matches!(self.state, State::Trying | State::TryingAgain | State::Failed)
    }
    /// The driver has passed.
    pub fn passed(&self) -> Self {
        self.with(if self.state == State::TryingAgain { State::WorksAgain } else { State::Works })
    }
}

impl Kept {
    /// `None` if there is no file, `Some(None)` if it cannot be read
    pub fn of(file: Option<Option<&[u8]>>) -> Self {
        match file {
            None => Self::Nothing,
            Some(bytes) => bytes
                .and_then(|b| core::str::from_utf8(b).ok())
                .and_then(Record::parse)
                .map_or(Self::Broken, Self::Known),
        }
    }
    /// What it says about this card. Another card in the same slot starts afresh.
    pub fn about(&self, card: [u16; 2]) -> Self {
        match self {
            Self::Known(r) if r.card != card => Self::Nothing,
            other => other.clone(),
        }
    }
    /// The answer that holds for a version
    pub fn answer(&self, card: [u16; 2], sum: &[u8; 32]) -> Answer {
        match self.about(card) {
            Self::Nothing | Self::Broken => Answer::Open,
            // The yes was for a driver that did not work.
            Self::Known(r) if r.sum != *sum && r.open_try() && r.answer == Answer::Yes => Answer::Open,
            Self::Known(r) => r.answer,
        }
    }
}

/// What to keep once the user has answered. A yes gives a driver that did not
/// work one more try, because somebody wants that. Everything else that is known
/// about the version stays, above all that it is being tried.
pub fn answered(kept: &Kept, card: [u16; 2], sum: [u8; 32], answer: Answer) -> Record {
    match kept.about(card) {
        Kept::Known(r) if r.sum == sum && !(answer == Answer::Yes && r.state == State::Failed) => Record { answer, ..r },
        _ => Record::new(card, sum, answer),
    }
}

/// Whether the stored driver of a card may start now
pub fn next(rule: Rule, kept: &Kept, card: [u16; 2], sum: &[u8; 32]) -> Step {
    if rule == Rule::Never {
        return Step::Never;
    }
    let answer = kept.answer(card, sum);
    let same = match kept.about(card) {
        // Perhaps it was being tried when the file broke.
        Kept::Broken => return Step::GivenUp,
        Kept::Known(r) if r.sum == *sum => Some(r),
        _ => None,
    };
    if same.as_ref().is_some_and(Record::open_try) {
        return Step::GivenUp;
    }
    if answer == Answer::No {
        return Step::Off;
    }
    let state = match same.map(|r| r.state) {
        Some(State::Unsure) => State::TryingAgain,
        _ => State::Trying,
    };
    Step::Start(Record { card, sum: *sum, answer, state })
}

/// Line of the file that names the driver whose picture somebody has confirmed
pub fn seen_line(card: [u16; 2], sum: &[u8; 32]) -> String {
    let text = Record::new(card, *sum, Answer::Open).text();
    format!("{}\n", text.rsplitn(3, ' ').last().unwrap_or(""))
}
/// Whether the mark of a dark screen means the card with this name. One that names no card
/// counts for all of them.
pub fn darkened(mark: &[u8], name: &str) -> bool {
    let whole = mark.len() == 7 && mark[2] == b'-' && mark[5] == b'-';
    !whole || mark == name.as_bytes()
}
/// At a start of anyOS, before any driver starts: what the last time says. The
/// new record, or `None` if nothing changes. `in_order` if the computer was switched
/// off in order.
pub fn settle(kept: &Kept, in_order: bool) -> Option<Record> {
    let Kept::Known(r) = kept else { return None };
    Some(match (r.state, in_order) {
        // Perhaps the screen was dark and somebody pressed the button, perhaps not.
        // The second time it was the driver.
        (State::Trying, true) => r.with(State::Unsure),
        (State::TryingAgain, _) | (State::Trying | State::WorksAgain, false) => r.with(State::Failed),
        (State::Works | State::WorksAgain, true) => r.with(State::Good),
        (State::Works, false) => r.with(State::Unsure),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const RTX: [u16; 2] = [0x10de, 0x2b85];
    const INTEL: [u16; 2] = [0x8086, 0x9a49];
    const ONE: [u8; 32] = [1; 32];
    const TWO: [u8; 32] = [2; 32];

    fn step(kept: &Kept, card: [u16; 2], sum: &[u8; 32]) -> Step {
        next(rule(card), kept, card, sum)
    }
    fn started(kept: &Kept, card: [u16; 2], sum: &[u8; 32]) -> Record {
        match step(kept, card, sum) {
            Step::Start(r) => r,
            other => panic!("{other:?}"),
        }
    }
    fn after(r: Record, in_order: bool) -> Kept {
        Kept::Known(settle(&Kept::Known(r.clone()), in_order).unwrap_or(r))
    }
    fn yes(card: [u16; 2]) -> Kept {
        Kept::Known(Record::new(card, ONE, Answer::Yes))
    }

    #[test]
    fn each_maker_has_its_rule() {
        for card in [RTX, [0x10de, 0x2684], [0x1002, 0x744c], INTEL, [0x8086, 0x56a0]] {
            assert_eq!(rule(card), Rule::Itself, "{card:x?}");
        }
        assert!([0x1af4, 0x1b36, 0x1234, 0x15ad, 0x80ee].iter().all(|v| rule([*v, 1]) == Rule::Itself));
        assert!([0x102b, 0x1022, 0xffff, 0].iter().all(|v| rule([*v, 0x2b85]) == Rule::Never));
    }
    #[test]
    fn a_dark_screen_counts_for_its_card_only() {
        assert!(darkened(b"01-00-0", "01-00-0") && !darkened(b"01-00-0", "10-00-0"));
        for mark in [&b""[..], b"x", b"01-00", b"01-00-0\n"] {
            assert!(darkened(mark, "01-00-0") && darkened(mark, "10-00-0"));
        }
    }
    #[test]
    fn a_failed_driver_of_a_real_card_leaves_the_former_display() {
        for card in [RTX, INTEL, [0x1002, 0x744c]] {
            let failed = Record::new(card, ONE, Answer::Open).with(State::Failed);
            assert_eq!(step(&Kept::Known(failed), card, &ONE), Step::GivenUp);
            assert_eq!(step(&Kept::Broken, card, &ONE), Step::GivenUp);
        }
    }
    #[test]
    fn a_driver_starts_unless_it_is_switched_off() {
        assert_eq!(started(&Kept::Nothing, INTEL, &ONE).state, State::Trying);
        assert_eq!(started(&yes(INTEL), INTEL, &ONE).state, State::Trying);
        for card in [INTEL, RTX] {
            for sum in [ONE, TWO] {
                assert_eq!(step(&Kept::Known(Record::new(card, ONE, Answer::No)), card, &sum), Step::Off);
            }
            let failed = Record::new(card, ONE, Answer::No).with(State::Failed);
            assert_eq!(step(&Kept::Known(failed), card, &TWO), Step::Off);
        }
        // The answer holds for the next version of a driver that works.
        let good = after(started(&yes(INTEL), INTEL, &ONE).passed(), true);
        assert_eq!(started(&good, INTEL, &TWO).answer, Answer::Yes);
        assert_eq!(step(&Kept::Nothing, [0x102b, 1], &ONE), Step::Never);
    }
    #[test]
    fn a_power_cut_during_the_try_ends_this_version() {
        for (kept, card) in [(Kept::Nothing, RTX), (yes(INTEL), INTEL)] {
            let cut = after(started(&kept, card, &ONE), false);
            assert_eq!(step(&cut, card, &ONE), Step::GivenUp);
            assert_eq!(step(&after(started(&kept, card, &ONE).with(State::Failed), true), card, &ONE), Step::GivenUp);
            // Also if nothing has looked at it since
            assert_eq!(step(&Kept::Known(started(&kept, card, &ONE)), card, &ONE), Step::GivenUp);
            // A new version has its own try.
            let new = started(&cut, card, &TWO);
            assert_eq!((new.state, new.answer), (State::Trying, Answer::Open));
        }
    }
    #[test]
    fn a_driver_that_passed_gets_one_more_try_after_a_crash() {
        let works = started(&Kept::Nothing, RTX, &ONE).passed();
        let crashed = after(works, false);
        let again = started(&crashed, RTX, &ONE);
        assert_eq!(again.state, State::TryingAgain);
        assert_eq!(step(&after(again.clone(), false), RTX, &ONE), Step::GivenUp);
        assert_eq!(step(&after(again.passed(), false), RTX, &ONE), Step::GivenUp);
        // In between it ended in order: everything is as at first.
        let good = after(again.passed(), true);
        assert_eq!(started(&good, RTX, &ONE).state, State::Trying);
        // A long run counts like that, whatever happens later.
        assert_eq!(started(&after(again.with(State::Good), false), RTX, &ONE).state, State::Trying);
    }
    #[test]
    fn an_answer_keeps_what_is_known() {
        let trying = started(&yes(INTEL), INTEL, &ONE);
        for state in [State::Trying, State::TryingAgain, State::Works, State::Good, State::Unsure] {
            for answer in [Answer::Yes, Answer::No] {
                let r = answered(&Kept::Known(trying.with(state)), INTEL, ONE, answer);
                assert_eq!((r.state, r.answer), (state, answer));
            }
        }
        // A yes during the try does not allow another one after a power cut.
        let cut = after(answered(&Kept::Known(trying.clone()), INTEL, ONE, Answer::Yes), false);
        assert_eq!(step(&cut, INTEL, &ONE), Step::GivenUp);
        let failed = Kept::Known(trying.with(State::Failed));
        assert_eq!(answered(&failed, INTEL, ONE, Answer::No).state, State::Failed);
        assert_eq!(started(&Kept::Known(answered(&failed, INTEL, ONE, Answer::Yes)), INTEL, &ONE).state, State::Trying);
        assert_eq!(answered(&failed, INTEL, TWO, Answer::Yes).state, State::New);
    }
    #[test]
    fn switching_off_during_the_try_leaves_one_more() {
        for (kept, card) in [(Kept::Nothing, RTX), (yes(INTEL), INTEL)] {
            let off = after(started(&kept, card, &ONE), true);
            let again = started(&off, card, &ONE);
            assert_eq!(again.state, State::TryingAgain);
            assert_eq!(started(&off, card, &TWO).state, State::Trying);
            for in_order in [true, false] {
                assert_eq!(step(&after(again.clone(), in_order), card, &ONE), Step::GivenUp);
            }
            assert_eq!(started(&after(again.passed(), true), card, &ONE).state, State::Trying);
        }
    }
    #[test]
    fn a_file_that_says_nothing_starts_nothing() {
        let good = started(&Kept::Nothing, RTX, &ONE).text();
        assert_eq!(Kept::of(None), Kept::Nothing);
        assert!(matches!(Kept::of(Some(Some(good.as_bytes()))), Kept::Known(_)));
        let cut = &good.as_bytes()[..good.len() - 1];
        for bytes in [None, Some(&b""[..]), Some(cut), Some(&b"\xff\xff"[..]), Some(&b"10de:2b85 12 yes good\n"[..])] {
            let broken = Kept::of(Some(bytes));
            assert_eq!(broken, Kept::Broken);
            assert_eq!(step(&broken, RTX, &ONE), Step::GivenUp);
            assert_eq!(settle(&broken, true), None);
            let wanted = Kept::Known(answered(&broken, RTX, ONE, Answer::Yes));
            assert_eq!(started(&wanted, RTX, &ONE).state, State::Trying);
        }
    }
    #[test]
    fn questions_of_earlier_versions_are_no_longer_open() {
        let old = |answer: &str, state: &str| {
            let text = Record::new(INTEL, ONE, Answer::Open).text().replace("open new", &format!("{answer} {state}"));
            Kept::of(Some(Some(text.as_bytes())))
        };
        assert_eq!(started(&old("later", "new"), INTEL, &ONE).state, State::Trying);
        assert_eq!(started(&old("later", "good"), INTEL, &ONE).state, State::Trying);
        assert_eq!(started(&old("ask", "new"), INTEL, &ONE).state, State::TryingAgain);
        for answer in ["ask", "later"] {
            for state in ["failed", "trying", "trying-again"] {
                assert_eq!(step(&old(answer, state), INTEL, &ONE), Step::GivenUp);
            }
        }
        assert_eq!(step(&old("no", "new"), INTEL, &ONE), Step::Off);
        assert_eq!(old("perhaps", "new"), Kept::Broken);
    }
    #[test]
    fn a_confirmed_picture_counts_for_its_card_and_version_only() {
        let seen = seen_line(RTX, &ONE);
        assert_eq!(seen, format!("10de:2b85 {}\n", "01".repeat(32)));
        assert!(seen != seen_line(RTX, &TWO) && seen != seen_line(INTEL, &ONE));
    }
    #[test]
    fn records_come_back_the_same() {
        for (answer, _) in ANSWERS {
            for (state, _) in STATES {
                let r = Record { card: RTX, sum: TWO, answer, state };
                assert_eq!(Kept::of(Some(Some(r.text().as_bytes()))), Kept::Known(r));
            }
        }
    }
    #[test]
    fn another_card_in_the_slot_starts_afresh() {
        let failed = Kept::Known(started(&Kept::Nothing, RTX, &ONE).with(State::Failed));
        assert_eq!(started(&failed, INTEL, &ONE).state, State::Trying);
        assert_eq!(started(&failed, [0x1af4, 0x1050], &ONE).state, State::Trying);
    }
}
