// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

pub mod esssa;

use crate::ConfigError;
use crate::buffer_writer::BufferWriter;
use crate::eapol;
use crate::ie::RsnxeOctet1;
use crate::ie::rsn::akm::{self, Akm};
#[cfg(feature = "pmf")]
use crate::ie::rsn::cipher::CIPHER_BIP_CMAC_128;
use crate::ie::rsn::cipher::{CCMP_128, Cipher, TKIP};
use crate::ie::rsn::rsne::{RsnCapabilities, Rsne};
use crate::ie::wpa::WpaIe;
use crate::key::exchange::{self, Key};
use crate::wlan_rsn::integrity::{self, integrity_algorithm};
use crate::wlan_rsn::keywrap::{self, keywrap_algorithm};
use crate::wlan_rsn::{Error, ProtectionInfo, rsn_ensure};
use arrayvec::ArrayVec;
use zerocopy::SplitByteSlice;
use zeroize::Zeroizing;

#[derive(Debug, Clone, PartialEq)]
pub enum ProtectionType {
    LegacyWpa1,
    Rsne,
}

#[cfg(feature = "pmf")]
#[derive(Debug)]
pub enum IgtkSupport {
    Unsupported,
    Capable,
    Required,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NegotiatedProtection {
    pub group_data: Cipher,
    pub pairwise: Cipher,
    pub group_mgmt: Option<Cipher>,
    pub akm: Akm,
    pub mic_size: u16,
    pub protection_type: ProtectionType,
    // Some networks carry RSN capabilities.
    // To construct a valid RSNE, these capabilities must be tracked.
    caps: Option<RsnCapabilities>,
    pub rsnxe: Option<RsnxeOctet1>,
}

impl NegotiatedProtection {
    pub fn from_protection(protection: &ProtectionInfo) -> Result<Self, ConfigError> {
        match protection {
            ProtectionInfo::Rsne { rsne, rsnxe } => Self::from_rsne(rsne, *rsnxe),
            ProtectionInfo::LegacyWpa(wpa) => Self::from_legacy_wpa(wpa),
        }
    }

    pub fn key_descriptor(&self) -> eapol::KeyDescriptor {
        match self.protection_type {
            ProtectionType::LegacyWpa1 => eapol::KeyDescriptor::LEGACY_WPA1,
            ProtectionType::Rsne => eapol::KeyDescriptor::IEEE802DOT11,
        }
    }

    pub fn key_descriptor_version(&self) -> u16 {
        derive_key_descriptor_version(self.key_descriptor(), self)
    }

    // Some WPA1 authenticators expect the negotiated key length in replies.
    pub fn reply_key_len(&self, request_key_len: u16) -> u16 {
        match self.protection_type {
            ProtectionType::LegacyWpa1 => request_key_len,
            ProtectionType::Rsne => 0,
        }
    }

    pub fn integrity_algorithm(&self) -> Result<&'static dyn integrity::Algorithm, Error> {
        integrity_algorithm(self.key_descriptor_version(), &self.akm)
            .ok_or(Error::UnknownIntegrityAlgorithm)
    }

    pub fn keywrap_algorithm(&self) -> Result<&'static dyn keywrap::Algorithm, Error> {
        keywrap_algorithm(self.key_descriptor_version(), &self.akm)
            .ok_or(Error::UnknownKeywrapAlgorithm)
    }

    /// Validates this RSNE contains only one of each cipher type and only one AKM with
    /// a defined number of MIC bytes, and produces a corresponding negotiated protection scheme.
    pub fn from_rsne(rsne: &Rsne, rsnxe: Option<RsnxeOctet1>) -> Result<Self, ConfigError> {
        rsne.ensure_valid_s_rsne()?;
        let akm = rsne.akm_suites[0];
        let mic_size = akm.mic_bytes().ok_or(ConfigError::UnsupportedMode)?;

        Ok(Self {
            group_data: rsne.group_data_cipher_suite,
            pairwise: rsne.pairwise_cipher_suites[0],
            group_mgmt: rsne.group_mgmt_cipher_suite,
            akm,
            mic_size,
            protection_type: ProtectionType::Rsne,
            caps: rsne.rsn_capabilities,
            rsnxe,
        })
    }

    /// Validates that this WPA1 element contains only one of each cipher type and one AKM, and
    /// produces a corresponding negotiated protection scheme.
    pub fn from_legacy_wpa(wpa: &WpaIe) -> Result<Self, ConfigError> {
        if wpa.unicast_cipher_list.len() != 1 || wpa.akm_list.len() != 1 {
            return Err(ConfigError::UnsupportedMode);
        }
        let akm = wpa.akm_list[0];
        let mic_size = akm.mic_bytes().ok_or(ConfigError::UnsupportedMode)?;
        let group_data = wpa.multicast_cipher;
        let pairwise = wpa.unicast_cipher_list[0];
        Ok(Self {
            group_data,
            pairwise,
            group_mgmt: None,
            akm,
            mic_size,
            protection_type: ProtectionType::LegacyWpa1,
            caps: None,
            rsnxe: None,
        })
    }

    /// Converts this `NegotiatedProtection` into a `ProtectionInfo` that may be written into 802.11
    /// frames.
    #[cfg(any(feature = "wpa3", test))]
    pub fn to_full_protection(&self) -> ProtectionInfo {
        match self.protection_type {
            ProtectionType::Rsne => ProtectionInfo::Rsne {
                rsne: Rsne {
                    group_data_cipher_suite: self.group_data,
                    pairwise_cipher_suites: [self.pairwise].into_iter().collect(),
                    group_mgmt_cipher_suite: self.group_mgmt,
                    akm_suites: [self.akm].into_iter().collect(),
                    rsn_capabilities: self.caps,
                    version: crate::ie::rsn::rsne::VERSION,
                    #[cfg(feature = "wpa3")]
                    pmkids: ArrayVec::new(),
                },
                rsnxe: self.rsnxe,
            },
            ProtectionType::LegacyWpa1 => ProtectionInfo::LegacyWpa(WpaIe {
                multicast_cipher: self.group_data,
                unicast_cipher_list: [self.pairwise].into_iter().collect(),
                akm_list: [self.akm].into_iter().collect(),
            }),
        }
    }

    #[cfg(feature = "pmf")]
    pub fn igtk_support(&self) -> IgtkSupport {
        match &self.caps {
            Some(caps) => {
                if caps.mgmt_frame_protection_req() {
                    IgtkSupport::Required
                } else if caps.mgmt_frame_protection_cap() {
                    IgtkSupport::Capable
                } else {
                    IgtkSupport::Unsupported
                }
            }
            None => IgtkSupport::Unsupported,
        }
    }

    #[cfg(feature = "pmf")]
    pub fn group_mgmt_cipher(&self) -> Cipher {
        // IEEE Std. 802.11-2016 9.4.2.25.2: BIP_CMAC_128 is the default if not specified.
        self.group_mgmt.unwrap_or(CIPHER_BIP_CMAC_128)
    }
}

/// Wraps an EAPOL key frame to enforce successful decryption before the frame can be used.
pub struct EncryptedKeyData<B: SplitByteSlice>(eapol::KeyFrameRx<B>);

impl<B: SplitByteSlice> EncryptedKeyData<B> {
    /// Yields a tuple of the captured EAPOL Key frame and its decrypted key data if decryption
    /// was successful. Otherwise, an Error is returned.
    pub fn decrypt<'a>(
        self,
        kek: &[u8; 16],
        protection: &NegotiatedProtection,
        out: &'a mut [u8],
    ) -> Result<(eapol::KeyFrameRx<B>, &'a [u8]), Error> {
        let key_data = protection.keywrap_algorithm()?.unwrap_key(
            kek,
            &self.0.key_frame_fields.key_iv,
            &self.0.key_data[..],
            out,
        )?;
        Ok((self.0, key_data))
    }
}

/// Wraps an EAPOL key frame to enforce successful MIC verification before the frame can be used.
#[derive(Debug)]
pub struct WithUnverifiedMic<B: SplitByteSlice>(eapol::KeyFrameRx<B>);

impl<B: SplitByteSlice> WithUnverifiedMic<B> {
    /// Yields the captured EAPOL Key frame if the MIC was successfully verified.
    /// The Key frame is wrapped to enforce decryption of potentially encrypted key data.
    /// Returns an Error if the MIC is invalid.
    pub fn verify_mic(
        self,
        kck: &[u8],
        protection: &NegotiatedProtection,
    ) -> Result<UnverifiedKeyData<B>, Error> {
        // IEEE Std 802.11-2016, 12.7.2 h)
        // IEEE Std 802.11-2016, 12.7.2 b.6)
        let mic_bytes = protection.akm.mic_bytes().ok_or(Error::UnsupportedAkmSuite)?;
        rsn_ensure!(self.0.key_mic.len() == mic_bytes as usize, Error::InvalidMicSize);

        // The MIC covers the declared EAPOL PDU, excluding link-layer padding.
        let mut buf = Zeroizing::new([0u8; eapol::MAX_EAPOL_LEN]);
        let mut writer = BufferWriter::new(&mut buf[..]);
        self.0.write_into(true, &mut writer)?;
        let len = writer.written();
        let valid_mic =
            protection.integrity_algorithm()?.verify(kck, &buf[..len], &self.0.key_mic[..]);
        rsn_ensure!(valid_mic, Error::InvalidMic);

        if self.0.key_frame_fields.key_info().encrypted_key_data() {
            Ok(UnverifiedKeyData::Encrypted(EncryptedKeyData(self.0)))
        } else {
            Ok(UnverifiedKeyData::NotEncrypted(self.0))
        }
    }
}

/// MIC-verified EAPOL-Key data, still encrypted when required.
pub enum UnverifiedKeyData<B: SplitByteSlice> {
    Encrypted(EncryptedKeyData<B>),
    NotEncrypted(eapol::KeyFrameRx<B>),
}

/// EAPOL Key frames carried in this struct comply with IEEE Std 802.11-2016, 12.7.2.
/// Neither the Key Frame's MIC nor its key data were verified at this point.
#[derive(Debug)]
pub enum Dot11VerifiedKeyFrame<B: SplitByteSlice> {
    WithUnverifiedMic(WithUnverifiedMic<B>),
    WithoutMic(eapol::KeyFrameRx<B>),
}

impl<B: SplitByteSlice> Dot11VerifiedKeyFrame<B> {
    // None indicates no authenticated replay counter yet. Some(0) is a
    // real counter and subsequent frames must strictly increase it.
    pub fn from_frame(
        frame: eapol::KeyFrameRx<B>,
        protection: &NegotiatedProtection,
        key_replay_counter: Option<u64>,
    ) -> Result<Dot11VerifiedKeyFrame<B>, Error> {
        rsn_ensure!(
            matches!(
                frame.eapol_fields.version,
                eapol::ProtocolVersion::IEEE802DOT1X2001
                    | eapol::ProtocolVersion::IEEE802DOT1X2004
                    | eapol::ProtocolVersion::IEEE802DOT1X2010
            ),
            "unsupported EAPOL protocol version"
        );
        let info = frame.key_frame_fields.key_info();
        rsn_ensure!(
            frame.key_frame_fields.reserved_is_zero() && info.0 & 0xc000 == 0,
            "reserved fields must be zero"
        );
        rsn_ensure!(
            info.legacy_wpa1_key_id() == 0
                || (protection.protection_type == ProtectionType::LegacyWpa1
                    && info.key_type() == eapol::KeyType::GROUP_SMK),
            "key ID is reserved outside a WPA1 group key exchange"
        );

        // IEEE Std 802.11-2016, 12.7.2 a)
        // IEEE Std 802.1X-2010, 11.9
        let key_descriptor = frame.key_frame_fields.descriptor_type;
        rsn_ensure!(
            key_descriptor == protection.key_descriptor(),
            Error::InvalidKeyDescriptor(key_descriptor, protection.key_descriptor())
        );

        // IEEE Std 802.11-2016, 12.7.2 b.1)
        let frame_key_descriptor_version =
            frame.key_frame_fields.key_info().key_descriptor_version();
        let expected_version = derive_key_descriptor_version(key_descriptor, protection);
        rsn_ensure!(
            frame_key_descriptor_version == expected_version,
            Error::UnsupportedKeyDescriptorVersion(frame_key_descriptor_version)
        );

        // IEEE Std 802.11-2016, 12.7.2 b.2)
        // IEEE Std 802.11-2016, 12.7.2 b.4)
        match frame.key_frame_fields.key_info().key_type() {
            eapol::KeyType::PAIRWISE => {}
            eapol::KeyType::GROUP_SMK => {
                // IEEE Std 802.11-2016, 12.7.2 b.4 ii)
                rsn_ensure!(
                    !frame.key_frame_fields.key_info().install(),
                    Error::InvalidInstallBitGroupSmkHandshake
                );
            }
        }

        // IEEE Std 802.11-2016, 12.7.2 b.6)
        // IEEE Std 802.11-2016, 12.7.2 b.7)
        // MIC and Secure bit depend on specific key-exchange methods and can not be verified now.
        // More specifically, there are frames which can carry a MIC or secure bit but are required
        // to compute the PTK and/or GTK and thus cannot be verified up-front.

        // IEEE Std 802.11-2016, 12.7.2 b.8)
        rsn_ensure!(
            !frame.key_frame_fields.key_info().error(),
            Error::InvalidErrorBitAuthenticator
        );

        // IEEE Std 802.11-2016, 12.7.2 b.9)
        rsn_ensure!(
            !frame.key_frame_fields.key_info().request(),
            Error::InvalidRequestBitAuthenticator
        );

        // IEEE Std 802.11-2016, 12.7.2 b.10)
        // Encrypted key data is validated at the end once all other validations succeeded.

        // IEEE Std 802.11-2016, 12.7.2 b.11)
        rsn_ensure!(
            !frame.key_frame_fields.key_info().smk_message(),
            Error::SmkHandshakeNotSupported
        );

        // IEEE Std 802.11-2016, 12.7.2 c)
        if info.key_type() == eapol::KeyType::PAIRWISE {
            // Authenticator must use the pairwise cipher's key length.
            let tk_len: usize =
                protection.pairwise.tk_bytes().ok_or(Error::UnsupportedCipherSuite)?.into();
            rsn_ensure!(
                usize::from(frame.key_frame_fields.key_len.get()) == tk_len,
                Error::InvalidKeyLength(frame.key_frame_fields.key_len.get().into(), tk_len)
            );
        }

        if let Some(key_replay_counter) = key_replay_counter {
            // Authenticator must send messages with a strictly larger key replay counter.
            rsn_ensure!(
                frame.key_frame_fields.key_replay_counter.get() > key_replay_counter,
                Error::InvalidKeyReplayCounter(
                    frame.key_frame_fields.key_replay_counter.get(),
                    key_replay_counter
                )
            );
        }

        // IEEE Std 802.11-2016, 12.7.2
        // Encrypted Key Data bit requires MIC bit to be set for all 802.11 handshakes.
        if frame.key_frame_fields.key_info().encrypted_key_data() {
            rsn_ensure!(
                frame.key_frame_fields.key_info().key_mic(),
                Error::InvalidMicBitForEncryptedKeyData
            );
        }

        if frame.key_frame_fields.key_info().key_mic() {
            Ok(Dot11VerifiedKeyFrame::WithUnverifiedMic(WithUnverifiedMic(frame)))
        } else {
            Ok(Dot11VerifiedKeyFrame::WithoutMic(frame))
        }
    }

    /// CAUTION: Returns the underlying frame without verifying its MIC or encrypted key data if
    /// either one is present.
    /// Use this only for structural checks and dispatch.
    pub fn unsafe_get_raw(&self) -> &eapol::KeyFrameRx<B> {
        match self {
            Dot11VerifiedKeyFrame::WithUnverifiedMic(WithUnverifiedMic(frame)) => frame,
            Dot11VerifiedKeyFrame::WithoutMic(frame) => frame,
        }
    }
}

/// IEEE Std 802.11-2016, 12.7.2 b.1)
/// Key Descriptor Version is based on the negotiated AKM, Pairwise- and Group Cipher suite.
pub fn derive_key_descriptor_version(
    key_descriptor_type: eapol::KeyDescriptor,
    protection: &NegotiatedProtection,
) -> u16 {
    let akm = &protection.akm;
    let pairwise = &protection.pairwise;

    if !akm.has_known_algorithm() || !pairwise.has_known_usage() {
        return 0;
    }

    match akm.suite_type {
        akm::PSK => match key_descriptor_type {
            eapol::KeyDescriptor::IEEE802DOT11 | eapol::KeyDescriptor::LEGACY_WPA1 => {
                match pairwise.suite_type {
                    TKIP => 1,
                    CCMP_128 => 2,
                    _ => 0,
                }
            }
            _ => 0,
        },
        #[cfg(feature = "pmf")]
        akm::PSK_SHA256 => 3,
        // SAE and OWE use the AKM-defined descriptor version.
        _ => 0,
    }
}

/// Builds a KCK-signed EAPOL-Key Michael MIC Failure Report (IEEE 802.11-2020 12.7.2, 12.5.2.4).
pub(crate) fn create_michael_mic_failure_report(
    protection: &NegotiatedProtection,
    kck: &[u8],
    key_type: eapol::KeyType,
    replay_counter: u64,
) -> Result<eapol::KeyFrameBuf, Error> {
    let descriptor = protection.key_descriptor();
    let key_info = eapol::KeyInformation::default()
        .with_key_descriptor_version(protection.key_descriptor_version())
        .with_key_type(key_type)
        .with_key_mic(true)
        .with_secure(true)
        .with_error(true)
        .with_request(true);
    let frame = eapol::KeyFrameTx::new(
        eapol::ProtocolVersion::IEEE802DOT1X2001,
        eapol::KeyFrameFields::new(descriptor, key_info, 0, replay_counter, [0; 32], [0; 16], 0),
        &[],
        usize::from(protection.mic_size),
    )
    .serialize()?;
    let mic = exchange::compute_mic_from_buf(kck, protection, frame.unfinalized_buf())?;
    frame.finalize_with_mic(&mic[..]).map_err(Into::into)
}

// The association adapter consumes this update before EAPOL can begin.
#[cfg(feature = "owe")]
pub(crate) struct OwePublicKey {
    pub group_id: u16,
    pub key: [u8; 32],
}

pub enum SecAssocUpdate {
    TxEapolKeyFrame {
        frame: eapol::KeyFrameBuf,
        // Indicates whether we expect that our peer in the EAPOL exchange will send us a
        // response to this frame. If so, we must also schedule a timeout for the response.
        expect_response: bool,
    },
    Key(Key),
}

// At most M4, PTK, GTK and (when negotiated) IGTK per input.
pub const MAX_UPDATES: usize = if cfg!(feature = "pmf") { 4 } else { 3 };
pub type UpdateSink = ArrayVec<SecAssocUpdate, MAX_UPDATES>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mode;
    use crate::ie::rsn::{akm::AKM_PSK, cipher::CIPHER_CCMP_128, rsne};

    #[test]
    fn test_negotiated_protection_from_rsne() {
        let mode = Mode::Wpa2(crate::Cipher::Ccmp128);
        let (_, mut rsne) = rsne::from_bytes(mode.station_ie(), mode).unwrap();
        let protection =
            NegotiatedProtection::from_rsne(&rsne, None).expect("could not create negotiated RSNE");
        assert_eq!(protection.pairwise, CIPHER_CCMP_128);
        assert_eq!(protection.group_data, CIPHER_CCMP_128);
        assert_eq!(protection.akm, AKM_PSK);
        assert_eq!(usize::from(protection.mic_size), eapol::MIC_LEN);

        rsne.pairwise_cipher_suites.clear();
        NegotiatedProtection::from_rsne(&rsne, None).expect_err("missing pairwise cipher");
        rsne.pairwise_cipher_suites.push(CIPHER_CCMP_128);
        rsne.akm_suites.clear();
        NegotiatedProtection::from_rsne(&rsne, None).expect_err("missing AKM");
        rsne.akm_suites.push(AKM_PSK);
        rsne.akm_suites.push(AKM_PSK);
        NegotiatedProtection::from_rsne(&rsne, None).expect_err("multiple AKM suites");
    }
}
