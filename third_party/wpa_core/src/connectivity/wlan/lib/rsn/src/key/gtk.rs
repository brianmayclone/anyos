// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::rsn::cipher::Cipher;
use crate::key::Tk;
use crate::wlan_rsn::{Error, rsn_ensure};
use zeroize::Zeroizing;

pub struct Gtk {
    pub identity: GtkIdentity,
    key_rsc: [u8; 8],
}

// The RSC is only needed for the installation request. Keep just the
// key and slot in history so changing the RSC cannot cause reinstallation.
#[derive(Eq)]
pub struct GtkIdentity {
    bytes: Zeroizing<[u8; 32]>,
    tk_len: u8,
    key_id: u8,
}

impl PartialEq for GtkIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.key_id == other.key_id && self.eq_tk(other)
    }
}

impl Gtk {
    pub fn from_bytes(
        gtk_bytes: &[u8],
        cipher: Cipher,
        key_id: u8,
        key_rsc: u64,
    ) -> Result<Gtk, Error> {
        // IEEE 802.11-2016 12.7.4 EAPOL-Key frame notation
        // Accept key ID zero for interoperability. Only two bits are defined.
        rsn_ensure!(key_id < 4, Error::InvalidKeyDataContent);

        let tk_len = cipher.tk_bytes().ok_or(Error::GtkHierarchyUnsupportedCipherError)?;
        rsn_ensure!(gtk_bytes.len() == usize::from(tk_len), Error::InvalidKeyDataLength);

        let mut bytes = Zeroizing::new([0; 32]);
        bytes[..gtk_bytes.len()].copy_from_slice(gtk_bytes);
        let identity = GtkIdentity { bytes, tk_len, key_id };
        Ok(Gtk { identity, key_rsc: key_rsc.to_be_bytes() })
    }

    pub fn key_id(&self) -> u8 {
        self.identity.key_id
    }

    pub fn key_rsc(&self) -> [u8; 8] {
        self.key_rsc
    }
}

impl Tk for GtkIdentity {
    fn tk(&self) -> &[u8] {
        &self.bytes[0..usize::from(self.tk_len)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ie::rsn::cipher::CIPHER_CCMP_128;

    #[test]
    fn gtk_equality_ignores_only_the_rsc() {
        let gtk =
            |key, id, rsc| Gtk::from_bytes(&[key; 16], CIPHER_CCMP_128, id, rsc).unwrap().identity;
        assert!(gtk(1, 0, 1) == gtk(1, 0, 2));
        assert!(gtk(1, 0, 1) != gtk(2, 0, 1));
        assert!(gtk(1, 0, 1) != gtk(1, 1, 1));
        assert!(Gtk::from_bytes(&[1; 16], CIPHER_CCMP_128, 4, 1).is_err());
        assert!(Gtk::from_bytes(&[1; 17], CIPHER_CCMP_128, 1, 1).is_err());
    }
}
