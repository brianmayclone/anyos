// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::Element;
use crate::ie::wpa;
use crate::organization::Oui;
use nom::bytes::streaming::take;
use nom::combinator::{complete, map, rest};
use nom::error::{Error, ErrorKind};
use nom::number::streaming::le_u8;
#[cfg(feature = "pmf")]
use nom::number::streaming::le_u16;
use nom::{IResult, Parser};

pub const TYPE: u8 = 0xDD;
const PADDING_DATA_LEN: u8 = 0;
#[cfg(test)]
/// Octets taken by OUI and data type.
const HDR_OUI_TYPE_LEN: usize = 4;

// IEEE Std 802.11-2016 Table 12.6
const GTK_DATA_TYPE: u8 = 1;
pub const IGTK_DATA_TYPE: u8 = 9;
pub const BIGTK_DATA_TYPE: u8 = 11;

#[cfg(test)]
const GTK_FIXED_LEN: usize = 2;
#[cfg(feature = "pmf")]
const IGTK_IPN_LEN: usize = 6;
#[cfg(all(test, feature = "pmf"))]
const IGTK_FIXED_LEN: usize = 2 + IGTK_IPN_LEN;

// IEEE Std 802.11-2016, 12.7.2, Figure 12-34
#[derive(Default, Debug, PartialEq)]
pub struct Header {
    pub type_: u8,
    pub len: u8,
    pub oui: Oui,
    pub data_type: u8,
}

impl Header {
    pub fn new(type_: u8, len: u8, oui: &[u8], data_type: u8) -> Header {
        let mut oui_buf = [0u8; 3];
        oui_buf.copy_from_slice(oui);
        Header { type_, len, data_type, oui: Oui::new(oui_buf) }
    }
}

#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct GtkInfo(u8);

impl GtkInfo {
    // Only the two low bits are the key ID. The Tx bit does not authorize
    // group transmission by this station.
    pub fn key_id(&self) -> u8 {
        self.0 & 3
    }
}

/// GTK KDE:
/// IEEE Std 802.11-2016, 12.7.2, Figure 12-35
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Gtk<'a> {
    pub info: GtkInfo,
    // 1 byte reserved.
    pub gtk: &'a [u8],
}

#[cfg(feature = "pmf")]
/// IGTK KDE:
/// IEEE Std 802.11-2016, 12.7.2, Figure 12-42
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Igtk<'a> {
    pub id: u16,
    pub ipn: [u8; IGTK_IPN_LEN],
    pub igtk: &'a [u8],
}

#[cfg(feature = "pmf")]
impl<'a> Igtk<'a> {
    fn new(id: u16, ipn: &[u8], igtk: &'a [u8]) -> Self {
        let mut ipn_buf = [0u8; IGTK_IPN_LEN];
        ipn_buf.copy_from_slice(ipn);
        Self { id, ipn: ipn_buf, igtk }
    }
}

pub fn parse(i0: &[u8]) -> IResult<&[u8], Element<'_>> {
    // Check whether parsing is finished.
    if i0.len() <= 1 {
        return Ok((&i0[i0.len()..], Element::Padding));
    }

    // Check whether the remaining data is padding.
    let data_len = i0[1];
    if data_len == PADDING_DATA_LEN {
        return parse_padding(&i0[1..]);
    }

    let (i1, (hdr, bytes)) = split_header_and_body(i0)?;
    match hdr.oui {
        Oui::DOT11 => match hdr.data_type {
            GTK_DATA_TYPE => {
                let (_, gtk) = parse_gtk(bytes)?;
                Ok((i1, Element::Gtk(hdr, gtk)))
            }
            #[cfg(feature = "pmf")]
            IGTK_DATA_TYPE => {
                let (_, igtk) = parse_igtk(bytes)?;
                Ok((i1, Element::Igtk(hdr, igtk)))
            }
            _ => Ok((i1, Element::UnsupportedKde(hdr))),
        },
        // The WPA1 IE uses the same vendor IE format as a KDE, so we handle it here as a special
        // case.
        Oui::MSFT if hdr.data_type == wpa::VENDOR_SPECIFIC_TYPE => {
            // Preserve the full IE for byte-exact comparison with the advertisement.
            let wpa = &i0[..2 + usize::from(hdr.len)];
            Ok((i1, Element::LegacyWpa1(wpa)))
        }
        _ => Ok((i1, Element::UnsupportedKde(hdr))),
    }
}

fn split_header_and_body(input: &[u8]) -> IResult<&[u8], (Header, &[u8])> {
    let (i1, (header_type, length)) = (le_u8, le_u8).parse(input)?;
    let (i2, body) = take(length as usize).parse(i1)?;
    let (data, (oui, data_type)) = complete((take(3usize), le_u8)).parse(body)?;
    Ok((i2, (Header::new(header_type, length, oui, data_type), data)))
}

fn parse_padding(input: &[u8]) -> IResult<&[u8], Element<'_>> {
    if input.iter().all(|&x| x == 0) {
        Ok((&[], Element::Padding))
    } else {
        // Return ErrorKind::Eof to indicate that we expected that the remaining input should have
        // been all padding bytes.
        Err(nom::Err::Error(Error::new(input, ErrorKind::Eof)))
    }
}

fn parse_gtk(input: &[u8]) -> IResult<&[u8], Gtk<'_>> {
    use nom::combinator::verify;
    complete(map(
        (
            map(verify(le_u8, |&info| info & !7 == 0), GtkInfo),
            /* 1 byte reserved */ verify(le_u8, |&reserved| reserved == 0),
            rest,
        ),
        |(info, _reserved, gtk)| Gtk { info, gtk },
    ))
    .parse(input)
}

#[cfg(feature = "pmf")]
fn parse_igtk(input: &[u8]) -> IResult<&[u8], Igtk<'_>> {
    complete(map((le_u16, take(IGTK_IPN_LEN), rest), |(id, ipn, igtk)| Igtk::new(id, ipn, igtk)))
        .parse(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use assert_matches::assert_matches;

    #[test]
    fn test_parse_short_kde_header_rejected() {
        for len in 1..HDR_OUI_TYPE_LEN as u8 {
            // Include enough trailing bytes to form a full DOT11 GTK/IGTK header so we verify
            // parse() respects the declared length rather than reading past it.
            let gtk_like = [TYPE, len, 0x00, 0x0F, 0xAC, GTK_DATA_TYPE, 0x00, 0x00];
            assert_matches!(parse(&gtk_like), Err(nom::Err::Error(_)));

            let igtk_like = [TYPE, len, 0x00, 0x0F, 0xAC, IGTK_DATA_TYPE, 0x00, 0x00];
            assert_matches!(parse(&igtk_like), Err(nom::Err::Error(_)));

            // Also reject an unknown OUI when declared length is shorter than OUI + data_type.
            let unknown_like = [TYPE, len, 0x01, 0x02, 0x03, 0x04];
            assert_matches!(parse(&unknown_like), Err(nom::Err::Error(_)));
        }
    }

    #[test]
    fn test_parse_truncated_gtk_kde_rejected() {
        for data_len in 0..GTK_FIXED_LEN {
            let mut buf =
                vec![TYPE, (HDR_OUI_TYPE_LEN + data_len) as u8, 0x00, 0x0F, 0xAC, GTK_DATA_TYPE];
            buf.resize(buf.len() + data_len, 0);
            assert_matches!(parse(&buf), Err(nom::Err::Error(_)));
        }
    }

    #[test]
    fn test_parse_empty_gtk_kde() {
        let buf = [
            TYPE,
            (HDR_OUI_TYPE_LEN + GTK_FIXED_LEN) as u8,
            0x00,
            0x0F,
            0xAC,
            GTK_DATA_TYPE,
            0x05,
            0x00,
        ];
        let (_, element) = parse(&buf).expect("expected empty GTK KDE to parse");
        assert_eq!(
            element,
            Element::Gtk(
                Header { type_: TYPE, len: 6, oui: Oui::DOT11, data_type: GTK_DATA_TYPE },
                Gtk { info: GtkInfo(0x05), gtk: &[] },
            )
        );
    }

    #[cfg(feature = "pmf")]
    #[test]
    fn test_parse_truncated_igtk_kde_rejected() {
        for data_len in 0..IGTK_FIXED_LEN {
            let mut buf =
                vec![TYPE, (HDR_OUI_TYPE_LEN + data_len) as u8, 0x00, 0x0F, 0xAC, IGTK_DATA_TYPE];
            buf.resize(buf.len() + data_len, 0);
            assert_matches!(parse(&buf), Err(nom::Err::Error(_)));
        }
    }

    #[cfg(feature = "pmf")]
    #[test]
    fn test_parse_empty_igtk_kde() {
        let buf = [
            TYPE,
            (HDR_OUI_TYPE_LEN + IGTK_FIXED_LEN) as u8,
            0x00,
            0x0F,
            0xAC,
            IGTK_DATA_TYPE,
            0x04,
            0x00,
            1,
            2,
            3,
            4,
            5,
            6,
        ];
        let (_, element) = parse(&buf).expect("expected empty IGTK KDE to parse");
        assert_eq!(
            element,
            Element::Igtk(
                Header { type_: TYPE, len: 12, oui: Oui::DOT11, data_type: IGTK_DATA_TYPE },
                Igtk { id: 4, ipn: [1, 2, 3, 4, 5, 6], igtk: &[] },
            )
        );
    }
}
