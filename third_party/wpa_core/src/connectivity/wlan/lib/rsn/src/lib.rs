// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::eapol;
use crate::ie::RsnxeOctet1;
use crate::ie::rsn::rsne::Rsne;
use crate::ie::wpa::WpaIe;
use crate::key::exchange::handshake::HandshakeMessageNumber;
use crate::key::exchange::handshake::fourway;
use crate::key::pmk::Ssid;
use crate::rsna::esssa::{Command, EssSa};
use crate::{Action, Association, Cipher, Disposition, Failure, KeyType, NonceSource, Submission};
#[cfg(feature = "owe")]
use crate::{
    Mode, OweError,
    rsna::{OwePublicKey, esssa::Ptksa},
};
use thiserror::Error;
use zerocopy::SplitByteSlice;

pub mod auth;
mod integrity;
pub mod key;
mod key_data;
mod keywrap;
mod prf;
pub mod rsna;

pub use crate::rsna::esssa::MichaelMicFailureOutcome;
pub use auth::psk;

pub(crate) struct Supplicant {
    esssa: EssSa,
    // Retain the network binding after discarding the association PMK.
    pub ssid: Option<Ssid>,
}

/// Any information (i.e. info elements) used to negotiate protection on an RSN.
#[derive(Debug, Clone, PartialEq)]
pub enum ProtectionInfo {
    Rsne { rsne: Rsne, rsnxe: Option<RsnxeOctet1> },
    LegacyWpa(WpaIe),
}

impl ProtectionInfo {
    pub fn from_rsne(rsne: Rsne) -> Self {
        Self::Rsne { rsne, rsnxe: None }
    }
}

// Association precedes construction of the portable supplicant. Keep the
// same OWE callbacks on the pending PTKSA for both initial joins and roams.
#[cfg(feature = "owe")]
impl Ptksa {
    pub fn initiate_owe(
        &mut self,
        source: &mut impl NonceSource,
    ) -> Result<OwePublicKey, OweError> {
        let Self::Uninitialized { cfg, owe } = self else {
            return Err(OweError::UnexpectedEvent);
        };
        if cfg.mode != Mode::Owe || owe.is_some() {
            return Err(OweError::UnexpectedEvent);
        }
        let mut auth_method = auth::Method::new_owe()?;
        let public_key = auth_method.initiate_owe(source)?;
        let auth::Method::Owe(data) = auth_method else {
            return Err(OweError::UnexpectedEvent);
        };
        *owe = Some(data);
        Ok(public_key)
    }

    pub fn on_owe_public_key_rx(&mut self, group: u16, public_key: &[u8]) -> Result<(), OweError> {
        let Self::Uninitialized { owe, .. } = self else {
            return Err(OweError::UnexpectedEvent);
        };
        let mut auth_method = auth::Method::Owe(owe.take().ok_or(OweError::UnexpectedEvent)?);
        auth_method.on_owe_public_key_rx(group, public_key)?;
        self.initialize(auth_method.take_pmk().ok_or(OweError::UnexpectedEvent)?);
        Ok(())
    }
}

impl Supplicant {
    /// WPA personal supplicant which supports 4-Way- and Group-Key Handshakes.
    pub fn new_wpa_personal(association: Association) -> Self {
        let Association { ptksa, ssid } = association;
        let esssa = EssSa::new(ptksa);
        Supplicant { esssa, ssid }
    }

    #[cfg(any(feature = "wpa3", feature = "owe"))]
    pub fn awaiting_pmk(&self) -> bool {
        matches!(self.esssa.ptksa, crate::rsna::esssa::Ptksa::Uninitialized { .. })
    }

    #[cfg(feature = "wpa3")]
    pub fn on_pmk_available(&mut self, pmk: &[u8; 32], pmkid: &[u8; 16]) -> &[u8] {
        self.esssa.on_pmk_available(auth::driver_pmk(pmk, pmkid));
        self.config().station_ies()
    }

    #[cfg(feature = "owe")]
    pub fn on_owe_public_key_rx(&mut self, group: u16, public_key: &[u8]) -> Result<(), OweError> {
        self.esssa.ptksa.on_owe_public_key_rx(group, public_key)
    }

    pub fn config(&self) -> &fourway::Config {
        self.esssa.ptksa.config()
    }

    pub fn is_established(&self) -> bool {
        self.esssa.is_established()
    }

    pub fn pending(&self) -> Option<Action<'_>> {
        match self.esssa.pending()? {
            Command::Tx(frame) => Some(Action::Transmit(frame)),
            Command::Key(key) => Some(Action::Install(key)),
            #[cfg(feature = "pmf")]
            Command::Igtk(index) => Some(Action::InstallIgtk(&self.esssa.igtksa[*index])),
        }
    }

    pub fn validate_for_queue<B: SplitByteSlice>(
        &self,
        frame: eapol::KeyFrameRx<B>,
    ) -> Result<(), Error> {
        self.esssa.validate_for_queue(frame)
    }

    pub fn on_eapol_frame<B: SplitByteSlice>(
        &mut self,
        frame: eapol::KeyFrameRx<B>,
        source: &mut impl NonceSource,
    ) -> Result<Disposition, Failure> {
        match self.esssa.on_eapol_frame(frame, source) {
            Ok(()) => Ok(Disposition::Accepted),
            Err(Error::Recovery(reason)) => Err(reason),
            Err(Error::InvalidKeyDataProtection) => Err(Failure::ProtectionMismatch),
            // Structural errors, unexpected messages, replayed counters and
            // unverifiable key data leave the current handshake in progress.
            Err(_) => Ok(Disposition::Discarded),
        }
    }

    pub fn on_eapol_conf(&mut self, result: Submission) -> Result<(), Failure> {
        self.esssa.on_eapol_conf(result)
    }

    pub fn on_rsna_retransmission_timeout(&mut self) -> bool {
        self.esssa.on_rsna_retransmission_timeout()
    }

    pub fn can_report_michael_mic_failure(&self, kind: KeyType) -> bool {
        let mode = self.config().mode;
        let cipher = match kind {
            KeyType::Pairwise => mode.cipher(),
            KeyType::Group => mode.group_cipher(),
        };
        self.esssa.pairwise_submitted && cipher == Cipher::Tkip
    }

    pub fn on_michael_mic_failure(&mut self, kind: KeyType) -> Result<(), Failure> {
        self.esssa.on_michael_mic_failure(kind)
    }
}

#[derive(Debug, Error)]
#[expect(
    clippy::enum_variant_names,
    reason = "Keep f33's error variants searchable by their upstream names"
)]
pub enum Error {
    #[error(transparent)]
    Recovery(#[from] crate::Failure),
    #[error("unsupported PRF bit size {}", _0)]
    InvalidBitSize(usize),
    #[error("error deriving PTK; invalid PMK")]
    PtkHierarchyInvalidPmkError,
    #[error("error deriving PTK; unsupported AKM suite")]
    PtkHierarchyUnsupportedAkmError,
    #[error("error deriving PTK; unsupported cipher suite")]
    PtkHierarchyUnsupportedCipherError,
    #[error("error deriving GTK; unsupported cipher suite")]
    GtkHierarchyUnsupportedCipherError,
    #[error("invalid key data")]
    InvalidKeyDataContent,
    #[error("invalid key data length; doesn't match with key data")]
    InvalidKeyDataLength,
    #[error("invalid key data; expected negotiated protection")]
    InvalidKeyDataProtection,
    #[error("unexpected message: {:?}", _0)]
    UnexpectedHandshakeMessage(HandshakeMessageNumber),
    #[error("invalid install bit value; message: {:?}", _0)]
    InvalidInstallBitValue(HandshakeMessageNumber),
    #[error("invalid key_ack bit value; message: {:?}", _0)]
    InvalidKeyAckBitValue(HandshakeMessageNumber),
    #[error("invalid key_mic bit value; message: {:?}", _0)]
    InvalidKeyMicBitValue(HandshakeMessageNumber),
    #[error("invalid secure bit value; message: {:?}", _0)]
    InvalidSecureBitValue(HandshakeMessageNumber),
    #[error("invalid encrypted_key_data bit value")]
    InvalidEncryptedKeyDataBitValue(HandshakeMessageNumber),
    #[error("invalid Nonce; expected to be non-zero")]
    InvalidNonce(HandshakeMessageNumber),
    #[error("invalid RSC; expected to be zero")]
    InvalidRsc(HandshakeMessageNumber),
    #[error("invalid key data; must not be zero")]
    EmptyKeyData(HandshakeMessageNumber),
    #[error("invalid IV; EAPOL protocol version: {:?}; message: {:?}", _0, _1)]
    InvalidIv(eapol::ProtocolVersion, HandshakeMessageNumber),
    #[error("unexpected Key Descriptor Type {:?}; expected {:?}", _0, _1)]
    InvalidKeyDescriptor(eapol::KeyDescriptor, eapol::KeyDescriptor),
    #[error("unsupported Key Descriptor Version: {:?}", _0)]
    UnsupportedKeyDescriptorVersion(u16),
    #[error("error, install bit set for Group-/SMK-Handshake")]
    InvalidInstallBitGroupSmkHandshake,
    #[error("error, Authenticator set request bit")]
    InvalidRequestBitAuthenticator,
    #[error("error, Authenticator set error bit")]
    InvalidErrorBitAuthenticator,
    #[error("encrypted_key_data bit requires MIC bit to be set")]
    InvalidMicBitForEncryptedKeyData,
    #[error("invalid key length {:?}; expected {:?}", _0, _1)]
    InvalidKeyLength(usize, usize),
    #[error("unsupported cipher suite")]
    UnsupportedCipherSuite,
    #[error("unsupported AKM suite")]
    UnsupportedAkmSuite,
    #[error("invalid MIC size")]
    InvalidMicSize,
    #[error("invalid MIC")]
    InvalidMic,
    #[error("cannot validate MIC; PTK not yet derived")]
    UnexpectedMic,
    #[error("invalid key replay counter {:?}; expected counter to be > {:?}", _0, _1)]
    InvalidKeyReplayCounter(u64, u64),
    #[error("error, SMK-Handshake is not supported")]
    SmkHandshakeNotSupported,
    #[error("unknown integrity algorithm for negotiated protection")]
    UnknownIntegrityAlgorithm,
    #[error("unknown keywrap algorithm for negotiated protection")]
    UnknownKeywrapAlgorithm,
    #[error("eapol error, {}", _0)]
    EapolError(#[from] eapol::Error),
    #[error("error, {}", _0)]
    GenericError(&'static str),
}

macro_rules! rsn_ensure {
    ($cond:expr, $err:literal) => {
        if !$cond {
            return Err(Error::GenericError($err));
        }
    };
    ($cond:expr, $err:expr $(,)?) => {
        if !$cond {
            return Err($err);
        }
    };
}

pub(crate) use rsn_ensure;

#[cfg(all(test, feature = "wpa3"))]
mod tests {
    use super::*;
    use crate::{DriverSae, Mode, PmksaCaching, PweMethod};

    // f33 rsna::test_util::get_wpa3_4whs_msg1 sends no PMKID KDE.
    fn get_wpa3_4whs_msg1(anonce: [u8; 32]) -> eapol::KeyFrameBuf {
        let msg1 = eapol::KeyFrameTx::new(
            eapol::ProtocolVersion::IEEE802DOT1X2004,
            eapol::KeyFrameFields::new(
                eapol::KeyDescriptor::IEEE802DOT11,
                eapol::KeyInformation(0x0088),
                16,
                1,
                anonce,
                [0u8; 16],
                0,
            ),
            &[],
            eapol::MIC_LEN,
        );
        msg1.serialize().unwrap().finalize_without_mic().expect("failed to construct 4whs msg 1")
    }

    #[test]
    fn supplicant_driver_sae_on_pmk_available() {
        for caching in [PmksaCaching::Enabled, PmksaCaching::Disabled] {
            let mode = Mode::Wpa3(PweMethod::Loop);
            let driver =
                DriverSae::new([2; 6], [4; 6], b"test", mode.station_ie(), None, caching).unwrap();
            let mut supplicant = Supplicant::new_wpa_personal(driver.association);
            let pmk = [0x11; 32];
            let pmkid = [0x22; 16];
            assert!(supplicant.awaiting_pmk());
            supplicant.on_pmk_available(&pmk, &pmkid);
            assert!(!supplicant.awaiting_pmk());

            let anonce = [0xaa; 32];
            let msg1 = get_wpa3_4whs_msg1(anonce);
            let msg1_frame = eapol::KeyFrameRx::parse(eapol::MIC_LEN, &msg1[..]).unwrap();
            let mut source = |nonce: &mut [u8; 32]| {
                nonce.fill(0xbb);
                Ok(())
            };
            assert_eq!(
                supplicant.on_eapol_frame(msg1_frame, &mut source),
                Ok(Disposition::Accepted)
            );
            let Some(Action::Transmit(msg2)) = supplicant.pending() else { panic!("missing M2") };
            let msg2 = eapol::KeyFrameRx::parse(eapol::MIC_LEN, msg2).unwrap();
            let raw_key_data = msg2.key_data;
            let pmksa_caching_supported = caching == PmksaCaching::Enabled;
            let expected_pmkids = if pmksa_caching_supported {
                &[&[1, 0][..], &pmkid[..]].concat()[..]
            } else {
                &[][..]
            };
            assert_eq!(&raw_key_data[mode.station_ie().len()..], expected_pmkids);
        }
    }
}

#[cfg(all(test, feature = "owe"))]
mod owe_tests {
    use super::*;

    const AP_PUBLIC_KEY: [u8; 32] = [
        0xa9, 0x8c, 0x47, 0xc5, 0xbd, 0xcf, 0x1d, 0x5e, 0x2c, 0x3c, 0x95, 0x8e, 0x10, 0xf3, 0x71,
        0x61, 0xc4, 0x61, 0x02, 0x13, 0x22, 0xb2, 0x95, 0xf6, 0xc7, 0x81, 0x1e, 0xf8, 0x14, 0xc6,
        0x03, 0x17,
    ];

    fn get_owe_supplicant() -> (Supplicant, OwePublicKey) {
        let mut association =
            Association::new_owe([2; 6], [4; 6], b"owe", Mode::Owe.station_ie(), None).unwrap();
        let public_key = association
            .ptksa
            .initiate_owe(&mut |out: &mut [u8; 32]| {
                out.fill(3);
                Ok(())
            })
            .expect("Failed to initiate OWE");
        (Supplicant::new_wpa_personal(association), public_key)
    }

    #[test]
    fn supplicant_initiate_owe_and_handle_public_key() {
        let (mut supplicant, OwePublicKey { group_id, key }) = get_owe_supplicant();
        assert_eq!(group_id, 19);
        assert_ne!(key, [0; 32]);
        assert!(supplicant.awaiting_pmk());
        supplicant
            .on_owe_public_key_rx(group_id, &AP_PUBLIC_KEY)
            .expect("Failed to handle OWE public key");
        assert!(!supplicant.awaiting_pmk());
        assert!(supplicant.config().pmkid.is_some());
        assert!(supplicant.pending().is_none());
        assert_eq!(
            supplicant.on_owe_public_key_rx(group_id, &AP_PUBLIC_KEY),
            Err(OweError::UnexpectedEvent)
        );
    }

    #[test]
    fn supplicant_handle_public_key_wrong_key_size() {
        let mut off_curve = AP_PUBLIC_KEY;
        off_curve[31] = 0x16;
        for public_key in [&AP_PUBLIC_KEY[..31], &off_curve[..]] {
            let (mut supplicant, OwePublicKey { group_id, .. }) = get_owe_supplicant();
            assert_eq!(
                supplicant.on_owe_public_key_rx(group_id, public_key),
                Err(OweError::InvalidPublicKey)
            );
            assert!(supplicant.awaiting_pmk());
            assert!(supplicant.pending().is_none());
        }
    }
}
