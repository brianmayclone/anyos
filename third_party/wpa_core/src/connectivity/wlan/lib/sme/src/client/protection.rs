// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::rsn::rsne::{self, Rsne};
use crate::ie::wpa::{self, WpaIe};
use crate::ie::{VENDOR, WPA_TYPE};
use crate::key::exchange::handshake::fourway;
use crate::organization::Oui;
use crate::rsna::NegotiatedProtection;
use crate::wlan_rsn::ProtectionInfo;
use crate::{ConfigError, Mode};
use ConfigError::{MalformedIe, UnsupportedMode};

// nom's verify predicates express unsupported suites and capabilities.
// Length, count and layout errors are malformed IEs.
fn ie_error(error: nom::Err<nom::error::Error<&[u8]>>) -> ConfigError {
    match error {
        nom::Err::Error(e) if e.code == nom::error::ErrorKind::Verify => UnsupportedMode,
        _ => MalformedIe,
    }
}

/// Context for authentication. The caller has selected the mode and
/// supplies the complete security elements from the target BSS.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SecurityContext<'a> {
    pub mode: Mode,
    pub ie: &'a [u8],
    pub rsnxe: Option<&'a [u8]>,
}

impl SecurityContext<'_> {
    /// Gets the authenticator and supplicant IEs for WPA1 from the associated BSS.
    fn authenticator_supplicant_ie(&self, body: &[u8]) -> Result<(WpaIe, WpaIe), ConfigError> {
        let body = body.strip_prefix(&WPA_TYPE).ok_or(UnsupportedMode)?;
        let (extra, a_wpa_ie) =
            wpa::from_bytes(body, self.mode.selected_cipher()).map_err(ie_error)?;
        // Some WPA1 APs append capabilities, but no-pairwise is incompatible.
        match extra {
            // Diagnose a complete incompatible capability before trailing data.
            [lo, _, ..] if lo & 2 != 0 => return Err(UnsupportedMode),
            [] | [_, _] => (),
            _ => return Err(MalformedIe),
        }
        let s_wpa_ie = a_wpa_ie.construct_s_wpa();
        Ok((a_wpa_ie, s_wpa_ie))
    }

    /// Gets the authenticator and supplicant RSNEs from the associated BSS.
    fn authenticator_supplicant_rsne(&self) -> Result<(Rsne, Rsne), ConfigError> {
        let (_, a_rsne) = rsne::from_bytes(self.ie, self.mode).map_err(ie_error)?;
        if let Some(mgmt) = a_rsne.group_mgmt_cipher_suite
            && (mgmt.oui != Oui::DOT11
                || !a_rsne.rsn_capabilities.is_some_and(|caps| caps.mgmt_frame_protection_cap()))
        {
            return Err(MalformedIe);
        }
        #[cfg(feature = "pmf")]
        if self.mode.requires_pmf()
            && (a_rsne.rsn_capabilities.is_none()
                || a_rsne
                    .group_mgmt_cipher_suite
                    .is_some_and(|c| c != crate::ie::rsn::cipher::CIPHER_BIP_CMAC_128))
        {
            return Err(UnsupportedMode);
        }
        #[cfg(feature = "wpa3")]
        if let Mode::Wpa3(method) = self.mode
            // An AP that offers both methods also takes the older one.
            && method == crate::PweMethod::Direct
            && method != crate::PweMethod::from_rsnxe(self.rsnxe)
        {
            return Err(UnsupportedMode);
        }
        let s_rsne = match self.mode {
            #[cfg(feature = "owe")]
            Mode::Owe => a_rsne.derive_owe_s_rsne()?,
            _ => a_rsne.derive_s_rsne(self.mode)?,
        };
        Ok((a_rsne, s_rsne))
    }

    pub fn authenticator_supplicant_protection(
        &self,
    ) -> Result<(ProtectionInfo, ProtectionInfo), ConfigError> {
        self.mode.validate_rsnxe(self.rsnxe)?;
        let [id, len, body @ ..] = self.ie else {
            return Err(MalformedIe);
        };
        if *len as usize != body.len() {
            return Err(MalformedIe);
        }
        match (self.mode, *id) {
            (Mode::Wpa1(_), VENDOR) => {
                let (a_wpa_ie, s_wpa_ie) = self.authenticator_supplicant_ie(body)?;
                Ok((ProtectionInfo::LegacyWpa(a_wpa_ie), ProtectionInfo::LegacyWpa(s_wpa_ie)))
            }
            (mode, rsne::ID) if !mode.legacy() => {
                let (a_rsne, s_rsne) = self.authenticator_supplicant_rsne()?;
                Ok((
                    ProtectionInfo::from_rsne(a_rsne),
                    ProtectionInfo::Rsne { rsne: s_rsne, rsnxe: self.mode.supplicant_rsnxe() },
                ))
            }
            _ => Err(UnsupportedMode),
        }
    }

    pub fn negotiate(&self) -> Result<NegotiatedProtection, ConfigError> {
        let protection = self.authenticator_supplicant_protection();
        let (a_protection, s_protection) = protection.as_ref().map_err(|&error| error)?;
        fourway::negotiate(s_protection, a_protection)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cipher;

    #[test]
    fn protection_from_wpa1_psk() {
        for cipher in [Cipher::Tkip, Cipher::Ccmp128] {
            let mode = Mode::Wpa1(cipher);
            let mut ie = mode.station_ie().to_vec();
            // Offer a second unicast choice. Only the selected cipher is used.
            ie.splice(14..14, [0, 0x50, 0xf2, if cipher == Cipher::Tkip { 4 } else { 2 }]);
            ie[1] += 4;
            ie[12] = 2;
            let ctx = SecurityContext { mode, ie: &ie, rsnxe: None };
            let (ap, station) = ctx.authenticator_supplicant_ie(&ie[2..]).unwrap();
            assert_eq!(ap.unicast_cipher_list.len(), 2);
            let (extra, expected) =
                wpa::from_bytes(&mode.station_ie()[6..], mode.selected_cipher()).unwrap();
            assert!(extra.is_empty());
            assert_eq!(station, expected);
        }
    }

    #[test]
    fn protection_from_wpa2_personal_psk() {
        for cipher in [Cipher::Tkip, Cipher::Ccmp128] {
            let mode = Mode::Wpa2(cipher);
            let mut ie = mode.station_ie().to_vec();
            // The authenticator's PMF capability and OCVC bit stay on the AP side.
            ie[20..22].copy_from_slice(&0x4080u16.to_le_bytes());
            let ctx = SecurityContext { mode, ie: &ie, rsnxe: None };
            let (ap, station) = ctx.authenticator_supplicant_rsne().unwrap();
            assert_eq!(ap.rsn_capabilities, Some(rsne::RsnCapabilities(0x4080)));
            let (_, expected) = rsne::from_bytes(mode.station_ie(), mode).unwrap();
            assert_eq!(station, expected);
        }
    }

    #[test]
    fn wpa1_capability_check_precedes_trailing_bytes() {
        let mode = Mode::Wpa1(Cipher::Tkip);
        let mut ie = mode.station_ie().to_vec();
        ie.extend_from_slice(&[2, 0, 0]);
        ie[1] += 3;
        assert_eq!(mode.validate_ap(&ie, None), Err(UnsupportedMode));
        ie[24] = 0;
        assert_eq!(mode.validate_ap(&ie, None), Err(MalformedIe));
        ie.truncate(25);
        ie[1] -= 2;
        ie[24] = 2;
        assert_eq!(mode.validate_ap(&ie, None), Err(MalformedIe));
    }

    #[test]
    fn station_protection_round_trips_without_ap_options() {
        for mode in [
            Mode::Wpa1(Cipher::Tkip),
            Mode::Wpa1(Cipher::Ccmp128),
            Mode::Wpa2(Cipher::Tkip),
            Mode::Wpa2(Cipher::Ccmp128),
            #[cfg(feature = "pmf")]
            Mode::Wpa2Pmf,
            #[cfg(feature = "pmf")]
            Mode::Wpa2PmfSha256,
            #[cfg(feature = "wpa3")]
            Mode::Wpa3(crate::PweMethod::Loop),
            #[cfg(feature = "wpa3")]
            Mode::Wpa3(crate::PweMethod::Direct),
            #[cfg(feature = "owe")]
            Mode::Owe,
        ] {
            let rsnxe = (!mode.legacy()).then_some(&[244, 2, 0x11, 0x80][..]);
            #[cfg(feature = "wpa3")]
            let rsnxe = if mode == Mode::Wpa3(crate::PweMethod::Direct) {
                Some(&[244, 2, 0x31, 0x80][..])
            } else {
                rsnxe
            };
            let ctx = SecurityContext { mode, ie: mode.station_ie(), rsnxe };
            let (ap, station) = ctx.authenticator_supplicant_protection().unwrap();
            let negotiated = NegotiatedProtection::from_protection(&station).unwrap();
            assert_eq!(negotiated.to_full_protection(), station);
            assert_eq!(negotiated, ctx.negotiate().unwrap());
            match station {
                ProtectionInfo::LegacyWpa(_) => assert_eq!(ap, station),
                ProtectionInfo::Rsne { rsnxe, .. } => {
                    assert_eq!(rsnxe, mode.supplicant_rsnxe());
                    assert!(matches!(ap, ProtectionInfo::Rsne { rsnxe: None, .. }));
                }
            }
        }
    }

    #[cfg(feature = "owe")]
    #[test]
    fn protection_from_owe() {
        let mode = Mode::Owe;
        let protection =
            SecurityContext { mode, ie: mode.station_ie(), rsnxe: None }.negotiate().unwrap();
        assert_eq!(protection.akm, crate::ie::rsn::akm::AKM_OWE);
        assert_eq!(protection.key_descriptor_version(), 0);
        assert_eq!(protection.mic_size, 16);
        assert!(matches!(protection.igtk_support(), crate::rsna::IgtkSupport::Required));
    }

    #[cfg(feature = "owe")]
    #[test]
    fn protection_from_owe_no_security_support_features() {
        let mut ie = Mode::Owe.station_ie().to_vec();
        ie[20] = 0;
        assert_eq!(Mode::Owe.validate_ap(&ie, None), Err(UnsupportedMode));
    }
}
