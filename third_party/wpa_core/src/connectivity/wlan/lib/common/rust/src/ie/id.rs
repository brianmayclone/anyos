// Copyright 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout, Unaligned};

#[repr(C, packed)]
#[derive(
    Eq, PartialEq, Hash, IntoBytes, KnownLayout, FromBytes, Immutable, Unaligned, Copy, Clone, Debug,
)]
pub struct Id(pub u8);

// IEEE Std 802.11-2024, 9.4.2.1, Table 9-130
impl Id {
    #[cfg(test)]
    pub const SSID: Self = Self(0);
    #[cfg(test)]
    pub const SUPPORTED_RATES: Self = Self(1);
    pub const RSNE: Self = Self(48);
    pub const VENDOR_SPECIFIC: Self = Self(221);
    pub const RSNXE: Self = Self(244);
    pub const EXTENSION: Self = Self(255);
}

#[repr(C, packed)]
#[derive(
    Eq, PartialEq, Hash, IntoBytes, KnownLayout, FromBytes, Immutable, Unaligned, Copy, Clone, Debug,
)]
pub struct ExtendedId(pub u8);

// IEEE Std 802.11-2024, 9.4.2.1, Table 9-130
impl ExtendedId {
    pub const DIFFIE_HELLMAN_PARAM: Self = Self(32);
}

#[derive(Eq, PartialEq, Hash, Copy, Clone, Debug)]
pub enum IeType {
    Ieee {
        id: Id,
        extension: Option<u8>,
    },
    // Known specific vendor IE with 4 bytes header (OUI + OUI type), such as Owe Transition IE.
    Vendor4 {
        vendor_ie_hdr: [u8; 4], // OUI (3B), OUI type (1B)
    },
    // Known specific vendor IE with 6 bytes header (OUI + OUI type + type + subtype), such as
    // WMM Param and WMM Info IEs.
    //
    // Unknown vendor IEs are also placed here.
    // TODO(https://fxbug.dev/42150940): Consider adding a separate variant for unknown vendor IEs
    Vendor6 {
        // TODO(https://fxbug.dev/42150940): The Vendor Specific element defined by IEEE 802.11-2016 9.4.2.26
        // does not have a header length of 6. Instead, the OUI is noted to be either 3 or 5
        // bytes and the vendor determines the remainder of the contents.
        vendor_ie_hdr: [u8; 6], // OUI (3B), OUI type (1B), type (1B), subtype (1B)
    },
}

const OWE_TRANSITION_HEADER: [u8; 4] =
    [0x50, 0x6f, 0x9a, super::owe_transition::VENDOR_SPECIFIC_TYPE];

macro_rules! ie_type_basic_const {
    ($id:ident) => {
        pub const $id: Self = Self::new_basic(Id::$id);
    };
}

macro_rules! ie_type_extended_const {
    ($id:ident) => {
        pub const $id: Self = Self::new_extended(ExtendedId::$id.0);
    };
}

impl IeType {
    ie_type_basic_const!(RSNE);
    ie_type_basic_const!(RSNXE);

    ie_type_extended_const!(DIFFIE_HELLMAN_PARAM);

    pub const OWE_TRANSITION: Self = Self::new_vendor4(OWE_TRANSITION_HEADER);

    pub const fn new_basic(id: Id) -> Self {
        Self::Ieee { id, extension: None }
    }

    pub const fn new_extended(ext_id: u8) -> Self {
        Self::Ieee { id: Id::EXTENSION, extension: Some(ext_id) }
    }

    pub fn new_vendor(vendor_ie_body: &[u8]) -> Option<Self> {
        if vendor_ie_body.len() >= 4 && vendor_ie_body[0..4] == OWE_TRANSITION_HEADER {
            Some(Self::OWE_TRANSITION)
        } else if vendor_ie_body.len() >= 6 {
            let mut header = [0u8; 6];
            header.copy_from_slice(&vendor_ie_body[0..6]);
            Some(Self::new_vendor6(header))
        } else {
            None
        }
    }

    pub const fn new_vendor4(vendor_ie_hdr: [u8; 4]) -> Self {
        Self::Vendor4 { vendor_ie_hdr }
    }

    pub const fn new_vendor6(vendor_ie_hdr: [u8; 6]) -> Self {
        Self::Vendor6 { vendor_ie_hdr }
    }

    /// Number of bytes consumed from the IE body to construct `IeType`
    pub fn extra_len(&self) -> usize {
        self.extra_bytes().len()
    }

    /// Return the bytes consumed from the IE body (not IE header) to construct `IeType`
    pub fn extra_bytes(&self) -> &[u8] {
        match self {
            Self::Ieee { extension, .. } => extension.as_slice(),
            Self::Vendor4 { vendor_ie_hdr } => &vendor_ie_hdr[..],
            Self::Vendor6 { vendor_ie_hdr } => &vendor_ie_hdr[..],
        }
    }
}
