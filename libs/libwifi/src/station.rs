// SPDX-License-Identifier: MIT
//! Asynchronous client for a single selected AP. The radio owns encryption,
//! replay windows and teardown. It must keep its data port closed until ready.
use crate::{Beacon, WifiSecurity};
use wpa_core::{
    Action, ActionId, Association, AssociationId, Cipher, Disposition, Mode, NonceSource, Pmk, Sae,
    SaeUpdates, Submission, Supplicant,
};
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    Unsupported,
    Credential,
    Authentication,
    Radio,
}

#[derive(Default, Clone, Copy)]
pub struct Capabilities {
    /// Includes both key installation and per-frame packet number enforcement.
    pub ccmp: bool,
    /// Requires management key support, replay checks, BIP and SA Query.
    pub pmf: bool,
    /// Requires MIC failure reporting and TKIP countermeasures.
    pub tkip: bool,
}

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub station: [u8; 6],
    pub peer: [u8; 6],
    pub ssid: &'a [u8],
    pub beacon: &'a Beacon<'a>,
    pub radio: Capabilities,
}

/// The association must be sent to this peer with these exact IEs. Only the
/// success event for that peer can advance this attempt to the key exchange.
pub struct Prepared {
    peer: [u8; 6],
    association: Association,
}

impl Prepared {
    pub fn ies(&self) -> &[u8] {
        self.association.station_ies()
    }
}

impl Target<'_> {
    fn check(&self) -> Result<(), Error> {
        if self.ssid.is_empty()
            || self.ssid.len() > 32
            || self
                .beacon
                .ssid
                .is_some_and(|s| !s.is_empty() && s != self.ssid)
            || self.peer == self.station
            || [self.peer, self.station]
                .iter()
                .any(|a| a[0] & 1 != 0 || *a == [0; 6])
        {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    /// The caller explicitly selects WPA1 for a legacy profile. No automatic
    /// fallback from SAE, RSN, mandatory PMF or CCMP after a failed exchange.
    pub fn psk(
        self,
        mode: Mode,
        credential: &[u8],
        keep_going: impl FnMut() -> bool,
    ) -> Result<Prepared, Error> {
        self.check()?;
        let ie = match (self.beacon.security(), mode) {
            (WifiSecurity::WpaPersonal, Mode::Wpa1(_)) => self.beacon.wpa,
            (
                WifiSecurity::Wpa2Personal,
                Mode::Wpa2(Cipher::Ccmp128) | Mode::Wpa2Pmf | Mode::Wpa2PmfSha256,
            ) => self.beacon.rsn,
            _ => None,
        }
        .ok_or(Error::Unsupported)?;
        if mode.requires_pmf() && !self.radio.pmf
            || mode.cipher() == Cipher::Tkip && !self.radio.tkip
            || mode.cipher() == Cipher::Ccmp128 && !self.radio.ccmp
        {
            return Err(Error::Unsupported);
        }
        mode.validate_ap(ie, self.beacon.rsnxe)
            .map_err(|_| Error::Unsupported)?;
        let pmk = if credential.len() == 64 {
            let mut raw = Zeroizing::new([0u8; 32]);
            for (dst, pair) in raw.iter_mut().zip(credential.chunks_exact(2)) {
                let hex = core::str::from_utf8(pair).map_err(|_| Error::Credential)?;
                if !pair.iter().all(u8::is_ascii_hexdigit) {
                    return Err(Error::Credential);
                }
                *dst = u8::from_str_radix(hex, 16).map_err(|_| Error::Credential)?;
            }
            Pmk::new(*raw).for_ssid(self.ssid)
        } else {
            Pmk::derive_while(credential, self.ssid, keep_going)
        }
        .map_err(|_| Error::Credential)?;
        let association =
            Association::new(mode, self.station, self.peer, pmk, ie, self.beacon.rsnxe)
                .map_err(|_| Error::Unsupported)?;
        Ok(Prepared {
            peer: self.peer,
            association,
        })
    }

    pub fn sae(
        self,
        password: &[u8],
        rng: &mut impl NonceSource,
    ) -> Result<(SaeExchange, SaeUpdates), Error> {
        self.check()?;
        if !matches!(
            self.beacon.security(),
            WifiSecurity::Wpa3Personal | WifiSecurity::Transition
        ) || !self.radio.pmf
            || !self.radio.ccmp
        {
            return Err(Error::Unsupported);
        }
        let mut sae = Sae::new(
            self.station,
            self.peer,
            self.ssid,
            password,
            self.beacon.rsn.ok_or(Error::Unsupported)?,
            self.beacon.rsnxe,
            rng,
        )
        .map_err(|_| Error::Authentication)?;
        let updates = sae.initiate_sae();
        Ok((
            SaeExchange {
                peer: self.peer,
                sae,
            },
            updates,
        ))
    }
}

pub struct SaeExchange {
    peer: [u8; 6],
    pub sae: Sae,
}

impl SaeExchange {
    pub fn finish(mut self) -> Result<Prepared, Error> {
        let association = self.sae.take_association().ok_or(Error::Authentication)?;
        Ok(Prepared {
            peer: self.peer,
            association,
        })
    }
}

/// Keep this object across attempts, so delayed completions have stale IDs.
pub struct Station<R> {
    core: Supplicant<R>,
    active: Option<(AssociationId, [u8; 6])>,
}

impl<R: NonceSource> Station<R> {
    pub fn new(source: R) -> Result<Self, Error> {
        Ok(Self {
            core: Supplicant::new(source).map_err(|_| Error::Authentication)?,
            active: None,
        })
    }

    pub fn associated(
        &mut self,
        peer: [u8; 6],
        attempt: Prepared,
        now_ms: u64,
    ) -> Result<AssociationId, Error> {
        if self.active.is_some() || peer != attempt.peer {
            return Err(Error::Radio);
        }
        let id = self
            .core
            .start(attempt.association, now_ms)
            .map_err(|_| Error::Authentication)?;
        self.active = Some((id, peer));
        Ok(id)
    }

    pub fn receive(
        &mut self,
        id: AssociationId,
        source: [u8; 6],
        eapol: &[u8],
        now_ms: u64,
    ) -> Result<Disposition, Error> {
        if self.active != Some((id, source)) {
            return Ok(Disposition::Discarded);
        }
        self.core
            .receive(id, eapol, now_ms)
            .map_err(|_| self.abort())
    }

    pub fn pending(&self) -> Option<(ActionId, Action<'_>)> {
        self.core.pending()
    }

    pub fn confirm(&mut self, id: ActionId, result: Submission, now_ms: u64) -> Result<(), Error> {
        if self.core.pending().map(|(key, _)| key) != Some(id) {
            return Err(Error::Radio);
        }
        self.core
            .confirm(id, result, now_ms)
            .map_err(|_| self.abort())
    }

    pub fn tick(&mut self, now_ms: u64) -> Result<(), Error> {
        self.core.tick(now_ms).map_err(|_| self.abort())
    }

    pub fn ready(&self) -> bool {
        self.active.is_some() && self.core.ready()
    }

    /// The radio owner must close the port and remove all keys on any abort.
    pub fn disconnect(&mut self) {
        if let Some((id, _)) = self.active.take() {
            let _ = self.core.cancel(id);
        }
    }

    fn abort(&mut self) -> Error {
        self.disconnect();
        Error::Authentication
    }
}
