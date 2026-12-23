// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::rsn::akm::{self, Akm};
use crate::ie::rsn::cipher::Cipher;
use crate::wlan_rsn::{Error, prf, rsn_ensure};
use core::cmp::{max, min};
use zeroize::{Zeroize, Zeroizing};

type MacAddr = [u8; 6];

// All supported AKMs use 128-bit KCK and KEK for both supported pairwise ciphers.
const KCK_LEN: usize = 16;
const KEK_LEN: usize = 16;

/// A PTK is derived from a PMK and provides access to the PTK's key-hierarchy which yields a KEK,
/// KCK, and TK, used for EAPOL frame protection, integrity check and unicast frame protection
/// respectively.
pub struct Ptk {
    ptk: Zeroizing<[u8; 64]>,
    tk_len: u8,
}

impl Ptk {
    // IEEE 802.11-2016, 12.7.1.3
    pub fn new(
        pmk: &[u8],
        aa: &MacAddr,
        spa: &MacAddr,
        anonce: &[u8; 32],
        snonce: &[u8; 32],
        akm: &Akm,
        cipher: Cipher,
    ) -> Result<Ptk, Error> {
        rsn_ensure!(akm.has_known_algorithm(), Error::PtkHierarchyUnsupportedAkmError);
        rsn_ensure!(pmk.len() == 32, Error::PtkHierarchyInvalidPmkError);

        let tk_bits = cipher.tk_bits().ok_or(Error::PtkHierarchyUnsupportedCipherError)?;
        let prf_bits = (KCK_LEN + KEK_LEN) * 8 + usize::from(tk_bits);

        // data length = 6 (aa) + 6 (spa) + 32 (anonce) + 32 (snonce)
        let mut data = Zeroizing::new([0u8; 76]);
        data[0..6].copy_from_slice(min(aa, spa));
        data[6..12].copy_from_slice(max(aa, spa));
        data[12..44].copy_from_slice(min(anonce, snonce));
        data[44..].copy_from_slice(max(anonce, snonce));

        // Derive the PTK from the PMK, providing access to the KEK, KCK and TK.
        let mut ptk = Zeroizing::new([0; 64]);
        match akm.suite_type {
            akm::PSK => prf::prf(pmk, "Pairwise key expansion", &data[..], prf_bits, &mut ptk[..])?,
            #[cfg(feature = "pmf")]
            akm::PSK_SHA256 | akm::SAE | akm::OWE
                if cipher == crate::ie::rsn::cipher::CIPHER_CCMP_128 =>
            {
                // IEEE 802.11-2024, 9.4.2.23.3, Table 9-190. SAE, OWE and PSK-SHA256.
                crate::wlan_fcg_crypto::hmac_utils::kdf_hash_length(
                    pmk,
                    "Pairwise key expansion",
                    &data[..],
                    &mut ptk[..prf_bits / 8],
                );
            }
            _ => return Err(Error::PtkHierarchyUnsupportedAkmError),
        }
        let tk_len =
            u8::try_from(tk_bits / 8).map_err(|_| Error::PtkHierarchyUnsupportedCipherError)?;
        Ok(Ptk { ptk, tk_len })
    }

    pub fn kck(&self) -> &[u8] {
        &self.ptk[0..KCK_LEN]
    }

    pub fn kek(&self) -> &[u8; KEK_LEN] {
        self.ptk[KCK_LEN..KCK_LEN + KEK_LEN].try_into().expect("fixed KEK size")
    }

    pub fn tk(&self) -> &[u8] {
        let start = KCK_LEN + KEK_LEN;
        &self.ptk[start..start + usize::from(self.tk_len)]
    }

    pub fn clear_tk(&mut self) {
        self.ptk[KCK_LEN + KEK_LEN..].zeroize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::rsn::akm::PSK;
    use crate::ie::rsn::cipher::{CCMP_128, TKIP};
    use alloc::vec::Vec;
    use hex::FromHex;

    struct TestData {
        pmk: Vec<u8>,
        aa: MacAddr,
        spa: MacAddr,
        anonce: [u8; 32],
        snonce: [u8; 32],
    }

    // IEEE Std 802.11-2016, J.7.1, Table J-13
    fn ieee_test_data() -> TestData {
        let pmk = Vec::from_hex("0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af")
            .unwrap();
        let aa = MacAddr::from_hex("a0a1a1a3a4a5").unwrap();
        let spa = MacAddr::from_hex("b0b1b2b3b4b5").unwrap();
        let anonce = <[u8; 32]>::from_hex(
            "e0e1e2e3e4e5e6e7e8e9f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff000102030405",
        )
        .unwrap();
        let snonce = <[u8; 32]>::from_hex(
            "c0c1c2c3c4c5c6c7c8c9d0d1d2d3d4d5d6d7d8d9dadbdcdddedfe0e1e2e3e4e5",
        )
        .unwrap();
        TestData { pmk, aa, spa, anonce, snonce }
    }

    fn new_ptk(data: &TestData, akm_suite: u8, cipher_suite: u8) -> Result<Ptk, Error> {
        let akm = Akm::new_dot11(akm_suite);
        let cipher = Cipher::new_dot11(cipher_suite);
        Ptk::new(&data.pmk[..], &data.aa, &data.spa, &data.anonce, &data.snonce, &akm, cipher)
    }

    // IEEE Std 802.11-2016, J.7.1 & J.7.2
    #[test]
    fn test_pairwise_key_hierarchy_ccmp() {
        let data = ieee_test_data();
        let ptk_result = new_ptk(&data, PSK, CCMP_128);
        assert!(ptk_result.is_ok());

        // IEEE Std 802.11-2016, J.7.2, Table J-14
        let expected_kck = Vec::from_hex("379f9852d0199236b94e407ce4c00ec8").unwrap();
        let expected_kek = Vec::from_hex("47c9edc01c2c6e5b4910caddfb3e51a7").unwrap();
        let expected_tk = Vec::from_hex("b2360c79e9710fdd58bea93deaf06599").unwrap();
        let ptk = ptk_result.unwrap();
        assert_eq!(ptk.kck(), &expected_kck[..]);
        assert_eq!(ptk.kek(), &expected_kek[..]);
        assert_eq!(ptk.tk(), &expected_tk[..]);
    }

    // IEEE Std 802.11-2016, J.7.1 & J.7.3
    #[test]
    fn test_pairwise_key_hierarchy_tkip() {
        let data = ieee_test_data();
        let ptk_result = new_ptk(&data, PSK, TKIP);
        assert!(ptk_result.is_ok());

        // IEEE Std 802.11-2016, J.7.3, Table J-15
        let expected_kck = Vec::from_hex("379f9852d0199236b94e407ce4c00ec8").unwrap();
        let expected_kek = Vec::from_hex("47c9edc01c2c6e5b4910caddfb3e51a7").unwrap();
        let expected_tk =
            Vec::from_hex("b2360c79e9710fdd58bea93deaf06599db980afbc29c152855740a6ce5ae3827")
                .unwrap();
        let ptk = ptk_result.unwrap();
        assert_eq!(ptk.kck(), &expected_kck[..]);
        assert_eq!(ptk.kek(), &expected_kek[..]);
        assert_eq!(ptk.tk(), &expected_tk[..]);
    }

    #[test]
    fn test_pairwise_key_hierarchy_invalid_pmk() {
        let mut data = ieee_test_data();
        data.pmk.remove(0); // Invalidate PMK.
        let ptk_result = new_ptk(&data, PSK, CCMP_128);
        assert!(ptk_result.is_err());
    }

    #[test]
    fn test_pairwise_key_hierarchy_unsupported_akm() {
        let data = ieee_test_data();
        let ptk_result = new_ptk(&data, 200, CCMP_128);
        assert!(ptk_result.is_err());
    }

    #[test]
    fn test_pairwise_key_hierarchy_unsupported_cipher() {
        let data = ieee_test_data();
        let ptk_result = new_ptk(&data, PSK, 200);
        assert!(ptk_result.is_err());
    }

    #[test]
    fn address_and_nonce_order_are_independent_and_tk_can_be_cleared() {
        let mut data = ieee_test_data();
        for cipher in [CCMP_128, TKIP] {
            let ptk = new_ptk(&data, PSK, cipher).unwrap();
            core::mem::swap(&mut data.aa, &mut data.spa);
            assert_eq!(ptk.ptk, new_ptk(&data, PSK, cipher).unwrap().ptk);
            core::mem::swap(&mut data.anonce, &mut data.snonce);
            let mut reversed = new_ptk(&data, PSK, cipher).unwrap();
            assert_eq!(ptk.ptk, reversed.ptk);
            reversed.clear_tk();
            assert!(reversed.tk().iter().all(|&b| b == 0));
            assert_eq!(reversed.kck(), ptk.kck());
            assert_eq!(reversed.kek(), ptk.kek());
        }
    }
}
