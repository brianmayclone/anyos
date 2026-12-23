// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::rsn::suite_selector::{SuiteList, read_suite_list, read_suite_selector};
use crate::ie::rsn::{akm, cipher};
use crate::organization::Oui;
use nom::combinator::{map, verify};
use nom::number::complete::le_u16;
use nom::{IResult, Parser};

// The WPA1 IE is not fully specified by IEEE. This format was derived from pcap.
// Note that this file only parses fields specific to WPA -- IE headers and MSFT-specific fields
// are omitted.
// (3B) OUI
pub const OUI: Oui = Oui::MSFT;
// (1B) OUI-specific element type
pub const VENDOR_SPECIFIC_TYPE: u8 = 1;
// (2B) WPA type
pub const WPA_TYPE: u16 = 1;
// (4B) multicast cipher
//     0-2 cipher suite (OUI)
//     3   cipher type
// (2B) unicast cipher count
// (4B x N) unicast cipher list
// (2B) AKM count
// (4B x N) AKM list
#[derive(Debug, PartialOrd, PartialEq, Eq, Clone)]
pub struct WpaIe {
    pub multicast_cipher: cipher::Cipher,
    pub unicast_cipher_list: SuiteList<cipher::Cipher>,
    pub akm_list: SuiteList<akm::Akm>,
}

const PSK: akm::Akm = akm::Akm { oui: OUI, suite_type: akm::PSK };

impl WpaIe {
    pub fn construct_s_wpa(&self) -> Self {
        Self {
            multicast_cipher: self.multicast_cipher,
            unicast_cipher_list: [self.multicast_cipher].into_iter().collect(),
            akm_list: [PSK].into_iter().collect(),
        }
    }
}

fn parse_cipher(input: &[u8]) -> IResult<&[u8], cipher::Cipher> {
    read_suite_selector::<cipher::Cipher>(input)
}

/// Convert bytes of a WPA information element into a WpaIe representation.
pub fn from_bytes(input: &[u8], selected: cipher::Cipher) -> IResult<&[u8], WpaIe> {
    map(
        // A terminated eof is not used since this IE sometimes adds extra
        // non-compliant bytes.
        (
            verify(le_u16, |&v| v == WPA_TYPE),
            verify(parse_cipher, |&c| c == selected),
            verify(read_suite_list::<cipher::Cipher>, |s: &SuiteList<_>| s.contains(&selected)),
            verify(read_suite_list::<akm::Akm>, |s: &SuiteList<_>| s.contains(&PSK)),
        ),
        |(_wpa_type, multicast_cipher, unicast_cipher_list, akm_list)| WpaIe {
            multicast_cipher,
            unicast_cipher_list,
            akm_list,
        },
    )
    .parse(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    use alloc::{vec, vec::Vec};

    const TKIP: cipher::Cipher = cipher::Cipher { oui: OUI, suite_type: cipher::TKIP };
    const CCMP: cipher::Cipher = cipher::Cipher { oui: OUI, suite_type: cipher::CCMP_128 };

    #[rustfmt::skip]
    const DEFAULT_FRAME: [u8; 18] = [
        // WPA version
        0x01, 0x00,
        // Multicast cipher
        0x00, 0x50, 0xf2, 0x02,
        // Unicast cipher list
        0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
        // AKM list
        0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
    ];

    #[rustfmt::skip]
    const FRAME_WITH_EXTRA_BYTES: [u8; 20] = [
        // WPA version
        0x01, 0x00,
        // Multicast cipher
        0x00, 0x50, 0xf2, 0x04,
        // Unicast cipher list
        0x01, 0x00, 0x00, 0x50, 0xf2, 0x04,
        // AKM list
        0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
        // Extra bytes
        0x0c, 0x00,
    ];

    #[test]
    fn test_parse_correct() {
        let wpa_frame = from_bytes(&DEFAULT_FRAME[..], TKIP);
        assert!(wpa_frame.is_ok());
        let wpa_frame = wpa_frame.unwrap().1;
        assert_eq!(
            wpa_frame.multicast_cipher,
            cipher::Cipher { oui: OUI, suite_type: cipher::TKIP }
        );
        assert_eq!(
            wpa_frame.unicast_cipher_list.as_slice(),
            [cipher::Cipher { oui: OUI, suite_type: cipher::TKIP }]
        );
        assert_eq!(wpa_frame.akm_list.as_slice(), [akm::Akm { oui: OUI, suite_type: akm::PSK }]);
    }

    #[test]
    fn test_parse_bad_frame() {
        #[rustfmt::skip]
        let bad_frame: Vec<u8> = vec![
            // WPA version
            0x01, 0x00,
            // Multicast cipher
            0x00, 0x50, 0xf2, 0x02,
            // Unicast cipher list (count is incorrect)
            0x16, 0x00, 0x00, 0x50, 0xf2, 0x02,
            // AKM list
            0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
        ];
        let wpa_frame = from_bytes(&bad_frame[..], TKIP);
        assert!(wpa_frame.is_err());
    }

    #[test]
    fn test_truncated_frame() {
        #[rustfmt::skip]
        let bad_frame: Vec<u8> = vec![
            // WPA version
            0x01, 0x00,
            // Multicast ciph... truncated frame.
            0x00, 0x50
        ];
        let wpa_frame = from_bytes(&bad_frame[..], TKIP);
        assert!(wpa_frame.is_err());
    }

    #[test]
    fn test_parse_with_extra_bytes() {
        let wpa_frame = from_bytes(&FRAME_WITH_EXTRA_BYTES[..], CCMP);
        assert!(wpa_frame.is_ok());
        let wpa_frame = wpa_frame.unwrap().1;
        assert_eq!(
            wpa_frame.multicast_cipher,
            cipher::Cipher { oui: OUI, suite_type: cipher::CCMP_128 }
        );
        assert_eq!(
            wpa_frame.unicast_cipher_list.as_slice(),
            [cipher::Cipher { oui: OUI, suite_type: cipher::CCMP_128 }]
        );
        assert_eq!(wpa_frame.akm_list.as_slice(), [akm::Akm { oui: OUI, suite_type: akm::PSK }]);
    }
}
