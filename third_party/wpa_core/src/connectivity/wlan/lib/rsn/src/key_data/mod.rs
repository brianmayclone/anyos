// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

pub mod kde;

use crate::KeyType;
use crate::ie::ApIes;
use crate::ie::{RSNXE, rsn::rsne};
use crate::key::{exchange::Key, gtk::Gtk};
use crate::rsna::{NegotiatedProtection, ProtectionType};
use crate::rsna::{SecAssocUpdate, UpdateSink};
use crate::wlan_rsn::{Error, rsn_ensure};
#[cfg(feature = "pmf")]
use crate::{Igtk, rsna::IgtkSupport};
use nom::bytes::complete::take;
use nom::{IResult, Needed, Parser};

#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum Element<'a> {
    Gtk(kde::Header, kde::Gtk<'a>),
    #[cfg(feature = "pmf")]
    Igtk(kde::Header, kde::Igtk<'a>),
    Rsne(&'a [u8]),
    Rsnxe(&'a [u8]),
    LegacyWpa1(&'a [u8]),
    Padding,
    UnsupportedKde(kde::Header),
    UnsupportedIe,
}

fn peek_u8_at(index: usize) -> impl FnMut(&[u8]) -> IResult<&[u8], u8> {
    move |input: &[u8]| {
        if input.len() <= index {
            Err(nom::Err::Incomplete(Needed::new(index + 1)))
        } else {
            Ok((input, input[index]))
        }
    }
}

fn parse_ie(i0: &[u8]) -> IResult<&[u8], Element<'_>> {
    let (i1, id) = peek_u8_at(0).parse(i0)?;
    let (i2, len) = peek_u8_at(1).parse(i1)?;
    let (out, bytes) = take(2 + (len as usize)).parse(i2)?;
    // Preserve the complete element for byte-exact comparison to the AP.
    match id {
        rsne::ID => Ok((out, Element::Rsne(bytes))),
        RSNXE => Ok((out, Element::Rsnxe(bytes))),
        _ => Ok((out, Element::UnsupportedIe)),
    }
}

fn parse_element(input: &[u8]) -> IResult<&[u8], Element<'_>> {
    let (_, type_) = peek_u8_at(0).parse(input)?;
    match type_ {
        kde::TYPE => kde::parse(input),
        _ => parse_ie(input),
    }
}

// Walk one element at a time without allocating a list. An incomplete
// trailing element invalidates the whole message, even after a valid GTK.
fn extract_elements(mut key_data: &[u8]) -> impl Iterator<Item = Result<Element<'_>, Error>> {
    core::iter::from_fn(move || {
        if key_data.is_empty() {
            return None;
        }
        match parse_element(key_data) {
            Ok((rest, element)) => {
                key_data = rest;
                Some(Ok(element))
            }
            Err(_) => {
                key_data = &[];
                Some(Err(Error::InvalidKeyDataContent))
            }
        }
    })
}

pub struct GroupKeys {
    pub gtk: Gtk,
    #[cfg(feature = "pmf")]
    pub igtk: Option<Igtk>,
}

impl GroupKeys {
    pub fn install(self, update_sink: &mut UpdateSink) {
        update_sink.push(SecAssocUpdate::Key(Key::Gtk(self.gtk)));
        #[cfg(feature = "pmf")]
        if let Some(igtk) = self.igtk {
            update_sink.push(SecAssocUpdate::Key(Key::Igtk(igtk)));
        }
    }
}

// Shared by message 3 and the RSN group key handshake. Run only after
// verifying the MIC and, for encrypted data, completing key unwrap.
pub fn extract_key_data(
    key_data: &[u8],
    negotiated_protection: &NegotiatedProtection,
    ap_ies: &ApIes,
    kind: KeyType,
    key_rsc: u64,
) -> Result<Option<GroupKeys>, Error> {
    let mut gtk = None;
    #[cfg(feature = "pmf")]
    let mut igtk = None;
    let mut protection = None;
    let mut other = false;
    let mut rsnxe = None;
    for element in extract_elements(key_data) {
        match element? {
            Element::Gtk(_hdr, e) => {
                rsn_ensure!(
                    gtk.is_none() && negotiated_protection.protection_type == ProtectionType::Rsne,
                    Error::InvalidKeyDataContent,
                );
                gtk = Some(
                    Gtk::from_bytes(
                        e.gtk,
                        negotiated_protection.group_data,
                        e.info.key_id(),
                        key_rsc,
                    )
                    .map_err(|_| Error::InvalidKeyDataContent)?,
                );
            }
            #[cfg(feature = "pmf")]
            Element::Igtk(_hdr, e) => {
                rsn_ensure!(igtk.is_none(), Error::InvalidKeyDataContent);
                igtk = Some(
                    Igtk::from_kde(e, negotiated_protection.group_mgmt_cipher())
                        .map_err(|_| Error::InvalidKeyDataContent)?,
                );
            }
            // Reject a management key we cannot install, even when PMF is compiled out.
            Element::UnsupportedKde(hdr)
                if hdr.oui == crate::organization::Oui::DOT11
                    && matches!(hdr.data_type, kde::IGTK_DATA_TYPE | kde::BIGTK_DATA_TYPE) =>
            {
                return Err(Error::InvalidKeyDataContent);
            }
            // An AP for WPA and WPA2 stations repeats both of its elements to
            // a WPA2 station. Only the RSNE counts there.
            Element::LegacyWpa1(_)
                if negotiated_protection.protection_type == ProtectionType::Rsne =>
            {
                rsn_ensure!(!core::mem::replace(&mut other, true), Error::InvalidKeyDataContent);
            }
            Element::Rsne(e) | Element::LegacyWpa1(e) => {
                rsn_ensure!(protection.replace(e).is_none(), Error::InvalidKeyDataContent);
            }
            Element::Rsnxe(e) => {
                rsn_ensure!(rsnxe.replace(e).is_none(), Error::InvalidKeyDataContent);
            }
            _ => (),
        }
    }
    // M3 must carry the AP's full protection. Group rekeys may omit it.
    if kind == KeyType::Pairwise || protection.is_some() || rsnxe.is_some() {
        rsn_ensure!(
            protection == Some(ap_ies.ie()) && rsnxe == ap_ies.rsnxe(),
            Error::InvalidKeyDataProtection
        );
    }
    #[cfg(feature = "pmf")]
    match (igtk.is_some(), negotiated_protection.igtk_support()) {
        (true, IgtkSupport::Unsupported) | (false, IgtkSupport::Required) => {
            return Err(Error::InvalidKeyDataContent);
        }
        _ => (),
    }

    // WPA1 supplies its GTK separately in the group handshake.
    if negotiated_protection.protection_type == ProtectionType::LegacyWpa1 {
        return Ok(None);
    }
    let gtk = gtk.ok_or(Error::InvalidKeyDataContent)?;
    Ok(Some(GroupKeys {
        gtk,
        #[cfg(feature = "pmf")]
        igtk,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Association, Cipher, Mode, Pmk};
    use alloc::vec::Vec;

    fn elements(data: &[u8]) -> Result<Vec<Element<'_>>, Error> {
        extract_elements(data).collect()
    }

    #[test]
    fn test_no_padding() {
        #[rustfmt::skip]
        let buf = [
            10, 14, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, // Unsupported IE
        ];
        let result = elements(&buf);
        assert!(result.is_ok(), "Error: {:?}", result);

        let elements = result.unwrap();
        assert_eq!(elements.len(), 1);
        assert_eq!(elements.into_iter().next(), Some(Element::UnsupportedIe));
    }

    #[test]
    fn test_single_padding_byte() {
        #[rustfmt::skip]
        let buf = [
            10, 13, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, // Unsupported IE
            0xDD, // 1 byte padding
        ];
        let result = elements(&buf);
        assert!(result.is_ok(), "Error: {:?}", result);

        let elements = result.unwrap();
        assert_eq!(elements.len(), 2);

        for e in elements {
            assert!(matches!(e, Element::UnsupportedIe | Element::Padding));
        }
    }

    #[test]
    fn test_long_padding() {
        #[rustfmt::skip]
        let buf = [
            20, 6, 1, 2, 3, 4, 5, 6, // Unsupported IE
            0xdd, 0, 0, 0, 0, 0, 0, 0, // 8 bytes padding
        ];
        let result = elements(&buf);
        assert!(result.is_ok(), "Error: {:?}", result);

        let elements = result.unwrap();
        assert_eq!(elements.len(), 2);

        for e in elements {
            assert!(matches!(e, Element::UnsupportedIe | Element::Padding));
        }
    }

    #[test]
    fn test_gtk() {
        #[rustfmt::skip]
        let buf = [
            // GTK KDE
            0xDD,
            14, // Length
            0x00, 0x0F, 0xAC, // OUI
            1, // Data Type
            5, // GTK Info
            0, // Reserved
            1, 2, 3, 4, 5, 6, 7, 8, // GTK (8 bytes)
        ];
        let result = elements(&buf);
        assert!(result.is_ok(), "Error: {:?}", result);

        let elements = result.unwrap();
        assert_eq!(elements.len(), 1);

        let [Element::Gtk(_, kde)] = &elements[..] else { panic!("expected GTK") };
        assert_eq!(kde.info.key_id(), 1);
        assert_eq!(kde.gtk, &[1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn test_long_gtk() {
        #[rustfmt::skip]
        let mut buf = [
            // GTK KDE
            0xDD,
            22, // Length
            0x00, 0x0F, 0xAC, // OUI
            1, // Data Type
            200, // GTK Info
            0, // Reserved
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, // GTK (16 bytes)
        ];
        // f33 accepted 200 as GTK Info. The PSK profile checks the
        // reserved bits and the entire reserved byte before taking the key.
        assert!(elements(&buf).is_err());
        buf[6] = 0;
        buf[7] = 1;
        assert!(elements(&buf).is_err());
        buf[7] = 0;
        let elements = elements(&buf).unwrap();
        let [Element::Gtk(_, kde)] = &elements[..] else { panic!("expected GTK") };
        assert_eq!(kde.info.key_id(), 0);
        assert_eq!(kde.gtk, &buf[8..]);
    }

    #[test]
    fn test_parse_legacy_wpa() {
        #[rustfmt::skip]
        let buf = [
            // MSFT Vendor IE
            0xdd, 0x16, 0x00, 0x50, 0xf2,
            // WPA header
            0x01, 0x01, 0x00,
            // Multicast cipher
            0x00, 0x50, 0xf2, 0x02,
            // Unicast cipher list
            0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
            // AKM list
            0x01, 0x00, 0x00, 0x50, 0xf2, 0x02,
        ];
        assert_eq!(elements(&buf).unwrap(), [Element::LegacyWpa1(&buf)]);
    }

    #[test]
    fn test_parse_rsnxe() {
        let buf = [244, 1, 0x20];
        assert_eq!(elements(&buf).unwrap(), [Element::Rsnxe(&buf)]);
    }

    #[test]
    fn an_rsne_counts_beside_the_element_for_wpa_stations() {
        let mode = Mode::Wpa2(Cipher::Ccmp128);
        let rsne = mode.station_ie();
        let wpa = Mode::Wpa1(Cipher::Tkip).station_ie();
        let ap = Association::new(mode, [2; 6], [4; 6], Pmk::new([0; 32]), rsne, None).unwrap();
        let cfg = ap.ptksa.config();
        let mut gtk = [0xa5; 24];
        gtk[..8].copy_from_slice(&[kde::TYPE, 22, 0, 15, 172, 1, 1, 0]);
        let extract = |parts: &[&[u8]]| {
            let kind = KeyType::Pairwise;
            extract_key_data(&parts.concat(), &cfg.protection, &cfg.ap_ies, kind, 0)
        };
        for parts in [&[rsne, &gtk[..]][..], &[rsne, wpa, &gtk], &[wpa, rsne, &gtk]] {
            assert!(extract(parts).unwrap().is_some());
        }
        let mut changed = rsne.to_vec();
        *changed.last_mut().unwrap() ^= 0x80;
        for parts in [
            &[wpa, &gtk[..]][..],
            &[rsne, wpa, wpa, &gtk],
            &[rsne, rsne, wpa, &gtk],
            &[&changed, wpa, &gtk],
        ] {
            assert!(extract(parts).is_err());
        }
    }

    #[test]
    fn short_kde_cannot_borrow_bytes_past_its_length() {
        let mode = Mode::Wpa2(Cipher::Ccmp128);
        let ap = Association::new(mode, [2; 6], [4; 6], Pmk::new([0; 32]), mode.station_ie(), None)
            .unwrap();
        let cfg = ap.ptksa.config();
        // The buffer always contains a complete GTK. Limit the declared
        // element to a partial OUI, selector, GTK header or key instead.
        let mut kde = [0xa5; 24];
        kde[..8].copy_from_slice(&[kde::TYPE, 22, 0, 15, 172, 1, 1, 0]);
        let gtk = extract_key_data(&kde, &cfg.protection, &cfg.ap_ies, KeyType::Group, 0)
            .unwrap()
            .unwrap();
        use crate::key::Tk;
        assert_eq!((gtk.gtk.key_id(), gtk.gtk.identity.tk()), (1, &kde[8..]));
        for declared in 0..22 {
            kde[1] = declared;
            assert!(matches!(
                extract_key_data(&kde, &cfg.protection, &cfg.ap_ies, KeyType::Group, 0),
                Err(Error::InvalidKeyDataContent)
            ));
        }
    }
}
