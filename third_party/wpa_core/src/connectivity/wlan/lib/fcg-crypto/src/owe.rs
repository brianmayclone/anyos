// Copyright 2025 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::ecc;
use super::fcg::FiniteCyclicGroup;
use super::hmac_utils::{hkdf_expand, hkdf_extract};
use crate::ie::rsn::akm::{self, Akm};
use crate::{ConfigError, NonceSource, OweError as Error};
use arrayvec::ArrayVec;
use p256::{FieldBytes, Scalar, elliptic_curve::PrimeField};
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

#[cfg_attr(test, derive(PartialEq))]
pub struct Key {
    pub pmk: Zeroizing<[u8; 32]>,
    pub pmkid: [u8; 16],
}

#[cfg(test)]
impl core::fmt::Debug for Key {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Key(..)")
    }
}

#[cfg_attr(test, derive(Debug))]
pub enum OweUpdate {
    TxPublicKey { group_id: u16, key: [u8; 32] },
    Success { key: Key },
}

// A client sends one public key, then derives one PMK on a separate event.
pub type OweUpdateSink = ArrayVec<OweUpdate, 1>;

/// IEEE 802.11-2024, 12.14: Opportunistic Wireless Encryption
///
/// An OWE handshake occurs during an association between a client and an AP. The client
/// initiates the handshake by generating a public/private key pair and sending its public key
/// to the AP. The AP generates its own public/private key pair and responds with its
/// own public key. Both parties then compute a shared secret and derive the Pairwise Master Key
/// (PMK) from it.
pub trait ClientOweHandshake: Send {
    /// Initiate OWE by generating a public/private key pair and putting the public key
    /// in the update sink.
    fn initiate_owe(
        &mut self,
        sink: &mut OweUpdateSink,
        source: &mut impl NonceSource,
    ) -> Result<(), Error>;

    /// Handle the received public key from the AP and compute the shared secret.
    /// A PMK is derived and put in the update sink.
    fn handle_public_key(
        &mut self,
        sink: &mut OweUpdateSink,
        group: u16,
        peer_public_key: &[u8],
    ) -> Result<(), Error>;
}

enum OweHandshakeEntity {
    Client,
    #[cfg(test)]
    Ap,
}

/// Creates a client OWE handshake for the given group ID and authentication parameters.
pub fn new_client_owe_handshake(group_id: u16, akm: Akm) -> Result<OweHandshakeImpl, Error> {
    new_owe_handshake(group_id, akm, OweHandshakeEntity::Client)
}

fn new_owe_handshake(
    group_id: u16,
    akm: Akm,
    entity: OweHandshakeEntity,
) -> Result<OweHandshakeImpl, Error> {
    if akm != akm::AKM_OWE {
        return Err(ConfigError::UnsupportedMode.into());
    }
    // IEEE 802.11-2024, 12.4.2. Group 19 has a 256-bit prime, so use SHA-256.
    if group_id != ecc::Group.group_id() {
        return Err(Error::UnsupportedGroup);
    }
    let params = OweParameters { group_id, entity };
    Ok(OweHandshakeImpl::new(params))
}

struct AsymmetricKeyPair {
    private_key: Zeroizing<Scalar>,
    public_key: [u8; 32],
}

pub struct OweHandshakeImpl {
    key_pair: Option<AsymmetricKeyPair>,
    params: OweParameters,
}

struct OweParameters {
    group_id: u16,
    entity: OweHandshakeEntity,
}

impl OweHandshakeImpl {
    fn new(params: OweParameters) -> Self {
        Self { key_pair: None, params }
    }

    fn generate_keys(
        &mut self,
        sink: &mut OweUpdateSink,
        source: &mut impl NonceSource,
    ) -> Result<(), Error> {
        // IEEE 802.11-2024, 12.14.2
        // 1 < private_key < order. Use bounded rejection sampling as in SAE.
        self.internal_generate_keys(sink, || {
            let mut bytes = Zeroizing::new([0; 32]);
            for _ in 0..4 {
                source.fill_nonce(&mut bytes).map_err(|_| Error::Entropy)?;
                let Some(private_key) = Scalar::from_repr(*FieldBytes::cast_from_core(&bytes))
                    .into_option()
                    .map(Zeroizing::new)
                else {
                    continue;
                };
                if *private_key != Scalar::ZERO && *private_key != Scalar::ONE {
                    return Ok(private_key);
                }
            }
            Err(Error::Entropy)
        })
    }

    fn internal_generate_keys(
        &mut self,
        sink: &mut OweUpdateSink,
        generate_private_key: impl FnOnce() -> Result<Zeroizing<Scalar>, Error>,
    ) -> Result<(), Error> {
        let private_key = generate_private_key()?;
        let fcg = ecc::Group;
        // IEEE 802.11-2024, 12.14.2
        // M = scalar-op(m, G) -- where M and m are the public/private key and G is the generator
        let generator = fcg.generator();
        let public_key_element = fcg.scalar_op(&private_key, &generator);
        // RFC 8110, Section 4.3 - If the public key is from a curve defined in [RFC6090],
        // compact representation SHALL be used.
        let public_key = fcg.element_to_octets_compact(&public_key_element);
        sink.try_push(OweUpdate::TxPublicKey { group_id: self.params.group_id, key: public_key })
            .map_err(|_| Error::UnexpectedEvent)?;
        self.key_pair = Some(AsymmetricKeyPair { private_key, public_key });
        Ok(())
    }

    // Handle the received public key from the peer and compute the shared secret.
    fn internal_handle_public_key(
        &mut self,
        sink: &mut OweUpdateSink,
        group: u16,
        peer_public_key: &[u8],
    ) -> Result<(), Error> {
        let AsymmetricKeyPair { private_key, public_key: self_public_key } =
            self.key_pair.take().ok_or(Error::UnexpectedEvent)?;
        if group != self.params.group_id {
            return Err(Error::UnsupportedGroup);
        }
        let peer_public_key: &[u8; 32] =
            peer_public_key.try_into().map_err(|_| Error::InvalidPublicKey)?;
        if peer_public_key == &self_public_key {
            return Err(Error::InvalidPublicKey);
        }
        let fcg = ecc::Group;
        // RFC 8110, Section 4.3 - If the public key is from a curve defined in [RFC6090],
        // compact representation SHALL be used.
        let peer_public_key_element =
            fcg.element_from_octets_compact(peer_public_key).ok_or(Error::InvalidPublicKey)?;
        // IEEE 802.11-2024, 12.14.2
        // S = scalar-op(m, N) -- where m is the private key and N is the peer's public key
        let element_s = Zeroizing::new(fcg.scalar_op(&private_key, &peer_public_key_element));
        // s = F(S) -- where F() is the element-to-scalar mapping function
        let s = fcg.map_to_secret_value(&element_s).ok_or(Error::InvalidPublicKey)?;
        // prk = HKDF-Extract(C || A || group, s) -- where C and A are the client and AP public keys
        let (client_public_key, ap_public_key) = match self.params.entity {
            OweHandshakeEntity::Client => (&self_public_key, peer_public_key),
            #[cfg(test)]
            OweHandshakeEntity::Ap => (peer_public_key, &self_public_key),
        };
        let salt =
            concat_public_keys_and_group(client_public_key, ap_public_key, self.params.group_id);
        let prk = hkdf_extract(&salt, &s[..]);
        // pmk = HKDF-Expand(prk, "OWE Key Generation", key_length)
        let pmk = hkdf_expand(&prk[..], "OWE Key Generation");
        // RFC 8110 section 4.4. PMKID = Truncate-128(Hash(C || A)), without the group.
        let mut pmkid = [0; 16];
        pmkid.copy_from_slice(&Sha256::digest(&salt[..64])[..16]);
        sink.try_push(OweUpdate::Success { key: Key { pmk, pmkid } })
            .map_err(|_| Error::UnexpectedEvent)
    }
}

impl ClientOweHandshake for OweHandshakeImpl {
    fn initiate_owe(
        &mut self,
        sink: &mut OweUpdateSink,
        source: &mut impl NonceSource,
    ) -> Result<(), Error> {
        self.generate_keys(sink, source)
    }

    fn handle_public_key(
        &mut self,
        sink: &mut OweUpdateSink,
        group: u16,
        ap_public_key: &[u8],
    ) -> Result<(), Error> {
        self.internal_handle_public_key(sink, group, ap_public_key)
    }
}

fn concat_public_keys_and_group(
    client_public_key: &[u8; 32],
    ap_public_key: &[u8; 32],
    group_id: u16,
) -> [u8; 66] {
    let mut result = [0; 66];
    result[..32].copy_from_slice(client_public_key);
    result[32..64].copy_from_slice(ap_public_key);
    result[64..].copy_from_slice(&group_id.to_le_bytes());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::rsn::akm::AKM_OWE;
    use assert_matches::assert_matches;

    struct TestHandshake {
        client: OweHandshakeImpl,
        ap: OweHandshakeImpl,
    }

    struct TxPublicKey {
        group_id: u16,
        key: [u8; 32],
    }

    impl TestHandshake {
        fn new(group_id: u16) -> Self {
            let client = new_client_owe_handshake(group_id, AKM_OWE).unwrap();
            let ap = new_owe_handshake(group_id, AKM_OWE, OweHandshakeEntity::Ap).unwrap();
            Self { client, ap }
        }

        fn client_initiate_owe(&mut self, seed: u8) -> TxPublicKey {
            let mut sink = OweUpdateSink::new();
            self.client
                .initiate_owe(&mut sink, &mut |out: &mut [u8; 32]| {
                    out.fill(seed);
                    Ok(())
                })
                .unwrap();
            assert_eq!(sink.len(), 1);
            expect_tx_public_key(&mut sink)
        }

        fn ap_handle_public_key(
            &mut self,
            client_public_key: &TxPublicKey,
            seed: u8,
        ) -> (TxPublicKey, Key) {
            let mut sink = OweUpdateSink::new();
            self.ap
                .generate_keys(&mut sink, &mut |out: &mut [u8; 32]| {
                    out.fill(seed);
                    Ok(())
                })
                .unwrap();
            let ap_public_key = expect_tx_public_key(&mut sink);
            self.ap
                .internal_handle_public_key(
                    &mut sink,
                    client_public_key.group_id,
                    &client_public_key.key,
                )
                .unwrap();
            assert_eq!(sink.len(), 1);
            let pmk = assert_matches!(sink.remove(0), OweUpdate::Success { key } => key);
            (ap_public_key, pmk)
        }

        fn client_handle_public_key(&mut self, ap_public_key: &TxPublicKey) -> Key {
            let mut sink = OweUpdateSink::new();
            self.client
                .handle_public_key(&mut sink, ap_public_key.group_id, &ap_public_key.key)
                .unwrap();
            assert_eq!(sink.len(), 1);
            assert_matches!(sink.remove(0), OweUpdate::Success { key } => key)
        }
    }

    fn expect_tx_public_key(sink: &mut OweUpdateSink) -> TxPublicKey {
        let (group_id, key) = assert_matches!(sink.remove(0), OweUpdate::TxPublicKey { group_id, key } => (group_id, key));
        TxPublicKey { group_id, key }
    }

    #[test]
    fn test_owe_handshake() {
        for i in 0..10 {
            let mut handshake = TestHandshake::new(19);
            let client_public_key = handshake.client_initiate_owe(i + 1);
            let (ap_public_key, ap_pmk) =
                handshake.ap_handle_public_key(&client_public_key, i + 11);
            let client_pmk = handshake.client_handle_public_key(&ap_public_key);
            assert_eq!(client_pmk, ap_pmk, "Iteration {i}");
        }
    }

    #[test]
    fn test_new_handshake_unsupported_group() {
        for group_id in [20, 21] {
            let result = new_owe_handshake(group_id, AKM_OWE, OweHandshakeEntity::Client);
            assert!(result.is_err());
        }
    }

    #[test]
    fn test_handshake_handle_public_key_unsupported_group() {
        for group in [20, 21] {
            let mut handshake = TestHandshake::new(19);
            let _ = handshake.client_initiate_owe(1);
            let peer_public_key = hex::decode(PEER_PUBLIC_KEY).unwrap();
            let result = handshake.client.handle_public_key(
                &mut OweUpdateSink::new(),
                group,
                &peer_public_key,
            );
            assert_eq!(result, Err(Error::UnsupportedGroup));
        }
    }

    #[test]
    fn only_owe_with_dot11_oui() {
        let vendor = Akm { oui: crate::organization::Oui::MSFT, suite_type: akm::OWE };
        for akm in [akm::AKM_PSK, vendor] {
            assert!(new_client_owe_handshake(19, akm).is_err());
        }
    }

    #[test]
    fn one_attempt_per_private_key() {
        let mut handshake = TestHandshake::new(19);
        let own = handshake.client_initiate_owe(3);
        let mut sink = OweUpdateSink::new();
        let peer_public_key = hex::decode(PEER_PUBLIC_KEY).unwrap();
        assert_eq!(
            handshake.client.handle_public_key(&mut sink, 19, &own.key),
            Err(Error::InvalidPublicKey)
        );
        assert_eq!(
            handshake.client.handle_public_key(&mut sink, 19, &peer_public_key),
            Err(Error::UnexpectedEvent)
        );
        assert!(sink.is_empty());
    }

    // There isn't an official OWE test vector that we know of.
    // The below test vector is generated from running our own implementation and is intended
    // to catch future regressions.
    const SELF_PRIVATE_KEY: &str =
        "5d6edb96f46993e0fb7621f93e5d3450813eb8c63ece17ecbf45376c574debb2";
    const EXPECTED_SELF_PUBLIC_KEY: &str =
        "4abf7c206407893a1c8b27a7b9b2c1dc6e3d7038fed9ad7ae2250d03dc18e080";
    const PEER_PUBLIC_KEY: &str =
        "40ac0ba500964f5872fb969e673d0c83869dd8976c688cec46fe4ba4b140e7ef";
    const EXPECTED_PMK: &str = "afac9db29ab652d7f76054c9c51204a3bb59339e302523d9c114b269a46f5734";

    #[test]
    fn test_handshake_test_vector() {
        let mut handshake = new_owe_handshake(19, AKM_OWE, OweHandshakeEntity::Client).unwrap();
        let mut sink = OweUpdateSink::new();
        handshake
            .internal_generate_keys(&mut sink, || {
                let private_key = hex::decode(SELF_PRIVATE_KEY).unwrap();
                Ok(Zeroizing::new(
                    Scalar::from_repr(private_key.as_slice().try_into().unwrap()).unwrap(),
                ))
            })
            .unwrap();
        let tx_public_key = expect_tx_public_key(&mut sink);
        let expected_self_public_key = hex::decode(EXPECTED_SELF_PUBLIC_KEY).unwrap();
        assert_eq!(tx_public_key.key.as_slice(), expected_self_public_key);

        let peer_public_key = hex::decode(PEER_PUBLIC_KEY).unwrap();
        handshake.internal_handle_public_key(&mut sink, 19, &peer_public_key).unwrap();
        let key = assert_matches!(sink.remove(0), OweUpdate::Success { key } => key);
        let expected_pmk = hex::decode(EXPECTED_PMK).unwrap();
        assert_eq!(&key.pmk[..], expected_pmk);
        assert_eq!(hex::encode(key.pmkid), "759336824c589517b463bc89a675cc8f");
    }
}
