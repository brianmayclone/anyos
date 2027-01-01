// SPDX-License-Identifier: MIT
#[path = "../../kernel/src/drivers/pci/aspm.rs"]
mod aspm;

use aspm::{sample, Snapshot};

#[test]
fn report_control_even_when_it_disagrees_with_advertised_support() {
    for supported in 0..4u8 {
        for enabled in 0..4u8 {
            let got = sample(0x80, 0xec, |offset, width| match (offset, width) {
                (0xec, 4) => Some(0x0002_4010),
                (0xf8, 4) => Some((u32::from(supported) << 10) | 0x3012),
                (0xfc, 2) => Some(u32::from(enabled) | 0x40),
                _ => panic!("unexpected register"),
            });
            assert_eq!(
                got,
                Some(Snapshot {
                    kind: 0,
                    supported,
                    enabled
                })
            );
        }
    }
}

#[test]
fn invalid_offsets_do_not_wrap() {
    for at in [0, 0x3c, 0x41, 0xf0, 0xfc] {
        assert_eq!(sample(0, at, |_, _| panic!("invalid offset")), None);
    }
}

#[test]
fn reject_unsupported_functions_before_link_access() {
    for (header, head) in [
        (0, 0x0092_0010),
        (0, 0x00a2_0010),
        (0, 0x0042_0010),
        (1, 0x0002_0010),
        (2, 0x0002_0010),
        (0, 0x0002_5010),
        (0, 0x0002_0011),
        (0, 0x0003_0010),
        (0, u32::MAX),
    ] {
        assert_eq!(
            sample(header, 0x40, |offset, width| {
                assert_eq!((offset, width), (0x40, 4));
                Some(head)
            }),
            None
        );
    }
}

#[test]
fn reject_missing_registers_and_changed_header() {
    for (cap, ctl, last) in [
        (None, Some(0), Some(0x0041_0010)),
        (Some(u32::MAX), Some(0), Some(0x0041_0010)),
        (Some(0x12), Some(0xffff), Some(0x0041_0010)),
        (Some(0x12), None, Some(0x0041_0010)),
        (Some(0x12), Some(0), Some(0x0051_0010)),
    ] {
        let mut values = [Some(0x0041_0010), cap, ctl, last].into_iter();
        assert_eq!(sample(1, 0x40, |_, _| values.next().unwrap()), None);
    }
}

mod topology {
    use super::aspm::{parent, Node};

    const ROOT: Node = Node {
        bus: 0,
        device: 28,
        function: 1,
        kind: Some(4),
        buses: Some([0, 2, 4]),
    };
    const ENDPOINT: Node = Node {
        bus: 2,
        device: 0,
        function: 0,
        kind: Some(0),
        buses: None,
    };

    #[test]
    fn only_function_zero_represents_a_multifunction_endpoint() {
        for kind in [0, 1] {
            let first = Node {
                kind: Some(kind),
                ..ENDPOINT
            };
            let audio = Node {
                function: 1,
                kind: None,
                ..first
            };
            let nodes = [audio, first, ROOT];
            assert_eq!(parent(&nodes, 1), Some(2));
            assert_eq!(parent(&nodes, 0), None);
            assert_eq!(parent(&[ROOT, audio], 1), None);
        }
    }

    #[test]
    fn switch_links_use_the_immediate_secondary_bus() {
        let upstream = Node {
            kind: Some(5),
            buses: Some([2, 3, 4]),
            ..ENDPOINT
        };
        let downstream = Node {
            bus: 3,
            device: 7,
            function: 0,
            kind: Some(6),
            buses: Some([3, 4, 4]),
        };
        let disk = Node { bus: 4, ..ENDPOINT };
        let nodes = [disk, upstream, ROOT, downstream];
        assert_eq!(parent(&nodes, 0), Some(3));
        assert_eq!(parent(&nodes, 1), Some(2));
        assert_eq!(parent(&nodes, 2), None);
        assert_eq!(parent(&nodes, 3), None);
        assert_eq!(parent(&[ROOT, disk], 1), None);
    }

    #[test]
    fn second_device_or_bridge_is_ambiguous_even_without_link_data() {
        assert_eq!(parent(&[ROOT, ENDPOINT, ENDPOINT], 1), None);
        for kind in [None, Some(0)] {
            let other = Node {
                device: 1,
                kind,
                ..ENDPOINT
            };
            assert_eq!(parent(&[ROOT, ENDPOINT, other], 1), None);
            assert_eq!(parent(&[ROOT, other], 1), None);
        }
        for kind in [None, Some(4), Some(5)] {
            let other = Node {
                function: 2,
                kind,
                ..ROOT
            };
            assert_eq!(parent(&[ROOT, ENDPOINT, other], 1), None);
            assert_eq!(parent(&[other, ENDPOINT, ROOT], 1), None);
        }
    }

    #[test]
    fn missing_link_data_or_wrong_port_direction_has_no_parent() {
        assert_eq!(parent(&[ENDPOINT], 0), None);
        for kind in [None, Some(0), Some(1), Some(5), Some(7)] {
            let bridge = Node { kind, ..ROOT };
            assert_eq!(parent(&[bridge, ENDPOINT], 1), None);
        }
        for kind in [None, Some(4), Some(6), Some(9)] {
            let child = Node { kind, ..ENDPOINT };
            assert_eq!(parent(&[ROOT, child], 1), None);
        }
    }

    #[test]
    fn bridge_bus_numbers_must_match_the_link() {
        for buses in [None, Some([1, 2, 4]), Some([0, 1, 4]), Some([0, 2, 1])] {
            let bridge = Node { buses, ..ROOT };
            assert_eq!(parent(&[bridge, ENDPOINT], 1), None);
        }
        let loopback = Node {
            bus: 2,
            buses: Some([2, 2, 4]),
            ..ROOT
        };
        assert_eq!(parent(&[loopback, ENDPOINT], 1), None);
        let reversed = Node {
            bus: 3,
            buses: Some([3, 2, 4]),
            ..ROOT
        };
        assert_eq!(parent(&[reversed, ENDPOINT], 1), None);
        let bus_zero = Node { bus: 0, ..ENDPOINT };
        let disabled = Node {
            buses: Some([0, 0, 0]),
            ..ROOT
        };
        assert_eq!(parent(&[disabled, bus_zero], 1), None);
    }

    #[test]
    fn sibling_bridges_must_have_disjoint_bus_ranges() {
        for buses in [[0, 1, 3], [0, 3, 5], [0, 4, 4]] {
            let other = Node {
                function: 2,
                buses: Some(buses),
                ..ROOT
            };
            assert_eq!(parent(&[other, ROOT, ENDPOINT], 2), None);
        }
        let other = Node {
            function: 2,
            buses: Some([0, 5, 6]),
            ..ROOT
        };
        assert_eq!(parent(&[other, ROOT, ENDPOINT], 2), Some(1));
    }

    #[test]
    fn unavailable_is_neither_a_pair_nor_a_disabled_link() {
        use super::aspm::unavailable;
        let missing = Node {
            kind: None,
            ..ENDPOINT
        };
        assert!(unavailable(&[ROOT, missing], 1));
        assert_eq!(parent(&[ROOT, missing], 1), None);
        assert!(!unavailable(&[ROOT, ENDPOINT], 1));
        assert!(!unavailable(&[ROOT, ROOT, missing], 2));
        assert!(!unavailable(&[missing], 0));
        assert!(!unavailable(&[ROOT, missing], 2));
    }
}
