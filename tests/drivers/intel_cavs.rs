// SPDX-License-Identifier: MIT
#[path = "../../drivers/audio/intel_cavs.rs"]
mod intel_cavs;
use intel_cavs::supports_hda;

#[test]
fn chipsets_since_skylake_use_codec_discovery_in_both_audio_classes() {
    for device in [0x02c8, 0x51ca, 0x9d71, 0xa348, 0xa0c8, 0x7ad0, 0x7e28] {
        for subclass in [1, 3] {
            assert!(supports_hda(0x8086, device, 4, subclass));
        }
        assert!(!supports_hda(0x8086, device, 4, 0));
        assert!(!supports_hda(0x8086, device, 2, 1));
        assert!(!supports_hda(0x1022, device, 4, 3));
    }
}

#[test]
fn leave_ac97_generic_hda_and_other_chipset_functions_alone() {
    for device in [
        0x2415, 0x2668, 0x293e, 0x02ed, 0x02f0, 0x02a3, 0x15c1, 0x9b41,
    ] {
        assert!(!supports_hda(0x8086, device, 4, 1));
        assert!(!supports_hda(0x8086, device, 4, 3));
    }
}

#[test]
fn short_and_long_codec_lists_preserve_expanded_selector_indices() {
    for (length, words) in [
        (5, vec![(0, 0x0a008502), (4, 0x0c)]),
        (0x85, vec![(0, 0x80050002), (2, 0x000a0000), (4, 0x0c)]),
    ] {
        let mut output = [0; 256];
        let mut responses = words.into_iter();
        let list = intel_cavs::connections(
            length,
            |idx| {
                let (expected, value) = responses.next().unwrap();
                assert_eq!(idx, expected);
                Some(value)
            },
            &mut output,
        )
        .unwrap();
        assert_eq!(list, &[2, 3, 4, 5, 0, 10, 12]);
        assert_eq!(list.iter().position(|&nid| nid == 12), Some(6));
        assert!(responses.next().is_none());
    }
}

#[test]
fn invalid_or_incomplete_codec_routes_do_not_alias_selectors() {
    let mut output = [0; 256];
    for (length, value) in [
        (1, 0x84),
        (2, 0x8284),
        (2, 0x8205),
        (0x81, 0x102),
        (0x82, 0x81000001),
        (6, 0xff01ff01),
    ] {
        assert!(intel_cavs::connections(length, |_| Some(value), &mut output).is_none());
    }
    assert!(
        intel_cavs::connections(5, |idx| (idx == 0).then_some(0x04030201), &mut output).is_none()
    );
}
