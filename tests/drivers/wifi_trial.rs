// SPDX-License-Identifier: MIT
//! Model the persistent choice separately from radio or disk hardware.
#[path = "../../drivers/network/wifi/trial.rs"]
mod trial;
#[path = "../../bin/wifi/src/status.rs"]
mod status;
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

#[test]
fn explicit_trial_wins_in_both_pci_orders() {
    let second = Adapter {
        at: [3, 0, 0],
        ..CARD
    };
    let auto = Adapter {
        at: [1, 0, 0],
        ids: [0x10ec, 0x8922, 0x10ec, 0x8922],
        ..CARD
    };
    for cards in [[auto, CARD, second], [second, CARD, auto]] {
        let chosen = take(&second.record(), || true, true, cards.into_iter());
        for menu in [false, true] {
            let eligible = cards
                .into_iter()
                .filter(|&p| trial::permitted(chosen, Some(p), p == auto || menu))
                .collect::<Vec<_>>();
            assert_eq!(eligible, [second]);
        }
    }
    assert!(trial::permitted(None, Some(auto), true));
    assert!(!trial::permitted(None, Some(CARD), false));
    assert!(!trial::permitted(Some(CARD), None, true));
}

#[path = "../../drivers/network/wlan/startup.rs"]
mod startup;

#[test]
fn vendor_table_match_does_not_authorize_another_board() {
    use startup::{policy, Startup::*};
    assert_eq!(policy(0x10ec, 0xb85b), Disabled);
    for id in 0..=u16::MAX {
        let expected = match id {
            0xb852 | 0xc852 | 0xb821 | 0xc821 | 0xb822 | 0xc822 | 0xc82f
            | 0xd723 | 0xb851 | 0x8852 | 0xa85a | 0xb520 => Trial,
            0x8922 => Automatic,
            _ => Disabled,
        };
        assert_eq!(policy(0x10ec, id), expected);
        assert_eq!(policy(0x8086, id), Disabled);
    }
}

/// Model the boot record only, after the vendor preflight has accepted a card.
/// No disk, firmware or automatic reconnection is involved.
#[test]
fn interrupted_trials_need_a_fresh_choice_on_every_supported_family() {
    for (vendor, devices) in [
        (
            0x8086,
            &[
                0x2723, 0x02f0, 0x06f0, 0x34f0, 0x3df0, 0x4df0, 0x43f0, 0xa0f0, 0x2725, 0x51f0,
                0x51f1, 0x54f0, 0x7a70, 0x7af0, 0x7f70,
            ][..],
        ),
        (0x10ec, &[0xb852, 0xc852, 0xb821, 0xc821, 0xb822, 0xc822, 0xc82f, 0xd723, 0xb851, 0x8852, 0xa85a, 0xb520][..]),
    ] {
        for &device in devices {
            let subsystem = if device == 0x7f70 { 0x1671 } else { 0x0074 };
            let card = Adapter {
                ids: [vendor, device, vendor, subsystem],
                ..CARD
            };
            if vendor == 0x10ec {
                assert_eq!(startup::policy(vendor, device), startup::Startup::Trial);
            }
            let mut pending = card.record().to_vec();
            let mut boot = || {
                let request = pending.clone();
                take(
                    &request,
                    || {
                        pending.clear();
                        true
                    },
                    true,
                    [card].into_iter(),
                )
            };
            assert_eq!(boot(), Some(card));
            assert_eq!(boot(), None);
            assert_eq!(
                take(&card.record(), || false, true, [card].into_iter()),
                None
            );
            assert_eq!(
                take(&card.record(), || true, true, [card].into_iter()),
                Some(card)
            );
        }
    }
}

#[test]
fn replacing_a_7f70_board_at_the_same_address_spends_the_choice() {
    let board = |subsystem| Adapter {
        ids: [0x8086, 0x7f70, 0x8086, subsystem],
        ..CARD
    };
    for (chosen, replacement) in [
        (board(0x1671), board(0x1672)),
        (board(0x1672), board(0x1671)),
    ] {
        let record = chosen.record();
        let mut cleared = false;
        let result = take(
            &record,
            || {
                cleared = true;
                true
            },
            true,
            [replacement].into_iter(),
        );
        assert!(cleared);
        assert_eq!(result, None);
        assert_eq!(
            take(&record, || true, true, [chosen].into_iter()),
            Some(chosen)
        );
    }
}
