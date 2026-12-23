// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// Adapted from f33 SME client/state roaming cases. Both peers and all
// expected key material come from our synthetic vectors.
use super::*;

const SSID: &[u8] = b"two\0APs\xff";

fn bound_pmk() -> Pmk {
    raw_pmk().for_ssid(SSID).unwrap()
}

fn connected(mode: Mode) -> Driver {
    let config = Association::new(mode, STA, AP, bound_pmk(), &fixture(mode, "ie"), None).unwrap();
    let mut d = Driver::with_config(mode, config);
    d.complete();
    d
}

fn target(mode: Mode, pmk: Pmk) -> Association {
    let xe = matches!(mode, Mode::Wpa2(_)).then(|| vector("roam_rsnxe"));
    Association::new(
        mode,
        STA,
        roam_ap(),
        pmk,
        &fixture(mode, "roam_ie"),
        xe.as_deref(),
    )
    .unwrap()
}

fn roam(d: &mut Driver) {
    d.id = d
        .core
        .begin_roam(d.id, target(d.mode, bound_pmk()), d.now)
        .unwrap();
    d.trace.push_str("_roam");
}

#[test]
fn both_peers_complete_and_renew_in_all_modes() {
    for mode in common::psk_modes() {
        for early in [false, true] {
            let pmk = bound_pmk();
            let config = Association::new(
                mode,
                STA,
                AP,
                pmk.for_ssid(SSID).unwrap(),
                &fixture(mode, "ie"),
                None,
            )
            .unwrap();
            let mut d = Driver::with_config(mode, config);
            d.accept("m1");
            let old_token = d.token();
            d.expect_tx("m2");
            d.finish_exchange();
            d.renew(); // A's replay counter is now higher than B's M1 and M3.
            let old = d.id;
            d.now = 10_000;
            d.id = d
                .core
                .begin_roam(old, target(mode, pmk.for_ssid(SSID).unwrap()), d.now)
                .unwrap();
            d.trace.push_str("_roam");
            assert_ne!(old, d.id);
            assert_eq!(d.core.status(), Status::Roaming);
            assert!(!d.core.ready());
            assert_eq!(d.core.cancel(old), Err(Error::StaleEvent));
            assert_eq!(d.core.confirm_roam(old, AP, 0), Err(Error::StaleEvent));
            assert_eq!(
                d.core.receive(old, &fixture(mode, "m1"), 0),
                Err(Error::StaleEvent)
            );
            assert_eq!(
                d.core.michael_mic_failure(old, KeyType::Group, 0),
                Err(Error::StaleEvent)
            );
            assert_eq!(d.core.hold_until_ms(), None);

            if early {
                let mut m1 = d.fixture("m1");
                assert_eq!(d.receive(&m1), Ok(Disposition::Queued));
                m1.fill(0);
                d.now += RETRY_MS;
                d.core.tick(d.now).unwrap();
            }
            assert!(d.core.pending().is_none());
            d.core.confirm_roam(d.id, roam_ap(), d.now).unwrap();
            assert_eq!(d.core.status(), Status::Authenticating);
            assert_eq!(
                d.core.confirm_roam(d.id, roam_ap(), 0),
                Err(Error::StaleEvent)
            );
            if !early {
                assert!(d.core.pending().is_none());
                d.accept("m1");
            }
            assert_eq!(
                d.core.confirm(old_token, Submission::Submitted, 0),
                Err(Error::StaleEvent)
            );
            assert_ne!(d.tx()[17..49], fixture(mode, "m2")[17..49]);
            d.expect_tx("m2");
            d.discard(&fixture(mode, "m3"));
            d.finish_exchange();
            d.renew();
            assert_ne!(d.fixture("ptk"), fixture(mode, "ptk"));
            assert_ne!(d.fixture("gtk"), fixture(mode, "gtk"));
        }
    }
}

#[test]
fn one_derivation_survives_roaming_and_reconnect() {
    return_to_original_ap(Pmk::derive(b"password", b"IEEE").unwrap(), true);
    return_to_original_ap(
        Pmk::derive_while(b"password", b"IEEE", || true).unwrap(),
        false,
    );
}

fn return_to_original_ap(pmk: Pmk, reconnect: bool) {
    let initial = || {
        Association::new(
            CCMP,
            STA,
            AP,
            pmk.for_ssid(b"IEEE").unwrap(),
            &vector("derived_ie"),
            None,
        )
        .unwrap()
    };
    let mut d = Driver::with_config(CCMP, initial());
    d.trace = "derived".into();
    d.complete();
    d.id = d
        .core
        .begin_roam(d.id, target(CCMP, pmk.for_ssid(b"IEEE").unwrap()), 0)
        .unwrap();
    d.trace.push_str("_roam");
    d.core.confirm_roam(d.id, roam_ap(), 0).unwrap();
    d.complete();
    d.renew();
    let second = d.id;
    if reconnect {
        d.core.cancel(second).unwrap();
        d.id = d.core.start(initial(), 1).unwrap();
    } else {
        d.id = d.core.begin_roam(second, initial(), 1).unwrap();
        d.core.confirm_roam(d.id, AP, 1).unwrap();
    }
    assert_eq!(d.core.cancel(second), Err(Error::StaleEvent));
    drop(pmk);
    d.now = 1;
    d.trace = "derived_return".into();
    d.start_exchange();
    // A repeats its ANonce. Its old M3 must still fail MIC verification.
    assert_ne!(d.fixture("m2")[17..49], vector("derived_m2")[17..49]);
    d.discard(&vector("derived_m3"));
    assert!(!d.core.ready());
    d.finish_exchange();
    d.renew();
}

#[test]
fn matching_ssid_does_not_replace_proof_of_key_possession() {
    let mut d = connected(CCMP);
    let wrong = Pmk::new([7; 32]).for_ssid(SSID).unwrap();
    d.id = d.core.begin_roam(d.id, target(CCMP, wrong), 0).unwrap();
    d.trace.push_str("_roam");
    d.core.confirm_roam(d.id, roam_ap(), 0).unwrap();
    d.accept("m1");
    assert_ne!(d.tx(), d.fixture("m2"));
    d.confirm();
    d.discard(&d.fixture("m3"));
    assert!(!d.core.ready());
    assert_eq!(
        d.core.tick(AUTH_TIMEOUT_MS),
        Err(Error::Recovery(Failure::AuthenticationTimeout))
    );
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}

#[test]
fn rejected_candidates_leave_the_original_link_usable() {
    for mode in MODES {
        let mut d = connected(mode);
        let mut reject = |candidate| {
            assert_eq!(
                d.core.begin_roam(d.id, candidate, 1),
                Err(Error::InvalidRoamTarget)
            );
            assert!(d.core.ready());
            assert!(d.core.pending().is_none());
        };
        // Each candidate is independently valid, including the WPA2 to WPA1
        // and CCMP to TKIP downgrades. None preserves negotiated protection.
        for other in MODES {
            if other != mode {
                reject(target(other, bound_pmk()));
            }
        }
        let ie = fixture(mode, "ie");
        reject(Association::new(mode, STA, AP, bound_pmk(), &ie, None).unwrap());
        reject(Association::new(mode, [2; 6], roam_ap(), bound_pmk(), &ie, None).unwrap());
        reject(target(mode, raw_pmk()));
        reject(target(mode, raw_pmk().for_ssid(b"two\0APs\xff\0").unwrap()));
        d.now = 1;
        d.renew();
    }

    let mut unbound = Driver::new(CCMP);
    unbound.complete();
    for key in [raw_pmk(), bound_pmk()] {
        assert_eq!(
            unbound.core.begin_roam(unbound.id, target(CCMP, key), 0),
            Err(Error::InvalidRoamTarget)
        );
    }
    assert!(unbound.core.ready());
}

#[test]
fn pending_work_and_tkip_countermeasures_cannot_be_evaded_by_roaming() {
    let mode = Mode::Wpa2(Cipher::Tkip);
    let mut d = connected(mode);
    d.accept("rekey");
    let token = d.token();
    assert_eq!(d.receive(&fixture(mode, "rekey")), Ok(Disposition::Queued));
    assert_eq!(
        d.core.begin_roam(d.id, target(mode, bound_pmk()), 0),
        Err(Error::NotReady)
    );
    assert_eq!(token, d.token());
    d.confirm();
    d.expect_tx("rekey_reply");
    assert!(d.core.ready());
    assert_eq!(
        d.core.michael_mic_failure(d.id, KeyType::Group, 1),
        Ok(MichaelMicFailureOutcome::Reported)
    );
    let report = d.token();
    assert_eq!(
        d.core.begin_roam(d.id, target(mode, bound_pmk()), 2),
        Err(Error::HoldUntil(1 + MIC_HOLD_MS))
    );
    assert_eq!(report, d.token());
    assert_eq!(
        d.core.confirm(report, Submission::Submitted, 3),
        Err(Error::Recovery(Failure::MichaelMicFailure))
    );
    assert_eq!(
        d.core.start(target(mode, bound_pmk()), 4),
        Err(Error::HoldUntil(1 + MIC_HOLD_MS))
    );
}

#[test]
fn early_frames_wait_for_the_expected_bssid_and_driver_confirmations() {
    let mut d = connected(CCMP);
    let old = d.id;
    roam(&mut d);
    assert_eq!(
        d.core.begin_roam(old, target(CCMP, bound_pmk()), 0),
        Err(Error::StaleEvent)
    );
    assert_eq!(
        d.core.begin_roam(d.id, target(CCMP, bound_pmk()), 0),
        Err(Error::NotReady)
    );
    assert_eq!(d.core.start(config(CCMP), 0), Err(Error::AlreadyAssociated));
    d.discard(&[0; MAX_EAPOL_LEN + 1]);
    d.discard(&fixture(Mode::Wpa1(Cipher::Ccmp128), "m1"));
    for name in ["m1", "m3", "rekey"] {
        assert_eq!(d.receive(&d.fixture(name)), Ok(Disposition::Queued));
        assert!(d.core.pending().is_none());
    }
    d.core.confirm_roam(d.id, roam_ap(), 0).unwrap();
    d.expect_tx("m2");
    d.expect_tx("m4");
    d.expect_key(KeyType::Pairwise, 0, &d.fixture("ptk")[32..], [0; 8]);
    d.expect_key(
        KeyType::Group,
        1,
        &d.fixture("gtk"),
        vector("initial_rsc").try_into().unwrap(),
    );
    d.expect_key(
        KeyType::Group,
        2,
        &d.fixture("newgtk"),
        vector("rotated_rsc").try_into().unwrap(),
    );
    d.expect_tx("rekey_reply");
    assert!(d.core.ready());
}

#[test]
fn failed_reassociation_drops_queued_frames_without_rollback() {
    for reason in [
        None,
        Some(Failure::UnexpectedBssid),
        Some(Failure::RxQueueFull),
    ] {
        let mut d = connected(CCMP);
        let old = d.id;
        roam(&mut d);
        let m1 = d.fixture("m1");
        for _ in 0..RX_CAPACITY {
            assert_eq!(d.receive(&m1), Ok(Disposition::Queued));
        }
        match reason {
            None => d.core.cancel(d.id).unwrap(),
            Some(Failure::UnexpectedBssid) => {
                assert_eq!(
                    d.core.confirm_roam(d.id, AP, 0),
                    Err(Error::Recovery(Failure::UnexpectedBssid))
                );
            }
            Some(failure) => assert_eq!(d.receive(&m1), Err(Error::Recovery(failure))),
        }
        assert_eq!(d.core.status(), reason.map_or(Status::Idle, Status::Failed));
        assert!(!d.core.ready());
        assert!(d.core.pending().is_none());
        assert_eq!(d.core.cancel(old), Err(Error::StaleEvent));
        assert_eq!(
            d.core.confirm_roam(d.id, roam_ap(), 0),
            Err(Error::StaleEvent)
        );
        d.id = d.core.start(target(CCMP, bound_pmk()), 0).unwrap();
        d.complete(); // No stale M1, no previously consumed target nonce.
    }
}

#[test]
fn reassociation_and_handshake_share_one_deadline() {
    for confirm in [false, true] {
        let mut d = connected(CCMP);
        d.now = 30_000;
        roam(&mut d);
        let deadline = d.now + AUTH_TIMEOUT_MS;
        d.core.tick(deadline - 1).unwrap();
        if confirm {
            d.core.confirm_roam(d.id, roam_ap(), deadline - 1).unwrap();
            assert_eq!(d.core.status(), Status::Authenticating);
        }
        assert_eq!(
            d.core.tick(deadline),
            Err(Error::Recovery(Failure::AuthenticationTimeout))
        );
        assert!(!d.core.ready());
    }
    let mut d = connected(CCMP);
    d.now = 10;
    roam(&mut d);
    assert_eq!(
        d.core.confirm_roam(d.id, roam_ap(), 9),
        Err(Error::Recovery(Failure::ClockWentBack))
    );
    assert!(!d.core.ready());
}

#[test]
fn authenticated_target_ies_must_match_the_new_scan() {
    for omit_xe in [false, true] {
        let mut d = connected(CCMP);
        // Omit B's advertised RSNXE or incorrectly supply A's IE.
        let ie = fixture(CCMP, if omit_xe { "roam_ie" } else { "ie" });
        let xe = (!omit_xe).then(|| vector("roam_rsnxe"));
        let candidate =
            Association::new(CCMP, STA, roam_ap(), bound_pmk(), &ie, xe.as_deref()).unwrap();
        d.id = d.core.begin_roam(d.id, candidate, 0).unwrap();
        d.trace.push_str("_roam");
        d.core.confirm_roam(d.id, roam_ap(), 0).unwrap();
        d.start_exchange();
        assert_eq!(
            d.receive(&d.fixture("m3")),
            Err(Error::Recovery(Failure::ProtectionMismatch))
        );
        assert!(d.core.pending().is_none());
        assert!(!d.core.ready());
    }
}
