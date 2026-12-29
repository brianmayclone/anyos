// SPDX-License-Identifier: MIT
//! Host model of the i915 module at every start. No PCI access or loading.
#[path = "../../drivers/gpu/intel/module_lasting.rs"]
mod lasting;
#[path = "../../drivers/gpu/intel/module_trial.rs"]
#[allow(dead_code)]
mod trial;
use lasting::{begin, proved, sound, Lasting, State};
use trial::{Card, Request};

const REQUEST: Request = Request {
    card: Card {
        at: [0, 2, 0],
        revision: 1,
        ids: [0x8086, 0x9b41, 0x8086, 0x1234],
    },
    number: 42,
    module: [7; 32],
};

fn record(state: State) -> Vec<u8> {
    Lasting {
        request: REQUEST,
        state,
    }
    .record()
    .to_vec()
}

/// One start on this disk. Whether the driver runs.
fn start(disk: &mut Vec<u8>, allowed: bool, card: Option<Card>, module: Option<[u8; 32]>) -> bool {
    let before = disk.clone();
    let save = |bytes: &[u8]| {
        *disk = bytes.to_vec();
        true
    };
    begin(&before, allowed, || card, || module.map(|m| ((), m)), save).is_some()
}
fn usual(disk: &mut Vec<u8>) -> bool {
    start(disk, true, Some(REQUEST.card), Some(REQUEST.module))
}
fn state(disk: &[u8]) -> State {
    Lasting::parse(disk).unwrap().state
}

#[test]
fn records() {
    for s in [State::Ready, State::Trying, State::Failed, State::Changed] {
        assert_eq!(
            Lasting::parse(&record(s)),
            Some(Lasting {
                request: REQUEST,
                state: s
            })
        );
    }
    let good = record(State::Ready);
    for length in 0..good.len() {
        assert_eq!(Lasting::parse(&good[..length]), None);
    }
    let mut unknown = good.clone();
    unknown[7] = 4;
    assert_eq!(Lasting::parse(&unknown), None);
    // Neither file is taken for the other one.
    assert_eq!(Lasting::parse(&REQUEST.record()), None);
    assert_eq!(Request::parse(&good), None);
}

#[test]
fn a_failed_start_is_the_last_one() {
    let mut disk = record(State::Ready);
    assert!(usual(&mut disk));
    assert_eq!(state(&disk), State::Trying);
    // Dark, power button held.
    assert!(!usual(&mut disk));
    assert_eq!(state(&disk), State::Failed);
    assert!(!usual(&mut disk));
}

#[test]
fn a_proved_start_repeats() {
    let mut disk = record(State::Ready);
    for _ in 0..3 {
        assert!(usual(&mut disk));
        disk = proved(&disk, 42).unwrap().to_vec();
    }
    // Switched off or requested anew while it ran: that stays.
    assert_eq!(proved(&[], 42), None);
    assert_eq!(proved(&record(State::Trying), 43), None);
    assert_eq!(proved(&record(State::Failed), 42), None);
}

#[test]
fn nothing_starts_without_the_note() {
    let bytes = record(State::Ready);
    let run = begin(
        &bytes,
        true,
        || Some(REQUEST.card),
        || Some(((), REQUEST.module)),
        |_| false,
    );
    assert!(run.is_none());
}

#[test]
fn another_choice_spends_nothing() {
    for s in [State::Ready, State::Trying, State::Failed] {
        let mut disk = record(s);
        assert!(!start(
            &mut disk,
            false,
            Some(REQUEST.card),
            Some(REQUEST.module)
        ));
        assert_eq!(disk, record(s));
    }
}

#[test]
fn another_card_or_module_switches_it_off() {
    let other = Card {
        revision: 2,
        ..REQUEST.card
    };
    for (card, module) in [
        (None, Some(REQUEST.module)),
        (Some(other), Some(REQUEST.module)),
        (Some(REQUEST.card), None),
        (Some(REQUEST.card), Some([8; 32])),
    ] {
        let mut disk = record(State::Ready);
        assert!(!start(&mut disk, true, card, module));
        assert_eq!(state(&disk), State::Changed);
        assert!(!usual(&mut disk));
    }
}

#[test]
fn only_a_seen_desktop_counts() {
    assert!(!sound(None, true, false));
    assert!(!sound(None, true, true)); // dark, power button pressed
    assert!(!sound(Some(59_999), true, false));
    assert!(sound(Some(60_000), true, false));
    assert!(sound(Some(1), true, true));
    assert!(!sound(Some(60_000), false, false));
    assert!(!sound(Some(60_000), false, true));
}
