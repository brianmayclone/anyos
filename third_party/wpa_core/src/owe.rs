//! Portable association interface for the f33 OWE client.
use crate::driver::state::{initiate_owe, parse_diffie_hellman_param_from_ies};
use crate::ie::OWE_REQUEST_LEN;
use crate::{Association, ConfigError, NonceSource};

/// Failure during an Opportunistic Wireless Encryption exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OweError {
    /// Invalid network parameters or incompatible security elements.
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// The CSPRNG failed or did not supply a usable private scalar.
    #[error("failed to obtain OWE entropy")]
    Entropy,
    /// Only group 19 (P-256) is supported.
    #[error("unsupported OWE group")]
    UnsupportedGroup,
    /// The peer sent an invalid or reflected public key.
    #[error("invalid OWE public key")]
    InvalidPublicKey,
    /// A required association response element was missing, duplicated or malformed.
    #[error("invalid OWE association response")]
    InvalidResponse,
    /// The association response came from a different BSSID.
    #[error("unexpected OWE peer")]
    UnexpectedBssid,
    /// A handshake event arrived in the wrong state or produced an unexpected update.
    #[error("unexpected OWE event")]
    UnexpectedEvent,
}

/// A single Wi-Fi Enhanced Open association attempt using OWE group 19.
///
/// The client and AP exchange fresh Diffie-Hellman public keys during
/// association. This encrypts the link without authenticating the AP.
/// Use a new attempt for every association, including a retry after failure.
/// Dropping the attempt discards the private key.
pub struct Owe {
    pub(crate) association: Association,
    request: [u8; OWE_REQUEST_LEN],
}

impl Owe {
    /// Validate the target and generate a fresh P-256 key using the caller's CSPRNG.
    /// Supply the exact SSID, complete advertised RSNE and optional RSNXE.
    ///
    /// # Errors
    ///
    /// Returns [`OweError::Config`] for an invalid target or incompatible
    /// advertisement, or [`OweError::Entropy`] if key generation fails.
    pub fn new(
        station: [u8; 6],
        peer: [u8; 6],
        ssid: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        source: &mut impl NonceSource,
    ) -> Result<Self, OweError> {
        let mut association = Association::new_owe(station, peer, ssid, ap_ie, rsnxe)?;
        let request = initiate_owe(&mut association, source)?;
        Ok(Self { association, request })
    }

    /// Complete security elements for this (re)association request.
    /// The RSNE is followed by the Diffie-Hellman Parameter element.
    /// Copy both unchanged. Only the RSNE goes into EAPOL message 2.
    #[must_use]
    pub fn association_ies(&self) -> &[u8; OWE_REQUEST_LEN] {
        &self.request
    }

    /// Finish a successful association with the actual BSSID and complete
    /// response IE list, excluding the fixed fields. Pass the result to
    /// [`crate::Supplicant::start`]. On rejection or timeout drop the attempt.
    ///
    /// # Errors
    ///
    /// Rejects a different BSSID, invalid security elements, unsupported
    /// groups and invalid public keys. Never falls back to an open connection.
    pub fn on_association_response(
        mut self,
        bssid: [u8; 6],
        ies: &[u8],
    ) -> Result<Association, OweError> {
        if self.association.ptksa.config().a_addr != bssid {
            return Err(OweError::UnexpectedBssid);
        }
        let (group, public_key) = parse_diffie_hellman_param_from_ies(ies)?;
        self.association.ptksa.on_owe_public_key_rx(group, public_key)?;
        Ok(self.association)
    }
}
