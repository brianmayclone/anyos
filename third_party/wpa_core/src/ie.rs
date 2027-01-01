// Copyright 2018, 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::organization::Oui;
use crate::protection::SecurityContext;
use thiserror::Error;

#[path = "connectivity/wlan/lib/common/rust/src/ie/fields.rs"]
mod fields;
#[cfg(feature = "owe")]
#[path = "connectivity/wlan/lib/common/rust/src/ie/id.rs"]
mod id;
#[cfg(feature = "owe")]
#[path = "connectivity/wlan/lib/common/rust/src/ie/owe_transition.rs"]
pub(crate) mod owe_transition;
#[path = "connectivity/wlan/lib/common/rust/src/ie/parse.rs"]
mod parse;
#[cfg(feature = "owe")]
#[path = "connectivity/wlan/lib/common/rust/src/ie/reader.rs"]
mod reader;
#[path = "connectivity/wlan/lib/common/rust/src/ie/rsn/mod.rs"]
pub mod rsn;
#[path = "connectivity/wlan/lib/common/rust/src/ie/wpa/mod.rs"]
pub mod wpa;

pub(crate) use fields::RsnxeOctet1;
#[cfg(feature = "owe")]
pub(crate) use id::{ExtendedId, Id, IeType};
#[cfg(feature = "owe")]
pub(crate) use parse::parse_diffie_hellman_param;
use parse::parse_rsnxe;
#[cfg(feature = "owe")]
pub(crate) use reader::IeSummaryIter;
use rsn::{
    akm::{self, PSK},
    cipher,
    rsne::ID as RSN,
};
#[cfg(feature = "owe")]
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned};

#[cfg(feature = "owe")]
#[repr(C, packed)]
#[derive(IntoBytes, KnownLayout, FromBytes, Immutable, Unaligned)]
pub struct Header {
    pub id: Id,
    pub body_len: u8,
}

pub const VENDOR: u8 = 221;
pub const RSNXE: u8 = 244;
pub const WPA_TYPE: [u8; 4] = [0, 0x50, 0xf2, wpa::VENDOR_SPECIFIC_TYPE];

#[cfg(feature = "wpa3")]
const H2E_RSNXE: RsnxeOctet1 = RsnxeOctet1(0).with_sae_hash_to_element(true);

#[cfg(feature = "wpa3")]
impl RsnxeOctet1 {
    // The station advertises exactly one capabilities octet.
    pub(crate) const fn station_ie(self) -> [u8; 3] {
        [RSNXE, 1, self.0]
    }
}

// Elements carried in EAPOL message 2. WPA1 needs 24 bytes. SAE can use a 22-byte RSNE,
// a two-byte count and one PMKID inside it, then the three-byte H2E RSNXE.
pub(crate) const MAX_STATION_IES_LEN: usize =
    if cfg!(feature = "wpa3") { 22 + 2 + 16 + 3 } else { 24 };
#[cfg(feature = "wpa3")]
pub(crate) type StationIes = arrayvec::ArrayVec<u8, MAX_STATION_IES_LEN>;

// RFC 8110 section 4.3. The extra association element contains the extension
// ID, a little-endian group number and the compact group 19 public key.
#[cfg(feature = "owe")]
pub(crate) const OWE_DH_BODY_LEN: u8 = 1 + 2 + 32;
#[cfg(feature = "owe")]
pub(crate) const OWE_REQUEST_LEN: usize =
    Mode::Owe.rsne().len() + size_of::<Header>() + OWE_DH_BODY_LEN as usize;

// An AP RSNE has up to 20 bytes outside its two selector lists, including
// capabilities, a zero PMKID count and the group management cipher. WPA1
// needs at most 18. Each selector is four bytes.
const MAX_AP_IE_LEN: usize = 20 + 2 * 4 * rsn::suite_selector::MAX_SUITES;

/// Exact AP elements from the selected BSS, including their ID and length.
#[derive(Clone)]
pub(crate) struct ApIes {
    ie: arrayvec::ArrayVec<u8, MAX_AP_IE_LEN>,
    xe: arrayvec::ArrayVec<u8, 18>,
}

impl ApIes {
    pub fn new(ie: &[u8], rsnxe: Option<&[u8]>) -> Result<Self, ConfigError> {
        Ok(Self {
            ie: ie.try_into().map_err(|_| ConfigError::MalformedIe)?,
            xe: rsnxe.unwrap_or_default().try_into().map_err(|_| ConfigError::InvalidRsnxe)?,
        })
    }

    pub fn ie(&self) -> &[u8] {
        &self.ie
    }

    pub fn rsnxe(&self) -> Option<&[u8]> {
        (!self.xe.is_empty()).then_some(&self.xe)
    }
}

/// A data cipher. Only [`Mode::Wpa2TkipGroup`] uses another one for the group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cipher {
    /// CCMP with a 128-bit temporal key.
    Ccmp128,
    /// Legacy TKIP with separate transmit and receive MIC keys.
    Tkip,
}

impl Cipher {
    pub(crate) const fn key_len(self) -> usize {
        match self {
            Self::Ccmp128 => 16,
            Self::Tkip => 32,
        }
    }

    const fn suite(self) -> u8 {
        match self {
            Self::Ccmp128 => cipher::CCMP_128,
            Self::Tkip => cipher::TKIP,
        }
    }
}

#[cfg(feature = "wpa3")]
impl crate::PweMethod {
    pub(crate) fn from_rsnxe(rsnxe: Option<&[u8]>) -> Self {
        let direct_hash_supported_by_peer = rsnxe
            .and_then(|xe| xe.get(2..))
            .and_then(|body| parse_rsnxe(body).rsnxe_octet_1)
            .is_some_and(|octet| octet.sae_hash_to_element());
        if direct_hash_supported_by_peer { Self::Direct } else { Self::Loop }
    }
}

/// The caller explicitly selects one mode. There is no fallback.
/// Reject any mode the driver does not support.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Mode {
    /// RSN with the PSK authentication suite.
    Wpa2(Cipher),
    /// Legacy WPA with a separate group key exchange.
    Wpa1(Cipher),
    /// WPA2-PSK with CCMP-128 for the station's own traffic and TKIP for
    /// group traffic, as APs send it that also admit WPA stations.
    Wpa2TkipGroup,
    /// WPA2-PSK, CCMP-128 and mandatory protected management frames.
    #[cfg(feature = "pmf")]
    Wpa2Pmf,
    /// WPA2-PSK-SHA256 (AKM 6), CCMP-128 and mandatory protected management frames.
    #[cfg(feature = "pmf")]
    Wpa2PmfSha256,
    /// WPA3-Personal (SAE, group 19), CCMP-128 and mandatory protected management frames.
    /// Use [`crate::Sae`] or [`crate::DriverSae`] to prepare the association.
    #[cfg(feature = "wpa3")]
    Wpa3(crate::PweMethod),
    /// Wi-Fi Enhanced Open (OWE, group 19), CCMP-128 and mandatory PMF.
    /// Prepare the request with [`crate::Owe`]. OWE does not authenticate the AP.
    #[cfg(feature = "owe")]
    Owe,
}

impl Mode {
    /// Return the negotiated pairwise cipher.
    #[must_use]
    pub const fn cipher(self) -> Cipher {
        match self {
            Self::Wpa1(c) | Self::Wpa2(c) => c,
            Self::Wpa2TkipGroup => Cipher::Ccmp128,
            #[cfg(feature = "pmf")]
            Self::Wpa2Pmf | Self::Wpa2PmfSha256 => Cipher::Ccmp128,
            #[cfg(feature = "wpa3")]
            Self::Wpa3(_) => Cipher::Ccmp128,
            #[cfg(feature = "owe")]
            Self::Owe => Cipher::Ccmp128,
        }
    }

    /// Return the negotiated cipher of group traffic.
    #[must_use]
    pub const fn group_cipher(self) -> Cipher {
        match self {
            Self::Wpa2TkipGroup => Cipher::Tkip,
            _ => self.cipher(),
        }
    }

    pub(crate) const fn legacy(self) -> bool {
        matches!(self, Self::Wpa1(_))
    }

    /// Whether the radio must enforce protected management frames, including
    /// BIP-CMAC-128 replay protection for group-addressed management frames.
    #[must_use]
    pub const fn requires_pmf(self) -> bool {
        !matches!(self, Self::Wpa1(_) | Self::Wpa2(_) | Self::Wpa2TkipGroup)
    }

    pub(crate) fn selected_cipher(self) -> cipher::Cipher {
        if let Self::Wpa1(c) = self {
            return cipher::Cipher { oui: Oui::MSFT, suite_type: c.suite() };
        }
        match self.cipher() {
            Cipher::Ccmp128 => cipher::CIPHER_CCMP_128,
            Cipher::Tkip => cipher::CIPHER_TKIP,
        }
    }

    pub(crate) fn selected_group_cipher(self) -> cipher::Cipher {
        match self {
            Self::Wpa2TkipGroup => cipher::CIPHER_TKIP,
            _ => self.selected_cipher(),
        }
    }

    pub(crate) const fn selected_akm(self) -> akm::Akm {
        match self {
            #[cfg(feature = "pmf")]
            Self::Wpa2PmfSha256 => akm::AKM_PSK_SHA256,
            #[cfg(feature = "wpa3")]
            Self::Wpa3(_) => akm::AKM_SAE,
            #[cfg(feature = "owe")]
            Self::Owe => akm::AKM_OWE,
            _ => akm::AKM_PSK,
        }
    }

    pub(crate) const fn rsn_capabilities(self) -> rsn::rsne::RsnCapabilities {
        // Set MFPC and MFPR together. Never copy other AP capabilities.
        rsn::rsne::RsnCapabilities(if self.requires_pmf() { 0xc0 } else { 0 })
    }

    const fn rsne(self) -> [u8; 22] {
        let c = self.cipher().suite();
        let g = self.group_cipher().suite();
        let akm = self.selected_akm().suite_type;
        let [lo, hi] = self.rsn_capabilities().0.to_le_bytes();
        [RSN, 20, 1, 0, 0, 15, 172, g, 1, 0, 0, 15, 172, c, 1, 0, 0, 15, 172, akm, lo, hi]
    }

    /// Base station WPA IE or RSNE alone, without any PMKID or RSN extension.
    /// For OWE, the association request also needs the per-attempt public key.
    #[must_use]
    pub fn station_ie(self) -> &'static [u8] {
        const fn wpa(c: u8) -> [u8; 24] {
            [
                VENDOR, 22, 0, 80, 242, 1, 1, 0, 0, 80, 242, c, 1, 0, 0, 80, 242, c, 1, 0, 0, 80,
                242, PSK,
            ]
        }
        const RSN_CCMP: [u8; 22] = Mode::Wpa2(Cipher::Ccmp128).rsne();
        const RSN_TKIP: [u8; 22] = Mode::Wpa2(Cipher::Tkip).rsne();
        const WPA_CCMP: [u8; 24] = wpa(Cipher::Ccmp128.suite());
        const WPA_TKIP: [u8; 24] = wpa(Cipher::Tkip.suite());
        match self {
            Self::Wpa2(Cipher::Ccmp128) => &RSN_CCMP,
            Self::Wpa2(Cipher::Tkip) => &RSN_TKIP,
            Self::Wpa2TkipGroup => &const { Mode::Wpa2TkipGroup.rsne() },
            Self::Wpa1(Cipher::Ccmp128) => &WPA_CCMP,
            Self::Wpa1(Cipher::Tkip) => &WPA_TKIP,
            #[cfg(feature = "pmf")]
            Self::Wpa2Pmf => &const { Mode::Wpa2Pmf.rsne() },
            #[cfg(feature = "pmf")]
            Self::Wpa2PmfSha256 => &const { Mode::Wpa2PmfSha256.rsne() },
            #[cfg(feature = "wpa3")]
            Self::Wpa3(_) => &const { Mode::Wpa3(crate::PweMethod::Loop).rsne() },
            #[cfg(feature = "owe")]
            Self::Owe => &const { Mode::Owe.rsne() },
        }
    }

    // H2E is the only station capability we advertise in an RSNXE.
    pub(crate) const fn supplicant_rsnxe(self) -> Option<RsnxeOctet1> {
        #[cfg(feature = "wpa3")]
        if let Self::Wpa3(crate::PweMethod::Direct) = self {
            return Some(H2E_RSNXE);
        }
        None
    }

    /// Base station security elements, including the H2E RSNXE when required.
    /// For driver SAE these are the bytes before any firmware PMKID insertion.
    /// [`crate::Association::station_ies`] includes the PMKID when enabled.
    /// For OWE use `Owe::association_ies` to include the Diffie-Hellman element.
    #[must_use]
    pub fn station_ies(self) -> &'static [u8] {
        #[cfg(feature = "wpa3")]
        if self.supplicant_rsnxe().is_some() {
            const H2E: [u8; 25] = {
                let mode = Mode::Wpa3(crate::PweMethod::Direct);
                let mut ies = [0; 25];
                let (rsne, rsnxe) = ies.split_at_mut(22);
                rsne.copy_from_slice(&mode.rsne());
                rsnxe.copy_from_slice(&H2E_RSNXE.station_ie());
                ies
            };
            return &H2E;
        }
        self.station_ie()
    }

    pub(crate) fn validate_rsnxe(self, rsnxe: Option<&[u8]>) -> Result<(), ConfigError> {
        if let Some(xe) = rsnxe {
            let [RSNXE, len, body @ ..] = xe else { return Err(ConfigError::InvalidRsnxe) };
            if self.legacy() || !(1..=16).contains(&body.len()) || usize::from(*len) != body.len() {
                return Err(ConfigError::InvalidRsnxe);
            }
            let rsnxe = parse_rsnxe(body);
            let octet = rsnxe.rsnxe_octet_1.ok_or(ConfigError::InvalidRsnxe)?;
            if usize::from(octet.field_length()) != rsnxe.remaining.len() {
                return Err(ConfigError::InvalidRsnxe);
            }
        }
        Ok(())
    }

    /// Check a complete, length-prefixed AP security IE and optional RSNXE.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::MalformedIe`] or [`ConfigError::InvalidRsnxe`] for
    /// invalid elements and [`ConfigError::UnsupportedMode`] for incompatible
    /// security parameters.
    pub fn validate_ap(self, ie: &[u8], rsnxe: Option<&[u8]>) -> Result<(), ConfigError> {
        SecurityContext { mode: self, ie, rsnxe }.negotiate().map(|_| ())
    }
}

/// A credential or AP configuration could not be used for association.
#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum ConfigError {
    /// The station and AP need distinct, nonzero unicast addresses.
    #[error("invalid station or AP address")]
    InvalidAddress,
    /// The advertised WPA or RSN element has an invalid length or layout.
    #[error("malformed WPA or RSN element")]
    MalformedIe,
    /// The AP and the requested mode have incompatible parameters.
    #[error("incompatible AP security parameters")]
    UnsupportedMode,
    /// The RSNXE is malformed or was supplied for WPA1.
    #[error("invalid RSN extension element")]
    InvalidRsnxe,
    /// A passphrase must contain 8–63 bytes of printable UTF-8.
    #[error("passphrase must contain 8–63 bytes of printable UTF-8")]
    InvalidPassphrase,
    /// The SSID is outside 1–32 bytes or differs from the PMK's binding.
    #[error("invalid SSID length or PMK binding")]
    InvalidSsid,
    /// The caller stopped key derivation before completion.
    #[error("key derivation cancelled")]
    Cancelled,
}
