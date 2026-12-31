// Copyright 2018 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::wlan_fcg_crypto::sae::{self, AuthError, PweMethod, Timeout};
use crate::wlan_rsn::auth::{self, Method};
use crate::{Association, ConfigError, Mode, NonceSource};
use arrayvec::ArrayVec;

type MacAddr = [u8; 6];

/// State of the SAE authentication exchange, before association.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaeStatus {
    /// Waiting for a valid commit or confirm.
    Authenticating,
    /// Peer confirmation verified. The one-use association can be taken.
    Accepted,
    /// Discard this attempt. Starting another requires fresh randomness.
    Rejected(sae::RejectReason),
}

/// Opaque timer token for a single SAE exchange. Retain it until the
/// corresponding timer fires or a new token replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaeTimeout {
    pub(crate) exchange: [u8; 16],
    pub(crate) id: u64,
    pub(crate) kind: Timeout,
}

impl SaeTimeout {
    /// The caller sets the duration for this type of timer.
    #[must_use]
    pub fn kind(self) -> Timeout {
        self.kind
    }
}

/// Result of one SAE input. Transmit the frames in order and update the timer.
#[must_use]
pub struct SaeUpdates {
    pub(crate) frames: ArrayVec<sae::AuthFrameTx, 2>,
    /// Authentication state after handling the input.
    pub status: SaeStatus,
    /// Currently armed timer. Start it only when the token changes. An
    /// unchanged token retains its original deadline. None cancels it.
    pub timeout: Option<SaeTimeout>,
}

impl SaeUpdates {
    pub(crate) fn new() -> Self {
        Self { frames: ArrayVec::new(), status: SaeStatus::Authenticating, timeout: None }
    }

    /// Up to two authentication frames in transmission order.
    #[must_use]
    pub fn frames(&self) -> &[sae::AuthFrameTx] {
        &self.frames
    }
}

/// How the driver signals PMKSA caching in its SAE association request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PmksaCaching {
    /// Omit the PMKID from the station RSNE. Still check it if present in M1.
    #[default]
    Disabled,
    /// Include the driver's PMKID in the station RSNE and in message 2.
    Enabled,
}

/// One WPA3 connection or roam authenticated by a trusted driver or firmware.
///
/// The driver performs SAE or selects a valid PMKSA from its own cache.
/// Keep this object with the corresponding request and drop it on cancellation,
/// failure, timeout or a change of target.
///
/// Only [`Sae`](crate::Sae) handles SAE frames and timers. The type system rejects
/// mixing the two methods.
///
/// ```compile_fail,E0599
/// fn driver_sae_rejects_sme_sae_calls(request: &mut wpa_core::DriverSae) {
///     request.initiate_sae();
/// }
/// ```
pub struct DriverSae {
    pub(crate) association: Association,
}

impl DriverSae {
    /// Validate the target's complete RSNE and optional RSNXE before offloading SAE.
    ///
    /// Select [`PmksaCaching::Enabled`] only when the association request will
    /// carry the PMKID returned by this driver.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for invalid addresses, an SSID outside 1–32 bytes,
    /// malformed elements or an AP incompatible with WPA3 and required PMF.
    pub fn new(
        station: MacAddr,
        peer: MacAddr,
        ssid: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        caching: PmksaCaching,
    ) -> Result<Self, ConfigError> {
        let pwe_method = PweMethod::from_rsnxe(rsnxe);
        let association =
            Association::new_sae(pwe_method, station, peer, ssid, ap_ie, rsnxe, caching)?;
        Ok(Self { association })
    }

    /// Selected SAE mode. [`Mode::station_ies`] gives the base elements before
    /// any PMKID insertion by firmware.
    #[must_use]
    pub fn mode(&self) -> Mode {
        self.association.ptksa.config().mode
    }

    /// Complete this request with the driver's SAE PMK and PMKID.
    ///
    /// Accept only the result for this request's station, peer, network and
    /// credential. The driver owns cache expiry and invalidation. The core
    /// wipes its PMK copy after accepting M3 or discarding the association.
    /// Use [`Association::station_ies`] for the final on-air elements.
    #[must_use]
    pub fn on_pmk_available(mut self, pmk: &[u8; 32], pmkid: &[u8; 16]) -> Association {
        self.association.ptksa.initialize(auth::driver_pmk(pmk, pmkid));
        self.association
    }
}

/// One group 19 SAE exchange, bound to the station, BSSID, SSID and AP elements.
///
/// Start with [`Self::initiate_sae`], or pass the peer's first commit to
/// [`Self::handle_frame`]. For each update, send the frames and honor the
/// timer token. Apply an overall authentication deadline in the caller.
/// Drop this object if transmission fails, the target changes or the attempt
/// is cancelled. Never automatically fall back to PSK on failure.
pub struct Sae {
    auth_method: Method,
    target: Option<Association>,
    pwe_method: PweMethod,
}

impl Sae {
    /// Prepare SAE using the complete AP RSNE and optional RSNXE. Select
    /// hash-to-element when advertised, otherwise hunting and pecking.
    /// The password is borrowed only during this call. Supply a CSPRNG
    /// capable of independent draws for the private value and mask.
    ///
    /// # Errors
    ///
    /// Rejects incompatible or malformed AP elements, invalid addresses,
    /// SSIDs outside 1–32 bytes, passwords outside 1–63 bytes, entropy
    /// failures and failure to produce a password element.
    pub fn new(
        station: MacAddr,
        peer: MacAddr,
        ssid: &[u8],
        password: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        source: &mut impl NonceSource,
    ) -> Result<Self, AuthError> {
        let method = PweMethod::from_rsnxe(rsnxe);
        Self::with_method(method, station, peer, ssid, password, ap_ie, rsnxe, source)
    }

    /// The same with hunting and pecking, even if the AP also offers
    /// hash-to-element. For drivers that cannot send the newer commit.
    ///
    /// # Errors
    ///
    /// As for [`Self::new`].
    pub fn new_looping(
        station: MacAddr,
        peer: MacAddr,
        ssid: &[u8],
        password: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        source: &mut impl NonceSource,
    ) -> Result<Self, AuthError> {
        Self::with_method(PweMethod::Loop, station, peer, ssid, password, ap_ie, rsnxe, source)
    }

    #[expect(clippy::too_many_arguments, reason = "the parameters of the public constructors")]
    fn with_method(
        pwe_method: PweMethod,
        station: MacAddr,
        peer: MacAddr,
        ssid: &[u8],
        password: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        source: &mut impl NonceSource,
    ) -> Result<Self, AuthError> {
        let target = Association::new_sae(
            pwe_method,
            station,
            peer,
            ssid,
            ap_ie,
            rsnxe,
            PmksaCaching::Disabled,
        )?;
        let auth_method = Method::new_sae(station, peer, ssid, password, pwe_method, source)?;
        Ok(Self { auth_method, target: Some(target), pwe_method })
    }

    /// Use [`Mode::station_ies`] on this mode when requesting association.
    #[must_use]
    pub fn mode(&self) -> Mode {
        Mode::Wpa3(self.pwe_method)
    }

    // Only the software method can be constructed by Sae::new. External
    // frames and timer tokens are checked inside the method.
    fn dispatch(
        &mut self,
        event: impl FnOnce(&mut Method, &mut SaeUpdates) -> Result<(), auth::AuthError>,
    ) -> SaeUpdates {
        let mut updates = SaeUpdates::new();
        event(&mut self.auth_method, &mut updates).expect("Sae owns a software SAE method");
        updates
    }

    /// Send the station's first Commit. Further calls have no effect.
    pub fn initiate_sae(&mut self) -> SaeUpdates {
        self.dispatch(Method::on_sae_handshake_ind)
    }

    /// Handle an algorithm 3 authentication frame addressed to the station.
    /// Frames from other peers and malformed frames are ignored.
    pub fn handle_frame(&mut self, peer: MacAddr, frame_rx: sae::AuthFrameRx<'_>) -> SaeUpdates {
        self.dispatch(|method, sink| method.on_sae_frame_rx(sink, peer, frame_rx))
    }

    /// Deliver the current timer when due. Stale or cancelled tokens are ignored.
    pub fn handle_timeout(&mut self, event: SaeTimeout) -> SaeUpdates {
        self.dispatch(|method, sink| method.on_sae_timeout(sink, event))
    }

    /// Transfer the verified PMK and PMKID into one association with the
    /// selected peer. Returns None before success, after expiry or on reuse.
    /// Cancel the SAE timer when taking the association. Discard the exchange
    /// once associated. A different BSSID needs a fresh exchange.
    #[must_use]
    pub fn take_association(&mut self) -> Option<Association> {
        let pmk = self.auth_method.take_pmk()?;
        let mut target = self.target.take()?;
        target.ptksa.initialize(pmk);
        Some(target)
    }
}
