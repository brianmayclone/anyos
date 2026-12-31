// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ConfigError;
use crate::key::pmk::{Pmk, Ssid};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use zeroize::{Zeroize, Zeroizing};

type HmacSha1 = Hmac<Sha1>;
pub type Psk = Zeroizing<[u8; 32]>;
const ITERS: u32 = 4096;

fn for_derivation(passphrase: &[u8], ssid: &[u8]) -> Result<Pmk, ConfigError> {
    // IEEE Std 802.11-2016, J.4.1 provides a reference implementation that describes the
    // passphrase as:
    //
    //   ... sequence of between 8 and 63 ASCII-encoded characters ... Each character in the
    //   pass-phrase has an encoding in the range 32 to 126 (decimal).
    // anyOS also takes other characters as UTF-8, as other stations do. APs
    // accept such passphrases and hash the same bytes.
    if !(8..=63).contains(&passphrase.len())
        || passphrase.iter().any(u8::is_ascii_control)
        || core::str::from_utf8(passphrase).is_err()
    {
        return Err(ConfigError::InvalidPassphrase);
    }
    Ok(Pmk { ssid: Some(Ssid::new(ssid)?), ..Pmk::from_pmk(Zeroizing::new([0; 32])) })
}

pub fn compute(passphrase: &[u8], ssid: &[u8]) -> Result<Pmk, ConfigError> {
    let mut pmk = for_derivation(passphrase, ssid)?;
    // Compute PSK: IEEE Std 802.11-2016, J.4.1
    // PBKDF2-HMAC-SHA1 is required for PSK computation.
    pbkdf2::pbkdf2_hmac::<Sha1>(passphrase, ssid, ITERS, &mut pmk.pmk[..]);
    Ok(pmk)
}

pub fn compute_while(
    passphrase: &[u8],
    ssid: &[u8],
    mut keep_going: impl FnMut() -> bool,
) -> Result<Pmk, ConfigError> {
    let mut pmk = for_derivation(passphrase, ssid)?;

    // RustCrypto's one-shot PBKDF2 has no cancellation hook. Schedule
    // its HMAC rounds here only when the caller needs bounded polling.
    let prf = HmacSha1::new_from_slice(passphrase).map_err(|_| ConfigError::InvalidPassphrase)?;
    let mut u = Zeroizing::new([0u8; 20]);
    for (index, block) in (1u32..).zip(pmk.pmk.chunks_mut(20)) {
        for round in 0..ITERS {
            if round % 64 == 0 && !keep_going() {
                return Err(ConfigError::Cancelled);
            }
            let mut hmac = prf.clone();
            if round == 0 {
                hmac.update(ssid);
                hmac.update(&index.to_be_bytes());
            } else {
                hmac.update(&u[..]);
            }
            let mut digest = hmac.finalize().into_bytes();
            u.copy_from_slice(&digest);
            digest.as_mut_slice().zeroize();
            for (out, byte) in block.iter_mut().zip(u.iter()) {
                *out ^= byte;
            }
        }
    }
    Ok(pmk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use hex::FromHex;

    fn assert_psk(password: &str, ssid: &str, expected: &str) {
        let psk = compute(password.as_bytes(), ssid.as_bytes()).expect("computing PSK failed");
        let expected = Vec::from_hex(expected).unwrap();
        assert_eq!(&psk.pmk[..], &expected[..]);
        let polled = compute_while(password.as_bytes(), ssid.as_bytes(), || true).unwrap();
        assert_eq!(*polled.pmk, *psk.pmk);
    }

    // IEEE Std 802.11-2016, J.4.2, Test case 1
    #[test]
    fn test_psk_test_case_1() {
        assert_psk(
            "password",
            "IEEE",
            "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e",
        );
    }

    // IEEE Std 802.11-2016, J.4.2, Test case 2
    #[test]
    fn test_psk_test_case_2() {
        assert_psk(
            "ThisIsAPassword",
            "ThisIsASSID",
            "0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af",
        );
    }

    // IEEE Std 802.11-2016, J.4.2, Test case 3
    #[test]
    fn test_psk_test_case_3() {
        assert_psk(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ",
            "becb93866bb8c3832cb777c2f559807c8c59afcb6eae734885001300a981cc62",
        );
    }

    #[test]
    fn test_psk_too_short_password() {
        let result = compute("short".as_bytes(), b"Some SSID");
        assert!(result.is_err());
    }

    #[test]
    fn test_psk_too_long_password() {
        let result = compute(
            "1234567890123456789012345678901234567890123456789012345678901234".as_bytes(),
            b"Some SSID",
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_psk_ascii_bounds_password() {
        let result = compute("\x20ASCII Bound Test \x7E".as_bytes(), b"Some SSID");
        assert!(result.is_ok());
    }

    #[test]
    fn test_psk_non_ascii_password() {
        // Computed with Python's hashlib.pbkdf2_hmac over the UTF-8 bytes.
        assert_psk(
            "パスワード",
            "Some SSID",
            "8e2c50f5b139babca03c88e93e42e1faf123322d9884c6a33c7c9fc8c565da71",
        );
    }

    #[test]
    fn test_psk_invalid_encoding_password() {
        assert!(compute(&[0xFFu8; 32], b"Some SSID").is_err());
    }
}
