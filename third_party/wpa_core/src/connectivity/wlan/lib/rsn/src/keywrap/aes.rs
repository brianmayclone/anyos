// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::Algorithm;
use crate::wlan_rsn::Error;
use aes_kw::{IV_LEN, KeyInit, KwAes128};
use zeroize::Zeroize;

/// RFC 3394 AES key wrapping.
pub struct NistAes;

impl Algorithm for NistAes {
    /// RFC 3394, 2.2.2 AES key unwrapping.
    // NOTE: The IV is never used in this implementation.
    fn unwrap_key<'a>(
        &self,
        key: &[u8; 16],
        _iv: &[u8; 16],
        c: &[u8],
        out: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        // RFC 3394 requires at least two data blocks in addition to the IV.
        if c.len() < 3 * IV_LEN || KwAes128::new(key.into()).unwrap_key(c, out).is_err() {
            out.zeroize();
            return Err(Error::InvalidKeyDataContent);
        }
        Ok(&out[..c.len() - IV_LEN])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hex::FromHex;

    // RFC 3394 section 4.1.
    #[test]
    fn test_128_data_128_kek() {
        let kek = <[u8; 16]>::from_hex("000102030405060708090A0B0C0D0E0F").unwrap();
        let mut wrapped = hex::decode("1FA68B0A8112B447AEF34BD8FB5A7B829D3E862371D2CFE5").unwrap();
        let mut out = [0xff; 32];
        assert_eq!(
            NistAes.unwrap_key(&kek, &[0; 16], &wrapped, &mut out).unwrap(),
            hex::decode("00112233445566778899AABBCCDDEEFF").unwrap()
        );
        wrapped[0] ^= 1;
        assert!(NistAes.unwrap_key(&kek, &[0; 16], &wrapped, &mut out).is_err());
        assert_eq!(out, [0; 32]);
    }
}
