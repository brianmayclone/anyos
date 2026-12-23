// Copyright 2018, 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::*;

// Adapted from wlan-rsn rsna/esssa.rs and fourway/mod.rs.
#[test]
fn first_message_does_not_change_replay_counter() {
    let mut d = Driver::new(CCMP);
    let mut m1 = fixture(CCMP, "m1");
    for counter in [0, 1, u64::MAX, 0] {
        m1[9..17].copy_from_slice(&counter.to_be_bytes());
        assert_eq!(d.receive(&m1), Ok(Disposition::Accepted));
        assert_eq!(d.tx()[9..17], m1[9..17]);
        assert_eq!(d.tx()[17..49], fixture(CCMP, "m2")[17..49]);
        d.confirm();
    }
    // The first authenticated M3 is allowed to be lower than M1.
    d.start_exchange();
    let mut m3 = fixture(CCMP, "m3");
    resign(CCMP, &mut m3, 0);
    assert_eq!(d.receive(&m3), Ok(Disposition::Accepted));
    assert_eq!(d.tx()[16], 0);
    for _ in 0..3 {
        d.confirm();
    }
    assert!(d.core.ready());
    d.discard(&m3);
}

// Fuchsia f4a27ce7735 backport, exercised with our synthetic peer.
#[test]
fn changed_anonce_after_invalid_msg3_regenerates_snonce() {
    let mut d = Driver::new(CCMP);
    d.start_exchange();
    let mut forged = fixture(CCMP, "m3");
    forged[81] ^= 1;
    d.discard(&forged);
    let mut m1 = fixture(CCMP, "m1");
    m1[17] ^= 1;
    assert_eq!(d.receive(&m1), Ok(Disposition::Accepted));
    assert_ne!(d.tx()[17..49], fixture(CCMP, "m2")[17..49]);
    d.confirm();
    d.discard(&fixture(CCMP, "m3"));
    assert!(!d.core.ready());
}

#[test]
fn invalid_mic_msg3_does_not_abort_or_advance() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.start_exchange();
        let m3 = fixture(mode, "m3");
        for i in [0, 1, 2, 4, 5, 6, 7, 9, 17, 65, 81, 97, 99] {
            let mut bad = m3.clone();
            bad[i] ^= 0x80;
            d.discard(&bad);
        }
        let mut bad_nonce = m3.clone();
        bad_nonce[17] ^= 1;
        resign(mode, &mut bad_nonce, 42);
        d.discard(&bad_nonce);
        let mut padded = m3;
        padded.extend([0; 5]);
        assert_eq!(d.receive(&padded), Ok(Disposition::Accepted));
        d.expect_tx("m4");
    }
}

// Adapted from the f33 fourway/mod.rs nonzero-IV compatibility cases.
#[test]
fn message_iv_rules_depend_on_message_and_protocol_version() {
    for version in 1..=3 {
        let mut d = Driver::new(CCMP);
        let mut m1 = fixture(CCMP, "m1");
        m1[0] = version;
        m1[49..65].fill(0xff);
        d.discard(&m1);
        m1[49..65].fill(0);
        assert_eq!(d.receive(&m1), Ok(Disposition::Accepted));
        assert_eq!(d.tx()[0], version);
        d.confirm();

        let mut m3 = fixture(CCMP, "m3");
        m3[0] = version;
        m3[49..65].fill(0xff);
        resign(CCMP, &mut m3, 2);
        if version == 3 {
            d.discard(&m3);
            m3[49..65].fill(0);
            resign(CCMP, &mut m3, 2);
        }
        assert_eq!(d.receive(&m3), Ok(Disposition::Accepted));
        assert_eq!(d.tx()[0], version);
    }
}

#[test]
fn repeated_m3_must_match_original_and_never_reinstalls() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.complete();
        d.renew();
        if mode == CCMP {
            let mut changed = fixture(mode, "different_gtk");
            resign(mode, &mut changed, 12);
            d.discard(&changed);
        }
        let mut m3 = fixture(mode, "m3");
        m3[65] ^= 1;
        resign(mode, &mut m3, 10);
        assert_eq!(d.receive(&m3), Ok(Disposition::Accepted));
        assert_eq!(d.tx()[16], 10);
        d.confirm();
        assert!(d.core.ready());
        d.discard(&m3);
    }
}

#[test]
fn gtk_identity_spans_handshakes_and_excludes_rsc() {
    let mut d = Driver::new(CCMP);
    d.complete();
    d.accept("same_initial");
    d.expect_tx("rekey_reply");
    d.accept("retry");
    d.confirm();
    d.confirm();
    d.accept("third");
    d.confirm();
    d.confirm();
    d.accept("retired");
    assert_eq!(d.tx()[16], 7);
    d.confirm();
    assert!(d.core.ready());
}

#[test]
fn group_index_is_part_of_identity_and_zero_is_valid() {
    for (name, slot, key) in [
        ("alias", 2, "gtk"),
        ("same_slot", 1, "newgtk"),
        ("index_zero", 0, "newgtk"),
    ] {
        let mut d = Driver::new(CCMP);
        d.complete();
        d.accept(name);
        d.expect_key(
            KeyType::Group,
            slot,
            &fixture(CCMP, key),
            vector("rotated_rsc").try_into().unwrap(),
        );
        d.expect_tx("rekey_reply");
    }
}

#[test]
fn history_exhaustion_never_evicts_keys() {
    let mut d = Driver::new(CCMP);
    d.complete();
    for i in 0..GTK_HISTORY_CAPACITY - 1 {
        let i = u8::try_from(i).unwrap();
        d.accept(&format!("rotation{i}"));
        d.expect_key(
            KeyType::Group,
            i % 4,
            &[i + 1; 16],
            vector("rotated_rsc").try_into().unwrap(),
        );
        d.confirm();
    }
    let mut old = fixture(CCMP, "retired");
    resign(CCMP, &mut old, 100);
    assert_eq!(d.receive(&old), Ok(Disposition::Accepted));
    assert_eq!(d.tx()[16], 100);
    d.confirm();
    let mut last = fixture(CCMP, "rotation15");
    resign(CCMP, &mut last, 101);
    assert_eq!(d.receive(&last), Err(Error::Recovery(Failure::HistoryFull)));
    assert!(!d.core.ready());
    assert!(d.core.pending().is_none());
}

#[test]
fn authenticated_counter_exhaustion_never_wraps() {
    let mut d = Driver::new(CCMP);
    d.complete();
    let mut group = fixture(CCMP, "rekey");
    resign(CCMP, &mut group, u64::MAX);
    assert_eq!(d.receive(&group), Ok(Disposition::Accepted));
    d.confirm();
    assert_eq!(d.tx()[9..17], [255; 8]);
    d.confirm();
    for replay in [u64::MAX, 0, 1] {
        resign(CCMP, &mut group, replay);
        d.discard(&group);
    }
}

#[test]
fn authenticated_ie_and_rsnxe_must_match() {
    let mut d = Driver::new(CCMP);
    d.start_exchange();
    assert_eq!(
        d.receive(&fixture(CCMP, "rsn_mismatch")),
        Err(Error::Recovery(Failure::ProtectionMismatch))
    );
    assert!(d.core.pending().is_none());
    let ie = fixture(CCMP, "mixed_ap_rsn");
    let xe = fixture(CCMP, "rsnxe");
    for name in ["missing_rsnxe", "bad_rsnxe", "mixed_m3"] {
        let input = Association::new(CCMP, STA, AP, raw_pmk(), &ie, Some(&xe)).unwrap();
        let mut d = Driver::with_config(CCMP, input);
        d.start_exchange();
        d.discard(&fixture(CCMP, "duplicate_xe"));
        if name == "mixed_m3" {
            d.accept(name);
            d.expect_tx("m4");
            d.confirm();
            d.confirm();
            assert!(d.core.ready());
        } else {
            assert_eq!(
                d.receive(&fixture(CCMP, name)),
                Err(Error::Recovery(Failure::ProtectionMismatch))
            );
            assert!(d.core.pending().is_none());
            assert!(!d.core.ready());
        }
    }
}

#[test]
fn rejected_group_key_data_preserves_the_link_and_replay_counter() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.complete();
        let mut group = fixture(mode, "rekey");
        if mode.cipher() == Cipher::Ccmp128 {
            // A valid outer MIC must not hide a failed AES-KW integrity check.
            let mut corrupt = group.clone();
            corrupt[99] ^= 1;
            resign(mode, &mut corrupt, 99);
            d.discard(&corrupt);
            assert!(d.core.ready());
        }

        // Keep both lengths and the MIC consistent so the truncated data
        // reaches the key unwrap and GTK parsers in each negotiated mode.
        group.pop();
        let len = u16::try_from(group.len()).unwrap();
        group[2..4].copy_from_slice(&(len - 4).to_be_bytes());
        group[97..99].copy_from_slice(&(len - 99).to_be_bytes());
        resign(mode, &mut group, 100);
        d.discard(&group);
        assert!(d.core.ready());
        d.renew();
    }
}

#[test]
fn malformed_authenticated_data_is_discarded() {
    let mut d = Driver::new(CCMP);
    d.start_exchange();
    for name in [
        "duplicate_gtk",
        "missing_gtk",
        "bad_padding",
        "duplicate_ie",
    ] {
        d.discard(&fixture(CCMP, name));
    }
    let mut corrupt = fixture(CCMP, "m3");
    corrupt[99] ^= 1;
    resign(CCMP, &mut corrupt, 99);
    d.discard(&corrupt);
    d.accept("unknown_ie");
    d.expect_tx("m4");
    d.confirm();
    d.confirm();
    assert!(d.core.ready());
}
