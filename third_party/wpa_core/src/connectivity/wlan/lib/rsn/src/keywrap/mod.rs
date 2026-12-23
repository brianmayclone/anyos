// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

mod aes;
mod rc4;

use crate::wlan_rsn::Error;

use crate::ie::rsn::akm;
use aes::NistAes;
use rc4::Rc4;

/// Decrypt the key data field of an EAPOL keyframe after MIC verification.
/// Usage is specified in IEEE 802.11-2016 8.5.2 j
pub trait Algorithm {
    /// The caller owns zeroizing scratch space for the plaintext.
    fn unwrap_key<'a>(
        &self,
        kek: &[u8; 16],
        iv: &[u8; 16],
        data: &[u8],
        out: &'a mut [u8],
    ) -> Result<&'a [u8], Error>;
}

/// IEEE Std 802.11-2024, 12.7.2 b.1)
/// IEEE Std 802.11-2024, 12.7.3 Table 12-11
pub fn keywrap_algorithm(
    key_descriptor_version: u16,
    akm: &akm::Akm,
) -> Option<&'static dyn Algorithm> {
    match key_descriptor_version {
        1 if akm.has_known_algorithm() && akm.suite_type == akm::PSK => Some(&Rc4),
        2 if akm.has_known_algorithm() && akm.suite_type == akm::PSK => Some(&NistAes),
        #[cfg(feature = "pmf")]
        3 if *akm == akm::AKM_PSK_SHA256 => Some(&NistAes),
        #[cfg(feature = "wpa3")]
        0 if *akm == akm::AKM_SAE => Some(&NistAes),
        #[cfg(feature = "owe")]
        0 if *akm == akm::AKM_OWE => Some(&NistAes),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cipher_states_are_wiped_on_drop() {
        fn check<T: zeroize::ZeroizeOnDrop>() {}
        check::<aes_kw::KwAes128>();
        check::<::rc4::Rc4>();
    }

    #[test]
    fn invalid_wrapped_lengths_and_short_buffers_are_rejected() {
        let mut out = [0xff; 32];
        for len in (0..24).chain(25..32) {
            out.fill(0xff);
            assert!(NistAes.unwrap_key(&[0; 16], &[0; 16], &[0xa6; 32][..len], &mut out).is_err());
            assert_eq!(out, [0; 32]);
        }
        assert!(NistAes.unwrap_key(&[0; 16], &[0; 16], &[0; 24], &mut out[..15]).is_err());
        assert!(Rc4.unwrap_key(&[0; 16], &[0; 16], &[0; 16], &mut out[..15]).is_err());
    }
}
