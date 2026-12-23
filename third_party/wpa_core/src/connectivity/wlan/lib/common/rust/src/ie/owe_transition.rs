// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ConfigError;
use crate::ConfigError::MalformedIe;
use crate::buffer_reader::BufferReader;

pub const VENDOR_SPECIFIC_TYPE: u8 = 0x1C;

/// A hint from an OWE Transition Mode element (WFA OWE v1.0, section 2.3.1).
///
/// Treat the advertised partner as untrusted scan information. Check its
/// own security elements before connecting. This does not select a network.
#[derive(Eq, PartialEq, Hash, Clone, Debug)]
pub struct OweTransition<'a> {
    /// BSSID of the other BSS in this transition pair.
    pub bssid: [u8; 6],
    /// Exact advertised SSID bytes, borrowed from the element.
    pub ssid: &'a [u8],
    /// Optional operating class and channel, in wire order.
    pub band_and_channel: Option<[u8; 2]>,
}

impl<'a> OweTransition<'a> {
    /// Parse one complete vendor IE, including its ID, length, WFA OUI and type.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::MalformedIe`] for a different element, an invalid
    /// address, a malformed length, an SSID over 32 bytes or trailing data.
    pub fn parse(ie: &'a [u8]) -> Result<Self, ConfigError> {
        let [super::VENDOR, len, body @ ..] = ie else { return Err(MalformedIe) };
        if usize::from(*len) != body.len() {
            return Err(MalformedIe);
        }
        let raw_body =
            body.strip_prefix(super::IeType::OWE_TRANSITION.extra_bytes()).ok_or(MalformedIe)?;
        parse_owe_transition(raw_body)
    }
}

fn parse_owe_transition(raw_body: &[u8]) -> Result<OweTransition<'_>, ConfigError> {
    let mut reader = BufferReader::new(raw_body);
    let bssid = reader.read_value::<[u8; 6]>().ok_or(MalformedIe)?;
    if bssid == [0; 6] || bssid[0] & 1 != 0 {
        return Err(MalformedIe);
    }
    let ssid_length = reader.read_byte().filter(|&n| n <= 32).ok_or(MalformedIe)?;
    let ssid = reader.read_bytes(usize::from(ssid_length)).ok_or(MalformedIe)?;

    let mut band_and_channel = None;
    if reader.bytes_remaining() > 0 {
        band_and_channel = Some(reader.read_value::<[u8; 2]>().ok_or(MalformedIe)?);
    }

    if reader.bytes_remaining() > 0 {
        return Err(MalformedIe);
    }

    Ok(OweTransition { bssid, ssid, band_and_channel })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_owe_transition() {
        let raw = [
            0x02, 0x00, 0x00, 0x00, 0x00, 0x01, // BSSID
            0x03, // SSID length
            0x66, 0x6f, 0x6f, // SSID "foo"
            0x01, 0x06, // Band and channel
        ];
        let owe_transition = parse_owe_transition(&raw).unwrap();
        assert_eq!(owe_transition.bssid, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]);
        assert_eq!(owe_transition.ssid, b"foo");
        assert_eq!(owe_transition.band_and_channel, Some([0x01, 0x06]));

        let raw_no_band_channel = [
            0x02, 0x00, 0x00, 0x00, 0x00, 0x01, // BSSID
            0x03, // SSID length
            0x66, 0x6f, 0x6f, // SSID "foo"
        ];
        let owe_transition = parse_owe_transition(&raw_no_band_channel).unwrap();
        assert_eq!(owe_transition.bssid, [0x02, 0x00, 0x00, 0x00, 0x00, 0x01]);
        assert_eq!(owe_transition.ssid, b"foo");
        assert_eq!(owe_transition.band_and_channel, None);
    }
}
