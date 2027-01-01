// Copyright 2026 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ConfigError;
#[cfg(any(feature = "wpa3", feature = "owe"))]
use crate::ie::rsn::pmkid::Pmkid;
use crate::wlan_rsn::psk::{self, Psk};
use zeroize::Zeroizing;

// Length is significant even for SSIDs that end in zero bytes.
#[derive(PartialEq, Eq)]
pub(crate) struct Ssid {
    bytes: Zeroizing<[u8; 32]>,
    len: u8,
}

impl Ssid {
    pub(crate) fn new(ssid: &[u8]) -> Result<Self, ConfigError> {
        let Ok(len @ 1..=32) = u8::try_from(ssid.len()) else {
            return Err(ConfigError::InvalidSsid);
        };
        let mut bytes = Zeroizing::new([0; 32]);
        bytes[..ssid.len()].copy_from_slice(ssid);
        Ok(Self { bytes, len })
    }
}

/// Pairwise master key. Keep it in the network profile and use [`Self::for_ssid`]
/// to issue an independent copy for each association, or move it directly into
/// [`crate::Association::new`] for one use. Each copy is wiped on drop.
///
/// Drop the retained key when the credential changes or the profile is removed.
/// The caller controls its lifetime. The supplicant has no global key cache.
pub struct Pmk {
    #[cfg_attr(
        any(feature = "wpa3", feature = "owe"),
        expect(clippy::struct_field_names, reason = "preserve f33 Pmk and PMKID field names")
    )]
    pub(crate) pmk: Psk,
    #[cfg(any(feature = "wpa3", feature = "owe"))]
    pub(crate) pmkid: Option<Pmkid>,
    pub(crate) ssid: Option<Ssid>,
}

impl Pmk {
    /// Import a raw PSK. Use [`Self::for_ssid`] to bind it to a network before
    /// starting a connection that should support roaming.
    #[must_use]
    pub fn new(key: [u8; 32]) -> Self {
        Self::from_pmk(Zeroizing::new(key))
    }

    #[cfg(any(feature = "wpa3", feature = "owe"))]
    pub(crate) fn with_pmkid(pmk: Psk, pmkid: Pmkid) -> Self {
        Self { pmk, pmkid: Some(pmkid), ssid: None }
    }

    pub(crate) fn from_pmk(pmk: Psk) -> Self {
        Self {
            pmk,
            #[cfg(any(feature = "wpa3", feature = "owe"))]
            pmkid: None,
            ssid: None,
        }
    }

    /// Copy a PMK for the specified network without repeating PBKDF2.
    ///
    /// A derived or previously bound key requires an exact SSID match. An
    /// unbound raw key takes its SSID from the caller. The original is unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidSsid`] for a different SSID or a length
    /// outside 1–32 bytes.
    pub fn for_ssid(&self, ssid: &[u8]) -> Result<Self, ConfigError> {
        let ssid = Ssid::new(ssid)?;
        if self.ssid.as_ref().is_some_and(|bound| bound != &ssid) {
            return Err(ConfigError::InvalidSsid);
        }
        Ok(Self { ssid: Some(ssid), ..Self::from_pmk(self.pmk.clone()) })
    }

    /// Derive a WPA PSK from 8–63 bytes of printable UTF-8 and a binary SSID.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidPassphrase`] for any other passphrase or
    /// [`ConfigError::InvalidSsid`] for an SSID outside 1–32 bytes.
    pub fn derive(passphrase: &[u8], ssid: &[u8]) -> Result<Self, ConfigError> {
        psk::compute(passphrase, ssid)
    }

    /// As [`Self::derive`], polling a deadline or cancellation predicate every
    /// 64 rounds. Returning false discards the partially derived key.
    ///
    /// # Errors
    ///
    /// Validates inputs as in [`Self::derive`] before the first poll. Returns
    /// [`ConfigError::Cancelled`] if `keep_going` returns false.
    pub fn derive_while(
        passphrase: &[u8],
        ssid: &[u8],
        keep_going: impl FnMut() -> bool,
    ) -> Result<Self, ConfigError> {
        psk::compute_while(passphrase, ssid, keep_going)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeroize::Zeroize;

    #[test]
    fn cancellable_derivation_matches_rustcrypto_at_input_limits() {
        for (pass, ssid) in [(&[b' '; 8][..], &[0xff][..]), (&[b'~'; 63], &[0; 32])] {
            let pmk = Pmk::derive(pass, ssid).unwrap();
            let mut calls = 0;
            let polled = Pmk::derive_while(pass, ssid, || {
                calls += 1;
                true
            })
            .unwrap();
            assert_eq!(*polled.pmk, *pmk.pmk);
            assert_eq!(calls, 128);
        }
    }

    #[test]
    fn reusable_keys_require_the_exact_binary_ssid() {
        let ssid = b"n\x00\xff\0";
        for pmk in [
            Pmk::derive(b"password", ssid).unwrap(),
            Pmk::derive_while(b"password", ssid, || true).unwrap(),
            Pmk::new([0x55; 32]).for_ssid(ssid).unwrap(),
        ] {
            for other in [&b""[..], b"n\0\xff", b"N\0\xff\0", b"n\0\xff\0\0", &[0; 33]] {
                assert!(matches!(pmk.for_ssid(other), Err(ConfigError::InvalidSsid)));
            }
            let mut copy = pmk.for_ssid(ssid).unwrap();
            assert_eq!(copy.pmk, pmk.pmk);
            copy.pmk.zeroize();
            assert_ne!(copy.pmk, pmk.pmk);
            let another = pmk.for_ssid(ssid).unwrap();
            drop(pmk);
            assert_ne!(another.pmk, copy.pmk);
            assert!(matches!(another.for_ssid(b"different"), Err(ConfigError::InvalidSsid)));
        }
    }

    #[test]
    fn credentials_are_bounded_and_cancellable() {
        for pass in [&b"1234567"[..], &[b' '; 64], b"1234567\0", b"passwor\xff"] {
            assert!(matches!(Pmk::derive(pass, b"s"), Err(ConfigError::InvalidPassphrase)));
            assert!(matches!(
                Pmk::derive_while(pass, b"s", || panic!("polled before validation")),
                Err(ConfigError::InvalidPassphrase)
            ));
        }
        for ssid in [&[][..], &[0; 33], &[0; 257]] {
            assert!(matches!(Pmk::derive(b"password", ssid), Err(ConfigError::InvalidSsid)));
            assert!(matches!(
                Pmk::derive_while(b"password", ssid, || panic!("polled before validation")),
                Err(ConfigError::InvalidSsid)
            ));
        }
        for stop_at in [1, 66, 128] {
            let mut calls = 0;
            assert!(matches!(
                Pmk::derive_while(b"password", b"s", || {
                    calls += 1;
                    calls < stop_at
                }),
                Err(ConfigError::Cancelled)
            ));
            assert_eq!(calls, stop_at);
        }
    }
}
