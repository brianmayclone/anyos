// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/ahci_link.rs
#[path = "../drivers/storage/ahci/link.rs"]
mod link;

use link::Sample;

fn disk() -> Sample {
    Sample {
        cap: 1 << 26,
        cmd: 1 << 26,
        status: 0x133,
        sata: 1 << 9,
        features: 8,
        enabled: 8,
    }
}

#[test]
fn only_defined_ipm_values_name_a_link_state() {
    for ipm in 0..16 {
        let state = match ipm {
            1 => "active",
            2 => "partial",
            6 => "slumber",
            8 => "devsleep",
            _ => "?",
        };
        let sample = Sample {
            status: (ipm << 8) | 0x33,
            ..disk()
        };
        assert_eq!(
            sample.to_string(),
            format!("salp=1 alpe=1 hipm=1 dipm=1 dipm_on=1 link={state}")
        );
    }
}

#[test]
fn independently_report_capabilities_and_settings_even_when_inconsistent() {
    // Include neighbouring flags so that a shifted mask also fails.
    for bits in 0..32u32 {
        let bit = |n: u32| (bits >> n) & 1;
        let sample = Sample {
            cap: (5 << 25) | (bit(0) << 26),
            cmd: (5 << 25) | (bit(1) << 26),
            sata: (5 << 8) | ((bit(2) as u16) << 9),
            features: 0x14 | ((bit(3) as u16) << 3),
            enabled: 0x14 | ((bit(4) as u16) << 3),
            ..disk()
        };
        assert_eq!(
            sample.to_string(),
            format!(
                "salp={} alpe={} hipm={} dipm={} dipm_on={} link=active",
                bit(0),
                bit(1),
                bit(2),
                bit(3),
                bit(4)
            )
        );
    }
}

#[test]
fn missing_phy_or_failed_status_read_hides_device_data() {
    for status in (0..16)
        .filter(|&det| det != 3)
        .map(|det| 0x130 | det)
        .chain([0, u32::MAX])
    {
        let sample = Sample { status, ..disk() };
        assert_eq!(
            sample.to_string(),
            "salp=1 alpe=1 hipm=? dipm=? dipm_on=? link=?",
            "PxSSTS={status:#x}"
        );
    }
}

#[test]
fn missing_identify_words_only_hide_dependent_fields() {
    for sata in [0, u16::MAX] {
        let sample = Sample { sata, ..disk() };
        assert_eq!(
            sample.to_string(),
            "salp=1 alpe=1 hipm=? dipm=? dipm_on=? link=active"
        );
    }
    let features = Sample {
        features: u16::MAX,
        ..disk()
    };
    assert_eq!(
        features.to_string(),
        "salp=1 alpe=1 hipm=1 dipm=? dipm_on=? link=active"
    );
    let enabled = Sample {
        enabled: u16::MAX,
        ..disk()
    };
    assert_eq!(
        enabled.to_string(),
        "salp=1 alpe=1 hipm=1 dipm=1 dipm_on=? link=active"
    );
    let zero = Sample {
        sata: 2,
        features: 0,
        enabled: 0,
        ..disk()
    };
    assert_eq!(
        zero.to_string(),
        "salp=1 alpe=1 hipm=0 dipm=0 dipm_on=0 link=active"
    );
}

#[test]
fn controller_read_failures_are_independent() {
    let cap = Sample {
        cap: u32::MAX,
        ..disk()
    };
    assert_eq!(
        cap.to_string(),
        "salp=? alpe=1 hipm=1 dipm=1 dipm_on=1 link=active"
    );
    let cmd = Sample {
        cmd: u32::MAX,
        ..disk()
    };
    assert_eq!(
        cmd.to_string(),
        "salp=1 alpe=? hipm=1 dipm=1 dipm_on=1 link=active"
    );
    let lost = Sample {
        cap: u32::MAX,
        cmd: u32::MAX,
        status: u32::MAX,
        ..disk()
    };
    assert_eq!(
        lost.to_string(),
        "salp=? alpe=? hipm=? dipm=? dipm_on=? link=?"
    );
}

#[test]
fn ports_share_only_controller_capabilities() {
    let cap = 1 << 26;
    let mut data = [0xff; 512];
    data[152..154].copy_from_slice(&0x0200u16.to_le_bytes());
    data[156..160].copy_from_slice(&[8, 0, 0, 0]);
    let first = Sample::from_identify(cap, 0, 0x133, &data);
    data[152..154].copy_from_slice(&1u16.to_le_bytes());
    data[156..160].copy_from_slice(&[0, 0, 8, 0]);
    let second = Sample::from_identify(cap, 1 << 26, 0x633, &data);
    assert_eq!(
        first.to_string(),
        "salp=1 alpe=0 hipm=1 dipm=1 dipm_on=0 link=active"
    );
    assert_eq!(
        second.to_string(),
        "salp=1 alpe=1 hipm=0 dipm=0 dipm_on=1 link=slumber"
    );
}
