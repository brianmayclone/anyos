// Copyright 2021 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

// Portable, single-owner adapter for the f33 RSNA state machines.
use crate::eapol::{KeyFrameRx, MAX_EAPOL_LEN, MIC_LEN};
use crate::wlan_rsn;
use crate::{Association, InstallKey, KeyType, MichaelMicFailureOutcome};
use alloc::collections::VecDeque;
use thiserror::Error;
use zeroize::{Zeroize, Zeroizing};

/// Absolute authentication budget, including reassociation during a roam.
/// Neither reassociation confirmation nor retries extend it.
pub const AUTH_TIMEOUT_MS: u64 = 6000;
/// Maximum wait for a driver action to be confirmed, in milliseconds.
pub const CONFIRM_TIMEOUT_MS: u64 = 1000;
/// Delay in milliseconds from M2 confirmation to the next retry.
pub const RETRY_MS: u64 = 1000;
/// Association hold in milliseconds from the last applicable TKIP failure.
pub const MIC_HOLD_MS: u64 = 60_000;
/// Maximum number of EAPOL frames deferred during reassociation or driver work.
pub const RX_CAPACITY: usize = 4;

#[path = "connectivity/wlan/lib/sme/src/client/state/mod.rs"]
pub(crate) mod state;

/// The platform could not supply a fresh nonce.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[error("could not generate a fresh nonce")]
pub struct EntropyError;

/// A platform CSPRNG. Fill the entire nonce with fresh random bytes or fail.
/// No clock, MAC address or deterministic fallback is used.
pub trait NonceSource {
    /// Fill every byte with fresh randomness for an SNonce, SAE secret or OWE private key.
    ///
    /// # Errors
    ///
    /// Return [`EntropyError`] if the source cannot fill the entire buffer.
    fn fill_nonce(&mut self, nonce: &mut [u8; 32]) -> Result<(), EntropyError>;
}

impl<F: FnMut(&mut [u8; 32]) -> Result<(), EntropyError>> NonceSource for F {
    fn fill_nonce(&mut self, nonce: &mut [u8; 32]) -> Result<(), EntropyError> {
        self(nonce)
    }
}

/// Identifies one association within a single [`Supplicant`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AssociationId(u64);

/// Identifies one driver request for [`Supplicant::confirm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActionId {
    association: AssociationId,
    sequence: u64,
}

/// A borrowed request. Only one request may be in flight.
///
/// Other dependencies can enable features that add actions. A driver that
/// supports only EAPOL and data keys can reject all other requests as follows.
///
/// ```
/// use wpa_core::{Action, InstallKey, Submission};
///
/// # #[deny(unreachable_patterns)]
/// fn submit(
///     action: Action<'_>,
///     transmit: impl FnOnce(&[u8]) -> Submission,
///     install: impl FnOnce(&InstallKey) -> Submission,
/// ) -> Submission {
///     match action {
///         Action::Transmit(packet) => transmit(packet),
///         Action::Install(key) => install(key),
///         _ => Submission::Failed,
///     }
/// }
/// ```
#[non_exhaustive]
pub enum Action<'a> {
    /// Submit the complete EAPOL PDU to the associated peer.
    Transmit(&'a [u8]),
    /// Install the key and perform any required driver synchronization.
    Install(&'a InstallKey),
    /// Install the BIP-CMAC-128 key with its initial integrity packet number.
    /// Confirm only when the driver enforces management frame protection.
    #[cfg(feature = "pmf")]
    InstallIgtk(&'a crate::Igtk),
}

/// Report actual submission, including any required driver synchronization.
/// A local enqueue alone is insufficient. No over-air ACK is assumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Submission {
    /// The driver completed the requested operation.
    Submitted,
    /// The operation failed and the link must be torn down.
    Failed,
}

/// How [`Supplicant::receive`] handled a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// The frame was ignored without advancing the handshake.
    Discarded,
    /// The frame was copied for later processing. Authentication is still pending.
    Queued,
    /// The frame produced new work for [`Supplicant::pending`].
    Accepted,
}

/// Protocol state. Use [`Supplicant::ready`] to gate ordinary traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// No association is active.
    Idle,
    /// Awaiting [`Supplicant::confirm_roam`]. Early EAPOL is queued once the PMK is available.
    Roaming,
    /// Waiting for the initial key exchanges to finish.
    Authenticating,
    /// The protocol has the required keys. Check [`Supplicant::ready`] separately.
    Established,
    /// A signed TKIP failure report is pending.
    ReportingMicFailure,
    /// The session ended with the indicated failure.
    Failed(Failure),
}

/// The association is invalid. Close the data path, clear driver keys and
/// unwind the link before another attempt, even for an unrecognized failure.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failure {
    /// The nonce source failed or returned an unusable station nonce.
    #[error("could not obtain a valid SNonce")]
    Entropy,
    /// Authenticated security elements differ from the AP advertisement.
    #[error("authenticated AP security parameters changed")]
    ProtectionMismatch,
    /// The driver reported reassociation with a different BSSID.
    #[error("reassociated with an unexpected BSSID")]
    UnexpectedBssid,
    /// An OWE reassociation did not produce a usable key.
    #[cfg(feature = "owe")]
    #[error("OWE handshake failed")]
    OweHandshake(#[source] crate::OweError),
    /// A fresh M1 arrived after pairwise key installation.
    #[error("pairwise rekeying is unsupported")]
    PairwiseRekey,
    /// Another distinct group key would exceed its installation history.
    #[error("no space left in group key history")]
    HistoryFull,
    /// No room remains for another deferred frame.
    #[error("deferred receive queue full")]
    RxQueueFull,
    /// The driver failed to submit an EAPOL frame.
    #[error("failed to submit EAPOL frame")]
    Transmit,
    /// The driver failed to install a key.
    #[error("failed to install key")]
    KeyInstallation,
    /// The overall deadline expired before authorization.
    #[error("authentication timed out")]
    AuthenticationTimeout,
    /// An outstanding driver operation reached its deadline.
    #[error("driver confirmation timed out")]
    ConfirmationTimeout,
    /// A new identifier or report counter would wrap.
    #[error("protocol counter exhausted")]
    CounterExhausted,
    /// An event used a timestamp older than the previous one.
    #[error("monotonic clock went backwards")]
    ClockWentBack,
    /// The signed TKIP failure report was submitted and the link must close.
    #[error("reported a Michael MIC failure")]
    MichaelMicFailure,
}

/// An operation failed. Only [`Self::Recovery`] invalidates the association.
#[derive(Clone, Copy, Debug, Error, PartialEq, Eq)]
pub enum Error {
    /// The deferred receive queue could not be reserved.
    #[error("could not reserve the receive queue")]
    Allocation,
    /// An association is already active.
    #[error("association already active")]
    AlreadyAssociated,
    /// Starting a roam requires a ready link. Confirming one requires the target PMK.
    #[error("link is not ready to roam")]
    NotReady,
    /// Both PMKs must be bound to the same SSID. The station and negotiated
    /// mode must remain unchanged and the new BSSID must differ.
    #[error("incompatible roam target")]
    InvalidRoamTarget,
    /// The event does not match the current association or pending operation.
    #[error("stale association or action event")]
    StaleEvent,
    /// TKIP countermeasures block association until this clock time in milliseconds.
    #[error("association on hold until {0} ms")]
    HoldUntil(u64),
    /// The supplicant discarded its session. Clear driver keys and unwind the link.
    #[error("association invalidated, recovery required")]
    Recovery(#[source] Failure),
}

struct Packet {
    bytes: Zeroizing<[u8; MAX_EAPOL_LEN]>,
    len: usize,
}

#[derive(PartialEq, Eq)]
enum Phase {
    Roaming,
    Authenticating,
    Authorized,
}

struct Session {
    id: AssociationId,
    supplicant: wlan_rsn::Supplicant,
    started: u64,
    phase: Phase,
    reporting: bool,
    sequence: u64,
    pending_since: u64,
}

impl Session {
    fn pending(&self) -> Option<(ActionId, Action<'_>)> {
        let action = self.supplicant.pending()?;
        Some((ActionId { association: self.id, sequence: self.sequence }, action))
    }

    fn process(
        &mut self,
        frame: KeyFrameRx<&[u8]>,
        source: &mut impl NonceSource,
        now: u64,
    ) -> Result<Disposition, Failure> {
        let disposition = self.supplicant.on_eapol_frame(frame, source)?;
        if disposition == Disposition::Accepted {
            self.pending_since = now;
        }
        Ok(disposition)
    }

    fn confirm(&mut self, result: Submission, now: u64) -> Result<(), Failure> {
        self.supplicant.on_eapol_conf(result)?;
        self.sequence = self.sequence.checked_add(1).ok_or(Failure::CounterExhausted)?;
        self.pending_since = now;
        if self.reporting && self.supplicant.pending().is_none() {
            return Err(Failure::MichaelMicFailure);
        }
        Ok(())
    }
}

/// Single-owner event loop. Keep this object and its monotonic millisecond
/// clock across reconnects so that tokens and TKIP countermeasures persist.
pub struct Supplicant<R> {
    source: R,
    rx: VecDeque<Packet>,
    session: Option<Session>,
    generation: u64,
    now: u64,
    last_mic_failure: Option<u64>,
    failure: Option<Failure>,
}

impl<R: NonceSource> Supplicant<R> {
    /// Reserve all RX storage up front. Processing events never grows a buffer.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if the deferred frame queue cannot be reserved.
    pub fn new(source: R) -> Result<Self, Error> {
        let mut rx = VecDeque::new();
        rx.try_reserve_exact(RX_CAPACITY).map_err(|_| Error::Allocation)?;
        Ok(Self {
            source,
            rx,
            session: None,
            generation: 0,
            now: 0,
            last_mic_failure: None,
            failure: None,
        })
    }

    /// Start after association. Tag RX and disconnect events with this ID.
    ///
    /// # Errors
    ///
    /// Returns [`Error::AlreadyAssociated`] for an active link, [`Error::HoldUntil`]
    /// during a TKIP hold, or [`Error::Recovery`] on clock or counter failure.
    pub fn start(&mut self, config: Association, now: u64) -> Result<AssociationId, Error> {
        if self.session.is_some() {
            return Err(Error::AlreadyAssociated);
        }
        self.check_start(now)?;
        self.new_session(config, Phase::Authenticating)
    }

    fn check_start(&mut self, now: u64) -> Result<(), Error> {
        self.advance(now)?;
        if let Some(until) = self.hold_until_ms() {
            return Err(Error::HoldUntil(until));
        }
        Ok(())
    }

    fn new_session(&mut self, config: Association, phase: Phase) -> Result<AssociationId, Error> {
        // A ready link has no deferred work. Neither keys nor replay state
        // cross the boundary, even when the two APs use the same PMK.
        debug_assert!(self.rx.is_empty());
        let Some(generation) = self.generation.checked_add(1) else {
            return self.fail(Failure::CounterExhausted);
        };
        self.generation = generation;
        let id = AssociationId(generation);
        self.failure = None;
        self.session = Some(Session {
            id,
            supplicant: wlan_rsn::Supplicant::new_wpa_personal(config),
            started: self.now,
            phase,
            reporting: false,
            sequence: 0,
            pending_since: self.now,
        });
        Ok(id)
    }

    /// Return the protocol state, including failures that ended the last session.
    #[must_use]
    pub fn status(&self) -> Status {
        match &self.session {
            Some(s) if s.reporting => Status::ReportingMicFailure,
            Some(s) if s.phase == Phase::Roaming => Status::Roaming,
            Some(s) if s.supplicant.is_established() => Status::Established,
            Some(_) => Status::Authenticating,
            None => self.failure.map_or(Status::Idle, Status::Failed),
        }
    }

    /// True only after all negotiated keys, submissions and deferred RX have cleared.
    /// Conservatively close this gate during any subsequent key transaction.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.session.as_ref().is_some_and(|s| {
            s.phase == Phase::Authorized && !s.reporting && s.supplicant.pending().is_none()
        }) && self.rx.is_empty()
    }

    /// Borrow the current request until its transport operation completes.
    /// Repeated calls before confirmation return the same request and ID.
    #[must_use]
    pub fn pending(&self) -> Option<(ActionId, Action<'_>)> {
        self.session.as_ref()?.pending()
    }

    /// Drop all work and key state on cancellation, disconnect or association loss.
    /// The countermeasure deadline survives cancellation.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleEvent`] if `id` is no longer active.
    pub fn cancel(&mut self, id: AssociationId) -> Result<(), Error> {
        self.check_id(id)?;
        self.session = None;
        self.rx.clear();
        Ok(())
    }

    /// Process one EAPOL PDU after the caller verifies its sender.
    ///
    /// Malformed and oversized frames are [`discarded`](Disposition::Discarded).
    /// Reassociation and pending driver work defer processing of eligible frames.
    /// A driver SAE roam discards frames until the driver supplies the target PMK.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleEvent`] for an inactive ID or [`Error::Recovery`]
    /// on a timing failure, a full receive queue or a fatal handshake error.
    pub fn receive(
        &mut self,
        id: AssociationId,
        bytes: &[u8],
        now: u64,
    ) -> Result<Disposition, Error> {
        self.check_id(id)?;
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        if s.reporting {
            return Ok(Disposition::Discarded);
        }
        let Ok(frame) = KeyFrameRx::parse(MIC_LEN, bytes) else {
            return Ok(Disposition::Discarded);
        };
        if s.phase == Phase::Roaming || s.supplicant.pending().is_some() {
            if s.supplicant.validate_for_queue(frame).is_err() {
                return Ok(Disposition::Discarded);
            }
            if self.rx.len() == RX_CAPACITY {
                return self.fail(Failure::RxQueueFull);
            }
            let mut packet = Packet { bytes: Zeroizing::new([0; MAX_EAPOL_LEN]), len: bytes.len() };
            packet.bytes[..bytes.len()].copy_from_slice(bytes);
            self.rx.push_back(packet);
            return Ok(Disposition::Queued);
        }
        match s.process(frame, &mut self.source, now) {
            Ok(d) => Ok(d),
            Err(f) => self.fail(f),
        }
    }

    /// Complete exactly the outstanding action. Late or duplicate confirmations
    /// cannot complete a different action, including after re-association.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleEvent`] for an unmatched action. Failed or timed-out
    /// submissions, fatal queued frames and completed Michael reports require
    /// [`Error::Recovery`].
    pub fn confirm(&mut self, id: ActionId, result: Submission, now: u64) -> Result<(), Error> {
        if self.pending().map(|(token, _)| token) != Some(id) {
            return Err(Error::StaleEvent);
        }
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        if let Err(f) = s.confirm(result, now) {
            return self.fail(f);
        }
        self.drain_rx()
    }

    // Both reassociation and submission confirmation can release queued RX.
    fn drain_rx(&mut self) -> Result<(), Error> {
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        debug_assert!(s.phase != Phase::Roaming);
        while s.supplicant.pending().is_none() {
            let Some(packet) = self.rx.front_mut() else {
                if s.supplicant.is_established() {
                    s.phase = Phase::Authorized;
                }
                break;
            };
            let frame = KeyFrameRx::parse(MIC_LEN, &packet.bytes[..packet.len])
                .expect("queued packet was parsed");
            let outcome = s.process(frame, &mut self.source, self.now);
            packet.bytes.zeroize();
            self.rx.pop_front();
            if let Err(f) = outcome {
                return self.fail(f);
            }
        }
        Ok(())
    }

    /// Poll even while waiting for credits or confirmations. Each accepted M1
    /// permits one M2 and two retries. A missing confirmation fails the link.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Recovery`] if the clock regresses or a deadline expires.
    pub fn tick(&mut self, now: u64) -> Result<(), Error> {
        self.advance(now)?;
        if let Some(s) = &mut self.session
            && s.supplicant.pending().is_none()
            && now - s.pending_since >= RETRY_MS
            && s.supplicant.on_rsna_retransmission_timeout()
        {
            s.pending_since = now;
        }
        Ok(())
    }

    /// One TKIP Michael failure closes the gate immediately. Submit the signed
    /// report behind any in-flight request, then recover even on success.
    /// Reporting is a backport. The one-failure hold is local policy.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleEvent`] for an inactive ID or [`Error::Recovery`]
    /// for a timing failure or an exhausted report counter. An applicable
    /// failure starts the hold even if the report cannot be sent.
    pub fn michael_mic_failure(
        &mut self,
        id: AssociationId,
        kind: KeyType,
        now: u64,
    ) -> Result<MichaelMicFailureOutcome, Error> {
        let s = self.check_id(id)?;
        let applicable = s.supplicant.can_report_michael_mic_failure(kind);
        if applicable {
            // Establish the hold even if this event coincides with a timeout,
            // a second failure, or exhaustion of the report counter.
            self.last_mic_failure = Some(now.max(self.now));
        }
        self.advance(now)?;
        let s = self.session.as_mut().ok_or(Error::StaleEvent)?;
        if !applicable || s.reporting {
            return Ok(MichaelMicFailureOutcome::Ignored);
        }
        let has_pending = s.supplicant.pending().is_some();
        if let Err(f) = s.supplicant.on_michael_mic_failure(kind) {
            return self.fail(f);
        }
        s.reporting = true;
        self.rx.clear();
        if !has_pending {
            s.pending_since = now;
        }
        Ok(MichaelMicFailureOutcome::Reported)
    }

    /// Return the active TKIP hold deadline on the caller's millisecond clock.
    #[must_use]
    pub fn hold_until_ms(&self) -> Option<u64> {
        let last = self.last_mic_failure?;
        (self.now.saturating_sub(last) < MIC_HOLD_MS).then(|| last.saturating_add(MIC_HOLD_MS))
    }

    // Reject late events before they can advance the active session's clock.
    fn check_id(&self, id: AssociationId) -> Result<&Session, Error> {
        self.session.as_ref().filter(|s| s.id == id).ok_or(Error::StaleEvent)
    }

    fn fail<T>(&mut self, reason: Failure) -> Result<T, Error> {
        self.session = None;
        self.rx.clear();
        self.failure = Some(reason);
        Err(Error::Recovery(reason))
    }

    fn advance(&mut self, now: u64) -> Result<(), Error> {
        if now < self.now {
            return self.fail(Failure::ClockWentBack);
        }
        self.now = now;
        if let Some(s) = &self.session {
            if s.phase != Phase::Authorized && now - s.started >= AUTH_TIMEOUT_MS {
                return self.fail(Failure::AuthenticationTimeout);
            }
            if s.supplicant.pending().is_some() && now - s.pending_since >= CONFIRM_TIMEOUT_MS {
                return self.fail(Failure::ConfirmationTimeout);
            }
        }
        Ok(())
    }
}
