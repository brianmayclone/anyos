// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use super::suite_selector;
use crate::ie::rsn::suite_selector::OUI;
use crate::organization::Oui;
use core::fmt;

// IEEE Std 802.11-2016, 9.4.2.25.3, Table 9-133
pub const PSK: u8 = 2;
#[cfg(feature = "pmf")]
pub const PSK_SHA256: u8 = 6;
#[cfg(feature = "pmf")]
pub const SAE: u8 = 8;
#[cfg(feature = "pmf")]
pub const OWE: u8 = 18;

pub const AKM_PSK: Akm = Akm::new_dot11(PSK);
#[cfg(feature = "pmf")]
pub const AKM_PSK_SHA256: Akm = Akm::new_dot11(PSK_SHA256);
#[cfg(feature = "wpa3")]
pub const AKM_SAE: Akm = Akm::new_dot11(SAE);
#[cfg(feature = "owe")]
pub const AKM_OWE: Akm = Akm::new_dot11(OWE);

#[derive(PartialOrd, PartialEq, Eq, Clone, Copy)]
pub struct Akm {
    pub oui: Oui,
    pub suite_type: u8,
}

impl Akm {
    /// Creates a new AKM instance for 802.11 specified AKMs.
    /// See IEEE Std 802.11-2016, 9.4.2.25.3, Table 9-133.
    pub const fn new_dot11(suite_type: u8) -> Self {
        Akm { oui: OUI, suite_type }
    }

    /// Only AKMs specified in IEEE 802.11-2016, 9.4.2.25.4, Table 9-133 have known algorithms.
    pub fn has_known_algorithm(&self) -> bool {
        // Support MSFT PSK for WPA1 as well as 802.11 PSK.
        if self.is_vendor_specific() {
            return self.oui == Oui::MSFT && self.suite_type == PSK;
        }
        match self.suite_type {
            PSK => true,
            #[cfg(feature = "pmf")]
            PSK_SHA256 => true,
            #[cfg(feature = "wpa3")]
            SAE => true,
            #[cfg(feature = "owe")]
            OWE => true,
            _ => false,
        }
    }

    pub fn is_vendor_specific(&self) -> bool {
        // IEEE 802.11-2016, 9.4.2.25.4, Table 9-133
        !self.oui.eq(&OUI)
    }

    // IEEE 802.11-2024, 12.7.3, Table 12-11
    pub fn mic_bytes(&self) -> Option<u16> {
        self.has_known_algorithm().then_some(16)
    }
}

impl suite_selector::Factory for Akm {
    type Suite = Akm;

    fn new(oui: Oui, suite_type: u8) -> Self::Suite {
        Akm { oui, suite_type }
    }
}

impl fmt::Debug for Akm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02X}-{:02X}-{:02X}:{}", self.oui[0], self.oui[1], self.oui[2], self.suite_type)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_new_dot11() {
        let psk = AKM_PSK;
        assert!(!psk.is_vendor_specific());
        assert!(psk.has_known_algorithm());
    }

    #[test]
    fn test_msft_akm() {
        let psk = Akm { oui: Oui::MSFT, suite_type: PSK };
        assert!(psk.is_vendor_specific());
        assert!(psk.has_known_algorithm());
    }
}
