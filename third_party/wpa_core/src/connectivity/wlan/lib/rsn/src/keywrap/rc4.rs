// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::Algorithm;
use crate::wlan_rsn::Error;
use rc4::{KeyInit, StreamCipher};
use zeroize::Zeroizing;

pub struct Rc4;

impl Rc4 {
    fn xor_stream_with_skip<'a>(
        key: &mut [u8; 32],
        data: &[u8],
        mut skip: usize,
        out: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        // RC4 is required by legacy descriptor version 1.
        let mut rc4 = rc4::Rc4::new((&*key).into());
        let out = out.get_mut(..data.len()).ok_or(Error::InvalidKeyDataLength)?;
        // Reuse the seed buffer to avoid an additional STREAM_SKIP bytes of stack.
        while skip != 0 {
            let len = skip.min(key.len());
            rc4.write_keystream(&mut key[..len]);
            skip -= len;
        }
        rc4.try_apply_keystream_b2b(data, out).map_err(|_| Error::InvalidKeyDataLength)?;
        Ok(out)
    }
}

const STREAM_SKIP: usize = 256;

impl Algorithm for Rc4 {
    fn unwrap_key<'a>(
        &self,
        kek: &[u8; 16],
        iv: &[u8; 16],
        data: &[u8],
        out: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        // RC4 uses IV || KEY for the seed.
        let mut seed = Zeroizing::new([0; 32]);
        seed[..16].copy_from_slice(iv);
        seed[16..].copy_from_slice(kek);
        // RC4 advances the stream cipher before processing key data.
        Self::xor_stream_with_skip(&mut seed, data, STREAM_SKIP, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hex::FromHex;

    // RFC 6229, 256-bit key 1, offset 0x100.
    #[test]
    fn test_iv_kek_concatenation_and_skip() {
        let iv = <[u8; 16]>::from_hex("0102030405060708090a0b0c0d0e0f10").unwrap();
        let kek = <[u8; 16]>::from_hex("1112131415161718191a1b1c1d1e1f20").unwrap();
        let mut out = [0xff; 32];
        let data = Rc4.unwrap_key(&kek, &iv, &[0; 16], &mut out).unwrap();
        assert_eq!(hex::encode(data), "02e1e7056b0f623900496422943e97b6");
    }

    // There are no published test vectors for the specific usage of RC4 we have here. We instead
    // use RFC 6229 test vectors to validate that the underlying third party implementation of RC4
    // produces correct byte streams.
    fn test_stream<T: AsRef<[u8]>>(key_hex: T, expected_stream: T, skip: usize) {
        let mut key = <[u8; 32]>::from_hex(key_hex).unwrap();
        let expected = <[u8; 16]>::from_hex(expected_stream).unwrap();
        let mut out = [0; 16];
        let actual = Rc4::xor_stream_with_skip(&mut key, &[0u8; 16], skip, &mut out).unwrap();
        assert_eq!(expected, actual);
    }

    #[test]
    fn test_256_bit_key_1() {
        let key = "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20";
        test_stream(key, "eaa6bd25880bf93d3f5d1e4ca2611d91", 0x0000);
        test_stream(key, "cfa45c9f7e714b54bdfa80027cb14380", 0x0010);
        test_stream(key, "114ae344ded71b35f2e60febad727fd8", 0x00f0);
        test_stream(key, "02e1e7056b0f623900496422943e97b6", 0x0100);
        test_stream(key, "91cb93c787964e10d9527d999c6f936b", 0x01f0);
        test_stream(key, "49b18b42f8e8367cbeb5ef104ba1c7cd", 0x0200);
        test_stream(key, "87084b3ba700bade955610672745b374", 0x02f0);
        test_stream(key, "e7a7b9e9ec540d5ff43bdb12792d1b35", 0x0300);
        test_stream(key, "c799b596738f6b018c76c74b1759bd90", 0x03f0);
        test_stream(key, "7fec5bfd9f9b89ce6548309092d7e958", 0x0400);
        test_stream(key, "40f250b26d1f096a4afd4c340a588815", 0x05f0);
        test_stream(key, "3e34135c79db010200767651cf263073", 0x0600);
        test_stream(key, "f656abccf88dd827027b2ce917d464ec", 0x07f0);
        test_stream(key, "18b62503bfbc077fbabb98f20d98ab34", 0x0800);
        test_stream(key, "8aed95ee5b0dcbfbef4eb21d3a3f52f9", 0x0bf0);
        test_stream(key, "625a1ab00ee39a5327346bddb01a9c18", 0x0c00);
        test_stream(key, "a13a7c79c7e119b5ab0296ab28c300b9", 0x0ff0);
        test_stream(key, "f3e4c0a2e02d1d01f7f0a74618af2b48", 0x1000);
    }

    #[test]
    fn test_256_bit_key_2() {
        let key = "1ada31d5cf688221c109163908ebe51debb46227c6cc8b37641910833222772a";
        test_stream(key, "dd5bcb0018e922d494759d7c395d02d3", 0x0000);
        test_stream(key, "c8446f8f77abf737685353eb89a1c9eb", 0x0010);
        test_stream(key, "af3e30f9c095045938151575c3fb9098", 0x00f0);
        test_stream(key, "f8cb6274db99b80b1d2012a98ed48f0e", 0x0100);
        test_stream(key, "25c3005a1cb85de076259839ab7198ab", 0x01f0);
        test_stream(key, "9dcbc183e8cb994b727b75be3180769c", 0x0200);
        test_stream(key, "a1d3078dfa9169503ed9d4491dee4eb2", 0x02f0);
        test_stream(key, "8514a5495858096f596e4bcd66b10665", 0x0300);
        test_stream(key, "5f40d59ec1b03b33738efa60b2255d31", 0x03f0);
        test_stream(key, "3477c7f764a41baceff90bf14f92b7cc", 0x0400);
        test_stream(key, "ac4e95368d99b9eb78b8da8f81ffa795", 0x05f0);
        test_stream(key, "8c3c13f8c2388bb73f38576e65b7c446", 0x0600);
        test_stream(key, "13c4b9c1dfb66579eddd8a280b9f7316", 0x07f0);
        test_stream(key, "ddd27820550126698efaadc64b64f66e", 0x0800);
        test_stream(key, "f08f2e66d28ed143f3a237cf9de73559", 0x0bf0);
        test_stream(key, "9ea36c525531b880ba124334f57b0b70", 0x0c00);
        test_stream(key, "d5a39e3dfcc50280bac4a6b5aa0dca7d", 0x0ff0);
        test_stream(key, "370b1c1fe655916d97fd0d47ca1d72b8", 0x1000);
    }
}
