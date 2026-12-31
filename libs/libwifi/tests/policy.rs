// SPDX-License-Identifier: MIT
//! Pure configuration and beacon tests. All inputs are synthetic.

use libwifi::{Beacon, WifiSecurity as Security};

#[test]
fn wire_values_unknown_to_this_version_stay_protected() {
    use Security::*;
    for value in [
        Open,
        Wpa2Personal,
        WpaPersonal,
        Wpa3Personal,
        Transition,
        WpaEnterprise,
        Wpa2Enterprise,
        Wpa3Enterprise,
        Owe,
        Protected,
    ] {
        assert_eq!(Security::from_wire(value as u8), value);
        assert!(!value.label().is_empty());
    }
    assert_eq!(Security::from_wire(0), Open);
    assert_eq!(Security::from_wire(1), Wpa2Personal);
    for value in 9..=255 {
        assert_eq!(Security::from_wire(value), Protected);
    }
}

const PRIVACY: u16 = 0x10;
const MFPC: u16 = 1 << 7;
const MFPR: u16 = 1 << 6;
const PMF: u16 = MFPC | MFPR;
const CCMP: u8 = 4;
const TKIP: u8 = 2;

fn element(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut ie = vec![tag, u8::try_from(body.len()).unwrap()];
    ie.extend_from_slice(body);
    ie
}

fn suites(legacy: bool, group: u8, pairwise: &[u8], akms: &[u8], caps: u16) -> Vec<u8> {
    let oui = if legacy {
        [0, 0x50, 0xf2]
    } else {
        [0, 0x0f, 0xac]
    };
    let mut body = Vec::new();
    if legacy {
        body.extend(oui);
        body.push(1);
    }
    body.extend(1u16.to_le_bytes());
    body.extend(oui);
    body.push(group);
    for list in [pairwise, akms] {
        body.extend((list.len() as u16).to_le_bytes());
        for &suite in list {
            body.extend(oui);
            body.push(suite);
        }
    }
    body.extend(caps.to_le_bytes());
    element(if legacy { 221 } else { 48 }, &body)
}

fn rsn(akm: &[u8], caps: u16) -> Vec<u8> {
    suites(false, CCMP, &[CCMP], akm, caps)
}

fn advertised(ie: &[u8]) -> Security {
    Beacon::parse(PRIVACY, ie)
        .expect("well-formed element boundaries")
        .security()
}

#[test]
fn ssid_and_channel_elements_are_length_delimited_and_unique() {
    let mut ies = element(0, &[0xFF; 32]);
    ies.extend(element(3, &[11]));
    ies.extend(element(199, &[7; 255]));
    let b = Beacon::parse(0, &ies).unwrap();
    assert_eq!(b.ssid.unwrap(), &[0xFF; 32]);
    assert_eq!(b.channel, Some(11));
    assert_eq!(b.security(), Security::Open);
    assert_eq!(Beacon::parse(0, &[0, 0]).unwrap().ssid, Some(&[][..]));
    assert_eq!(Beacon::parse(0, &[]).unwrap().ssid, None);
    assert_eq!(advertised(&ies), Security::Protected);
    for bad in [
        element(0, &[0; 33]),
        vec![1],
        vec![0, 2, b'x'],
        vec![3, 0],
        vec![3, 2, 1, 6],
        vec![0, 0, 0, 0],
        vec![3, 1, 6, 3, 1, 6],
        vec![244, 0],
    ] {
        assert!(Beacon::parse(0, &bad).is_none());
    }
}

#[test]
fn policy_distinguishes_personal_enterprise_transition_and_enhanced_open() {
    use Security::*;
    for (akms, caps, expected) in [
        (&[2][..], 0, Wpa2Personal),
        (&[2], PMF, Wpa2Personal),
        (&[6], PMF, Wpa2Personal),
        (&[8], PMF, Wpa3Personal),
        (&[2, 8], MFPC, Transition),
        (&[8, 2], MFPC, Transition),
        // Not a way in with WPA3, but one with WPA2
        (&[2, 8], 0, Wpa2Personal),
        (&[2, 8], 1 << 6, Protected),
        (&[6, 8], 0, Protected),
        (&[8], 0, Protected),
        (&[1], 0, Wpa2Enterprise),
        (&[5], MFPC, Wpa2Enterprise),
        (&[5], PMF, Wpa3Enterprise),
        (&[18], PMF, Owe),
    ] {
        assert_eq!(advertised(&rsn(akms, caps)), expected, "{akms:?} {caps}");
    }
    assert_eq!(
        advertised(&suites(true, TKIP, &[TKIP], &[1], 0)),
        WpaEnterprise
    );
    assert_eq!(
        advertised(&suites(true, TKIP, &[CCMP], &[2], 0)),
        WpaPersonal
    );
    assert_eq!(
        advertised(&suites(false, 9, &[9], &[12], PMF)),
        Wpa3Enterprise
    );
}

#[test]
fn invalid_pmf_cipher_and_mixed_profiles_remain_protected() {
    for bad in [
        rsn(&[2], MFPR),
        rsn(&[8], 0),
        rsn(&[8], MFPC),
        rsn(&[18], MFPC),
        rsn(&[18, 8], PMF),
        rsn(&[1, 2], PMF),
        rsn(&[1, 8], PMF),
        rsn(&[5, 18], PMF),
        rsn(&[255], PMF),
        suites(false, TKIP, &[CCMP], &[8], PMF),
        suites(false, CCMP, &[TKIP], &[8], PMF),
        suites(false, CCMP, &[], &[2], 0),
        suites(false, CCMP, &[CCMP], &[], 0),
        suites(true, TKIP, &[TKIP], &[1, 2], 0),
    ] {
        assert_eq!(advertised(&bad), Security::Protected, "{bad:?}");
    }
}

#[test]
fn malformed_or_duplicate_security_elements_do_not_replace_the_chosen_profile() {
    use Security::*;
    let wpa = suites(true, TKIP, &[TKIP], &[2], 0);
    let secure = rsn(&[8], PMF);
    let ext = element(244, &[0x20]);
    let ies = [wpa.clone(), secure.clone(), ext.clone()].concat();
    let b = Beacon::parse(PRIVACY, &ies).unwrap();
    assert_eq!(b.wpa, Some(wpa.as_slice()));
    assert_eq!(b.rsn, Some(secure.as_slice()));
    assert_eq!(b.rsnxe, Some(ext.as_slice()));
    assert_eq!(b.security(), Wpa3Personal);
    for duplicate in [&wpa, &secure, &ext] {
        assert!(Beacon::parse(PRIVACY, &[ies.as_slice(), duplicate].concat()).is_none());
    }
    for length in 1..secure.len() {
        assert!(Beacon::parse(PRIVACY, &secure[..length]).is_none());
    }
    assert_eq!(Beacon::parse(0, &ext).unwrap().security(), Protected);
    assert_eq!(advertised(&[wpa.clone(), ext].concat()), Protected);
    assert_eq!(advertised(&[wpa, element(48, &[])].concat()), Protected);
    let mut corrupt = rsn(&[2], 0);
    for i in [2, 4, 8, 10, 14, 16] {
        let saved = corrupt[i];
        corrupt[i] = 0xFF;
        assert_eq!(advertised(&corrupt), Protected, "offset {i}");
        corrupt[i] = saved;
    }
}

#[test]
fn optional_rsn_fields_are_consumed_at_their_exact_boundaries() {
    let base = rsn(&[2], PMF);
    let mut body = base[2..].to_vec();
    body.extend(1u16.to_le_bytes());
    body.extend([0; 16]);
    body.extend([0, 0x0F, 0xAC, 6]);
    // The PMKID count and one full identifier take 18 bytes. The
    // group management cipher suite, when present, adds another four.
    for extra in 0..=22 {
        let short = element(48, &body[..base.len() - 2 + extra]);
        let expected = match extra {
            0 | 18 | 22 => Security::Wpa2Personal,
            _ => Security::Protected,
        };
        assert_eq!(advertised(&short), expected, "{extra}");
    }
    body.push(0);
    assert_eq!(advertised(&element(48, &body)), Security::Protected);
}

#[test]
fn input_rules_are_specific_to_the_requested_profile() {
    use Security::*;
    for mode in [Open, Owe] {
        assert!(mode.accepts(&[]));
        assert!(!mode.accepts(b"test-only"));
        assert!(!mode.personal());
    }
    for mode in [WpaPersonal, Wpa2Personal] {
        assert!(mode.personal());
        for input in [&[b' '; 8][..], &[b'~'; 63], &[b'A'; 64], "Grüße 123".as_bytes()] {
            assert!(mode.accepts(input));
        }
        for input in [
            &[b'A'; 7][..],
            &[b'z'; 64],
            &[b'A'; 65],
            &[0x1F; 8],
            &[127; 8],
            &[0xFF; 8],
            "Grüße".as_bytes(),
        ] {
            assert!(!mode.accepts(input));
        }
    }
    for mode in [Wpa3Personal, Transition] {
        assert!(mode.personal());
        assert!(mode.accepts(b"x"));
        assert!(mode.accepts("München".as_bytes()));
        assert!(mode.accepts(&[b'x'; 63]));
        for bad in [&[][..], b"a\0b", &[0xFF], &[b'x'; 64]] {
            assert!(!mode.accepts(bad));
        }
        // A raw key fits only where a WPA2 station may join.
        assert_eq!(mode.accepts(&[b'a'; 64]), mode == Transition);
    }
    for mode in [Protected, WpaEnterprise, Wpa2Enterprise, Wpa3Enterprise] {
        assert!(!mode.personal());
        assert!(!mode.accepts(&[]));
        assert!(!mode.accepts(b"test-only"));
        assert!(!mode.accepts(&[b'A'; 64]));
    }
}

#[cfg(feature = "station")]
mod station {
    use super::*;
    use libwifi::{
        station::{Capabilities, Error, Target},
        wpa_core::{Cipher, Mode},
    };

    const WPA2: Mode = Mode::Wpa2(Cipher::Ccmp128);
    const WPA1: Mode = Mode::Wpa1(Cipher::Tkip);

    fn target<'a>(beacon: &'a Beacon<'a>) -> Target<'a> {
        Target {
            ssid: b"lab",
            station: [2, 0, 0, 0, 0, 1],
            peer: [2, 0, 0, 0, 0, 2],
            radio: Capabilities {
                ccmp: true,
                pmf: true,
                tkip: true,
                group_tkip: true,
                sae_loop_only: false,
                ofdm_only: false,
            },
            beacon,
        }
    }

    fn reject(target: Target<'_>, mode: Mode) {
        let result = target.psk(mode, b"test-only", || {
            panic!("invalid configuration reached key preparation")
        });
        assert!(matches!(result, Err(Error::Unsupported)));
    }

    #[test]
    fn inconsistent_identifiers_and_capability_mismatches_are_rejected_early() {
        let ies = [element(0, b"lab"), rsn(&[2], 0)].concat();
        let beacon = Beacon::parse(PRIVACY, &ies).unwrap();
        let chosen = target(&beacon);
        for ssid in [&[][..], b"other", &[b'x'; 33]] {
            reject(Target { ssid, ..chosen }, WPA2);
        }
        for peer in [[0; 6], [3; 6], chosen.station] {
            reject(Target { peer, ..chosen }, WPA2);
        }
        for station in [[0; 6], [3; 6], chosen.peer] {
            reject(Target { station, ..chosen }, WPA2);
        }
        let no_ccmp = Capabilities {
            ccmp: false,
            ..chosen.radio
        };
        reject(
            Target {
                radio: no_ccmp,
                ..chosen
            },
            WPA2,
        );
        reject(chosen, WPA1);
        assert!(matches!(
            chosen.psk(WPA2, &[b'X'; 64], || true),
            Err(Error::Credential)
        ));
        assert!(matches!(
            chosen.psk(WPA2, b"short", || true),
            Err(Error::Credential)
        ));
    }

    #[test]
    fn no_implicit_fallback_to_legacy_or_personal_modes() {
        for ies in [
            rsn(&[8], PMF),
            rsn(&[1], 0),
            rsn(&[5], PMF),
            rsn(&[18], PMF),
        ] {
            let b = Beacon::parse(PRIVACY, &ies).unwrap();
            reject(target(&b), WPA2);
            reject(target(&b), WPA1);
        }
        let legacy = suites(true, TKIP, &[TKIP], &[2], 0);
        let b = Beacon::parse(PRIVACY, &legacy).unwrap();
        let mut t = target(&b);
        reject(t, WPA2);
        t.radio.tkip = false;
        reject(t, WPA1);
        let required = rsn(&[2], PMF);
        let b = Beacon::parse(PRIVACY, &required).unwrap();
        let mut t = target(&b);
        reject(t, WPA2);
        t.radio.pmf = false;
        reject(t, Mode::Wpa2Pmf);
    }

    #[test]
    fn a_station_without_sae_joins_a_network_in_transition_with_wpa2() {
        let plain = |radio| Capabilities { pmf: false, ..radio };
        let joins = |ies: &[u8], adjust: fn(Capabilities) -> Capabilities| {
            let b = Beacon::parse(PRIVACY, ies).unwrap();
            let t = target(&b);
            let t = Target { radio: adjust(t.radio), ..t };
            t.personal(b"test-only", || true).map(|p| p.ies().to_vec())
        };
        let expected = |akm, caps| Ok(rsn(&[akm], caps));
        for akms in [&[2, 8][..], &[8, 2], &[2, 4, 8, 9], &[2, 6, 8]] {
            assert_eq!(joins(&rsn(akms, MFPC), plain), expected(2, 0), "{akms:?}");
        }
        // The caller decides whether to use SAE there.
        assert_eq!(joins(&rsn(&[2, 8], MFPC), |r| r), expected(2, 0));
        // Management protection is demanded, or there is only WPA3.
        assert_eq!(joins(&rsn(&[2, 8], PMF), plain), Err(Error::Unsupported));
        assert_eq!(joins(&rsn(&[8], PMF), plain), Err(Error::Unsupported));
        // Beside plain WPA2: fast transition and the newer key derivation
        for akms in [&[2, 4][..], &[4, 2], &[2, 6]] {
            assert_eq!(joins(&rsn(akms, 0), plain), expected(2, 0), "{akms:?}");
        }
        assert_eq!(joins(&rsn(&[2], PMF), |r| r), expected(2, PMF));
        assert_eq!(joins(&rsn(&[6], PMF), |r| r), expected(6, PMF));
    }

    #[test]
    fn a_capable_adapter_uses_sae_in_transition() {
        let uses = |akms: &[u8], caps, radio: fn(&mut Capabilities), key: &[u8]| {
            let ies = [element(0, b"lab"), rsn(akms, caps)].concat();
            let beacon = Beacon::parse(PRIVACY, &ies).unwrap();
            let mut chosen = target(&beacon);
            radio(&mut chosen.radio);
            chosen.uses_sae(key)
        };
        assert!(uses(&[2, 8], MFPC, |_| (), b"test-only"));
        assert!(!uses(&[2, 8], MFPC, |r| r.pmf = false, b"test-only"));
        assert!(!uses(&[2, 8], MFPC, |r| r.ccmp = false, b"test-only"));
        assert!(!uses(&[2, 8], MFPC, |_| (), &[b'a'; 64]));
        assert!(!uses(&[2], MFPC, |_| (), b"test-only"));
        // Nothing leads from a network with WPA3 only to WPA2.
        assert!(uses(&[8], MFPC | MFPR, |r| r.pmf = false, b"test-only"));
    }

    #[test]
    fn group_frames_may_use_tkip_beside_ccmp() {
        for pairwise in [&[CCMP][..], &[TKIP, CCMP]] {
            let ies = suites(false, TKIP, pairwise, &[2], 0);
            let b = Beacon::parse(PRIVACY, &ies).unwrap();
            assert_eq!(b.security(), Security::Wpa2Personal);
            let t = target(&b);
            let p = t.personal(b"test-only", || true).unwrap();
            assert_eq!(p.group_cipher(), Cipher::Tkip);
            assert_eq!(p.ies(), suites(false, TKIP, &[CCMP], &[2], 0));
            let radio = Capabilities { group_tkip: false, ..t.radio };
            let refused = Target { radio, ..t }.personal(b"test-only", || true);
            assert!(matches!(refused, Err(Error::Unsupported)));
        }
        let ies = suites(false, TKIP, &[TKIP], &[2], 0);
        let b = Beacon::parse(PRIVACY, &ies).unwrap();
        assert!(target(&b).personal(b"test-only", || true).is_err());
    }

    #[test]
    fn sae_requires_management_protection_and_ccmp() {
        let mut never = |_: &mut [u8; 32]| -> Result<(), libwifi::wpa_core::EntropyError> {
            panic!("unsupported profile reached SAE")
        };
        for ies in [rsn(&[8], PMF), rsn(&[2, 8], MFPC)] {
            let b = Beacon::parse(PRIVACY, &ies).unwrap();
            let t = target(&b);
            for radio in [
                Capabilities {
                    ccmp: false,
                    ..t.radio
                },
                Capabilities {
                    pmf: false,
                    ..t.radio
                },
            ] {
                let t = Target { radio, ..t };
                assert!(matches!(
                    t.sae(b"test-only", &mut never),
                    Err(Error::Unsupported)
                ));
            }
        }
    }
}

#[test]
fn station_selection_preserves_the_advertised_mode() {
    use libwifi::{select_station, AmbiguousProfile};
    use Security::*;
    assert_eq!(select_station([].into_iter()), Ok(None));
    for mode in [Open, Wpa2Personal, Wpa3Personal, Transition] {
        assert!(mode.station_profile());
        let cells = [(mode, -72), (mode, -35), (mode, -58)];
        assert_eq!(select_station(cells.into_iter()), Ok(Some(1)));
    }
    for mode in [WpaPersonal, WpaEnterprise, Wpa2Enterprise, Wpa3Enterprise, Owe, Protected] {
        assert!(!mode.station_profile());
    }
    for other in [Open, Transition, Wpa3Personal, Wpa2Enterprise, Protected] {
        let cells = [(Wpa2Personal, -30), (other, -80)];
        assert_eq!(select_station(cells.into_iter()), Err(AmbiguousProfile));
        assert_eq!(select_station(cells.into_iter().rev()), Err(AmbiguousProfile));
    }
}
