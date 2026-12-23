// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(feature = "wpa3")]
use super::sae::{AuthError, SaeParameters};
use p256::Scalar;
use zeroize::{Zeroize, Zeroizing};

/// IEEE 802.11-2016 12.4.4
/// SAE may use many different finite cyclic groups (FCGs) to compute the various values used
/// during the handshake. This trait allows our SAE implementation to seamlessly handle
/// different classes of FCG. IEEE 802.11-2016 defines support for both elliptic curve groups
/// and finite field cryptography groups.
pub trait FiniteCyclicGroup {
    type Element: Zeroize;

    fn group_id(&self) -> u16;

    /// IEEE 802.11-2016 12.4.3
    /// Generates a new password element, a secret value shared by the two peers in SAE.
    #[cfg(feature = "wpa3")]
    fn generate_pwe(
        &self,
        params: &SaeParameters<'_>,
    ) -> Result<Zeroizing<Self::Element>, AuthError>;

    /// IEEE 12.4.4.1
    /// These three operators are used to manipulate FCG elements for the purposes of the
    /// Diffie-Hellman key exchange used by protocols like SAE and OWE.
    fn scalar_op(&self, scalar: &Scalar, element: &Self::Element) -> Self::Element;
    #[cfg(feature = "wpa3")]
    fn elem_op(&self, element1: &Self::Element, element2: &Self::Element) -> Self::Element;
    #[cfg(feature = "wpa3")]
    fn inverse_op(&self, element: Self::Element) -> Self::Element;

    /// Return the generator point of the FCG.
    #[cfg(feature = "owe")]
    fn generator(&self) -> Self::Element;

    /// IEEE 802.11-2016 12.4.5.4
    /// The identity element does not yield a shared secret.
    fn map_to_secret_value(&self, element: &Self::Element) -> Option<Zeroizing<[u8; 32]>>;
    /// IEEE 802.11-2016 12.4.2: The FCG Element must convert into an octet string such
    /// that it may be included in the confirmation hash when completing SAE.
    #[cfg(feature = "wpa3")]
    fn element_to_octets(&self, element: &Self::Element) -> [u8; 64];
    /// RFC 8110 4.3 + RFC 6090 4.2 and 6.2
    /// For OWE, The compact representation may be used to send the public key. In that case,
    /// the FCG Element is converted into an octet string containing only the x-coordinate.
    #[cfg(feature = "owe")]
    fn element_to_octets_compact(&self, element: &Self::Element) -> [u8; 32];

    /// Convert octets into an element. Returns None if the given octet string does not
    /// contain a valid element for this group.
    #[cfg(feature = "wpa3")]
    fn element_from_octets(&self, octets: &[u8]) -> Option<Self::Element>;
    /// Convert octets that use the compact representation into an element. Returns None
    /// if the given octet string does not contain a valid element for this group.
    #[cfg(feature = "owe")]
    fn element_from_octets_compact(&self, octets: &[u8]) -> Option<Self::Element>;
}
