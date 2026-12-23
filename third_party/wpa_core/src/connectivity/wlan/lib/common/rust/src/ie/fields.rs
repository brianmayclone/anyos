// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use zerocopy::{ByteSlice, FromBytes, Immutable, IntoBytes, KnownLayout, Ref, Unaligned};

// IEEE Std 802.11-2020, 9.4.2.241
#[derive(Debug)]
pub struct RsnxeView<B: ByteSlice> {
    pub rsnxe_octet_1: Option<Ref<B, RsnxeOctet1>>,
    pub remaining: B,
}

#[repr(C)]
#[derive(
    Debug, PartialEq, Eq, Hash, IntoBytes, KnownLayout, FromBytes, Immutable, Clone, Copy, Unaligned,
)]
pub struct RsnxeOctet1(pub u8);

// Accessors for the bits used by the supplicant, in place of wlan_bitfield.
impl RsnxeOctet1 {
    pub fn field_length(self) -> u8 {
        self.0 & 0x0f
    }

    #[cfg(test)]
    pub fn protected_twt_operations_support(self) -> bool {
        self.0 & (1 << 4) != 0
    }

    #[cfg(any(feature = "wpa3", test))]
    pub fn sae_hash_to_element(self) -> bool {
        self.0 & (1 << 5) != 0
    }

    #[cfg(feature = "wpa3")]
    pub const fn with_sae_hash_to_element(self, value: bool) -> Self {
        Self((self.0 & !(1 << 5)) | ((value as u8) << 5))
    }
}

#[cfg(feature = "owe")]
/// IEEE Std 802.11-2024, 9.4.2.312
#[derive(Debug)]
pub struct DiffieHellmanParamView<B: ByteSlice> {
    pub group: u16,
    pub public_key: B,
}
