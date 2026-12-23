// SPDX-License-Identifier: MIT
//! Intel cAVS controllers with a legacy HDA interface in BAR0.
//! The multimedia class alone does not distinguish AC97 from cAVS.
//! Codec discovery still decides whether an analog HDA path is available.

pub(crate) fn supports_hda(vendor: u16, device: u16, class: u8, subclass: u8) -> bool {
    vendor == 0x8086 && class == 0x04 && matches!(subclass, 0x01 | 0x03) && CONTROLLERS.contains(&device)
}

/// Chipsets since Skylake, whose signal processor makes the firmware report
/// class 04:01. The register file at BAR0 stays the one of the HDA standard
/// while that processor is not started. Numbers as listed by FreeBSD hdac.h.
const CONTROLLERS: &[u16] = &[
    0x9d70, 0x9d71, 0xa170, 0xa171, 0xa2f0, // Skylake, Kaby Lake
    0x9dc8, 0xa348, // Cannon Lake, Coffee Lake
    0x02c8, 0x06c8, 0xa3f0, // Comet Lake
    0x34c8, 0x38c8, 0x4dc8, // Ice Lake, Jasper Lake
    0x3198, 0x5a98, // Gemini Lake, Apollo Lake
    0x4b55, 0x4b58, // Elkhart Lake
    0xa0c8, 0x43c8, // Tiger Lake
    0x51c8, 0x51c9, 0x51cc, 0x51cd, 0x54c8, 0x7ad0, // Alder Lake
    0x51ca, 0x51cb, 0x7a50, // Raptor Lake
    0x7e28, 0x7728, 0x7f50, 0xa828, // Meteor, Arrow and Lunar Lake
];

/// GET_CONNECT_LIST addresses encoded entries, while SET_CONNECT_SEL
/// indexes the expanded node list. Read each response once and validate the
/// complete list before selecting a converter. HDA verbs address 7-bit NIDs.
pub(crate) fn connections<'a>(
    length: u32,
    mut read: impl FnMut(u32) -> Option<u32>,
    output: &'a mut [u8; 256],
) -> Option<&'a [u8]> {
    let width = if length & 0x80 == 0 { 8 } else { 16 };
    let flag = 1u32 << (width - 1);
    let mut previous = 0;
    let mut packed = 0;
    let mut used = 0;
    for index in 0..(length & 0x7f) {
        if index % (32 / width) == 0 {
            packed = read(index)?;
        }
        let nid = packed & (flag - 1);
        if nid > 127 {
            return None;
        }
        let start = if packed & flag != 0 {
            if previous == 0 || previous >= nid {
                return None;
            }
            previous + 1
        } else {
            nid
        };
        // Include unconnected slots so that selector indices never shift.
        for value in start..=nid {
            *output.get_mut(used)? = value as u8;
            used += 1;
        }
        previous = nid;
        packed >>= width;
    }
    Some(&output[..used])
}
