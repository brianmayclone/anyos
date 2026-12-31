// Copyright 2018, 2019 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

use crate::ie::ApIes;
use crate::key::exchange::handshake::fourway;
use crate::key::pmk::Ssid;
use crate::protection::SecurityContext;
use crate::rsna::esssa::Ptksa;
use crate::wlan_rsn::auth;
use crate::{ConfigError, Mode, Pmk};
#[cfg(feature = "wpa3")]
use crate::{PmksaCaching, PweMethod};

/// Validated, owned inputs for a single association.
pub struct Association {
    pub(crate) ptksa: Ptksa,
    pub(crate) ssid: Option<Ssid>,
}

impl Association {
    /// Exact station security elements for EAPOL message 2.
    ///
    /// Use these for the association request too, except with OWE. Its
    /// request also includes the public key from `Owe::association_ies`.
    ///
    /// This includes the PMKID when the driver uses PMKSA caching. If firmware
    /// inserts the PMKID itself, these are the expected bytes after insertion.
    #[must_use]
    pub fn station_ies(&self) -> &[u8] {
        self.ptksa.config().station_ies()
    }

    /// Supply unicast addresses, a PSK and complete AP elements including ID and length.
    /// For WPA3, obtain the association from SAE or the driver's PMK callback.
    /// For Enhanced Open, complete an `Owe` exchange instead.
    /// Use [`Self::station_ies`] for the station's association request.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError::InvalidAddress`] for identical, zero or multicast
    /// addresses. Rejects SAE and OWE and propagates element errors from [`Mode::validate_ap`].
    pub fn new(
        mode: Mode,
        station: [u8; 6],
        ap: [u8; 6],
        mut pmk: Pmk,
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
    ) -> Result<Self, ConfigError> {
        #[cfg(feature = "wpa3")]
        if matches!(mode, Mode::Wpa3(_)) {
            return Err(ConfigError::UnsupportedMode);
        }
        #[cfg(feature = "owe")]
        if mode == Mode::Owe {
            return Err(ConfigError::UnsupportedMode);
        }
        let cfg = Self::fourway_config(
            SecurityContext { mode, ie: ap_ie, rsnxe },
            station,
            ap,
            #[cfg(feature = "wpa3")]
            PmksaCaching::Disabled,
        )?;
        let ssid = pmk.ssid.take();
        let mut ptksa = Ptksa::uninitialized(cfg);
        let mut auth_method = auth::Method::Psk(Some(pmk.pmk));
        ptksa.initialize(auth_method.take_pmk().ok_or(ConfigError::UnsupportedMode)?);
        Ok(Self { ptksa, ssid })
    }

    #[cfg(feature = "wpa3")]
    pub(crate) fn new_sae(
        pwe_method: PweMethod,
        station: [u8; 6],
        peer: [u8; 6],
        ssid: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
        caching: PmksaCaching,
    ) -> Result<Self, ConfigError> {
        let mode = Mode::Wpa3(pwe_method);
        let cfg = Self::fourway_config(
            SecurityContext { mode, ie: ap_ie, rsnxe },
            station,
            peer,
            caching,
        )?;
        Ok(Self { ptksa: Ptksa::uninitialized(cfg), ssid: Some(Ssid::new(ssid)?) })
    }

    #[cfg(feature = "owe")]
    pub(crate) fn new_owe(
        station: [u8; 6],
        peer: [u8; 6],
        ssid: &[u8],
        ap_ie: &[u8],
        rsnxe: Option<&[u8]>,
    ) -> Result<Self, ConfigError> {
        let cfg = Self::fourway_config(
            SecurityContext { mode: Mode::Owe, ie: ap_ie, rsnxe },
            station,
            peer,
            #[cfg(feature = "wpa3")]
            PmksaCaching::Disabled,
        )?;
        Ok(Self { ptksa: Ptksa::uninitialized(cfg), ssid: Some(Ssid::new(ssid)?) })
    }

    /// Use the RSNE that the driver put into the association request itself.
    ///
    /// Message 2 has to repeat exactly these bytes. Only the capabilities
    /// and an empty PMKID list may differ from the profile. Both agree on
    /// whether management frames are protected. Call this before the exchange starts.
    ///
    /// # Errors
    ///
    /// Returns an error if the element selects anything else than the profile.
    #[cfg(feature = "wpa3")]
    pub fn adopt_station_rsne(&mut self, ie: &[u8]) -> Result<(), ConfigError> {
        self.ptksa.config_mut().adopt_station_rsne(ie)
    }

    fn fourway_config(
        context: SecurityContext<'_>,
        station: [u8; 6],
        ap: [u8; 6],
        #[cfg(feature = "wpa3")] caching: PmksaCaching,
    ) -> Result<fourway::Config, ConfigError> {
        if station == ap || [station, ap].iter().any(|a| *a == [0; 6] || a[0] & 1 != 0) {
            return Err(ConfigError::InvalidAddress);
        }
        // Borrow both inline suite lists directly from the parser result.
        let protection = context.authenticator_supplicant_protection();
        let (a_protection, s_protection) = protection.as_ref().map_err(|&error| error)?;
        #[cfg(feature = "wpa3")]
        let pmksa_caching_supported = caching == PmksaCaching::Enabled;
        fourway::Config::new(
            station,
            s_protection,
            ap,
            a_protection,
            context.mode,
            ApIes::new(context.ie, context.rsnxe)?,
            #[cfg(feature = "wpa3")]
            pmksa_caching_supported,
        )
    }
}
