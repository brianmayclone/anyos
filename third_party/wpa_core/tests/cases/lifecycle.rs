// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::*;

#[test]
fn m3_waits_for_m2_confirmation_and_queued_group_drains() {
    let mut d = Driver::new(CCMP);
    d.accept("m1");
    let token = d.token();
    let mut m3 = fixture(CCMP, "m3");
    assert_eq!(d.receive(&m3), Ok(Disposition::Queued));
    m3.fill(0); // RX storage belongs to the caller.
    assert_eq!(d.receive(&fixture(CCMP, "rekey")), Ok(Disposition::Queued));
    assert_eq!(token, d.token());
    assert_eq!(d.core.status(), Status::Authenticating);
    d.expect_tx("m2");
    assert_eq!(
        d.core.confirm(token, Submission::Submitted, 0),
        Err(Error::StaleEvent)
    );
    d.expect_tx("m4");
    d.confirm();
    d.confirm();
    assert!(!d.core.ready());
    d.expect_key(
        KeyType::Group,
        2,
        &fixture(CCMP, "newgtk"),
        vector("rotated_rsc").try_into().unwrap(),
    );
    d.expect_tx("rekey_reply");
    assert!(d.core.ready());
}

#[test]
fn every_submission_can_fail_closed() {
    for step in 0..6 {
        let mut d = Driver::new(CCMP);
        d.accept("m1");
        assert_eq!(d.receive(&fixture(CCMP, "m3")), Ok(Disposition::Queued));
        assert_eq!(d.receive(&fixture(CCMP, "rekey")), Ok(Disposition::Queued));
        for _ in 0..step {
            d.confirm();
        }
        let expected = if matches!(step, 0 | 1 | 5) {
            Failure::Transmit
        } else {
            Failure::KeyInstallation
        };
        let id = d.token();
        assert_eq!(
            d.core.confirm(id, Submission::Failed, 0),
            Err(Error::Recovery(expected))
        );
        assert_eq!(d.core.status(), Status::Failed(expected));
        assert!(!d.core.ready());
        assert!(d.core.pending().is_none());
        assert_eq!(
            d.core.confirm(id, Submission::Submitted, 0),
            Err(Error::StaleEvent)
        );
    }
}

#[test]
fn cancellation_and_reconnect_reject_stale_input() {
    let mut d = Driver::new(CCMP);
    d.start_exchange();
    d.accept("m3");
    d.confirm();
    let installation = d.token();
    let old = d.id;
    assert_eq!(d.receive(&fixture(CCMP, "rekey")), Ok(Disposition::Queued));
    d.core.cancel(old).unwrap();
    assert!(d.core.pending().is_none());
    assert_eq!(d.core.status(), Status::Idle);
    d.id = d.core.start(config(CCMP), 1).unwrap();
    d.now = 1;
    d.accept("m1");
    assert_ne!(d.tx()[17..49], fixture(CCMP, "m2")[17..49]);
    assert_eq!(
        d.core.receive(old, &fixture(CCMP, "m3"), 0),
        Err(Error::StaleEvent)
    );
    assert_eq!(
        d.core.confirm(installation, Submission::Submitted, 0),
        Err(Error::StaleEvent)
    );
    assert_eq!(d.core.cancel(old), Err(Error::StaleEvent));
    d.confirm();
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}

#[test]
fn cancelling_m2_drops_the_retry_frame_and_deferred_rx() {
    for confirmed in [false, true] {
        let mut d = Driver::new(CCMP);
        d.accept("m1");
        let old = d.token();
        if confirmed {
            d.confirm();
        } else {
            assert_eq!(d.receive(&fixture(CCMP, "m3")), Ok(Disposition::Queued));
            // A stale M1 would elicit another M2 even under the new PTK.
            assert_eq!(d.receive(&fixture(CCMP, "m1")), Ok(Disposition::Queued));
        }
        d.core.cancel(d.id).unwrap();
        d.id = d.core.start(config(CCMP), 1).unwrap();
        d.now = 1 + RETRY_MS;
        d.core.tick(d.now).unwrap();
        assert!(d.core.pending().is_none());
        assert_eq!(
            d.core.confirm(old, Submission::Submitted, d.now),
            Err(Error::StaleEvent)
        );
        assert!(!d.core.ready());
        d.accept("m1");
        assert_ne!(d.tx()[17..49], fixture(CCMP, "m2")[17..49]);
        d.confirm();
        assert!(d.core.pending().is_none());
    }
}

#[test]
fn missing_or_late_confirmations_and_backwards_time() {
    let mut d = Driver::new(CCMP);
    d.accept("m1");
    assert_eq!(
        d.core.tick(CONFIRM_TIMEOUT_MS),
        Err(Error::Recovery(Failure::ConfirmationTimeout))
    );
    assert!(d.core.pending().is_none());
    let mut d = Driver::new(CCMP);
    d.complete();
    d.accept("rekey");
    assert_eq!(
        d.core
            .confirm(d.token(), Submission::Submitted, CONFIRM_TIMEOUT_MS),
        Err(Error::Recovery(Failure::ConfirmationTimeout))
    );
    assert!(!d.core.ready());
    let mut d = Driver::new(CCMP);
    d.core.tick(5).unwrap();
    assert_eq!(d.core.tick(4), Err(Error::Recovery(Failure::ClockWentBack)));
}

// Adapted from f33 rsna/esssa.rs test_rsna_retransmission_timeout{,_retries_reset}.
#[test]
fn m2_budget_includes_the_first_send_and_resets_on_m1() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        for start in [0, 3 * RETRY_MS] {
            d.now = start;
            d.start_exchange();
            for n in 1..=2 {
                d.now = start + RETRY_MS * n;
                d.core.tick(d.now - 1).unwrap();
                assert!(d.core.pending().is_none());
                d.core.tick(d.now).unwrap();
                d.expect_tx("m2");
            }
            if start == 0 {
                d.core.tick(3 * RETRY_MS).unwrap();
                assert!(d.core.pending().is_none());
            }
        }
        // A new M1 renews the transmission budget but never the local deadline.
        assert_eq!(
            d.core.tick(AUTH_TIMEOUT_MS),
            Err(Error::Recovery(Failure::AuthenticationTimeout))
        );
    }
}

#[test]
fn final_m2_retry_still_requires_confirmation() {
    let mut d = Driver::new(CCMP);
    d.start_exchange();
    d.now = RETRY_MS;
    d.core.tick(d.now).unwrap();
    d.expect_tx("m2");
    d.now += RETRY_MS;
    d.core.tick(d.now).unwrap();
    assert_eq!(d.tx(), fixture(CCMP, "m2"));
    assert_eq!(
        d.core.tick(d.now + CONFIRM_TIMEOUT_MS),
        Err(Error::Recovery(Failure::ConfirmationTimeout))
    );
    assert!(d.core.pending().is_none());
}

#[test]
fn failed_and_degenerate_entropy_never_send_m2() {
    for fail in [true, false] {
        let mut core = Supplicant::new(move |out: &mut [u8; 32]| {
            if fail {
                out.fill(10);
                Err(EntropyError)
            } else {
                out.fill(0);
                Ok(())
            }
        })
        .unwrap();
        let id = core.start(config(CCMP), 0).unwrap();
        assert_eq!(
            core.receive(id, &fixture(CCMP, "m1"), 0),
            Err(Error::Recovery(Failure::Entropy))
        );
        assert!(core.pending().is_none());
        assert!(!core.ready());
    }
}

#[test]
fn queue_pressure_is_bounded() {
    let mut d = Driver::new(CCMP);
    d.accept("m1");
    for _ in 0..RX_CAPACITY {
        assert_eq!(d.receive(&fixture(CCMP, "m3")), Ok(Disposition::Queued));
    }
    assert_eq!(d.receive(&[0; 513]), Ok(Disposition::Discarded));
    assert_eq!(
        d.receive(&fixture(CCMP, "m3")),
        Err(Error::Recovery(Failure::RxQueueFull))
    );
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}

#[test]
fn installed_pairwise_key_cannot_be_rekeyed_in_place() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.complete();
        let mut m1 = fixture(mode, "m1");
        d.discard(&m1);
        assert!(d.core.ready());
        m1[16] = 8;
        assert_eq!(d.receive(&m1), Err(Error::Recovery(Failure::PairwiseRekey)));
        assert!(!d.core.ready());
        assert!(d.core.pending().is_none());
    }
}

#[test]
fn michael_report_ignored_without_tkip_ptksa() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        if mode.cipher() == Cipher::Ccmp128 {
            d.complete();
        }
        assert_eq!(
            d.core.michael_mic_failure(d.id, KeyType::Pairwise, 0),
            Ok(MichaelMicFailureOutcome::Ignored)
        );
        assert_eq!(d.core.hold_until_ms(), None);
        assert!(d.core.pending().is_none());
    }
}

#[test]
fn signed_report_and_hold_survive_success_failure_and_cancel() {
    for mode in [Mode::Wpa1(Cipher::Tkip), Mode::Wpa2(Cipher::Tkip)] {
        for kind in [KeyType::Pairwise, KeyType::Group] {
            for result in [Some(Submission::Submitted), Some(Submission::Failed), None] {
                let mut d = Driver::new(mode);
                d.complete();
                d.renew();
                assert_eq!(
                    d.core.michael_mic_failure(d.id, kind, 10),
                    Ok(MichaelMicFailureOutcome::Reported)
                );
                assert!(!d.core.ready());
                assert_eq!(d.core.status(), Status::ReportingMicFailure);
                let mut expected = vec![0; 99];
                expected[..7].copy_from_slice(&[
                    1,
                    3,
                    0,
                    95,
                    if matches!(mode, Mode::Wpa1(_)) {
                        254
                    } else {
                        2
                    },
                    0x0f,
                    if kind == KeyType::Pairwise { 9 } else { 1 },
                ]);
                resign(mode, &mut expected, 5);
                assert_eq!(d.tx(), expected);
                if let Some(outcome) = result {
                    let reason = if outcome == Submission::Submitted {
                        Failure::MichaelMicFailure
                    } else {
                        Failure::Transmit
                    };
                    assert_eq!(
                        d.core.confirm(d.token(), outcome, 11),
                        Err(Error::Recovery(reason))
                    );
                } else {
                    d.core.cancel(d.id).unwrap();
                }
                let until = MIC_HOLD_MS + 10;
                assert_eq!(d.core.hold_until_ms(), Some(until));
                assert_eq!(
                    d.core.start(config(mode), until - 1),
                    Err(Error::HoldUntil(until))
                );
                d.core.start(config(mode), until).unwrap();
                assert_eq!(d.core.hold_until_ms(), None);
            }
        }
    }
}

#[test]
fn report_waits_behind_outstanding_submission_and_times_out() {
    let mut d = Driver::new(Mode::Wpa2(Cipher::Tkip));
    d.complete();
    d.accept("rekey");
    let token = d.token();
    assert_eq!(
        d.core.michael_mic_failure(d.id, KeyType::Group, 0),
        Ok(MichaelMicFailureOutcome::Reported)
    );
    assert_eq!(d.token(), token);
    d.confirm();
    assert_eq!(d.tx()[5], 0x0f);
    assert_eq!(
        d.core.tick(CONFIRM_TIMEOUT_MS),
        Err(Error::Recovery(Failure::ConfirmationTimeout))
    );
    assert_eq!(d.core.hold_until_ms(), Some(MIC_HOLD_MS));
}

#[test]
fn exhausted_report_counter_still_holds() {
    let mode = Mode::Wpa2(Cipher::Tkip);
    let mut d = Driver::new(mode);
    d.complete();
    let mut frame = fixture(mode, "rekey");
    resign(mode, &mut frame, u64::MAX);
    assert_eq!(d.receive(&frame), Ok(Disposition::Accepted));
    d.confirm();
    d.confirm();
    assert_eq!(
        d.core.michael_mic_failure(d.id, KeyType::Group, 0),
        Err(Error::Recovery(Failure::CounterExhausted))
    );
    assert_eq!(d.core.hold_until_ms(), Some(MIC_HOLD_MS));
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}

#[test]
fn michael_failure_at_submission_deadline_preserves_hold() {
    let mut d = Driver::new(Mode::Wpa1(Cipher::Tkip));
    d.complete();
    d.accept("rekey");
    assert_eq!(
        d.core
            .michael_mic_failure(d.id, KeyType::Pairwise, CONFIRM_TIMEOUT_MS),
        Err(Error::Recovery(Failure::ConfirmationTimeout))
    );
    assert_eq!(
        d.core.hold_until_ms(),
        Some(CONFIRM_TIMEOUT_MS + MIC_HOLD_MS)
    );
}

#[test]
fn repeated_failure_extends_hold_without_queueing_more_reports() {
    let mut d = Driver::new(Mode::Wpa2(Cipher::Tkip));
    d.complete();
    d.core
        .michael_mic_failure(d.id, KeyType::Pairwise, 10)
        .unwrap();
    let first = d.token();
    assert_eq!(
        d.core.michael_mic_failure(d.id, KeyType::Pairwise, 30),
        Ok(MichaelMicFailureOutcome::Ignored)
    );
    assert_eq!(first, d.token());
    assert_eq!(d.core.hold_until_ms(), Some(30 + MIC_HOLD_MS));
    assert_eq!(
        d.core.confirm(first, Submission::Submitted, 40),
        Err(Error::Recovery(Failure::MichaelMicFailure))
    );
}
