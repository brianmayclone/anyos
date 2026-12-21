// SPDX-License-Identifier: MIT
//! Intel cAVS controllers with a legacy HDA interface in BAR0.
//! The multimedia class alone does not distinguish AC97 from cAVS.
//! Codec discovery still decides whether an analog HDA path is available.

pub(crate) fn supports_hda(vendor: u16, device: u16, class: u8, subclass: u8) -> bool {
    vendor == 0x8086
        && matches!(device, 0x02c8 | 0x51ca)
        && class == 0x04
        && matches!(subclass, 0x01 | 0x03)
}
