use super::*;

#[test]
fn negotiated_mode_is_explicit() {
    for mode in MODES {
        let ie = fixture(mode, "ie");
        assert_eq!(mode.validate_ap(mode.station_ie(), None), Ok(()));
        for other in MODES {
            assert_eq!(other.validate_ap(&ie, None).is_ok(), mode == other);
        }
        for end in 0..ie.len() {
            assert!(mode.validate_ap(&ie[..end], None).is_err());
        }
        let mut trailing = ie.clone();
        trailing.push(0);
        assert!(mode.validate_ap(&trailing, None).is_err());
        trailing[1] += 1;
        assert!(mode.validate_ap(&trailing, None).is_err());
        let offset = if matches!(mode, Mode::Wpa1(_)) { 4 } else { 0 };
        for pos in [2, 4, 7, 8, 9, 10, 13, 14, 15, 16, 19] {
            let mut bad = ie.clone();
            bad[offset + pos] ^= 0x80;
            assert!(mode.validate_ap(&bad, None).is_err());
        }
        let mut extras = ie.clone();
        extras.splice(
            10 + offset..10 + offset,
            ie[10 + offset..14 + offset].iter().copied(),
        );
        extras[8 + offset] = 2;
        extras[13 + offset] = 0xff;
        extras[1] += 4;
        assert_eq!(mode.validate_ap(&extras, None), Ok(()));
    }
    for addr in [AP, [0; 6], [1; 6]] {
        assert!(matches!(
            Association::new(CCMP, addr, AP, raw_pmk(), CCMP.station_ie(), None),
            Err(ConfigError::InvalidAddress)
        ));
    }
}

#[test]
fn rejects_mandatory_pmf_and_invalid_extensions() {
    let ie = CCMP.station_ie();
    for caps in [0x40, 0xc0, 2] {
        let mut bad = ie.to_vec();
        bad[20] = caps;
        assert_eq!(
            CCMP.validate_ap(&bad, None),
            Err(ConfigError::UnsupportedMode)
        );
    }
    for bad in [
        &[][..],
        &[244, 0],
        &[244, 1, 1],
        &[0, 1, 0],
        &[244, 2, 0],
        &[244; 19],
    ] {
        assert_eq!(
            CCMP.validate_ap(ie, Some(bad)),
            Err(ConfigError::InvalidRsnxe)
        );
    }
    let mode = Mode::Wpa1(Cipher::Tkip);
    assert_eq!(
        mode.validate_ap(mode.station_ie(), Some(&[244, 1, 0])),
        Err(ConfigError::InvalidRsnxe)
    );
}

#[test]
fn rsnxe_field_length_counts_only_the_following_octets() {
    let ie = CCMP.station_ie();
    let mut xe = [0; 19];
    xe[0] = 244;
    for len in 1u8..=16 {
        let element = &mut xe[..2 + usize::from(len)];
        element[1] = len;
        element[2] = 0x20 | (len - 1); // H2E and the four-bit field length.
        assert_eq!(CCMP.validate_ap(ie, Some(element)), Ok(()));
        element[2] ^= 1;
        assert_eq!(
            CCMP.validate_ap(ie, Some(element)),
            Err(ConfigError::InvalidRsnxe)
        );
    }
    xe[1] = 17;
    assert_eq!(
        CCMP.validate_ap(ie, Some(&xe)),
        Err(ConfigError::InvalidRsnxe)
    );
}

#[test]
fn largest_ap_suite_lists_fit_an_association() {
    for mode in common::psk_modes() {
        let legacy = matches!(mode, Mode::Wpa1(_));
        let base = mode.station_ie();
        let offset = if legacy { 4 } else { 0 };
        let mut ie = base[..8 + offset].to_vec();
        for start in [10 + offset, 16 + offset] {
            ie.extend_from_slice(&16u16.to_le_bytes());
            for n in 0..15 {
                ie.extend_from_slice(&[0xff, 0xff, 0xff, n]);
            }
            ie.extend_from_slice(&base[start..start + 4]);
        }
        let mut xe = [0xff; 18];
        xe[..3].copy_from_slice(&[244, 16, 15]);
        let rsnxe = if legacy {
            ie.extend_from_slice(&[0x0c, 0]);
            None
        } else {
            ie.extend_from_slice(&[0x80, 0, 0, 0, 0, 15, 172, 6]);
            Some(&xe[..])
        };
        ie[1] = u8::try_from(ie.len() - 2).unwrap();
        assert_eq!(mode.validate_ap(&ie, rsnxe), Ok(()));
        let association = Association::new(mode, STA, AP, raw_pmk(), &ie, rsnxe).unwrap();
        assert_eq!(association.station_ies(), base);
    }
}

#[test]
fn optional_group_management_cipher_requires_pmf_capability() {
    let mut ie = CCMP.station_ie().to_vec();
    ie[20] = 0x80; // Management frame protection capable but not required.
    ie.extend_from_slice(&[0, 0, 0, 0x0f, 0xac, 6]); // No PMKIDs, BIP-CMAC-128.
    ie[1] += 6;
    assert_eq!(CCMP.validate_ap(&ie, None), Ok(()));

    ie[20] = 0;
    assert_eq!(CCMP.validate_ap(&ie, None), Err(ConfigError::MalformedIe));
    ie[20] = 0x80;
    ie.pop();
    ie[1] -= 1;
    assert_eq!(CCMP.validate_ap(&ie, None), Err(ConfigError::MalformedIe));
}

#[test]
fn message_1_flags_nonce_iv_and_rsc() {
    let mut d = Driver::new(CCMP);
    let m1 = fixture(CCMP, "m1");
    for i in [4, 5, 6, 7, 8, 49, 65, 73] {
        for bit in 0..8 {
            let mut bad = m1.clone();
            bad[i] ^= 1 << bit;
            d.discard(&bad);
        }
    }
    let mut zero = m1.clone();
    zero[17..49].fill(0);
    d.discard(&zero);
    let mut dirty = m1;
    dirty[81..97].fill(0xde);
    assert_eq!(d.receive(&dirty), Ok(Disposition::Accepted));
    d.expect_tx("m2");
}

#[test]
fn truncation_and_unrelated_packets_preserve_service() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.complete();
        let input = fixture(mode, "rekey");
        for end in 0..input.len() {
            d.discard(&input[..end]);
        }
        let mut bad = input.clone();
        bad[1] = 1;
        d.discard(&bad);
        d.discard(&[0; MAX_EAPOL_LEN + 1]);
        let mut corrupt = input.clone();
        corrupt[81] ^= 0x2a;
        d.discard(&corrupt);
        assert!(d.core.ready());
        d.renew();
    }
}

#[test]
fn validates_authenticated_flags_and_lengths_before_install() {
    for mode in MODES {
        let mut d = Driver::new(mode);
        d.start_exchange();
        for pos in [4, 5, 6, 7, 8, 73, 98] {
            let mut m3 = fixture(mode, "m3");
            m3[pos] ^= 0x80;
            resign(mode, &mut m3, 100);
            d.discard(&m3);
        }
        let mut m3 = fixture(mode, "m3");
        m3.push(0);
        m3[3] += 1;
        resign(mode, &mut m3, 100);
        d.discard(&m3);
        d.accept("m3");
    }
}

// Fixed-seed mutation harness for parsers and the production handshake entry.
// Every authenticated mutation changes an authenticated byte without a new
// MIC. Even a valid-looking payload must never produce an installation.
#[test]
fn seeded_mutations() {
    let count: usize = std::env::var("WPA_CORE_MUTATIONS").map_or(2048, |v| v.parse().unwrap());
    let mut x = 0xc741_1b3f_u32;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as usize
    };
    let mut total = 0;
    let start = std::time::Instant::now();
    for mode in common::psk_modes() {
        let mut waiting = Driver::new(mode);
        waiting.start_exchange();
        let mut established = Driver::new(mode);
        established.complete();
        let m1 = fixture(mode, "m1");
        let m3 = fixture(mode, "m3");
        let group = fixture(mode, "rekey");
        let ie = fixture(mode, "ie");
        for _ in 0..count {
            match next() % 4 {
                0 => {
                    let mut data = ie.clone();
                    data.resize(next() % 280, 0);
                    if !data.is_empty() {
                        let pos = next() % data.len();
                        data[pos] ^= 1 << (next() % 8);
                    }
                    let split = next() % (data.len() + 1);
                    let _ = mode.validate_ap(&data, None);
                    let _ = mode.validate_ap(&data[..split], Some(&data[split..]));
                }
                1 => {
                    let mut data = m1.clone();
                    let pos = next() % data.len();
                    data[pos] ^= 1 << (next() % 8);
                    if next() % 2 == 0 {
                        data.resize(next() % 540, 0xff);
                    }
                    let mut d = Driver::new(mode);
                    match d.receive(&data) {
                        Ok(Disposition::Accepted) => {
                            assert_eq!(d.tx()[1], 3);
                            d.confirm();
                        }
                        Ok(Disposition::Discarded) => assert!(d.core.pending().is_none()),
                        result => panic!("unexpected M1 result {result:?}"),
                    }
                    assert!(!d.core.ready());
                }
                choice => {
                    let (driver, mut data) = if choice == 2 {
                        (&mut waiting, m3.clone())
                    } else {
                        (&mut established, group.clone())
                    };
                    let pos = next() % data.len();
                    data[pos] ^= 1 << (next() % 8);
                    if next() % 3 == 0 {
                        data.resize(next() % 540, 0);
                    }
                    driver.discard(&data);
                    assert_eq!(driver.core.ready(), choice == 3);
                }
            }
            total += 1;
        }
        waiting.accept("m3");
        established.renew();
    }
    println!("{total} mutations in {:?}", start.elapsed());
}
