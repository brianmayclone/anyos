// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

pub mod handshake;

use crate::InstallKey;
use crate::eapol::MIC_LEN;
use crate::key::gtk::Gtk;
use crate::rsna::NegotiatedProtection;
use crate::wlan_rsn::{Error, rsn_ensure};

pub enum Key {
    // The KCK and KEK remain in the supplicant. Export only the TK.
    Ptk(InstallKey),
    Gtk(Gtk),
    #[cfg(feature = "pmf")]
    Igtk(crate::key::igtk::Igtk),
}

/// Computes and returns a serialized key frame's MIC.
/// Fails if the AKM has no associated integrity algorithm or MIC size.
pub fn compute_mic_from_buf(
    kck: &[u8],
    protection: &NegotiatedProtection,
    frame: &[u8],
) -> Result<[u8; MIC_LEN], Error> {
    let integrity_alg = protection.integrity_algorithm()?;
    let mic_len = protection.akm.mic_bytes().ok_or(Error::UnsupportedAkmSuite)? as usize;
    rsn_ensure!(mic_len == MIC_LEN, Error::InvalidMicSize);
    integrity_alg.compute(kck, frame)
}
