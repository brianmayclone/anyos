// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#[cfg(feature = "pmf")]
pub mod cmac_aes128;
pub mod hmac_md5;
pub mod hmac_sha1;
#[cfg(feature = "owe")]
pub mod hmac_sha256;

#[cfg(feature = "pmf")]
use self::cmac_aes128::CmacAes128;
use self::hmac_md5::HmacMd5;
use self::hmac_sha1::HmacSha1;
#[cfg(feature = "owe")]
use self::hmac_sha256::HmacSha256;
use crate::eapol::MIC_LEN;
use crate::ie::rsn::akm;
use crate::wlan_rsn::Error;
use subtle::ConstantTimeEq;

pub trait Algorithm {
    // All supported AKMs use a 128-bit MIC.
    fn verify(&self, key: &[u8], data: &[u8], expected: &[u8]) -> bool {
        expected.len() == MIC_LEN
            && self.compute(key, data).is_ok_and(|output| bool::from(output.ct_eq(expected)))
    }

    fn compute(&self, key: &[u8], data: &[u8]) -> Result<[u8; MIC_LEN], Error>;
}

/// IEEE Std 802.11-2024, 12.7.2 b.1)
pub fn integrity_algorithm(
    key_descriptor_version: u16,
    akm: &akm::Akm,
) -> Option<&'static dyn Algorithm> {
    match key_descriptor_version {
        1 if akm.has_known_algorithm() && akm.suite_type == akm::PSK => Some(&HmacMd5),
        2 if akm.has_known_algorithm() && akm.suite_type == akm::PSK => Some(&HmacSha1),
        #[cfg(feature = "pmf")]
        3 if *akm == akm::AKM_PSK_SHA256 => Some(&CmacAes128),
        #[cfg(feature = "wpa3")]
        0 if *akm == akm::AKM_SAE => Some(&CmacAes128),
        // OWE group 19 uses HMAC-SHA-256 (RFC 8110 section 4.4).
        #[cfg(feature = "owe")]
        0 if *akm == akm::AKM_OWE => Some(&HmacSha256),
        _ => None,
    }
}
