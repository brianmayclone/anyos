// SPDX-License-Identifier: MIT
//! Asynchronous client for a single selected AP. The radio owns encryption,
//! replay windows and teardown. It must keep its data port closed until ready.
#[path = "../../../drivers/network/wifi/ccmp.rs"]
mod ccmp;
pub mod driver_sae;
mod mfp;
mod tkip;
#[path = "../../../drivers/network/wifi/worker.rs"]
pub mod worker;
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
    /// The same for group frames only, as access points send them that also
    /// admit WPA stations. The station's own traffic uses CCMP.
    pub group_tkip: bool,
    /// The driver cannot send a commit of the newer SAE method.
    pub sae_loop_only: bool,
    /// The selected channel is in a band without CCK rates (5 GHz).
    pub ofdm_only: bool,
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
    software: Option<ccmp::Port>,
    peer: [u8; 6],
    group: Cipher,
    protects_management: bool,
    association: Association,
}

impl Prepared {
    pub fn ies(&self) -> &[u8] {
        self.association.station_ies()
    }
    /// The cipher of frames from the access point to everyone
    pub fn group_cipher(&self) -> Cipher {
        self.group
    }
    /// The driver must protect management frames.
    pub fn protects_management(&self) -> bool {
        self.protects_management
    }
    /// The driver built the security element of the request itself. The
    /// exchange repeats it if it stands for the same profile.
    pub fn adopt(&mut self, element: &[u8]) -> Result<(), Error> {
        self.association.adopt_station_rsne(element).map_err(|_| Error::Unsupported)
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

    /// Join with the password in the first way without SAE that the access
    /// point and this radio have in common.
    pub fn personal(
        self,
        credential: &[u8],
        keep_going: impl FnMut() -> bool,
    ) -> Result<Prepared, Error> {
        self.check()?;
        let ie = self.beacon.rsn.ok_or(Error::Unsupported)?;
        let radio = self.radio;
        let mode = [
            (Mode::Wpa2(Cipher::Ccmp128), radio.ccmp),
            (Mode::Wpa2TkipGroup, radio.ccmp && radio.group_tkip),
            (Mode::Wpa2Pmf, radio.ccmp && radio.pmf),
            (Mode::Wpa2PmfSha256, radio.ccmp && radio.pmf),
        ]
        .into_iter()
        .find(|(mode, able)| *able && mode.validate_ap(ie, self.beacon.rsnxe).is_ok())
        .ok_or(Error::Unsupported)?
        .0;
        self.psk(mode, credential, keep_going)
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
                // For adapters without SAE and for raw keys, see `uses_sae`
                WifiSecurity::Wpa2Personal | WifiSecurity::Transition,
                Mode::Wpa2(Cipher::Ccmp128)
                | Mode::Wpa2TkipGroup
                | Mode::Wpa2Pmf
                | Mode::Wpa2PmfSha256,
            ) => self.beacon.rsn,
            _ => None,
        }
        .ok_or(Error::Unsupported)?;
        if mode.requires_pmf() && !self.radio.pmf
            || mode.cipher() == Cipher::Tkip && !self.radio.tkip
            || mode.cipher() == Cipher::Ccmp128 && !self.radio.ccmp
            || mode == Mode::Wpa2TkipGroup && !self.radio.group_tkip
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
            software: None,
            peer: self.peer,
            group: mode.group_cipher(),
            protects_management: mode.requires_pmf(),
            association,
        })
    }

    /// The same, with software protection of ordered, raw three-address MPDUs.
    /// No legacy fallback.
    pub fn software_wpa2(
        mut self,
        credential: &[u8],
        keep_going: impl FnMut() -> bool,
    ) -> Result<Prepared, Error> {
        self.radio = Capabilities {
            ccmp: true,
            group_tkip: true,
            ..self.radio
        };
        let mut prepared = self.personal(credential, keep_going)?;
        prepared.software = Some(ccmp::Port::new(self.station, self.peer));
        Ok(prepared)
    }

    /// Which way a network is joined. In transition mode a capable adapter uses
    /// SAE. A raw key belongs to WPA2, SAE needs the password itself. This is
    /// decided once, a failed exchange never continues with the other way.
    pub fn uses_sae(&self, credential: &[u8]) -> bool {
        match self.beacon.security() {
            WifiSecurity::Wpa3Personal => true,
            WifiSecurity::Transition => {
                self.radio.pmf && self.radio.ccmp && credential.len() < 64
            }
            _ => false,
        }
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
        let new = if self.radio.sae_loop_only { Sae::new_looping } else { Sae::new };
        let mut sae = new(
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
                station: self.station,
                peer: self.peer,
                sae,
            },
            updates,
        ))
    }
}

pub struct SaeExchange {
    station: [u8; 6],
    peer: [u8; 6],
    pub sae: Sae,
}

impl SaeExchange {
    /// Like `finish`, with software protection of data and management frames
    pub fn finish_software(self) -> Result<Prepared, Error> {
        let port = ccmp::Port::new(self.station, self.peer);
        Ok(Prepared { software: Some(port), ..self.finish()? })
    }
    pub fn finish(mut self) -> Result<Prepared, Error> {
        let association = self.sae.take_association().ok_or(Error::Authentication)?;
        Ok(Prepared {
            software: None,
            peer: self.peer,
            group: Cipher::Ccmp128,
            protects_management: true,
            association,
        })
    }
}

/// Keep this object across attempts, so delayed completions have stale IDs.
pub struct Station<R> {
    software: Option<ccmp::Port>,
    core: Supplicant<R>,
    active: Option<(AssociationId, [u8; 6])>,
    /// Replies sent in this attempt before the access point proved that it
    /// has the same key, and whether it did
    replies: u8,
    agreed: bool,
    /// Management frames are protected in software.
    shielded: bool,
}

impl<R: NonceSource> Station<R> {
    pub fn new(source: R) -> Result<Self, Error> {
        Ok(Self {
            core: Supplicant::new(source).map_err(|_| Error::Authentication)?,
            active: None,
            software: None,
            replies: 0,
            agreed: false,
            shielded: false,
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
        self.software = attempt.software;
        self.active = Some((id, peer));
        (self.replies, self.agreed, self.shielded) = (0, false, false);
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
        if let (Some(port), Submission::Submitted) = (&mut self.software, &result) {
            let installed = match self.core.pending() {
                Some((_, Action::Install(key))) => port.install(key),
                Some((_, Action::InstallIgtk(key))) => {
                    self.shielded = true;
                    port.shield.install(key)
                }
                _ => true,
            };
            if !installed {
                return Err(self.abort());
            }
        }
        let reply = result == Submission::Submitted
            && matches!(self.core.pending(), Some((_, Action::Transmit(_))));
        self.core
            .confirm(id, result, now_ms)
            .map_err(|_| self.abort())?;
        // Keys to install follow only a message that was made with our key.
        if self.ready() || matches!(self.core.pending(), Some((_, Action::Install(_)))) {
            self.agreed = true;
        } else if reply {
            self.replies = self.replies.saturating_add(1);
        }
        Ok(())
    }

    /// The access point asked again after a reply, instead of going on. Most
    /// likely it has another key, from another password. Replies that got lost
    /// or came late look the same. Also known after the end of the attempt.
    pub fn key_rejected(&self) -> bool {
        self.replies >= 2 && !self.agreed
    }

    pub fn tick(&mut self, now_ms: u64) -> Result<(), Error> {
        self.core.tick(now_ms).map_err(|_| self.abort())
    }

    /// Transfer one Ethernet II packet with a caller-provided 12-bit MAC
    /// sequence. Retries reuse the returned MPDU, never the packet number.
    pub fn protect(
        &mut self,
        id: AssociationId,
        ethernet: &[u8],
        sequence: u16,
        mpdu: &mut [u8],
    ) -> Option<usize> {
        if !self.ready() || self.active?.0 != id {
            return None;
        }
        self.software.as_mut()?.transmit(ethernet, sequence, mpdu)
    }

    /// Like `protect`, for the reply to an encrypted message of the key
    /// exchange. The data port is closed until that reply is out.
    fn protect_reply(&mut self, eapol: &[u8], sequence: u16, mpdu: &mut [u8]) -> Option<usize> {
        let (_, peer) = self.active?;
        let port = self.software.as_mut()?;
        let mut ethernet = alloc::vec::Vec::with_capacity(14 + eapol.len());
        ethernet.extend_from_slice(&peer);
        ethernet.extend_from_slice(&port.station());
        ethernet.extend_from_slice(&[0x88, 0x8e]);
        ethernet.extend_from_slice(eapol);
        port.seal(&ethernet, sequence, mpdu)
    }

    /// Management frames count only with protection from now on.
    fn shielded(&self) -> bool {
        self.shielded && self.active.is_some()
    }
    fn port(&mut self) -> Option<&mut ccmp::Port> {
        self.software.as_mut().filter(|_| self.shielded && self.active.is_some())
    }

    /// The driver found a group frame with a forged Michael code. The report
    /// to the access point is the next pending action, then the link ends.
    pub fn forged_group_frame(&mut self, id: AssociationId, now_ms: u64) -> Result<(), Error> {
        self.core
            .michael_mic_failure(id, wpa_core::KeyType::Group, now_ms)
            .map(|_| ())
            .map_err(|_| self.abort())
    }

    /// Consume an ordered, complete MPDU without FCS. Only authenticated
    /// frames produce Ethernet output. EAPOL remains outside the data port.
    pub fn unprotect(
        &mut self,
        id: AssociationId,
        mpdu: &mut [u8],
        ethernet: &mut [u8],
    ) -> Option<usize> {
        match self.open(id, mpdu, ethernet)? {
            ccmp::Content::Data(n) => Some(n),
            _ => None,
        }
    }

    fn open(
        &mut self,
        id: AssociationId,
        mpdu: &mut [u8],
        ethernet: &mut [u8],
    ) -> Option<ccmp::Content> {
        if !self.ready() || self.active?.0 != id {
            return None;
        }
        self.software.as_mut()?.receive(mpdu, ethernet)
    }

    pub fn ready(&self) -> bool {
        self.active.is_some() && self.core.ready()
    }

    /// The radio owner must close the port and remove all keys on any abort.
    pub fn disconnect(&mut self) {
        self.software = None;
        if let Some((id, _)) = self.active.take() {
            let _ = self.core.cancel(id);
        }
    }

    fn abort(&mut self) -> Error {
        self.disconnect();
        Error::Authentication
    }
}
