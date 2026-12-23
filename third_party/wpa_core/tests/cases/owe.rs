// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// The f33 SME connection cases use the public adapter and a synthetic peer.
use super::*;
use wpa_core::{Owe, OweError, OweTransition};

const SSID: &[u8] = b"Enhanced\x00Open";

fn request(peer: [u8; 6], ssid: &[u8], name: &str) -> Owe {
    let private = vector(&format!("{name}_private"));
    let mut source = |out: &mut [u8; 32]| {
        out.copy_from_slice(&private);
        Ok(())
    };
    let owe = Owe::new(
        STA,
        peer,
        ssid,
        &vector(&format!("{name}_ie")),
        None,
        &mut source,
    )
    .unwrap();
    assert_eq!(
        owe.association_ies().as_slice(),
        vector(&format!("{name}_request"))
    );
    owe
}

fn connect() -> Owe {
    request(AP, SSID, "owe")
}

fn driver() -> Driver {
    let config = connect()
        .on_association_response(AP, &vector("owe_response"))
        .unwrap();
    assert_eq!(config.station_ies(), vector("owe_station"));
    Driver::with_config(Mode::Owe, config)
}

#[test]
fn connect_happy_path_owe() {
    let mut d = driver();
    d.accept("m1");
    assert_eq!(&d.tx()[99..], Mode::Owe.station_ie());
    d.expect_tx("m2");
    d.discard(&d.fixture("missing"));
    d.finish_exchange();
    d.renew();
    d.discard(&d.fixture("rekey"));
    d.accept("retired");
    d.expect_tx("retired_reply");
    assert!(d.core.ready());
}

#[test]
fn malformed_management_keys_and_retries_do_not_reinstall() {
    pmf::check_rejected_keys(&mut driver());
}

#[test]
fn rejected_scalar_candidates_do_not_bias_the_key() {
    let mut one = [0; 32];
    one[31] = 1;
    let order = hex::decode("ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551")
        .unwrap()
        .try_into()
        .unwrap();
    let private = vector("owe_private").try_into().unwrap();
    let mut candidates = [[0; 32], one, order, private].into_iter();
    let mut source = |out: &mut [u8; 32]| {
        *out = candidates.next().ok_or(EntropyError)?;
        Ok(())
    };
    let attempt = Owe::new(STA, AP, SSID, &vector("owe_ie"), None, &mut source).unwrap();
    assert_eq!(attempt.association_ies().as_slice(), vector("owe_request"));
    assert!(candidates.next().is_none());
}

#[test]
fn initiate_owe_fails() {
    let ie = vector("owe_ie");
    assert!(matches!(
        Owe::new(STA, AP, SSID, &ie, None, &mut |_: &mut [u8; 32]| Err(
            EntropyError
        )),
        Err(OweError::Entropy)
    ));
    let mut one = [0; 32];
    one[31] = 1;
    let mut samples = [[0; 32], one, [0xff; 32], [0; 32]].into_iter();
    let mut source = |out: &mut [u8; 32]| {
        *out = samples.next().expect("rejection sampling must be bounded");
        Ok(())
    };
    assert!(matches!(
        Owe::new(STA, AP, SSID, &ie, None, &mut source),
        Err(OweError::Entropy)
    ));
    assert!(samples.next().is_none());
}

#[test]
fn handle_owe_public_key_fails() {
    let response = vector("owe_response");
    let (rsne, dh) = response.split_at(vector("owe_ie").len());
    let short = [0xff, 7, 32, 19, 0, 0xcc, 0xcc, 0xcc, 0xcc];
    for key in [
        &short[..],
        &[&dh[..5], &[0xff; 32]].concat(),
        &vector("owe_request")[22..],
    ] {
        assert!(matches!(
            connect().on_association_response(AP, &[rsne, key].concat()),
            Err(OweError::InvalidPublicKey)
        ));
    }
    for group in [0, 20, 21, 19 << 8] {
        let mut key = dh.to_vec();
        key[3..5].copy_from_slice(&u16::to_le_bytes(group));
        assert!(matches!(
            connect().on_association_response(AP, &[rsne, &key].concat()),
            Err(OweError::UnsupportedGroup)
        ));
    }
}

#[test]
fn validate_target_before_drawing_entropy_and_forbid_psk_bypass() {
    let mut source = |_: &mut [u8; 32]| panic!("invalid target consumed entropy");
    let mut ie = vector("owe_ie");
    assert!(Mode::Owe.requires_pmf());
    assert_eq!(Mode::Owe.cipher(), Cipher::Ccmp128);
    let pmk = Pmk::new(vector("owe_pmk").try_into().unwrap());
    assert!(matches!(
        Association::new(Mode::Owe, STA, AP, pmk, &ie, None),
        Err(ConfigError::UnsupportedMode)
    ));
    for mode in common::psk_modes() {
        assert!(mode.validate_ap(&ie, None).is_err());
        assert!(Mode::Owe.validate_ap(mode.station_ie(), None).is_err());
    }
    for (index, value) in [
        (7, 2),
        (13, 2),
        (16, 1),
        (19, 2),
        (19, 8),
        (20, 0x80),
        (20, 0x40),
        (20, 0xc2),
        (21, 0x20),
        (27, 11),
    ] {
        let old = std::mem::replace(&mut ie[index], value);
        assert!(matches!(
            Owe::new(STA, AP, SSID, &ie, None, &mut source),
            Err(OweError::Config(_))
        ));
        ie[index] = old;
    }
    for peer in [STA, [0; 6], [1; 6]] {
        assert!(matches!(
            Owe::new(STA, peer, SSID, &ie, None, &mut source),
            Err(OweError::Config(ConfigError::InvalidAddress))
        ));
    }
    for ssid in [&[][..], &[0; 33]] {
        assert!(matches!(
            Owe::new(STA, AP, ssid, &ie, None, &mut source),
            Err(OweError::Config(ConfigError::InvalidSsid))
        ));
    }
    assert!(matches!(
        Owe::new(STA, AP, SSID, &ie, Some(&[244, 1, 1]), &mut source),
        Err(OweError::Config(ConfigError::InvalidRsnxe))
    ));
}

#[test]
fn response_requires_matching_bssid_one_owe_rsne_and_one_dh_element() {
    let response = vector("owe_response");
    let (rsne, dh) = response.split_at(vector("owe_ie").len());
    assert!(matches!(
        connect().on_association_response(roam_ap(), &response),
        Err(OweError::UnexpectedBssid)
    ));
    for end in 0..response.len() {
        assert!(
            connect()
                .on_association_response(AP, &response[..end])
                .is_err(),
            "prefix {end}"
        );
    }
    let mut bad_count = rsne.to_vec();
    bad_count[22..24].copy_from_slice(&u16::MAX.to_le_bytes());
    for invalid in [
        dh.to_vec(),
        [rsne, rsne, dh].concat(),
        [dh, rsne, dh].concat(),
        [CCMP.station_ie(), dh].concat(),
        [&bad_count[..], dh].concat(),
        [rsne, &[255, 2, 32, 19]].concat(),
        [rsne, dh, &[1]].concat(),
        [rsne, dh, &[0, 1]].concat(),
        [rsne, dh, &[244, 1, 0x21]].concat(),
        [rsne, dh, &[244, 1, 0, 244, 1, 0]].concat(),
    ] {
        assert!(connect().on_association_response(AP, &invalid).is_err());
    }
    for (index, value) in [(19, 8), (20, 0x80), (27, 11)] {
        let mut invalid = response.clone();
        invalid[index] = value;
        assert!(connect().on_association_response(AP, &invalid).is_err());
    }
}

#[test]
fn unsolicited_pmkid_is_ignored_and_dh_may_precede_rsne() {
    let response = vector("owe_response");
    let (rsne, dh) = response.split_at(vector("owe_ie").len());
    let mut response_rsne = rsne.to_vec();
    response_rsne[1] += 16;
    response_rsne[22] = 1;
    response_rsne.splice(24..24, [0xa5; 16]);
    // This exception is specific to association responses, never advertisements.
    assert!(Mode::Owe.validate_ap(&response_rsne, None).is_err());
    let ies = [
        &[1, 1, 2, 255, 2, 35, 1][..],
        dh,
        &response_rsne,
        &[244, 1, 0],
    ]
    .concat();
    let config = connect().on_association_response(AP, &ies).unwrap();
    assert_eq!(config.station_ies(), vector("owe_station"));
    Driver::with_config(Mode::Owe, config).complete();
}

#[test]
fn pmkid_is_optional_but_must_match_the_fresh_dh_exchange() {
    let mut d = driver();
    let mut m1 = d.fixture("m1");
    assert_eq!(&m1[105..], d.fixture("pmkid"));
    let mut wrong = m1.clone();
    wrong[120] ^= 1;
    d.discard(&wrong);
    m1.truncate(99);
    m1[2..4].copy_from_slice(&95u16.to_be_bytes());
    m1[97..99].fill(0);
    assert_eq!(d.receive(&m1), Ok(Disposition::Accepted));
    for _ in 0..=RX_CAPACITY {
        assert_eq!(d.receive(&wrong), Ok(Disposition::Discarded));
    }
    d.expect_tx("m2");
    d.discard(&wrong);
    d.finish_exchange();
    assert!(d.core.ready());
}

#[test]
fn authenticated_ap_elements_must_match_the_advertisement() {
    let mut ie = vector("owe_ie");
    ie[20] ^= 4;
    let mut source = |out: &mut [u8; 32]| {
        out.copy_from_slice(&vector("owe_private"));
        Ok(())
    };
    for (ap_ie, xe) in [(ie, None), (vector("owe_ie"), Some(&[244, 1, 0][..]))] {
        let attempt = Owe::new(STA, AP, SSID, &ap_ie, xe, &mut source).unwrap();
        let config = attempt
            .on_association_response(AP, &vector("owe_response"))
            .unwrap();
        let mut d = Driver::with_config(Mode::Owe, config);
        d.start_exchange();
        assert_eq!(
            d.receive(&d.fixture("m3")),
            Err(Error::Recovery(Failure::ProtectionMismatch))
        );
        assert!(d.core.pending().is_none());
        assert!(!d.core.ready());
    }
}

#[test]
fn descriptor_zero_uses_hmac_sha256_and_rejects_every_single_bit_change() {
    let mut d = driver();
    for version in 1..=3 {
        let mut m1 = d.fixture("m1");
        m1[6] |= version;
        d.discard(&m1);
    }
    d.start_exchange();
    let mut wrong = d.fixture("m3");
    wrong[81..97].fill(0);
    let mut cmac = cmac::Cmac::<aes::Aes128>::new_from_slice(&d.fixture("ptk")[..16]).unwrap();
    cmac.update(&wrong);
    wrong[81..97].copy_from_slice(&cmac.finalize().into_bytes());
    d.discard(&wrong);
    resign(Mode::Owe, &mut wrong, 2);
    assert_eq!(wrong, d.fixture("m3"));
    for name in ["m3", "rekey"] {
        let mut bytes = d.fixture(name);
        for i in 0..bytes.len() {
            for mask in (0..8).map(|n| 1 << n) {
                bytes[i] ^= mask;
                d.discard(&bytes);
                assert_eq!(d.core.ready(), name == "rekey");
                bytes[i] ^= mask;
            }
        }
        if name == "m3" {
            d.finish_exchange();
        } else {
            d.renew();
        }
    }
}

#[cfg(feature = "wpa3")]
#[test]
fn owe_response_cannot_complete_a_driver_sae_roam() {
    use wpa_core::{DriverSae, PmksaCaching, PweMethod};
    let mode = Mode::Wpa3(PweMethod::Loop);
    let prepare = |ap, name| {
        DriverSae::new(
            STA,
            ap,
            SSID,
            &fixture(mode, name),
            None,
            PmksaCaching::Disabled,
        )
        .unwrap()
    };
    let config = prepare(AP, "ie").on_pmk_available(
        &fixture(mode, "pmk").try_into().unwrap(),
        &fixture(mode, "pmkid").try_into().unwrap(),
    );
    let mut d = Driver::with_config(mode, config);
    d.complete();
    assert_eq!(
        d.core.begin_owe_roam(d.id, roam_target(), 0),
        Err(Error::InvalidRoamTarget)
    );
    assert!(d.core.ready());
    let id = d
        .core
        .begin_driver_sae_roam(d.id, prepare(roam_ap(), "roam_ie"), 0)
        .unwrap();
    assert_eq!(
        d.core
            .confirm_owe_roam(id, roam_ap(), &vector("owe_roam_response"), AUTH_TIMEOUT_MS),
        Err(Error::StaleEvent)
    );
    d.core
        .on_pmk_available(
            id,
            &fixture(mode, "roam_pmk").try_into().unwrap(),
            &fixture(mode, "roam_pmkid").try_into().unwrap(),
            0,
        )
        .unwrap();
    d.core.confirm_roam(id, roam_ap(), 0).unwrap();
    d.id = id;
    d.trace.push_str("_roam");
    d.complete();
}

fn roam_target() -> Owe {
    request(roam_ap(), SSID, "owe_roam")
}

#[test]
fn roam_requires_a_fresh_exchange_for_the_same_profile() {
    let mut d = driver();
    d.complete();
    let old = d.id;
    for invalid in [connect(), request(roam_ap(), b"Enhanced", "owe_roam")] {
        assert_eq!(
            d.core.begin_owe_roam(old, invalid, 0),
            Err(Error::InvalidRoamTarget)
        );
        assert!(d.core.ready());
    }
    let target = roam_target();
    assert_ne!(target.association_ies().as_slice(), vector("owe_request"));
    d.id = d.core.begin_owe_roam(old, target, 0).unwrap();
    assert_eq!(d.core.status(), Status::Roaming);
    assert!(!d.core.ready());
    let response = d.fixture("roam_response");
    assert_eq!(
        d.core
            .confirm_owe_roam(old, roam_ap(), &response, AUTH_TIMEOUT_MS),
        Err(Error::StaleEvent)
    );
    assert_eq!(
        d.core.confirm_roam(d.id, roam_ap(), 0),
        Err(Error::NotReady)
    );
    #[cfg(feature = "wpa3")]
    assert_eq!(
        d.core.on_pmk_available(
            d.id,
            &d.fixture("roam_pmk").try_into().unwrap(),
            &d.fixture("roam_pmkid").try_into().unwrap(),
            AUTH_TIMEOUT_MS
        ),
        Err(Error::StaleEvent)
    );
    let old_m1 = d.fixture("m1");
    d.trace.push_str("_roam");
    for _ in 0..=RX_CAPACITY {
        d.discard(&d.fixture("m1"));
    }
    d.core
        .confirm_owe_roam(d.id, roam_ap(), &response, 0)
        .unwrap();
    assert_eq!(d.core.status(), Status::Authenticating);
    assert_eq!(
        d.core
            .confirm_owe_roam(d.id, roam_ap(), &response, AUTH_TIMEOUT_MS),
        Err(Error::StaleEvent)
    );
    d.discard(&old_m1);
    d.complete();
    d.renew();
}

#[test]
fn cancelled_expired_or_invalid_roam_cannot_use_a_late_key() {
    let response = vector("owe_roam_response");
    for (bssid, ies, now, failure) in [
        (AP, &response[..], 1, Failure::UnexpectedBssid),
        (
            roam_ap(),
            &[][..],
            1,
            Failure::OweHandshake(OweError::InvalidResponse),
        ),
        (
            roam_ap(),
            &response[..],
            AUTH_TIMEOUT_MS,
            Failure::AuthenticationTimeout,
        ),
    ] {
        let mut d = driver();
        d.complete();
        let id = d.core.begin_owe_roam(d.id, roam_target(), 0).unwrap();
        assert_eq!(
            d.core.confirm_owe_roam(id, bssid, ies, now),
            Err(Error::Recovery(failure))
        );
        assert_eq!(d.core.status(), Status::Failed(failure));
        assert!(d.core.pending().is_none());
        assert!(!d.core.ready());
        assert_eq!(
            d.core.confirm_owe_roam(id, roam_ap(), &response, now),
            Err(Error::StaleEvent)
        );
    }
    let mut d = driver();
    d.complete();
    let id = d.core.begin_owe_roam(d.id, roam_target(), 0).unwrap();
    d.core.cancel(id).unwrap();
    assert_eq!(
        d.core.confirm_owe_roam(id, roam_ap(), &response, 1),
        Err(Error::StaleEvent)
    );
    assert_eq!(d.core.status(), Status::Idle);
}

#[test]
fn transition_mode_hint_is_a_single_bounded_vendor_element() {
    let mut ie = vec![221, 0, 0x50, 0x6f, 0x9a, 0x1c];
    ie.extend_from_slice(&AP);
    ie.push(u8::try_from(SSID.len()).unwrap());
    ie.extend_from_slice(SSID);
    ie[1] = u8::try_from(ie.len() - 2).unwrap();
    let hint = OweTransition::parse(&ie).unwrap();
    assert_eq!(hint.bssid, AP);
    assert_eq!(hint.ssid, SSID);
    assert_eq!(hint.band_and_channel, None);
    ie.extend_from_slice(&[81, 6]);
    ie[1] += 2;
    assert_eq!(
        OweTransition::parse(&ie).unwrap().band_and_channel,
        Some([81, 6])
    );
    for end in 0..ie.len() {
        assert_eq!(
            OweTransition::parse(&ie[..end]),
            Err(ConfigError::MalformedIe)
        );
    }
    for index in [0, 1, 2, 3, 4, 5, 6, 12] {
        ie[index] ^= 1;
        assert_eq!(OweTransition::parse(&ie), Err(ConfigError::MalformedIe));
        ie[index] ^= 1;
    }
    ie.push(0);
    ie[1] += 1;
    assert!(OweTransition::parse(&ie).is_err());
    ie.truncate(13);
    ie[12] = 33;
    ie.extend_from_slice(&[0; 33]);
    ie[1] = u8::try_from(ie.len() - 2).unwrap();
    assert!(OweTransition::parse(&ie).is_err());
    ie[12] = 32;
    ie[1] -= 1;
    ie.pop();
    assert_eq!(OweTransition::parse(&ie).unwrap().ssid, [0; 32]);
}
