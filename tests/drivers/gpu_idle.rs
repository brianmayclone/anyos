//! rustc --edition 2021 --test tests/drivers/gpu_idle.rs
#[path = "../../kernel/src/drivers/gpu/spare/check.rs"]
mod check;
use check::Candidate;

fn card() -> Candidate {
    Candidate {
        at: (1, 0, 0),
        owner: Some((0, 2, 0)),
        id: 0x1436_10de,
        bound: false,
        shared: false,
    }
}

fn config() -> [u32; 64] {
    let mut r = [0; 64];
    r[0] = card().id;
    r[1] = 0x100002;
    r[2] = 0x0302_00a1;
    r[0x34 / 4] = 0x40;
    r[0x40 / 4] = 0x0003_5001;
    r[0x50 / 4] = 0x0002_0010;
    r
}

#[test]
fn uncertain_ownership_never_probes_pci() {
    for device in [
        Candidate {
            owner: None,
            ..card()
        },
        Candidate {
            owner: Some(card().at),
            ..card()
        },
        Candidate {
            at: (0, 3, 0),
            ..card()
        },
        Candidate {
            at: (1, 0, 1),
            ..card()
        },
        Candidate {
            bound: true,
            ..card()
        },
        Candidate {
            shared: true,
            ..card()
        },
        Candidate {
            id: 0x1d34_10de,
            ..card()
        },
    ] {
        assert_ne!(
            device.inspect(|_| panic!("unexpected PCI read")),
            "D0 idle sample only"
        );
    }
}

fn inspect(r: &[u32; 64]) -> &'static str {
    card().inspect(|at| Some(r[at as usize / 4]))
}

#[test]
fn sleep_and_wake_status() {
    assert_eq!(inspect(&config()), "D0 idle sample only");
    for (state, expected) in [
        (1, "intermediate state"),
        (2, "intermediate state"),
        (3, "already D3hot"),
        (0x100, "wake enabled or pending"),
        (0x8000, "wake enabled or pending"),
        (0xffff, "no power state"),
        (u32::MAX, "no power state"),
    ] {
        let mut r = config();
        r[0x44 / 4] = state;
        assert_eq!(inspect(&r), expected);
    }
}

#[test]
fn reject_busy_or_ambiguous_devices() {
    for (offset, value) in [
        (0, 0x1435_10de),
        (4, 0x100006),
        (4, 2),
        (8, 0x04030000),
        (12, 0x800000),
        (0x34, 0x41),
        (0x34, 0x38),
        (0x34, 0xfc),
        (0x40, 0x5001),
        (0x40, 0x0003_4401),
        (0x40, 0x0003_4001),
        (0x50, 0x0003_0001),
        (0x50, 0x0001_0005),
        (0x50, 0x8000_0011),
        (0x50, 0x0002_4410),
        (0x50, 0x0002_5810),
        (0x50, 0x0042_0010),
        (0x58, 1 << 21),
    ] {
        let mut r = config();
        r[offset / 4] = value;
        assert_ne!(
            inspect(&r),
            "D0 idle sample only",
            "offset {offset:x} value {value:x}"
        );
    }
}

#[test]
fn loss_during_configuration_reads() {
    let r = config();
    let mut trace = Vec::new();
    card().inspect(|at| {
        trace.push(at);
        Some(r[at as usize / 4])
    });
    for failure in 0..trace.len() {
        for missing in [None, Some(u32::MAX)] {
            let mut index = 0;
            let verdict = card().inspect(|at| {
                index += 1;
                if index - 1 == failure {
                    missing
                } else {
                    Some(r[at as usize / 4])
                }
            });
            assert_ne!(verdict, "D0 idle sample only", "read {failure}");
        }
    }
}

#[test]
fn pci_express_header_inside_msi_data() {
    let mut r = config();
    r[0x40 / 4] = 0x0003_4801;
    r[0x48 / 4] = 0x0000_5005;
    assert_eq!(inspect(&r), "overlap");
    r[0x48 / 4] = 0x0000_6005;
    r[0x60 / 4] = 0x0002_0010;
    assert_eq!(inspect(&r), "D0 idle sample only");
}

#[test]
fn sample_skips_owned_or_unidentified_functions_without_reads() {
    for device in [
        Candidate {
            bound: true,
            ..card()
        },
        Candidate {
            owner: None,
            ..card()
        },
        Candidate {
            owner: Some(card().at),
            ..card()
        },
        Candidate {
            at: (0, 3, 0),
            ..card()
        },
        Candidate {
            at: (1, 0, 1),
            ..card()
        },
    ] {
        assert_eq!(device.sample(|_| panic!("unexpected PCI read")), None);
    }
}

#[test]
fn sample_reports_all_states_even_for_shared_bus_masters() {
    for id in [0x1d34_10de, 0x28e0_10de] {
        for class in [0x0300_00a1, 0x0302_00a1] {
            for shared in [false, true] {
                let device = Candidate {
                    id,
                    shared,
                    ..card()
                };
                let mut r = config();
                r[0] = id;
                r[1] |= 4;
                r[2] = class;
                r[3] = if shared { 0x0080_0000 } else { 0 };
                for (state, name) in [(0, "D0"), (1, "D1"), (2, "D2"), (3, "D3hot")] {
                    r[0x44 / 4] = state;
                    assert_eq!(device.sample(|at| Some(r[at as usize / 4])), Some(name));
                }
            }
        }
    }
}

#[test]
fn sample_rejects_bad_identity_list_or_power_register() {
    for (offset, value) in [
        (0, 0x28e0_10de),
        (0, u32::MAX),
        (4, 2),
        (8, 0x0403_0000),
        (12, 0x0081_0000),
        (0x34, 0x38),
        (0x34, 0x41),
        (0x34, 0xfc),
        (0x40, 0x0003_4001),
        (0x40, 0x0003_4401),
        (0x50, 0x0003_0001),
        (0x50, 0x0002_4010),
        (0x44, 0xffff),
        (0x44, u32::MAX),
    ] {
        let mut r = config();
        r[offset / 4] = value;
        assert_eq!(
            card().sample(|at| Some(r[at as usize / 4])),
            None,
            "offset {offset:x} value {value:x}"
        );
    }
}

#[test]
fn sample_requires_stable_identity_and_power_state() {
    let r = config();
    assert_eq!(card().sample(|at| Some(r[at as usize / 4])), Some("D0"));
    for (offset, changed) in [(0, 0x28e0_10de), (0x44, 3), (0x44, 0xffff)] {
        let mut seen = 0;
        let state = card().sample(|at| {
            if at == offset {
                seen += 1;
                if seen > 1 {
                    return Some(changed);
                }
            }
            Some(r[at as usize / 4])
        });
        assert!(seen >= 2, "missing second read at {offset:x}");
        assert_eq!(state, None);
    }
}

#[test]
fn sample_rejects_replaced_capabilities_even_with_unchanged_pmcsr() {
    let r = config();
    // Both versions are individually valid and PMCSR stays at D0.
    for (offset, replacement) in [(0x40, 0x0002_5001), (0x50, 0x0001_0010)] {
        let mut seen = 0;
        let result = card().sample(|at| {
            if at == offset {
                seen += 1;
                if seen == 2 {
                    return Some(replacement);
                }
            }
            Some(r[at as usize / 4])
        });
        assert_eq!(seen, 2);
        assert_eq!(result, None, "changed capability at {offset:x}");
    }
}
