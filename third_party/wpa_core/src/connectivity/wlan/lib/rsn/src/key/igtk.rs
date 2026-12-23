// Copyright 2020 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::rsn::cipher::{CIPHER_BIP_CMAC_128, Cipher};
use crate::key::Tk;
use crate::wlan_rsn::key_data::kde;
use crate::wlan_rsn::{Error, rsn_ensure};
use zeroize::Zeroizing;

/// Integrity group temporal key for BIP-CMAC-128. Borrowed until installation
/// is confirmed. The driver must reject stale group management frames.
#[derive(Eq)]
pub struct Igtk {
    igtk: Zeroizing<[u8; 16]>,
    /// Management key slot, either 4 or 5.
    pub key_id: u16,
    /// Initial integrity packet number in the six-octet KDE wire order.
    pub ipn: [u8; 6],
}

/// PartialEq explicitly excludes the IPN (Integrity Packet Number).
/// Ignore it to prevent key re-installation on retransmissions.
impl PartialEq for Igtk {
    fn eq(&self, other: &Self) -> bool {
        self.key_id == other.key_id && self.eq_tk(other)
    }
}

impl Igtk {
    /// The 16-byte BIP-CMAC-128 key.
    #[must_use]
    pub fn bytes(&self) -> &[u8; 16] {
        &self.igtk
    }

    pub(crate) fn from_kde(element: kde::Igtk<'_>, cipher: Cipher) -> Result<Self, Error> {
        rsn_ensure!(cipher == CIPHER_BIP_CMAC_128, Error::UnsupportedCipherSuite);
        rsn_ensure!(matches!(element.id, 4 | 5), Error::InvalidKeyDataContent);
        let tk_len = usize::from(cipher.tk_bytes().ok_or(Error::UnsupportedCipherSuite)?);
        rsn_ensure!(
            element.igtk.len() == tk_len,
            Error::InvalidKeyLength(element.igtk.len(), tk_len)
        );
        let mut igtk = Zeroizing::new([0; 16]);
        igtk.copy_from_slice(element.igtk);
        Ok(Self { igtk, key_id: element.id, ipn: element.ipn })
    }
}

impl Tk for Igtk {
    fn tk(&self) -> &[u8] {
        &self.igtk[..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_igtk_from_kde_validation() {
        let key = |id, ipn, igtk| Igtk::from_kde(kde::Igtk { id, ipn, igtk }, CIPHER_BIP_CMAC_128);
        let exact_key = [0xaa; 16];
        let igtk = key(4, [0; 6], &exact_key).unwrap();
        assert_eq!(igtk.bytes(), &exact_key);
        assert!(igtk == key(4, [1; 6], &exact_key).unwrap());
        assert!(igtk != key(5, [0; 6], &exact_key).unwrap());
        assert!(key(4, [0; 6], &[0xcc; 15]).is_err());
        assert!(key(5, [0; 6], &[0xcc; 17]).is_err());
        assert!(key(6, [0; 6], &exact_key).is_err());
    }
}
