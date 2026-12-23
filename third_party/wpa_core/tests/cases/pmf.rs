use super::*;

const MODES_PMF: [Mode; 2] = [Mode::Wpa2Pmf, Mode::Wpa2PmfSha256];

#[test]
fn pmf_is_explicit_and_requires_a_compatible_ap() {
    for mode in MODES_PMF {
        let mut ie = fixture(mode, "ie");
        assert_eq!(mode.station_ie(), fixture(mode, "station"));
        assert_eq!(mode.validate_ap(&ie, None), Ok(()));
        assert_eq!(
            CCMP.validate_ap(&ie, None),
            Err(ConfigError::UnsupportedMode)
        );
        ie[20] &= !0x40;
        assert_eq!(mode.validate_ap(&ie, None), Ok(()));
        ie[27] = 11;
        assert_eq!(
            mode.validate_ap(&ie, None),
            Err(ConfigError::UnsupportedMode)
        );
        assert!(mode.validate_ap(CCMP.station_ie(), None).is_err());
        assert!(mode.validate_ap(mode.station_ie(), None).is_ok());
        assert!(!CCMP.requires_pmf());
    }
    for mode in MODES_PMF {
        let other = MODES_PMF.into_iter().find(|m| *m != mode).unwrap();
        assert!(mode.validate_ap(other.station_ie(), None).is_err());
    }
}

#[test]
fn installed_keys_match_the_protected_exchange() {
    for mode in MODES_PMF {
        let mut driver = Driver::new(mode);
        driver.complete();
        driver.renew();
        driver.accept("retired");
        driver.expect_tx("retired_reply");
        assert!(driver.core.ready());
    }
}

pub(super) fn check_rejected_keys(driver: &mut Driver) {
    let mut wrong_descriptor = driver.fixture("m1");
    wrong_descriptor[6] ^= 1;
    driver.discard(&wrong_descriptor);
    driver.start_exchange();
    for case in [
        "missing",
        "duplicate",
        "short",
        "long",
        "bad_slot",
        "bad_mgmt",
    ] {
        driver.discard(&driver.fixture(case));
        assert!(!driver.core.ready());
    }
    driver.finish_exchange();
    let mut changed = driver.fixture("changed_igtk");
    resign(driver.mode, &mut changed, 3);
    driver.discard(&changed);
    driver.discard(&driver.fixture("missing_rekey"));
    assert!(driver.core.ready());
    driver.renew();
    let mut retry = driver.fixture("m3");
    resign(driver.mode, &mut retry, 5);
    driver.receive(&retry).unwrap();
    assert!(matches!(
        driver.core.pending(),
        Some((_, Action::Transmit(_)))
    ));
    driver.confirm();
    assert!(driver.core.ready());
}

#[test]
fn malformed_and_missing_management_keys_publish_no_partial_updates() {
    for mode in MODES_PMF {
        check_rejected_keys(&mut Driver::new(mode));
    }
}

#[test]
fn either_group_key_can_rotate_while_the_other_counter_changes() {
    for mode in MODES_PMF {
        let mut driver = Driver::new(mode);
        driver.complete();
        driver.accept("only_gtk");
        driver.expect_key(
            KeyType::Group,
            2,
            &driver.fixture("newgtk"),
            vector("rotated_rsc").try_into().unwrap(),
        );
        driver.expect_tx("rekey_reply");
        assert!(driver.core.ready());

        let mut driver = Driver::new(mode);
        driver.complete();
        driver.accept("only_igtk");
        driver.expect_igtk(5, "newigtk", "newipn");
        driver.expect_tx("rekey_reply");
        assert!(driver.core.ready());
    }
}

#[test]
fn rejected_management_key_installation_closes_the_port() {
    for mode in MODES_PMF {
        let mut driver = Driver::new(mode);
        driver.start_exchange();
        driver.accept("m3");
        driver.expect_tx("m4");
        driver.confirm();
        driver.confirm();
        assert!(matches!(
            driver.core.pending(),
            Some((_, Action::InstallIgtk(_)))
        ));
        assert!(!driver.core.ready());
        assert_eq!(
            driver.core.confirm(driver.token(), Submission::Failed, 0),
            Err(Error::Recovery(Failure::KeyInstallation))
        );
        assert!(driver.core.pending().is_none());
        assert!(!driver.core.ready());
    }
}

#[test]
fn management_key_history_fails_closed_before_a_partial_update() {
    let mode = Mode::Wpa2Pmf;
    let mut d = Driver::new(mode);
    d.complete();
    let ipn = d.fixture("newipn");
    for i in 0..GTK_HISTORY_CAPACITY - 1 {
        d.accept(&format!("rotation{i}"));
        let (_, Action::InstallIgtk(key)) = d.core.pending().unwrap() else {
            panic!("expected a new management key")
        };
        assert_eq!(key.key_id, 4 + u16::try_from(i % 2).unwrap());
        assert_eq!(key.ipn.as_slice(), ipn);
        assert_eq!(key.bytes(), &[u8::try_from(i + 1).unwrap(); 16]);
        d.confirm();
        assert_eq!(d.tx()[16], u8::try_from(i + 4).unwrap());
        d.confirm();
        assert!(d.core.ready());
    }

    // A previously seen key still gets only a reply at capacity.
    let mut retired = d.fixture("retired");
    resign(mode, &mut retired, 100);
    assert_eq!(d.receive(&retired), Ok(Disposition::Accepted));
    assert_eq!(d.tx()[16], 100);
    d.confirm();
    let mut final_rotation = d.fixture("rotation15");
    resign(mode, &mut final_rotation, 101);
    assert_eq!(
        d.receive(&final_rotation),
        Err(Error::Recovery(Failure::HistoryFull))
    );
    assert!(d.core.pending().is_none());
    assert!(!d.core.ready());
}
