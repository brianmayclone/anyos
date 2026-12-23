// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// The caller supplies the selected BSS and reports the driver's result.
// Keep the old link intact until the candidate passes all preflight checks.
use super::{Association, AssociationId, Error, Failure, NonceSource, Phase, Supplicant};

#[cfg(feature = "owe")]
use crate::{Mode, Owe, OweError, ie};

#[cfg(feature = "owe")]
pub(crate) fn initiate_owe(
    association: &mut Association,
    source: &mut impl NonceSource,
) -> Result<[u8; ie::OWE_REQUEST_LEN], OweError> {
    use crate::append::Append;
    use crate::buffer_writer::BufferWriter;
    use zerocopy::IntoBytes;

    let public_key = association.ptksa.initiate_owe(source)?;
    let mut ies = [0; ie::OWE_REQUEST_LEN];
    let mut writer = BufferWriter::new(&mut ies[..]);
    let header = ie::Header { id: ie::Id::EXTENSION, body_len: ie::OWE_DH_BODY_LEN };
    for part in [
        association.station_ies(),
        header.as_bytes(),
        ie::ExtendedId::DIFFIE_HELLMAN_PARAM.as_bytes(),
        &public_key.group_id.to_le_bytes(),
        &public_key.key,
    ] {
        writer.append_bytes(part).map_err(|_| OweError::UnexpectedEvent)?;
    }
    if writer.remaining() != 0 {
        return Err(OweError::UnexpectedEvent);
    }
    Ok(ies)
}

#[cfg(feature = "owe")]
pub(crate) fn parse_diffie_hellman_param_from_ies(ies: &[u8]) -> Result<(u16, &[u8]), OweError> {
    use OweError::InvalidResponse;
    use ie::{IeSummaryIter, IeType, rsn::rsne};

    // RFC 8110 section 4.3. With no cached PMK, a successful response must
    // negotiate OWE and carry a fresh public key. Check the entire IE list
    // for truncation and duplicates, including elements after the key.
    let mut iter = IeSummaryIter::new(ies);
    let mut rsne_seen = false;
    let mut extension_seen = false;
    let mut dh_param = None;
    for (ie_type, range) in iter.by_ref() {
        // The iterator gives body ranges. The RSN parsers expect the
        // complete basic IE, including its two-byte header.
        let full_ie = || ies.get(range.start.checked_sub(size_of::<ie::Header>())?..range.end);
        match ie_type {
            IeType::DIFFIE_HELLMAN_PARAM if dh_param.is_none() => {
                let body = ies.get(range).ok_or(InvalidResponse)?;
                dh_param = Some(ie::parse_diffie_hellman_param(body).ok_or(InvalidResponse)?);
            }
            IeType::RSNE if !rsne_seen => {
                let element = full_ie().ok_or(InvalidResponse)?;
                let (_, ap_rsne) = rsne::from_owe_response(element).map_err(|_| InvalidResponse)?;
                if !ap_rsne.is_owe_rsn_compatible() {
                    return Err(InvalidResponse);
                }
                rsne_seen = true;
            }
            IeType::RSNXE if !extension_seen => {
                Mode::Owe.validate_rsnxe(Some(full_ie().ok_or(InvalidResponse)?))?;
                extension_seen = true;
            }
            IeType::RSNE | IeType::RSNXE | IeType::DIFFIE_HELLMAN_PARAM => {
                return Err(InvalidResponse);
            }
            _ => (),
        }
    }
    if !iter.is_complete() || !rsne_seen {
        return Err(InvalidResponse);
    }
    let dh_param = dh_param.ok_or(InvalidResponse)?;
    Ok((dh_param.group, dh_param.public_key))
}

impl<R: NonceSource> Supplicant<R> {
    /// Commit to an ordinary roam before requesting reassociation.
    ///
    /// Build `target` with the new AP's IEs and the same network credential
    /// using [`crate::Pmk::for_ssid`] or the target's own SAE result. Both associations
    /// need an SSID binding and the same mode, including the SAE password
    /// element method when applicable.
    ///
    /// Success closes the data gate, drops the old keys and invalidates `id`.
    /// Clear driver keys and stop old traffic. Tag only the target AP's events
    /// with the new ID. [`Self::receive`] can queue them until [`Self::confirm_roam`].
    /// If reassociation fails, call [`Self::cancel`] with the new ID. There is
    /// no rollback to the old keys.
    ///
    /// # Errors
    ///
    /// An expired ID, unready link, active hold or incompatible target leaves
    /// the current link intact. Cancel it if the radio already left that AP.
    /// Clock, deadline or counter failures return [`Error::Recovery`].
    pub fn begin_roam(
        &mut self,
        id: AssociationId,
        target: Association,
        now: u64,
    ) -> Result<AssociationId, Error> {
        let current = &self.check_id(id)?.supplicant;
        let cfg = current.config();
        let next = target.ptksa.config();
        let valid_target = cfg.protection == next.protection
            && cfg.mode == next.mode
            && cfg.s_addr == next.s_addr
            && cfg.a_addr != next.a_addr
            && current.ssid.is_some()
            && current.ssid == target.ssid;
        self.check_start(now)?;
        if !self.ready() {
            return Err(Error::NotReady);
        }
        if !valid_target {
            return Err(Error::InvalidRoamTarget);
        }
        // Reassociation is imminent. The selected BSS needs a fresh ESS-SA
        // and replay counter per IEEE 802.11-2016 12.7.2.
        self.new_session(target, Phase::Roaming)
    }

    /// Start an OWE roam with a fresh key for the target. Copy
    /// [`Owe::association_ies`] before moving the target here. Send them
    /// only on success. Call [`Self::confirm_owe_roam`] with the response.
    /// Target EAPOL is discarded until the public key is received.
    ///
    /// # Errors
    ///
    /// Same preflight and recovery rules as [`Self::begin_roam`].
    #[cfg(feature = "owe")]
    pub fn begin_owe_roam(
        &mut self,
        id: AssociationId,
        target: Owe,
        now: u64,
    ) -> Result<AssociationId, Error> {
        self.begin_roam(id, target.association, now)
    }

    /// Report success for [`Self::begin_owe_roam`] with the actual BSSID
    /// and the complete response IE list. On driver failure cancel the ID.
    ///
    /// # Errors
    ///
    /// Rejects stale or unrelated callbacks. A mismatched BSSID, invalid
    /// response or timing failure invalidates the session.
    #[cfg(feature = "owe")]
    pub fn confirm_owe_roam(
        &mut self,
        id: AssociationId,
        bssid: [u8; 6],
        ies: &[u8],
        now: u64,
    ) -> Result<(), Error> {
        let s = self.check_id(id)?;
        if s.phase != Phase::Roaming
            || s.supplicant.config().mode != Mode::Owe
            || !s.supplicant.awaiting_pmk()
        {
            return Err(Error::StaleEvent);
        }
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        if s.supplicant.config().a_addr != bssid {
            return self.fail(Failure::UnexpectedBssid);
        }
        // As on initial association, get the AP public key before starting EAPOL.
        let result = parse_diffie_hellman_param_from_ies(ies)
            .and_then(|(group, key)| s.supplicant.on_owe_public_key_rx(group, key));
        if let Err(error) = result {
            return self.fail(Failure::OweHandshake(error));
        }
        s.phase = Phase::Authenticating;
        self.drain_rx()
    }

    /// Start a roam when the driver can report its SAE key only during
    /// reassociation. Use the returned ID for [`Self::on_pmk_available`] before
    /// [`Self::confirm_roam`]. Both events share the normal roam deadline.
    /// Discard frames received before the driver supplies the PMK.
    ///
    /// # Errors
    ///
    /// Same preflight and recovery rules as [`Self::begin_roam`].
    #[cfg(feature = "wpa3")]
    pub fn begin_driver_sae_roam(
        &mut self,
        id: AssociationId,
        target: crate::DriverSae,
        now: u64,
    ) -> Result<AssociationId, Error> {
        self.begin_roam(id, target.association, now)
    }

    /// Supply the target driver's PMK and PMKID once during a pending
    /// [`Self::begin_driver_sae_roam`]. Returns the expected station elements
    /// after firmware insertion. For a connection or a key available before
    /// roaming, use [`crate::DriverSae::on_pmk_available`] instead.
    ///
    /// # Errors
    ///
    /// [`Error::StaleEvent`] rejects a different ID, a duplicate callback or a
    /// link that did not request a key. Timing failures require [`Error::Recovery`].
    #[cfg(feature = "wpa3")]
    pub fn on_pmk_available(
        &mut self,
        id: AssociationId,
        pmk: &[u8; 32],
        pmkid: &[u8; 16],
        now: u64,
    ) -> Result<&[u8], Error> {
        let s = self.check_id(id)?;
        if s.phase != Phase::Roaming
            || !matches!(s.supplicant.config().mode, crate::Mode::Wpa3(_))
            || !s.supplicant.awaiting_pmk()
        {
            return Err(Error::StaleEvent);
        }
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        Ok(s.supplicant.on_pmk_available(pmk, pmkid))
    }

    /// Report a successful reassociation with the BSSID supplied by the driver.
    /// A mismatch forces recovery. A match starts the fresh handshake and
    /// processes queued EAPOL. Service [`Self::pending`] before waiting again.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleEvent`] unless this handoff is pending. A BSSID
    /// mismatch, timing failure or fatal queued frame returns [`Error::Recovery`].
    /// [`Error::NotReady`] means a driver SAE or OWE roam still needs the target key.
    pub fn confirm_roam(
        &mut self,
        id: AssociationId,
        bssid: [u8; 6],
        now: u64,
    ) -> Result<(), Error> {
        if self.check_id(id)?.phase != Phase::Roaming {
            return Err(Error::StaleEvent);
        }
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        if s.supplicant.config().a_addr != bssid {
            return self.fail(Failure::UnexpectedBssid);
        }
        #[cfg(any(feature = "wpa3", feature = "owe"))]
        if s.supplicant.awaiting_pmk() {
            return Err(Error::NotReady);
        }
        s.phase = Phase::Authenticating;
        self.drain_rx()
    }
}
