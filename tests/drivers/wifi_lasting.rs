// SPDX-License-Identifier: MIT
//! A Wi-Fi driver at every start: every way in which one can end.
#[path = "../../drivers/network/wifi/lasting.rs"]
mod lasting;
#[path = "../../drivers/network/wifi/trial.rs"]
mod trial;
use lasting::{begin, note, record, state, State::*, Watch};
use trial::Adapter;

const CARD: Adapter = Adapter { at: [0, 20, 3], revision: 0, ids: [0x8086, 0x02f0, 0x8086, 0x0074] };
const OTHER: Adapter = Adapter { at: [0, 20, 4], ..CARD };

/// One start on this disk. `runs` tells for each second whether the radio
/// works, and then the power goes away, or the computer is shut down.
fn start(disk: &mut Vec<u8>, runs: impl Fn(u32) -> bool, seconds: u32, orderly: bool) -> bool {
    let before = disk.clone();
    let chosen = begin(&before, true, [OTHER, CARD].into_iter(), |bytes| {
        *disk = bytes.to_vec();
        true
    });
    let mut watch = Watch::new();
    for s in 0..=seconds {
        let now = (u32::MAX - 20_000).wrapping_add(s * 1000);
        if chosen.is_some() {
            if let Some(new) = watch.look(runs(s), now, orderly && s == seconds) {
                if let Some(bytes) = note(disk, CARD, new) {
                    *disk = bytes.to_vec();
                }
            }
        }
    }
    chosen == Some(CARD)
}
fn on() -> Vec<u8> {
    record(CARD, Ready).to_vec()
}

#[test]
fn a_driver_that_works_is_used_every_time() {
    let mut disk = on();
    for _ in 0..3 {
        assert!(start(&mut disk, |s| s > 5, 300, false));
        assert!(start(&mut disk, |s| s > 5, 20, true), "shut down early but orderly");
        // Away for a moment, such as during sleep
        assert!(start(&mut disk, |s| s > 5 && s % 100 > 30, 900, true));
    }
    assert_eq!(state(&disk, CARD), Some(Ready));
}

#[test]
fn sleep_is_no_failure() {
    let mut watch = Watch::new();
    let mut looks = (0..=60).map(|s| watch.look(true, s * 1000, false));
    assert!(looks.any(|new| new == Some(Ready)));
    // The radio goes first, and needs a while after an hour of sleep.
    assert_eq!(watch.look(false, 61_000, false), None);
    for s in 0..30 {
        assert_eq!(watch.look(false, 3_661_000 + s * 1000, false), None);
    }
    assert_eq!(watch.look(true, 3_691_000, false), None);
}

#[test]
fn every_kind_of_failure_brings_the_usual_driver_back() {
    // Refused, stuck early, and gone after it had worked
    for (runs, seconds, orderly) in [
        (0..0, 300, true),
        (0..0, 0, false),
        (5..30, 300, true),
        (5..30, 20, false),
        (5..200, 300, true),
    ] {
        let mut disk = on();
        assert!(start(&mut disk, |s| runs.contains(&s), seconds, orderly));
        for _ in 0..3 {
            assert!(!start(&mut disk, |_| true, 300, true), "{runs:?} {seconds}");
            assert_eq!(state(&disk, CARD), Some(Failed));
        }
    }
}

#[test]
fn no_attempt_without_a_note() {
    assert_eq!(begin(&on(), true, [CARD].into_iter(), |_| false), None);
    let never = |_: &[u8]| -> bool { panic!("nothing to write") };
    assert_eq!(begin(&on(), false, [CARD].into_iter(), never), None);
    assert_eq!(begin(&[], true, [CARD].into_iter(), never), None);
    // Another adapter, damaged or foreign records, the request for one trial
    assert_eq!(begin(&on(), true, [OTHER].into_iter(), never), None);
    assert_eq!(begin(&CARD.record(), true, [CARD].into_iter(), never), None);
    for at in 0..16 {
        let mut bytes = on();
        bytes[at] ^= 0x40;
        assert_eq!(begin(&bytes, true, [CARD].into_iter(), never), None);
        assert_eq!(begin(&on()[..at], true, [CARD].into_iter(), never), None);
    }
}

#[test]
fn a_decision_of_the_user_stays() {
    assert_eq!(note(&[], CARD, Ready), None, "switched off meanwhile");
    assert_eq!(note(&record(CARD, Failed), CARD, Ready), None);
    assert_eq!(note(&on(), OTHER, Failed), None);
}
