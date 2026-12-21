// SPDX-License-Identifier: MIT
#[path = "../../drivers/audio/intel_cavs.rs"]
mod intel_cavs;
use intel_cavs::supports_hda;

#[test]
fn comet_and_alder_lake_use_codec_discovery_in_both_audio_classes() {
    for device in [0x02c8, 0x51ca] {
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
    for device in [0x2415, 0x2668, 0x293e, 0x02ed, 0x02f0, 0x02a3, 0x15c1, 0x9b41] {
        assert!(!supports_hda(0x8086, device, 4, 1));
        assert!(!supports_hda(0x8086, device, 4, 3));
    }
}
