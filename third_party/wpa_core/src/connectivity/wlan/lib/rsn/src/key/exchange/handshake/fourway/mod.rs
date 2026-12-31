// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

mod supplicant;

use crate::eapol;
use crate::ie::ApIes;
use crate::ie::rsn::pmkid;
use crate::rsna::{Dot11VerifiedKeyFrame, NegotiatedProtection, ProtectionType};
use crate::wlan_rsn::{Error, ProtectionInfo, rsn_ensure};
use crate::{ConfigError, Mode};
use zerocopy::SplitByteSlice;

pub use supplicant::Fourway;

type MacAddr = [u8; 6];

#[derive(Debug, PartialEq)]
pub enum MessageNumber {
    Message1 = 1,
    Message2 = 2,
    Message3 = 3,
    Message4 = 4,
}

/// Struct which carries EAPOL key frames which comply with IEEE Std 802.11-2016, 12.7.2 and
/// IEEE Std 802.11-2016, 12.7.6.
pub struct FourwayHandshakeFrame<B: SplitByteSlice>(Dot11VerifiedKeyFrame<B>);

impl<B: SplitByteSlice> FourwayHandshakeFrame<B> {
    pub fn from_verified(
        frame: Dot11VerifiedKeyFrame<B>,
        cfg: &Config,
        nonce: Option<&[u8]>,
    ) -> Result<FourwayHandshakeFrame<B>, Error> {
        // Safe: the raw frame is never exposed outside of this function.
        let raw_frame = frame.unsafe_get_raw();
        // The supplicant only receives messages 1 and 3.
        let msg_no = message_number(raw_frame);

        // Explicit validation based on the frame's message number.
        match msg_no {
            MessageNumber::Message1 => validate_message_1(raw_frame, cfg),
            MessageNumber::Message3 => validate_message_3(raw_frame, nonce),
            _ => return Err(Error::UnexpectedHandshakeMessage(msg_no.into())),
        }?;

        Ok(FourwayHandshakeFrame(frame))
    }

    pub fn get(self) -> Dot11VerifiedKeyFrame<B> {
        self.0
    }

    /// Returns the 4-Way Handshake's message number.
    fn message_number(&self) -> MessageNumber {
        // Safe: At this point the frame was validated to be a valid 4-Way Handshake frame.
        message_number(self.unsafe_get_raw())
    }
}

impl<B: SplitByteSlice> core::ops::Deref for FourwayHandshakeFrame<B> {
    type Target = Dot11VerifiedKeyFrame<B>;

    fn deref(&self) -> &Dot11VerifiedKeyFrame<B> {
        &self.0
    }
}

// Share the four-way configuration checks with scan-time validation.
pub(crate) fn negotiate(
    s_protection: &ProtectionInfo,
    a_protection: &ProtectionInfo,
) -> Result<NegotiatedProtection, ConfigError> {
    // Check that the supplicant protection is a subset of the authenticator protection.
    match (s_protection, a_protection) {
        (ProtectionInfo::Rsne { rsne: s_rsne, .. }, ProtectionInfo::Rsne { rsne: a_rsne, .. }) => {
            if !s_rsne.is_valid_subset_of(a_rsne)? {
                return Err(ConfigError::UnsupportedMode);
            }
        }
        // The station WPA IE is constructed from the selected AP suites.
        (ProtectionInfo::LegacyWpa(_), ProtectionInfo::LegacyWpa(_)) => (),
        _ => return Err(ConfigError::UnsupportedMode),
    }
    NegotiatedProtection::from_protection(s_protection)
}

#[derive(Clone)]
pub struct Config {
    pub s_addr: MacAddr,
    pub a_addr: MacAddr,
    // The portable mode supplies the static station bytes and driver cipher.
    pub mode: Mode,
    // Keep the selected suites and the exact AP bytes after negotiation.
    // Retaining both 16-entry suite lists for each peer would duplicate them.
    pub protection: NegotiatedProtection,
    pub ap_ies: ApIes,
    #[cfg(any(feature = "wpa3", feature = "owe"))]
    pub pmkid: Option<pmkid::Pmkid>,
    #[cfg(feature = "wpa3")]
    pub cached_ies: Option<crate::ie::StationIes>,
    #[cfg(feature = "wpa3")]
    pub pmksa_caching_supported: bool,
}

impl Config {
    pub fn new(
        s_addr: MacAddr,
        s_protection: &ProtectionInfo,
        a_addr: MacAddr,
        a_protection: &ProtectionInfo,
        mode: Mode,
        ap_ies: ApIes,
        #[cfg(feature = "wpa3")] pmksa_caching_supported: bool,
    ) -> Result<Self, ConfigError> {
        let protection = negotiate(s_protection, a_protection)?;
        Ok(Config {
            s_addr,
            a_addr,
            mode,
            protection,
            ap_ies,
            #[cfg(any(feature = "wpa3", feature = "owe"))]
            pmkid: None,
            #[cfg(feature = "wpa3")]
            cached_ies: None,
            #[cfg(feature = "wpa3")]
            pmksa_caching_supported,
        })
    }

    #[cfg(feature = "wpa3")]
    pub fn adopt_station_rsne(&mut self, ie: &[u8]) -> Result<(), ConfigError> {
        use crate::ie::rsn::rsne;
        let own = self.mode.station_ies();
        // The suites of the profile stand first and must match byte by byte.
        let suites = own.len().checked_sub(2).ok_or(ConfigError::UnsupportedMode)?;
        let pmf = self.mode.requires_pmf();
        // A driver never builds the RSNXE of hash-to-element here.
        if !pmf && !matches!(self.mode, Mode::Wpa2(_) | Mode::Wpa2TkipGroup)
            || own[0] != rsne::ID
            || self.mode.supplicant_rsnxe().is_some()
        {
            return Err(ConfigError::UnsupportedMode);
        }
        if ie.len() < suites || ie[0] != rsne::ID || usize::from(ie[1]) != ie.len() - 2 {
            return Err(ConfigError::MalformedIe);
        }
        if ie[2..suites] != own[2..suites] {
            return Err(ConfigError::UnsupportedMode);
        }
        match ie[suites..] {
            [] => {}
            // The driver may leave open whether it requires protection.
            [lo, _] | [lo, _, 0, 0] | [lo, _, 0, 0, 0, 0x0f, 0xac, 6]
                if pmf && lo & 0x82 == 0x80 => {}
            _ if pmf => return Err(ConfigError::UnsupportedMode),
            // Without pairwise keys or with protected management frames the
            // exchange would be another one.
            [lo, _] | [lo, _, 0, 0] if lo & 0xc2 == 0 => {}
            [_, _] | [_, _, _, _, ..] => return Err(ConfigError::UnsupportedMode),
            _ => return Err(ConfigError::MalformedIe),
        }
        let mut copy = crate::ie::StationIes::new();
        copy.try_extend_from_slice(ie).map_err(|_| ConfigError::MalformedIe)?;
        self.cached_ies = Some(copy);
        Ok(())
    }

    pub fn station_ies(&self) -> &[u8] {
        #[cfg(feature = "wpa3")]
        if let Some(ref ies) = self.cached_ies {
            return ies;
        }
        self.mode.station_ies()
    }
}

fn validate_message_1<B: SplitByteSlice>(
    frame: &eapol::KeyFrameRx<B>,
    cfg: &Config,
) -> Result<(), Error> {
    let key_info = frame.key_frame_fields.key_info();
    // IEEE Std 802.11-2016, 12.7.2 b.4)
    rsn_ensure!(!key_info.install(), Error::InvalidInstallBitValue(MessageNumber::Message1.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.5)
    rsn_ensure!(key_info.key_ack(), Error::InvalidKeyAckBitValue(MessageNumber::Message1.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.6)
    rsn_ensure!(!key_info.key_mic(), Error::InvalidKeyMicBitValue(MessageNumber::Message1.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.7)
    rsn_ensure!(!key_info.secure(), Error::InvalidSecureBitValue(MessageNumber::Message1.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.10)
    rsn_ensure!(
        !key_info.encrypted_key_data(),
        Error::InvalidEncryptedKeyDataBitValue(MessageNumber::Message1.into())
    );
    // IEEE Std 802.11-2016, 12.7.2 e)
    rsn_ensure!(
        !is_zero(&frame.key_frame_fields.key_nonce[..]),
        Error::InvalidNonce(MessageNumber::Message1.into())
    );
    // IEEE Std 802.11-2016, 12.7.2 f)
    // IEEE Std 802.11-2016, 12.7.6.2
    rsn_ensure!(
        is_zero(&frame.key_frame_fields.key_iv[..]),
        Error::InvalidIv(frame.eapol_fields.version, MessageNumber::Message1.into())
    );
    // IEEE Std 802.11-2016, 12.7.2 g)
    rsn_ensure!(
        frame.key_frame_fields.key_rsc.get() == 0,
        Error::InvalidRsc(MessageNumber::Message1.into())
    );

    // A PMKID KDE is optional. When present in SAE or OWE it must identify the
    // exchange with this AP, even on retries and before queue admission.
    if !frame.key_data.is_empty() {
        rsn_ensure!(
            cfg.protection.protection_type == ProtectionType::Rsne
                && frame.key_frame_fields.descriptor_type == eapol::KeyDescriptor::IEEE802DOT11,
            Error::InvalidKeyDataContent
        );
        let pmkid = frame
            .key_data
            .strip_prefix(&[221, 20, 0, 15, 172, 4])
            .ok_or(Error::InvalidKeyDataContent)?;
        pmkid::new(pmkid).map_err(|_| Error::InvalidKeyDataContent)?;
        #[cfg(any(feature = "wpa3", feature = "owe"))]
        if let Some(expected) = cfg.pmkid {
            rsn_ensure!(pmkid == expected, Error::InvalidKeyDataContent);
        }
    }

    // The first message of the Handshake is also required to carry a zeroed MIC.
    // Some routers however send messages without zeroing out the MIC beforehand.
    // To ensure compatibility with such routers, the MIC of the first message is
    // allowed to be set.
    Ok(())
}

fn validate_message_3<B: SplitByteSlice>(
    frame: &eapol::KeyFrameRx<B>,
    nonce: Option<&[u8]>,
) -> Result<(), Error> {
    let key_info = frame.key_frame_fields.key_info();
    // IEEE Std 802.11-2016, 12.7.2 b.4)
    rsn_ensure!(key_info.install(), Error::InvalidInstallBitValue(MessageNumber::Message3.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.5)
    rsn_ensure!(key_info.key_ack(), Error::InvalidKeyAckBitValue(MessageNumber::Message3.into()));
    // IEEE Std 802.11-2016, 12.7.2 b.6)
    rsn_ensure!(key_info.key_mic(), Error::InvalidKeyMicBitValue(MessageNumber::Message3.into()));
    // WPA1 message 3 is plaintext and may have the Secure bit set.
    if frame.key_frame_fields.descriptor_type == eapol::KeyDescriptor::LEGACY_WPA1 {
        rsn_ensure!(
            !key_info.encrypted_key_data(),
            Error::InvalidEncryptedKeyDataBitValue(MessageNumber::Message3.into())
        );
    } else {
        // IEEE Std 802.11-2016, 12.7.2 b.7)
        rsn_ensure!(
            key_info.secure(),
            Error::InvalidSecureBitValue(MessageNumber::Message3.into())
        );
        // IEEE Std 802.11-2016, 12.7.2 b.10)
        rsn_ensure!(
            key_info.encrypted_key_data(),
            Error::InvalidEncryptedKeyDataBitValue(MessageNumber::Message3.into())
        );
    }
    // IEEE Std 802.11-2016, 12.7.2 e)
    rsn_ensure!(
        !is_zero(&frame.key_frame_fields.key_nonce[..])
            && nonce.is_none_or(|expected| &frame.key_frame_fields.key_nonce[..] == expected),
        Error::InvalidNonce(MessageNumber::Message3.into())
    );
    // IEEE Std 802.11-2016, 12.7.2 f)
    // IEEE Std 802.11-2016, 12.7.6.4
    // IEEE 802.11-2016 requires a zeroed IV for 802.1X-2004+ and allows random ones for older
    // protocols. Some APs such as TP-Link violate this requirement and send non-zeroed IVs while
    // using 802.1X-2004. For compatibility, random IVs are allowed for 802.1X-2004.
    rsn_ensure!(
        frame.eapol_fields.version < eapol::ProtocolVersion::IEEE802DOT1X2010
            || is_zero(&frame.key_frame_fields.key_iv[..]),
        Error::InvalidIv(frame.eapol_fields.version, MessageNumber::Message3.into())
    );
    // IEEE Std 802.11-2016, 12.7.2 i) & j)
    // Key Data must not be empty.
    rsn_ensure!(!frame.key_data.is_empty(), Error::EmptyKeyData(MessageNumber::Message3.into()));

    Ok(())
}

fn message_number<B: SplitByteSlice>(rx_frame: &eapol::KeyFrameRx<B>) -> MessageNumber {
    // IEEE does not specify how to determine a frame's message number in the 4-Way Handshake
    // sequence. However, it's important to know a frame's message number to do further
    // validations. To derive the message number the key info field is used.
    // 4-Way Handshake specific EAPOL Key frame requirements:
    // IEEE Std 802.11-2016, 12.7.6.1

    // IEEE Std 802.11-2016, 12.7.6.2 & 12.7.6.4
    // Authenticator requires acknowledgement of all its sent frames.
    if rx_frame.key_frame_fields.key_info().key_ack() {
        // Authenticator only sends 1st and 3rd message of the handshake.
        // IEEE Std 802.11-2016, 12.7.2 b.4)
        // The third requires key installation while the first one doesn't.
        if rx_frame.key_frame_fields.key_info().install() {
            MessageNumber::Message3
        } else {
            MessageNumber::Message1
        }
    } else {
        // Supplicant only sends 2nd and 4th message of the handshake.
        // IEEE Std 802.11-2016, 12.7.2 b.7)
        // The fourth message is secured while the second one is not.
        if rx_frame.key_frame_fields.key_info().secure() {
            MessageNumber::Message4
        } else {
            MessageNumber::Message2
        }
    }
}

fn is_zero(slice: &[u8]) -> bool {
    slice.iter().all(|&x| x == 0)
}
