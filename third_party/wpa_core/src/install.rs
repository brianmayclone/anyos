// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// Portable key-installation boundary. The driver borrows this key until
// it confirms the current action.
use crate::Cipher;
use zeroize::Zeroizing;

/// Maximum distinct group keys remembered per association to prevent reinstallation.
pub const GTK_HISTORY_CAPACITY: usize = 16;

/// The traffic protected by a key or affected by a Michael MIC failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyType {
    /// Unicast traffic between the station and its AP.
    Pairwise,
    /// Broadcast and multicast traffic from the AP.
    Group,
}

/// Borrowed from a pending installation. The RSC is in EAPOL wire order.
pub struct InstallKey {
    /// Which traffic this key protects.
    pub kind: KeyType,
    /// The cipher negotiated during association.
    pub cipher: Cipher,
    /// Driver key slot. Pairwise keys always use zero.
    pub index: u8,
    /// Initial receive sequence counter in EAPOL wire order.
    pub rsc: [u8; 8],
    material: Zeroizing<[u8; 32]>,
}

impl InstallKey {
    /// Temporal key followed, for TKIP only, by station Tx MIC and station Rx MIC.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.material[..self.cipher.key_len()]
    }

    pub(crate) fn new(kind: KeyType, cipher: Cipher, index: u8, rsc: [u8; 8], key: &[u8]) -> Self {
        let mut material = Zeroizing::new([0; 32]);
        material[..key.len()].copy_from_slice(key);
        if cipher == Cipher::Tkip {
            // The PRF output and the GTK are both in authenticator order.
            material[16..].rotate_left(8);
        }
        Self { kind, cipher, index, rsc, material }
    }
}
