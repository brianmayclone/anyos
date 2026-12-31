use super::*;
use wpa_core::{
    AuthFrameRx, DriverSae, PmksaCaching, PweMethod, Sae, SaeError, SaeRejectReason, SaeStatus,
    SaeTimeoutKind,
};

const LOOP: Mode = Mode::Wpa3(PweMethod::Loop);
const H2E: Mode = Mode::Wpa3(PweMethod::Direct);
const MODES_SAE: [Mode; 2] = [LOOP, H2E];
const XE: &[u8] = &[244, 1, 0x20];

fn extension(mode: Mode) -> Option<&'static [u8]> {
    (mode == H2E).then_some(XE)
}

fn status(mode: Mode) -> u16 {
    if mode == H2E { 126 } else { 0 }
}

fn frame(seq: u16, status_code: u16, body: &[u8]) -> AuthFrameRx<'_> {
    AuthFrameRx {
        seq,
        status_code,
        body,
    }
}

fn source(mode: Mode, peer: bool) -> impl NonceSource {
    let mut values = if peer {
        ["ap_rand", "ap_mask"]
    } else {
        ["sta_rand", "sta_mask"]
    }
    .into_iter();
    move |out: &mut [u8; 32]| {
        out.copy_from_slice(&fixture(mode, values.next().ok_or(EntropyError)?));
        Ok(())
    }
}

fn new_sae(mode: Mode) -> Sae {
    let mut sae = Sae::new(
        STA,
        AP,
        &fixture(mode, "ssid"),
        &fixture(mode, "password"),
        &fixture(mode, "ie"),
        extension(mode),
        &mut source(mode, false),
    )
    .unwrap();
    assert_eq!(sae.mode(), mode);
    assert_eq!(mode.station_ies(), fixture(mode, "station"));
    assert!(sae.take_association().is_none());
    sae
}

fn accepted(mode: Mode) -> Sae {
    let mut sae = new_sae(mode);
    let commit = sae.initiate_sae();
    assert_eq!(
        commit.timeout.unwrap().kind(),
        SaeTimeoutKind::Retransmission
    );
    assert_eq!(commit.status, SaeStatus::Authenticating);
    let [tx] = commit.frames() else {
        panic!("expected commit")
    };
    assert_eq!((tx.seq, tx.status_code), (1, status(mode)));
    assert_eq!(tx.body(), fixture(mode, "sta_commit"));
    let ap_commit = fixture(mode, "ap_commit");
    let reply = sae.handle_frame(AP, frame(1, status(mode), &ap_commit));
    assert_eq!(reply.status, SaeStatus::Authenticating);
    assert_ne!(reply.timeout, commit.timeout);
    let [tx] = reply.frames() else {
        panic!("expected confirm")
    };
    assert_eq!((tx.seq, tx.status_code), (2, 0));
    assert_eq!(tx.body(), fixture(mode, "sta_confirm"));
    assert!(sae.take_association().is_none());

    let mut wrong = fixture(mode, "ap_confirm");
    wrong[2] ^= 1;
    let dropped = sae.handle_frame(AP, frame(2, 0, &wrong));
    assert_eq!(dropped.timeout, reply.timeout);
    assert_eq!(dropped.status, SaeStatus::Authenticating);
    assert!(dropped.frames().is_empty());
    assert!(sae.take_association().is_none());
    let success = sae.handle_frame(AP, frame(2, 0, &fixture(mode, "ap_confirm")));
    assert_eq!(success.status, SaeStatus::Accepted);
    assert_eq!(
        success.timeout.unwrap().kind(),
        SaeTimeoutKind::KeyExpiration
    );
    assert!(success.frames().is_empty());
    assert_eq!(
        sae.handle_timeout(reply.timeout.unwrap()).timeout,
        success.timeout
    );
    sae
}

#[test]
fn synthetic_commit_confirm_and_eapol_match_independent_peer() {
    for mode in MODES_SAE {
        let mut sae = accepted(mode);
        let mut driver = Driver::with_config(mode, sae.take_association().unwrap());
        assert!(sae.take_association().is_none());

        let mut bad_pmkid = driver.fixture("m1");
        assert_eq!(&bad_pmkid[105..], fixture(mode, "pmkid"));
        bad_pmkid[105] ^= 1;
        driver.discard(&bad_pmkid);
        pmf::check_rejected_keys(&mut driver);
    }
}

fn driver_request(mode: Mode, caching: PmksaCaching, bssid: [u8; 6]) -> DriverSae {
    let ie = if bssid == AP { "ie" } else { "roam_ie" };
    let auth = DriverSae::new(
        STA,
        bssid,
        &fixture(mode, "ssid"),
        &fixture(mode, ie),
        extension(mode),
        caching,
    )
    .unwrap();
    assert_eq!(auth.mode(), mode);
    auth
}

fn driver_sae(mode: Mode, caching: PmksaCaching) -> Association {
    let auth = driver_request(mode, caching, AP);
    let pmk = fixture(mode, "pmk").try_into().unwrap();
    let pmkid = fixture(mode, "pmkid").try_into().unwrap();
    auth.on_pmk_available(&pmk, &pmkid)
}

// f33 wlan-rsn checks the M2 PMKID list with the driver capability on and off.
// Also compare the complete, signed M2 against an independent implementation.
#[test]
fn driver_sae_pmk_available_in_connecting() {
    for mode in MODES_SAE {
        for (caching, station, m2) in [
            (PmksaCaching::Disabled, "station", "m2"),
            (PmksaCaching::Enabled, "cached_station", "cached_m2"),
        ] {
            let config = driver_sae(mode, caching);
            assert_eq!(config.station_ies(), fixture(mode, station));
            let mut d = Driver::with_config(mode, config);
            let mut other = d.fixture("m1");
            *other.last_mut().unwrap() ^= 1;
            d.discard(&other);
            d.accept("m1");
            assert_eq!(&d.tx()[99..], fixture(mode, station));
            assert_eq!(d.receive(&other), Ok(Disposition::Discarded));
            d.expect_tx(m2);
            d.now += RETRY_MS;
            d.core.tick(d.now).unwrap();
            d.expect_tx(m2);
            assert!(!d.core.ready());
            d.finish_exchange();
            d.renew();
        }
    }
}

#[test]
fn driver_sae_keeps_the_complete_ap_extension_for_message_three() {
    // The AP advertises H2E and another octet. Only the H2E bit belongs
    // in our request and M2, even when a PMKID is inserted before it.
    let ap_rsnxe = [244, 2, 0x21, 0x80];
    let request = DriverSae::new(
        STA,
        AP,
        &fixture(H2E, "ssid"),
        &fixture(H2E, "ie"),
        Some(&ap_rsnxe),
        PmksaCaching::Enabled,
    )
    .unwrap();
    let config = request.on_pmk_available(
        &fixture(H2E, "pmk").try_into().unwrap(),
        &fixture(H2E, "pmkid").try_into().unwrap(),
    );
    assert_eq!(config.station_ies(), fixture(H2E, "cached_station"));
    let mut d = Driver::with_config(H2E, config);
    d.accept("m1");
    d.expect_tx("cached_m2");

    // The signed M3 has the same H2E bit but omits the AP's second octet.
    assert_eq!(
        d.receive(&d.fixture("m3")),
        Err(Error::Recovery(Failure::ProtectionMismatch))
    );
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}

#[test]
fn cached_reconnect_reuses_the_pmk_but_derives_a_fresh_ptk() {
    for mode in MODES_SAE {
        let mut d = Driver::with_config(mode, driver_sae(mode, PmksaCaching::Disabled));
        d.complete();
        let old = d.id;
        let old_m3 = d.fixture("m3");
        let old_ptk = d.fixture("ptk");
        d.core.cancel(old).unwrap();

        let next = driver_sae(mode, PmksaCaching::Enabled);
        d.id = d.core.start(next, 1).unwrap();
        d.now = 1;
        assert_ne!(d.id, old);
        // The same AP sends the same M1, including its original ANonce.
        d.accept("m1");
        assert_ne!(&d.tx()[17..49], &d.fixture("m2")[17..49]);
        d.trace.push_str("_reconnect");
        d.expect_tx("cached_m2");
        d.discard(&old_m3);
        assert!(!d.core.ready());
        assert_ne!(d.fixture("ptk"), old_ptk);
        d.finish_exchange();
    }
}

#[test]
fn driver_sae_pmk_available_in_roaming() {
    for mode in MODES_SAE {
        let mut d = Driver::with_config(mode, driver_sae(mode, PmksaCaching::Disabled));
        d.complete();
        let old = d.id;
        let target = driver_request(mode, PmksaCaching::Enabled, roam_ap());
        d.id = d.core.begin_driver_sae_roam(old, target, d.now).unwrap();
        assert_eq!(d.core.status(), Status::Roaming);
        assert!(!d.core.ready());
        assert_eq!(
            d.core.confirm_roam(d.id, roam_ap(), d.now),
            Err(Error::NotReady)
        );
        let previous = d.fixture("m1");
        assert_eq!(
            d.core.receive(old, &previous, d.now),
            Err(Error::StaleEvent)
        );
        // No target key yet. An early frame cannot use the last AP's PMK.
        d.discard(&previous);
        let pmk = d.fixture("roam_pmk").try_into().unwrap();
        let pmkid = d.fixture("roam_pmkid").try_into().unwrap();
        assert_eq!(
            d.core.on_pmk_available(old, &pmk, &pmkid, 100),
            Err(Error::StaleEvent)
        );
        let ies = d.core.on_pmk_available(d.id, &pmk, &pmkid, d.now).unwrap();
        assert_eq!(ies, fixture(mode, "roam_cached_station"));
        assert_eq!(
            d.core.on_pmk_available(d.id, &[7; 32], &pmkid, 100),
            Err(Error::StaleEvent)
        );
        d.discard(&previous);
        d.trace.push_str("_roam");
        assert_eq!(d.receive(&d.fixture("m1")), Ok(Disposition::Queued));
        assert!(d.core.pending().is_none());
        d.core.confirm_roam(d.id, roam_ap(), d.now).unwrap();
        assert_eq!(
            d.core.on_pmk_available(d.id, &pmk, &pmkid, 100),
            Err(Error::StaleEvent)
        );
        d.expect_tx("cached_m2");
        d.finish_exchange();
        d.renew();
    }
}

#[test]
fn a_prepared_roam_target_does_not_inherit_or_replace_a_pmkid() {
    for mode in MODES_SAE {
        let mut d = Driver::with_config(mode, driver_sae(mode, PmksaCaching::Enabled));
        d.accept("m1");
        d.expect_tx("cached_m2");
        d.finish_exchange();
        let request = driver_request(mode, PmksaCaching::Disabled, roam_ap());
        let pmk = d.fixture("roam_pmk").try_into().unwrap();
        let pmkid = d.fixture("roam_pmkid").try_into().unwrap();
        let target = request.on_pmk_available(&pmk, &pmkid);
        assert_eq!(target.station_ies(), mode.station_ies());
        d.id = d.core.begin_roam(d.id, target, d.now).unwrap();
        assert_eq!(
            d.core.on_pmk_available(d.id, &[7; 32], &[8; 16], d.now),
            Err(Error::StaleEvent)
        );
        d.discard(&d.fixture("m1"));
        d.trace.push_str("_roam");
        d.core.confirm_roam(d.id, roam_ap(), d.now).unwrap();
        d.complete();
        d.renew();
    }
}

#[test]
fn driver_sae_roam_drops_cancelled_and_expired_requests() {
    let mut d = Driver::with_config(LOOP, driver_sae(LOOP, PmksaCaching::Enabled));
    d.accept("m1");
    d.expect_tx("cached_m2");
    d.finish_exchange();
    let request = |mode| driver_request(mode, PmksaCaching::Disabled, roam_ap());
    assert_eq!(
        d.core.begin_driver_sae_roam(d.id, request(H2E), 1),
        Err(Error::InvalidRoamTarget)
    );
    assert!(d.core.ready());
    let id = d
        .core
        .begin_driver_sae_roam(d.id, request(LOOP), 2)
        .unwrap();
    d.core.cancel(id).unwrap();
    assert_eq!(
        d.core.on_pmk_available(id, &[1; 32], &[2; 16], 3),
        Err(Error::StaleEvent)
    );
    assert_eq!(d.core.status(), Status::Idle);

    let mut d = Driver::with_config(LOOP, driver_sae(LOOP, PmksaCaching::Disabled));
    d.complete();
    let id = d
        .core
        .begin_driver_sae_roam(d.id, request(LOOP), 3)
        .unwrap();
    assert_eq!(
        d.core
            .on_pmk_available(id, &[1; 32], &[2; 16], 3 + AUTH_TIMEOUT_MS),
        Err(Error::Recovery(Failure::AuthenticationTimeout))
    );
    assert!(!d.core.ready());
}

#[test]
fn matching_driver_pmkid_does_not_replace_proof_of_key_possession() {
    let auth = driver_request(H2E, PmksaCaching::Enabled, AP);
    let pmkid = fixture(H2E, "pmkid").try_into().unwrap();
    let mut d = Driver::with_config(H2E, auth.on_pmk_available(&[7; 32], &pmkid));
    d.accept("m1");
    assert_ne!(d.tx(), d.fixture("cached_m2"));
    d.confirm();
    d.discard(&d.fixture("m3"));
    assert!(!d.core.ready());
    assert_eq!(
        d.core.tick(AUTH_TIMEOUT_MS),
        Err(Error::Recovery(Failure::AuthenticationTimeout))
    );
    assert!(d.core.pending().is_none());
}

#[test]
fn driver_sae_validates_the_target_and_authenticates_its_advertisement() {
    let ie = fixture(H2E, "ie");
    let new = |ap, ssid: &[u8], rsne: &[u8], xe| {
        DriverSae::new(STA, ap, ssid, rsne, xe, PmksaCaching::Enabled)
    };
    assert!(matches!(
        new(STA, b"n", &ie, Some(XE)),
        Err(ConfigError::InvalidAddress)
    ));
    assert!(matches!(
        new(AP, b"", &ie, Some(XE)),
        Err(ConfigError::InvalidSsid)
    ));
    assert!(matches!(
        new(AP, &[0; 33], &ie, None),
        Err(ConfigError::InvalidSsid)
    ));
    assert!(new(AP, b"n", CCMP.station_ie(), None).is_err());
    assert!(new(AP, b"n", &ie, Some(&[244, 1, 0x21])).is_err());
    // A PMKID list in the station request must never be accepted as AP input.
    assert!(new(AP, b"n", &fixture(LOOP, "cached_station"), None).is_err());
    let mut d = Driver::with_config(H2E, driver_sae(H2E, PmksaCaching::Enabled));
    d.accept("m1");
    d.expect_tx("cached_m2");
    assert_eq!(
        d.receive(&d.fixture("missing_xe")),
        Err(Error::Recovery(Failure::ProtectionMismatch))
    );
    assert!(!d.core.ready());
}

#[test]
fn first_message_may_omit_the_pmkid_but_retries_must_match() {
    for mode in MODES_SAE {
        let mut driver = Driver::with_config(mode, accepted(mode).take_association().unwrap());
        let mut m1 = driver.fixture("m1");
        m1.truncate(99);
        m1[2..4].copy_from_slice(&95u16.to_be_bytes());
        m1[97..99].fill(0);
        assert_eq!(driver.receive(&m1), Ok(Disposition::Accepted));
        let mut retry = driver.fixture("m1");
        retry[120] ^= 1;
        for _ in 0..=RX_CAPACITY {
            assert_eq!(driver.receive(&retry), Ok(Disposition::Discarded));
        }
        driver.expect_tx("m2");
        driver.discard(&retry);
        driver.finish_exchange();
        retry[16] = 3;
        driver.discard(&retry);
        assert!(driver.core.ready());
    }
}

#[test]
fn sae_cannot_be_bypassed_by_raw_psk_or_unsupported_advertisement() {
    for mode in MODES_SAE {
        let mut ie = fixture(mode, "ie");
        let xe = extension(mode);
        assert!(matches!(
            Association::new(mode, STA, AP, raw_pmk(), &ie, xe),
            Err(ConfigError::UnsupportedMode)
        ));
        // Hash-to-element must be offered. An AP that offers it still takes
        // stations with the older method.
        assert_eq!(H2E.validate_ap(&ie, None), Err(ConfigError::UnsupportedMode));
        assert_eq!(mode.validate_ap(&ie, Some(XE)), Ok(()));
        assert!(mode.validate_ap(&ie, Some(&[244, 1, 0x21])).is_err());
        assert!(CCMP.validate_ap(&ie, xe).is_err());
        ie[20] &= !0x40;
        assert!(mode.validate_ap(&ie, xe).is_err());
        // MFPC without MFPR is sufficient for a transition AP advertising both AKMs.
        ie.splice(20..20, [0, 15, 172, 2]);
        ie[14] = 2;
        ie[1] += 4;
        assert_eq!(mode.validate_ap(&ie, xe), Ok(()));
        assert_eq!(CCMP.validate_ap(&ie, xe), Ok(()));
        let mut tkip = ie.clone();
        tkip[7] = 2;
        assert!(mode.validate_ap(&tkip, xe).is_err());
        ie[24] &= !0x80;
        assert!(mode.validate_ap(&ie, xe).is_err());
    }
}

#[test]
fn h2e_requires_authenticated_ap_extension_in_message_three() {
    let mut driver = Driver::with_config(H2E, accepted(H2E).take_association().unwrap());
    driver.start_exchange();
    assert_eq!(
        driver.receive(&driver.fixture("missing_xe")),
        Err(Error::Recovery(Failure::ProtectionMismatch))
    );
    assert!(!driver.core.ready());
}

#[test]
fn no_entropy_fallback_and_no_random_draws_for_invalid_inputs() {
    let ie = fixture(H2E, "ie");
    let never = &mut |_: &mut [u8; 32]| -> Result<(), EntropyError> { panic!("unexpected draw") };
    for (sta, ssid, pwd) in [
        (STA, b"".as_slice(), b"pwd".as_slice()),
        (STA, &[0; 33], b"pwd"),
        (STA, b"ssid", b""),
        (STA, b"ssid", &[0; 64]),
        (AP, b"ssid", b"pwd"),
        ([0; 6], b"ssid", b"pwd"),
    ] {
        assert!(Sae::new(sta, AP, ssid, pwd, &ie, Some(XE), never).is_err());
    }
    assert!(Sae::new(STA, AP, b"ssid", b"pwd", CCMP.station_ie(), None, never).is_err());

    for sample in [None, Some(0), Some(0xff), Some(42)] {
        let mut count = 0;
        let mut source = |out: &mut [u8; 32]| {
            count += 1;
            out.fill(sample.ok_or(EntropyError)?);
            Ok(())
        };
        let result = Sae::new(STA, AP, b"ssid", b"pwd", &ie, Some(XE), &mut source);
        assert!(matches!(result, Err(SaeError::Entropy)));
        assert!((1..=8).contains(&count));
    }
}

#[test]
fn wrong_peer_method_group_scalar_and_point_cannot_advance_state() {
    for mode in MODES_SAE {
        let mut sae = new_sae(mode);
        let timeout = sae.initiate_sae().timeout;
        let commit = fixture(mode, "ap_commit");
        let mut invalid = |peer, code, body: &[u8]| {
            let ignored = sae.handle_frame(peer, frame(1, code, body));
            assert!(ignored.frames().is_empty());
            assert_eq!(ignored.timeout, timeout);
            assert_eq!(ignored.status, SaeStatus::Authenticating);
        };
        invalid(STA, status(mode), &commit);
        invalid(AP, status(mode) ^ 126, &commit);
        for n in 0..commit.len() {
            invalid(AP, status(mode), &commit[..n]);
        }
        let mut bad = commit.clone();
        bad[0] = 20;
        invalid(AP, status(mode), &bad);
        let mut bad = commit.clone();
        bad[34..].fill(0);
        invalid(AP, status(mode), &bad);
        let mut bad = commit.clone();
        let order = hex::decode("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551")
            .unwrap();
        for scalar in [[0; 32].as_slice(), &[0xff; 32], &order] {
            bad[2..34].copy_from_slice(scalar);
            invalid(AP, status(mode), &bad);
        }
        bad[2..34].fill(0);
        bad[33] = 1;
        invalid(AP, status(mode), &bad);
        assert_eq!(
            sae.handle_frame(AP, frame(1, status(mode), &commit))
                .frames()
                .len(),
            1
        );
    }
}

#[test]
fn anti_clogging_retry_is_bounded_and_preserves_the_original_commit() {
    for mode in MODES_SAE {
        let mut sae = new_sae(mode);
        let first = sae.initiate_sae();
        let mut request = vec![19, 0];
        if mode == H2E {
            request.extend_from_slice(&[255, 255, 93]);
        }
        request.extend_from_slice(&[42; 254]);
        let mut oversize = request.clone();
        oversize.push(0);
        assert_eq!(
            sae.handle_frame(AP, frame(1, 76, &oversize)).timeout,
            first.timeout
        );
        let retry = sae.handle_frame(AP, frame(1, 76, &request));
        let [tx] = retry.frames() else {
            panic!("retry")
        };
        assert_eq!(tx.status_code, status(mode));
        let mut expected = first.frames()[0].body().to_vec();
        let start = if mode == H2E { expected.len() } else { 2 };
        expected.splice(start..start, request[2..].iter().copied());
        assert_eq!(tx.body(), expected);
        let mut current = retry.timeout.unwrap();
        for _ in 0..2 {
            assert_eq!(
                sae.handle_timeout(first.timeout.unwrap()).timeout,
                Some(current)
            );
            let next = sae.handle_timeout(current);
            current = next.timeout.unwrap();
            assert_eq!(next.frames()[0].body(), expected);
        }
        let rejected = sae.handle_timeout(current);
        assert_eq!(
            rejected.status,
            SaeStatus::Rejected(SaeRejectReason::TooManyRetries)
        );
        assert_eq!(rejected.timeout, None);
        assert!(sae.initiate_sae().frames().is_empty());
        assert!(sae.take_association().is_none());
    }
}

#[test]
fn expired_key_and_explicit_refusal_require_a_new_attempt() {
    let mut sae = accepted(H2E);
    let expiry = sae.initiate_sae().timeout.unwrap();
    assert_eq!(
        sae.handle_timeout(expiry).status,
        SaeStatus::Rejected(SaeRejectReason::KeyExpiration)
    );
    assert!(sae.take_association().is_none());
    let mut sae = new_sae(H2E);
    let _first = sae.initiate_sae();
    let rejected = sae.handle_frame(AP, frame(1, 77, &[19, 0]));
    assert_eq!(
        rejected.status,
        SaeStatus::Rejected(SaeRejectReason::PeerRejected(77))
    );
    assert_eq!(rejected.timeout, None);
    assert!(sae.take_association().is_none());
}

fn roam_association(mode: Mode) -> Association {
    let target = roam_ap();
    let new_peer = |local, remote, rand, mask| {
        let mut draws = [rand, mask].into_iter();
        Sae::new(
            local,
            remote,
            &fixture(mode, "ssid"),
            &fixture(mode, "password"),
            &fixture(mode, "roam_ie"),
            extension(mode),
            &mut |bytes: &mut [u8; 32]| {
                bytes.copy_from_slice(&fixture(mode, draws.next().ok_or(EntropyError)?));
                Ok(())
            },
        )
        .unwrap()
    };
    let mut sta = new_peer(STA, target, "roam_sta_rand", "roam_sta_mask");
    let mut ap = new_peer(target, STA, "roam_ap_rand", "roam_ap_mask");
    let start = sta.initiate_sae();
    let response = ap.handle_frame(STA, start.frames()[0].as_rx());
    let confirm = sta.handle_frame(target, response.frames()[0].as_rx());
    assert_eq!(
        ap.handle_frame(STA, confirm.frames()[0].as_rx()).status,
        SaeStatus::Accepted
    );
    assert_eq!(
        sta.handle_frame(target, response.frames()[1].as_rx())
            .status,
        SaeStatus::Accepted
    );
    sta.take_association().unwrap()
}

#[test]
fn roaming_needs_a_fresh_exchange_with_the_same_method() {
    for mode in MODES_SAE {
        let mut d = Driver::with_config(mode, accepted(mode).take_association().unwrap());
        d.complete();
        d.renew();
        let other = if mode == H2E { LOOP } else { H2E };
        assert_eq!(
            d.core.begin_roam(d.id, roam_association(other), d.now),
            Err(Error::InvalidRoamTarget)
        );
        assert!(d.core.ready());
        let psk = Association::new(
            Mode::Wpa2Pmf,
            STA,
            roam_ap(),
            raw_pmk().for_ssid(&d.fixture("ssid")).unwrap(),
            Mode::Wpa2Pmf.station_ie(),
            None,
        )
        .unwrap();
        assert_eq!(
            d.core.begin_roam(d.id, psk, d.now),
            Err(Error::InvalidRoamTarget)
        );
        assert!(d.core.ready());

        let old = d.id;
        d.id = d
            .core
            .begin_roam(old, roam_association(mode), d.now)
            .unwrap();
        assert!(!d.core.ready());
        assert_eq!(d.core.cancel(old), Err(Error::StaleEvent));
        assert_ne!(d.fixture("pmkid"), d.fixture("roam_pmkid"));
        d.trace.push_str("_roam");
        assert_eq!(d.receive(&d.fixture("m1")), Ok(Disposition::Queued));
        assert!(d.core.pending().is_none());
        d.core.confirm_roam(d.id, roam_ap(), d.now).unwrap();
        d.expect_tx("m2");
        d.finish_exchange();
        d.renew();
        assert_ne!(d.fixture("ptk"), fixture(mode, "ptk"));
        assert_ne!(d.fixture("igtk"), fixture(mode, "igtk"));
    }
}

#[test]
fn authenticated_sae_and_eapol_frames_reject_every_single_bit_change() {
    fn corrupt(mut bytes: Vec<u8>, mut check: impl FnMut(&[u8])) {
        for i in 0..bytes.len() {
            for mask in (0..8).map(|n| 1 << n) {
                bytes[i] ^= mask;
                check(&bytes);
                bytes[i] ^= mask;
            }
        }
    }

    for mode in MODES_SAE {
        let mut sae = new_sae(mode);
        let _first = sae.initiate_sae();
        let reply = sae.handle_frame(AP, frame(1, status(mode), &fixture(mode, "ap_commit")));
        corrupt(fixture(mode, "ap_confirm"), |bytes| {
            let update = sae.handle_frame(AP, frame(2, 0, bytes));
            assert!(update.frames().is_empty());
            assert_eq!(update.status, SaeStatus::Authenticating);
            assert_eq!(update.timeout, reply.timeout);
            assert!(sae.take_association().is_none());
        });
        let good = sae.handle_frame(AP, frame(2, 0, &fixture(mode, "ap_confirm")));
        assert_eq!(good.status, SaeStatus::Accepted);
        let mut d = Driver::with_config(mode, sae.take_association().unwrap());
        d.start_exchange();
        corrupt(d.fixture("m3"), |bytes| {
            d.discard(bytes);
            assert!(!d.core.ready());
        });
        d.finish_exchange();
        corrupt(d.fixture("rekey"), |bytes| {
            d.discard(bytes);
            assert!(d.core.ready());
        });
        d.renew();
    }
}
