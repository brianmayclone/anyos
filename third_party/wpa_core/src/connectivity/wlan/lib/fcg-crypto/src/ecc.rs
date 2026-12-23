// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::fcg::FiniteCyclicGroup;
use p256::elliptic_curve::point::{AffineCoordinates, DecompressPoint};
use p256::{AffinePoint, FieldBytes, ProjectivePoint, Scalar};
use subtle::Choice;
use zeroize::{Zeroize, Zeroizing};
#[cfg(feature = "wpa3")]
use {
    super::hmac_utils::{finish, hkdf_expand, hkdf_extract, hmac_sha256, kdf_hash_length},
    super::sae::{AuthError, MacAddr, PweMethod, SaeParameters},
    hmac::Mac as _,
    p256::elliptic_curve::group::Group as _,
    p256::elliptic_curve::{
        array::Array,
        consts::U48,
        ops::{Reduce, ReduceNonZero},
    },
    p256::{NistP256, hash2curve::MapToCurve},
    subtle::ConditionallySelectable,
};

/// An elliptic curve group to be used as the finite cyclic group for SAE and OWE.
/// IEEE 802.11 group 19 uses NIST P-256 and SHA-256.
pub struct Group;

#[cfg(feature = "wpa3")]
const PRIME: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
];

/// Concatenates two MAC addresses in canonical order (largest one first)
#[cfg(feature = "wpa3")]
fn concat_mac_addrs(sta_a_mac: &MacAddr, sta_b_mac: &MacAddr) -> [u8; 12] {
    let mut result = [0; 12];
    result[..6].copy_from_slice(sta_a_mac.max(sta_b_mac));
    result[6..].copy_from_slice(sta_a_mac.min(sta_b_mac));
    result
}

// The minimum number of times we must attempt to generate a PWE to avoid timing attacks.
// IEEE Std 802.11-2016 12.4.4.2.2 states that this number should be high enough that the
// probability of not finding a PWE is "sufficiently small". For a given odd prime modulus, there
// are (p + 1) / 2 quadratic residues. This means that for large p, there's a ~50% chance of
// finding a residue on each PWE iteration, so the probability of exceeding our number of iters is
// (1/2)^MIN_PWE_ITER. Run exactly this many rounds for every password.
#[cfg(feature = "wpa3")]
const MIN_PWE_ITER: u8 = 50;

#[cfg(feature = "wpa3")]
impl Group {
    // IEEE Std 802.11-2020 12.4.4.2.2
    fn generate_pwe_loop(
        &self,
        params: &SaeParameters<'_>,
    ) -> Result<Zeroizing<ProjectivePoint>, AuthError> {
        if params.password_id.is_some() {
            // IEEE Std 802.11-2020 12.4.4.3.2
            return Err(AuthError::InvalidPassword);
        }

        let salt = concat_mac_addrs(&params.sta_a_mac, &params.sta_b_mac);
        let mut pwe = Zeroizing::new(AffinePoint::IDENTITY);
        let mut found = Choice::from(0);
        for counter in 1..=MIN_PWE_ITER {
            let mut hmac = hmac_sha256(&salt);
            hmac.update(params.password);
            hmac.update(&[counter]);
            let seed = finish(hmac);
            let mut x = Zeroizing::new([0u8; 32]);
            kdf_hash_length(&seed[..], "SAE Hunting and Pecking", &PRIME, &mut x[..]);

            // Decompression checks x < p and the square root. Select only the
            // first solution without branching on which round succeeded.
            let candidate =
                AffinePoint::decompress(FieldBytes::cast_from_core(&x), Choice::from(seed[31] & 1));
            let valid = candidate.is_some();
            let point = Zeroizing::new(candidate.unwrap_or(AffinePoint::IDENTITY));
            pwe.conditional_assign(&point, !found & valid);
            found |= valid;
        }
        if !bool::from(found) {
            return Err(AuthError::PasswordElement);
        }
        Ok(Zeroizing::new(ProjectivePoint::from(&*pwe)))
    }

    /// IEEE Std 802.11-2020 12.4.4.2.3
    /// Returns the secret PT used to generate the PWE.
    fn generate_pt(&self, params: &SaeParameters<'_>) -> Zeroizing<ProjectivePoint> {
        let mut hmac = hmac_sha256(params.ssid);
        hmac.update(params.password);
        if let Some(password_id) = params.password_id {
            hmac.update(password_id);
        }
        let pwd_seed = finish(hmac);

        // SAE has its own two HKDF labels. Only the simplified SWU map
        // and field reduction are shared with hash-to-curve.
        let map = |info| {
            let uniform = hkdf_expand::<48>(&pwd_seed[..], info);
            let u = <NistP256 as MapToCurve>::FieldElement::reduce(
                Array::<u8, U48>::cast_from_core(&uniform),
            );
            Zeroizing::new(NistP256::map_to_curve(u))
        };
        let p1 = map("SAE Hash to Element u1 P1");
        let p2 = map("SAE Hash to Element u2 P2");
        Zeroizing::new(self.elem_op(&p1, &p2))
    }

    // IEEE Std 802.11-2020 12.4.5.2
    fn generate_pwe_direct(
        &self,
        params: &SaeParameters<'_>,
    ) -> Result<Zeroizing<ProjectivePoint>, AuthError> {
        let pt = self.generate_pt(params);
        if bool::from(pt.is_identity()) {
            return Err(AuthError::PasswordElement);
        }
        // Now generate the PWE from the PT and MAC addresses.
        let ikm = concat_mac_addrs(&params.sta_a_mac, &params.sta_b_mac);
        let val = hkdf_extract(&[0; 32], &ikm);
        // ReduceNonZero maps v to (v mod (q - 1)) + 1.
        let val = Scalar::reduce_nonzero(FieldBytes::cast_from_core(&val));
        Ok(Zeroizing::new(self.scalar_op(&val, &pt)))
    }
}

impl FiniteCyclicGroup for Group {
    type Element = ProjectivePoint;

    fn group_id(&self) -> u16 {
        19
    }

    #[cfg(feature = "wpa3")]
    fn generate_pwe(
        &self,
        params: &SaeParameters<'_>,
    ) -> Result<Zeroizing<Self::Element>, AuthError> {
        match params.pwe_method {
            PweMethod::Loop => self.generate_pwe_loop(params),
            PweMethod::Direct => self.generate_pwe_direct(params),
        }
    }

    fn scalar_op(&self, scalar: &Scalar, element: &Self::Element) -> Self::Element {
        element * scalar
    }

    #[cfg(feature = "wpa3")]
    fn elem_op(&self, element1: &Self::Element, element2: &Self::Element) -> Self::Element {
        element1 + element2
    }

    #[cfg(feature = "wpa3")]
    fn inverse_op(&self, element: Self::Element) -> Self::Element {
        -element
    }

    #[cfg(feature = "owe")]
    fn generator(&self) -> Self::Element {
        ProjectivePoint::GENERATOR
    }

    fn map_to_secret_value(&self, element: &Self::Element) -> Option<Zeroizing<[u8; 32]>> {
        // IEEE Std 802.11-2016 12.4.4.2.1 (end of section)
        let point = Zeroizing::new(element.to_affine());
        if bool::from(point.is_identity()) {
            return None;
        }
        let mut x = point.x();
        let mut result = Zeroizing::new([0; 32]);
        result.copy_from_slice(&x);
        x.as_mut_slice().zeroize();
        Some(result)
    }

    // IEEE Std 802.11-2016 12.4.7.2.4
    #[cfg(feature = "wpa3")]
    fn element_to_octets(&self, element: &Self::Element) -> [u8; 64] {
        let point = element.to_affine();
        let mut res = [0; 64];
        res[..32].copy_from_slice(&point.x());
        res[32..].copy_from_slice(&point.y());
        res
    }

    #[cfg(feature = "owe")]
    fn element_to_octets_compact(&self, element: &Self::Element) -> [u8; 32] {
        element.to_affine().x().into()
    }

    #[cfg(feature = "wpa3")]
    fn element_from_octets(&self, octets: &[u8]) -> Option<Self::Element> {
        let (x, y) = octets.split_at_checked(32)?;
        // Both coordinates must be canonical and on the curve. There is
        // no encoding for the point at infinity in this pair of coordinates.
        AffinePoint::from_coordinates(x.try_into().ok()?, y.try_into().ok()?)
            .into_option()
            .map(Into::into)
    }

    #[cfg(feature = "owe")]
    fn element_from_octets_compact(&self, octets: &[u8]) -> Option<Self::Element> {
        // RFC 6090 section 4.2. Both possible signs give the same shared x.
        // Decompression rejects out-of-field values and points off the curve.
        let x = FieldBytes::cast_from_core(octets.try_into().ok()?);
        AffinePoint::decompress(x, Choice::from(0)).into_option().map(Into::into)
    }
}

#[cfg(all(test, feature = "wpa3"))]
mod tests {
    use super::*;

    // IEEE Std 802.11-2020 J.10
    // SAE test vectors (common)
    const TEST_SSID: &str = "byteme";
    const TEST_PWD: &str = "mekmitasdigoat";
    const TEST_PWD_ID: &str = "psk4internet";

    // IEEE Std 802.11-2020 J.10
    // Test vectors for looping PWE generation
    const TEST_LOOP_STA_A: MacAddr = [0x4d, 0x3f, 0x2f, 0xff, 0xe3, 0x87];
    const TEST_LOOP_STA_B: MacAddr = [0xa5, 0xd8, 0xaa, 0x95, 0x8e, 0x3c];
    const TEST_LOOP_PWE_X: &str =
        "da6eb7b06a1ac5624974f90afdd6a8e9d5722634cf987c34defc91a9874e5658";
    const TEST_LOOP_PWE_Y: &str =
        "f4fefd130bd5be08fe68af3e4a290272ec065fd3671f3c25bf8ec419ddc9b822";

    // IEEE Std 802.11-2020 J.10
    // Test vectors for direct PWE generation
    const TEST_DIRECT_STA_A: MacAddr = [0x00, 0x09, 0x5b, 0x66, 0xec, 0x1e];
    const TEST_DIRECT_STA_B: MacAddr = [0x00, 0x0b, 0x6b, 0xd9, 0x02, 0x46];

    const TEST_DIRECT_PT_X: &str =
        "b6e38c98750c684b5d17c3d8c9a4100b39931279187ca6cced5f37ef46ddfa97";
    const TEST_DIRECT_PT_Y: &str =
        "5687e972e50f73e3898861e7edad21bea7d5f622df88243bb804920ae8e647fa";
    const TEST_DIRECT_PWE_X: &str =
        "c93049b9e64000f848201649e999f2b5c22dea69b5632c9df4d633b8aa1f6c1e";
    const TEST_DIRECT_PWE_Y: &str =
        "73634e94b53d82e7383a8d258199d9dc1a5ee8269d060382ccbf33e614ff59a0";

    #[test]
    fn get_group_id() {
        assert_eq!(Group.group_id(), 19);
    }

    #[test]
    fn generate_pwe_loop() {
        let group = Group;
        let params = SaeParameters {
            pwe_method: PweMethod::Loop,
            ssid: TEST_SSID.as_bytes(),
            password: TEST_PWD.as_bytes(),
            password_id: None,
            sta_a_mac: TEST_LOOP_STA_A,
            sta_b_mac: TEST_LOOP_STA_B,
        };
        let pwe = group.generate_pwe(&params).unwrap();
        let bytes = group.element_to_octets(&pwe);
        assert_eq!(&bytes[..32], hex::decode(TEST_LOOP_PWE_X).unwrap());
        assert_eq!(&bytes[32..], hex::decode(TEST_LOOP_PWE_Y).unwrap());

        // The PWE should not change depending on the order of mac addresses.
        let params =
            SaeParameters { sta_a_mac: TEST_LOOP_STA_B, sta_b_mac: TEST_LOOP_STA_A, ..params };
        let pwe = group.generate_pwe(&params).unwrap();
        let bytes = group.element_to_octets(&pwe);
        assert_eq!(&bytes[..32], hex::decode(TEST_LOOP_PWE_X).unwrap());
        assert_eq!(&bytes[32..], hex::decode(TEST_LOOP_PWE_Y).unwrap());
    }

    #[test]
    fn generate_pwe_direct() {
        let group = Group;
        let params = SaeParameters {
            pwe_method: PweMethod::Direct,
            ssid: TEST_SSID.as_bytes(),
            password: TEST_PWD.as_bytes(),
            password_id: Some(TEST_PWD_ID.as_bytes()),
            sta_a_mac: TEST_DIRECT_STA_A,
            sta_b_mac: TEST_DIRECT_STA_B,
        };
        let pwe = group.generate_pwe(&params).unwrap();
        let bytes = group.element_to_octets(&pwe);
        assert_eq!(&bytes[..32], hex::decode(TEST_DIRECT_PWE_X).unwrap());
        assert_eq!(&bytes[32..], hex::decode(TEST_DIRECT_PWE_Y).unwrap());

        // The PWE should not change depending on the order of mac addresses.
        let params =
            SaeParameters { sta_a_mac: TEST_DIRECT_STA_B, sta_b_mac: TEST_DIRECT_STA_A, ..params };
        let pwe = group.generate_pwe(&params).unwrap();
        let bytes = group.element_to_octets(&pwe);
        assert_eq!(&bytes[..32], hex::decode(TEST_DIRECT_PWE_X).unwrap());
        assert_eq!(&bytes[32..], hex::decode(TEST_DIRECT_PWE_Y).unwrap());
    }

    #[test]
    fn generate_pwe_loop_no_pwd_id() {
        let group = Group;
        let params = SaeParameters {
            pwe_method: PweMethod::Loop,
            ssid: TEST_SSID.as_bytes(),
            password: TEST_PWD.as_bytes(),
            password_id: Some(TEST_PWD_ID.as_bytes()),
            sta_a_mac: TEST_LOOP_STA_A,
            sta_b_mac: TEST_LOOP_STA_B,
        };
        let pwe = group.generate_pwe(&params);
        // IEEE Std 802.11-2020: password ID cannot be used with PWE generation by looping
        assert!(pwe.is_err());
    }

    #[test]
    fn generate_pt() {
        let group = Group;
        let params = SaeParameters {
            pwe_method: PweMethod::Direct,
            ssid: TEST_SSID.as_bytes(),
            password: TEST_PWD.as_bytes(),
            password_id: Some(TEST_PWD_ID.as_bytes()),
            sta_a_mac: TEST_DIRECT_STA_A,
            sta_b_mac: TEST_DIRECT_STA_B,
        };

        let pt = group.generate_pt(&params);
        let bytes = group.element_to_octets(&pt);
        assert_eq!(hex::encode(&bytes[..32]), TEST_DIRECT_PT_X);
        assert_eq!(hex::encode(&bytes[32..]), TEST_DIRECT_PT_Y);
    }

    #[test]
    fn test_element_to_octets_padding() {
        // A short x coordinate must still be zero padded to 32 bytes.
        let mut x = FieldBytes::default();
        x[28..].fill(0xff);
        let point = AffinePoint::decompress(&x, Choice::from(0)).unwrap();
        let octets = Group.element_to_octets(&point.into());
        assert_eq!(&octets[..32], x.as_slice());
    }

    #[test]
    fn test_element_from_octets() {
        let mut octets = hex::decode(TEST_LOOP_PWE_X).unwrap();
        octets.extend_from_slice(&hex::decode(TEST_LOOP_PWE_Y).unwrap());
        let element = Group.element_from_octets(&octets).unwrap();
        assert_eq!(&Group.element_to_octets(&element)[..], octets);
        assert!(Group.element_from_octets(&[0; 64]).is_none());
        assert!(Group.map_to_secret_value(&ProjectivePoint::IDENTITY).is_none());
    }

    #[test]
    fn test_element_from_octets_padded() {
        let mut octets = hex::decode(TEST_LOOP_PWE_X).unwrap();
        octets.extend_from_slice(&hex::decode(TEST_LOOP_PWE_Y).unwrap());
        octets.extend_from_slice(&[0xff; 10]);
        let group = Group;
        let element = group.element_from_octets(&octets);
        assert!(element.is_none());
    }

    #[test]
    fn test_element_from_octets_truncated() {
        let mut octets = hex::decode(TEST_LOOP_PWE_X).unwrap();
        octets.extend_from_slice(&hex::decode(TEST_LOOP_PWE_Y).unwrap());
        octets.truncate(octets.len() - 10);
        let group = Group;
        let element = group.element_from_octets(&octets);
        assert!(element.is_none());
    }

    #[test]
    fn test_element_from_octets_bad_point() {
        let mut octets = hex::decode(TEST_LOOP_PWE_X).unwrap();
        octets.extend_from_slice(&hex::decode(TEST_LOOP_PWE_Y).unwrap());
        let idx = octets.len() - 1;
        octets[idx] += 1; // This is no longer the right Y value for this X.
        let group = Group;
        let element = group.element_from_octets(&octets);
        assert!(element.is_none());
    }
}
