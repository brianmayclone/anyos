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
