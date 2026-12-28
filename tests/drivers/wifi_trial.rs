// SPDX-License-Identifier: MIT
//! Model the persistent choice separately from radio or disk hardware.
#[path = "../../drivers/network/wifi/trial.rs"]
mod trial;
use trial::{take, Adapter};

const CARD: Adapter = Adapter {
    at: [0, 20, 3],
    revision: 1,
    ids: [0x8086, 0x02f0, 0x8086, 0x0074],
};

#[test]
fn crash_after_selection_does_not_repeat_the_trial() {
    let mut pending = CARD.record().to_vec();
    let trial = take(
        &pending.clone(),
        || {
            pending.clear();
            true
        },
        true,
        [CARD].into_iter(),
    );
    assert_eq!(trial, Some(CARD));
    // Abrupt restart without a shutdown or a success callback.
    assert_eq!(take(&pending, || panic!(), true, [CARD].into_iter()), None);
}

#[test]
fn no_access_before_durable_removal() {
    let devices = std::iter::once_with(|| panic!("radio was selected"));
    assert_eq!(take(&CARD.record(), || false, true, devices), None);
}

#[test]
fn altered_identity_and_partial_writes_are_ignored() {
    for index in 0..16 {
        let mut bytes = CARD.record();
        bytes[index] ^= 1;
        assert_eq!(take(&bytes, || true, true, [CARD].into_iter()), None);
        assert_eq!(
            take(&bytes[..index], || true, true, [CARD].into_iter()),
            None
        );
    }
}

#[test]
fn safe_start_or_missing_device_also_spends_request() {
    for (enabled, card) in [(false, Some(CARD)), (true, None)] {
        let mut spent = false;
        assert_eq!(
            take(
                &CARD.record(),
                || {
                    spent = true;
                    true
                },
                enabled,
                card.into_iter()
            ),
            None
        );
        assert!(spent);
    }
}
