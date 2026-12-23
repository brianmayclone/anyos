// Copyright 2022 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::Sha256;
use zeroize::{Zeroize, Zeroizing};

type HmacSha256 = Hmac<Sha256>;

pub(super) fn hmac_sha256(key: &[u8]) -> HmacSha256 {
    HmacSha256::new_from_slice(key).expect("HMAC accepts any key length")
}

pub(super) fn finish(hmac: HmacSha256) -> Zeroizing<[u8; 32]> {
    let mut digest = hmac.finalize().into_bytes();
    let mut result = Zeroizing::new([0; 32]);
    result.copy_from_slice(&digest);
    digest.as_mut_slice().zeroize();
    result
}

/// IEEE Std. 802.11-2020 12.7.1.6.2
/// The KDF function (named "KDF-Hash-Length" in the specification).
/// All supported key lengths are whole bytes, at most 64.
pub fn kdf_hash_length(key: &[u8], label: &str, context: &[u8], result: &mut [u8]) {
    let bits = u16::try_from(result.len() * 8).expect("bounded key length");
    for (i, chunk) in (1u16..).zip(result.chunks_mut(32)) {
        let mut hmac = hmac_sha256(key);
        hmac.update(&i.to_le_bytes());
        hmac.update(label.as_bytes());
        hmac.update(context);
        hmac.update(&bits.to_le_bytes());
        // IEEE Std. 802.11-2020 12.7.1.6.2: erase even the unused bits.
        let digest = finish(hmac);
        chunk.copy_from_slice(&digest[..chunk.len()]);
    }
}

#[cfg(any(feature = "wpa3", feature = "owe", test))]
/// IEEE Std. 802.11-2020 12.4.4.2.3/12.4.4.3.3, IETF RFC 5869
/// A KDF to "extract" entropy from a short key (named "H" or "HKDF-Extract" in the specification).
pub fn hkdf_extract(salt: &[u8], ikm: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut hmac = hmac_sha256(salt);
    hmac.update(ikm);
    finish(hmac)
}

#[cfg(any(feature = "wpa3", feature = "owe", test))]
/// IEEE Std. 802.11-2020 12.4.4.2.3/12.4.4.3.3, IETF RFC 5869
/// A KDF to "expand" entropy into a long key (named "H" and "HKDF-Expand" in the specification).
pub fn hkdf_expand<const N: usize>(prk: &[u8], info: &str) -> Zeroizing<[u8; N]> {
    const { assert!(N <= 255 * 32) };
    let mut result = Zeroizing::new([0; N]);
    let mut prev_digest: Option<Zeroizing<[u8; 32]>> = None;
    for (counter, chunk) in (1u8..).zip(result.chunks_mut(32)) {
        let mut hmac = hmac_sha256(prk);
        if let Some(prev_digest) = &prev_digest {
            hmac.update(&prev_digest[..]);
        }
        hmac.update(info.as_bytes());
        hmac.update(&[counter]);
        let digest = finish(hmac);
        chunk.copy_from_slice(&digest[..chunk.len()]);
        prev_digest = Some(digest);
    }
    result
}

#[cfg(any(feature = "wpa3", test))]
/// IEEE Std. 802.11-2020 12.4.2
/// The "confirm function" (named "CN" in the specification).
pub fn confirm(key: &[u8], counter: u16, data: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    let mut hmac = hmac_sha256(key);
    hmac.update(&counter.to_le_bytes());
    for data_part in data {
        hmac.update(data_part);
    }
    finish(hmac)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    // IEEE Std. 802.11-2020 J.10
    // The 802.11 spec does not specify test vectors for the individual HMAC constructions
    // explicitly; instead we test them against the test vectors for a step of an example SAE
    // exchange that exercises the construction.
    const TEST_P: &str = "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff";
    const TEST_LABEL: &str = "SAE Hunting and Pecking";
    const TEST_H_1: &str = "a9025368ef78f7d65e8d4d556f0d1d0d758f2f7f1e116eb1d11307a7e8a9621a";
    const TEST_CAND_1: &str = "b8e89a725c57f18e8f68a7f72613e15f1c904938c38800efa01f1306f5e454b5";
    const TEST_H_2: &str = "954bbbf8923284e4ca164e3af0b9520ce53aa35be39020e9ccb23aff86df2226";
    const TEST_CAND_2: &str = "da6eb7b06a1ac5624974f90afdd6a8e9d5722634cf987c34defc91a9874e5658";
    const TEST_H_40: &str = "cde7b81eb539c87af5bf1be2402d315c45ad4c3db06c9c56b7f8b7daae5e5842";
    const TEST_CAND_40: &str = "2e12a1d615647963fd7aa4a905fd51b6f49a902fd917ef8f0ff200102699ecdb";
    const TEST_SSID: &str = "byteme";
    const TEST_IDENTIFIER: &str = "psk4internet";
    const TEST_PASSWORD: &str = "mekmitasdigoat";
    const TEST_INFO_1: &str = "SAE Hash to Element u1 P1";
    const TEST_INFO_2: &str = "SAE Hash to Element u2 P2";
    const TEST_PRK: &str = "3bd53fe9223dc0280fbfce17d7a3564064e20f48c6ec72246ce367b5569a22af";
    const TEST_OKM_1: &str = "a5044469ab16f25b6abf1e0e37a36b56f50be73369053df8db87989a6b66fd1a\
         491f1cdacbd07931620f83008ffc0ecc";
    const TEST_OKM_2: &str = "9b4e0d5b1879f253c5319615099b05aec5b06fa5e788bcfd1e9ea60d33436927\
         190814c322a62585c93c577bbaa3d307";

    // IEEE Std. 802.11-18/1104r0: "New Test Vectors for SAE"
    // Neither the 802.11-2016 nor the 802.11-2020 specs define a test vector result for the
    // confirm construction.  For this we use the proposed new test vectors in 802.11-18/1104r0.
    const TEST_LABEL_2: &str = "SAE KCK and PMK";
    const TEST_LOCAL_COMMIT: &str = "1300eb3bab1964e4a0ab05925ddf3339519138bc65d6cdc0f813dd6fd4344eb4\
         bfe44b5c21597658f4e3eddfb4b99f25b4d6540f32ff1fd5c530c60a79444861\
         0bc6de3d92bdbbd47d935980ca6cf8988ab6630be6764c885ceb9793970f6952\
         17eeff0d2170736b34696e7465726e6574";
    const TEST_PEER_COMMIT: &str = "13005564f045b2ea1e566cf1dd741f70d9be35d2df5b9a5502946ee03cf8dae2\
         7e1e05b8430eb7a99e24877ce69baf3dc580e309633d6b385f83ee1c3ec3591f\
         1a5393c06e805ddceb2fde50930dd7cfebb987c6ff9666af164eb5184d8e6662\
         ed6aff0d2170736b34696e7465726e6574";
    const TEST_KEYSEED: &str = "7457a00754dcc4e3dc2850c124d6bb8fa1699d7fa33bb0667d9c34eeb513deb9";
    const TEST_KCK: &str = "599d6f1e27548be8499dceed2feccf94818ce1c79f1b4eb3d6a53228a09bf3ed";
    const TEST_LOCAL_CONFIRM: &str = "010012d9d5c78c500526d36c41dbc56aedf2914cedddd7cad4a58c48f83dbde9\
         fc77";
    const TEST_PEER_CONFIRM: &str = "010002871cf906898b8060ec184143be77b8c08a8019b13eb6d0aef0d8383dfa\
         c2fd";
    const TEST_PMK: &str = "7aead86fba4c3221fc437f5f14d70d854ea5d5aac1690116793081eda4d557c5";

    #[test]
    fn test_kdf_sha256_256() {
        let p_vec = hex::decode(TEST_P).unwrap();
        for (seed, expected) in
            [(TEST_H_1, TEST_CAND_1), (TEST_H_2, TEST_CAND_2), (TEST_H_40, TEST_CAND_40)]
        {
            let mut cand = [0; 32];
            kdf_hash_length(&hex::decode(seed).unwrap(), TEST_LABEL, &p_vec, &mut cand);
            assert_eq!(hex::encode(cand), expected);
        }
    }

    #[test]
    fn test_kdf_sha256_512() {
        // (local_commit_scalar + peer_commit_scalar) mod r.
        let context =
            hex::decode("40a09b6017cebf0072843b5352aa2b4fb1a84a84c0fe5c235896466a2d3418b1")
                .unwrap();
        let mut kck_and_pmk = [0; 64];
        kdf_hash_length(
            &hex::decode(TEST_KEYSEED).unwrap(),
            TEST_LABEL_2,
            &context,
            &mut kck_and_pmk,
        );
        assert_eq!(hex::encode(&kck_and_pmk[..32]), TEST_KCK);
        assert_eq!(hex::encode(&kck_and_pmk[32..]), TEST_PMK);
    }

    #[test]
    fn test_kdf_sha256_short() {
        let key = hex::decode("f0f0f0f0").unwrap();
        let label = "LABELED!";
        let context = hex::decode("babababa").unwrap();
        let mut hash = [0; 16];
        kdf_hash_length(&key, label, &context, &mut hash);
        assert_ne!(hash, [0; 16]);
        kdf_hash_length(&key, label, &context, &mut []);
        kdf_hash_length(&[], "", &[], &mut []);
    }

    #[test]
    fn test_hkdf_extract() {
        let mut password_with_id: String = String::from(TEST_PASSWORD);
        password_with_id.push_str(TEST_IDENTIFIER);
        let pwd_seed = hkdf_extract(TEST_SSID.as_bytes(), password_with_id.as_bytes());
        assert_eq!(hex::encode(&pwd_seed[..]), TEST_PRK);
    }

    #[test]
    fn test_hkdf_expand() {
        let prk = hex::decode(TEST_PRK).unwrap();
        let okm_1 = hkdf_expand::<48>(&prk, TEST_INFO_1);
        assert_eq!(hex::encode(&okm_1[..]), TEST_OKM_1);
        let okm_2 = hkdf_expand::<48>(&prk, TEST_INFO_2);
        assert_eq!(hex::encode(&okm_2[..]), TEST_OKM_2);
    }

    #[test]
    fn test_confirm() {
        // IEEE Std. 802.11-2020 12.4.7.4
        // TEST_LOCAL_COMMIT and TEST_PEER_COMMIT contain constructed SAE commit messages; we parse
        // their fields here.
        let local_commit_bytes = hex::decode(TEST_LOCAL_COMMIT).unwrap();
        let local_commit_scalar = &local_commit_bytes[2..2 + 32];
        let local_commit_element = &local_commit_bytes[2 + 32..2 + 32 * 3];
        let peer_commit_bytes = hex::decode(TEST_PEER_COMMIT).unwrap();
        let peer_commit_scalar = &peer_commit_bytes[2..2 + 32];
        let peer_commit_element = &peer_commit_bytes[2 + 32..2 + 32 * 3];

        // IEEE Std. 802.11-2020 12.4.7.5
        // TEST_LOCAL_CONFIRM and TEST_PEER_CONFIRM contain constructed SAE confirm messages; we
        // parse their fields here.
        let local_confirm_bytes = hex::decode(TEST_LOCAL_CONFIRM).unwrap();
        let local_send_confirm =
            u16::from_le_bytes(*<&[u8; 2]>::try_from(&local_confirm_bytes[0..2]).unwrap());
        let local_confirm_element = &local_confirm_bytes[2..2 + 32];
        let peer_confirm_bytes = hex::decode(TEST_PEER_CONFIRM).unwrap();
        let peer_send_confirm =
            u16::from_le_bytes(*<&[u8; 2]>::try_from(&peer_confirm_bytes[0..2]).unwrap());
        let peer_confirm_element = &peer_confirm_bytes[2..2 + 32];

        let local_confirm = confirm(
            &hex::decode(TEST_KCK).unwrap(),
            local_send_confirm,
            &[local_commit_scalar, local_commit_element, peer_commit_scalar, peer_commit_element],
        );
        assert_eq!(hex::encode(&local_confirm[..]), hex::encode(local_confirm_element));

        let peer_confirm = confirm(
            &hex::decode(TEST_KCK).unwrap(),
            peer_send_confirm,
            &[peer_commit_scalar, peer_commit_element, local_commit_scalar, local_commit_element],
        );
        assert_eq!(hex::encode(&peer_confirm[..]), hex::encode(peer_confirm_element));
    }
}
