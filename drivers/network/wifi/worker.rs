// SPDX-License-Identifier: MIT
//! WPA2 and WPA3 SoftMAC station worker. One owner serializes events on one
//! tuned infrastructure channel. No host firmware or OS networking calls.
use super::{
    ccmp::Content,
    mfp::{self, Next, Query, Request, ACTION, DEAUTHENTICATION, DISASSOCIATION},
    Error, Prepared, SaeExchange, Station, Target,
};
use crate::WifiSecurity;
use alloc::{boxed::Box, vec::Vec};
use wpa_core::{
    Action, AssociationId, AuthFrameRx, NonceSource, SaeRejectReason as RejectReason, SaeStatus, SaeTimeout,
    SaeUpdates, Submission,
};

const EAPOL: [u8; 8] = [0xaa, 0xaa, 3, 0, 0, 0, 0x88, 0x8e];
const SETUP_TIMEOUT_MS: u64 = 10_000;
/// An unanswered authentication or association request is repeated.
const RETRY_MS: u64 = 500;

/// All operations must match the driver's current generation. The adapter
/// checks RF policy and owns channel selection, TX completion and teardown.
pub trait Radio {
    fn transmit(&mut self, generation: u64, mpdu: &[u8]) -> bool;
    fn associated(&mut self, generation: u64, aid: u16) -> bool;
    fn authorize(&mut self, generation: u64) -> bool;
    fn close(&mut self, generation: u64);
    /// An earlier frame still waits for the radio. No repetition is due.
    fn busy(&self) -> bool {
        false
    }
}

/// Supported rate elements of an association request.
pub fn rates(ofdm_only: bool) -> &'static [u8] {
    if ofdm_only {
        &[1, 8, 0x8c, 18, 0x98, 36, 0xb0, 72, 96, 108]
    } else {
        &[1, 8, 0x82, 0x84, 0x8b, 0x96, 12, 18, 24, 36, 50, 4, 48, 72, 96, 108]
    }
}

/// Why the access point did not let the station in, if it said so
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refused {
    Password,
    Association,
}

/// "Try again later": the access point first asks the station of an earlier
/// session whether it is still there.
const COMEBACK: u16 = 30;
const COMEBACK_LIMIT_MS: u64 = 4000;
/// The SAE proof of the other side did not match, IEEE 802.11 table 9-50
const CHALLENGE_FAILURE: u16 = 15;

enum Phase {
    /// WPA3: both sides prove the password before the association.
    Proving(Box<SaeExchange>, Option<(SaeTimeout, u64)>),
    Authenticating(Prepared),
    Associating(Prepared),
    Keys(AssociationId),
    Online(AssociationId),
    Closed,
}

/// Wait before the next request, from the Timeout Interval element
fn comeback(mut ies: &[u8]) -> u64 {
    while let [id, n, rest @ ..] = ies {
        let Some(value) = rest.get(..usize::from(*n)) else { break };
        if let (56, [3, a, b, c, d]) = (*id, value) {
            let units = u32::from_le_bytes([*a, *b, *c, *d]);
            return (u64::from(units) * 1024 / 1000).min(COMEBACK_LIMIT_MS);
        }
        ies = &rest[value.len()..];
    }
    RETRY_MS
}

pub struct Worker<R> {
    station: Station<R>,
    phase: Phase,
    local: [u8; 6],
    peer: [u8; 6],
    ssid: Vec<u8>,
    generation: u64,
    sequence: u16,
    started: u64,
    asked: u64,
    ofdm_only: bool,
    /// The message of the key exchange now being answered was encrypted.
    sealed: bool,
    refused: Option<Refused>,
    /// Running question whether the session still exists
    query: Option<Query>,
}

impl<R: NonceSource> Worker<R> {
    /// Start after the selected BSSID is confirmed on-channel. The caller
    /// provides fresh entropy and discards queued frames from earlier joins.
    pub fn start(
        mut target: Target<'_>,
        credential: &[u8],
        mut source: R,
        generation: u64,
        now: u64,
        radio: &mut impl Radio,
    ) -> Result<Self, Error> {
        let ofdm_only = target.radio.ofdm_only;
        target.radio.ccmp = true;
        // In transition mode WPA2 stays the tried way.
        let mut updates = None;
        let phase = if target.beacon.security() == WifiSecurity::Wpa3Personal {
            let (exchange, first) = target.sae(credential, &mut source)?;
            updates = Some(first);
            Phase::Proving(Box::new(exchange), None)
        } else {
            Phase::Authenticating(target.software_wpa2(credential, || true)?)
        };
        let mut worker = Self {
            station: Station::new(source)?,
            phase,
            local: target.station,
            peer: target.peer,
            ssid: target.ssid.to_vec(),
            generation,
            sequence: 0,
            started: now,
            asked: now,
            ofdm_only,
            sealed: false,
            refused: None,
            query: None,
        };
        match updates {
            Some(first) => worker.prove(first, now, radio)?,
            None if !worker.ask(radio) => return Err(worker.close(radio)),
            None => {}
        }
        Ok(worker)
    }

    /// Send the request that belongs to the current setup phase.
    fn ask(&mut self, radio: &mut impl Radio) -> bool {
        let ies = match &self.phase {
            Phase::Authenticating(_) => None,
            Phase::Associating(attempt) => Some(attempt.ies().to_vec()),
            _ => return true,
        };
        let frame = if let Some(ies) = ies {
            let mut frame = self.header(0, 0);
            // Short preamble and short slot time belong to 2.4 GHz.
            let caps: [u8; 2] = if self.ofdm_only { [0x11, 0] } else { [0x31, 4] };
            frame.extend_from_slice(&caps);
            frame.extend_from_slice(&[10, 0, 0, self.ssid.len() as u8]);
            frame.extend_from_slice(&self.ssid);
            frame.extend_from_slice(rates(self.ofdm_only));
            frame.extend_from_slice(&ies);
            frame
        } else {
            let mut frame = self.header(0xb0, 0);
            frame.extend_from_slice(&[0, 0, 1, 0, 0, 0]);
            frame
        };
        radio.transmit(self.generation, &frame)
    }

    /// Send what the SAE exchange asks for, and associate once it is over.
    fn prove(
        &mut self,
        updates: SaeUpdates,
        now: u64,
        radio: &mut impl Radio,
    ) -> Result<(), Error> {
        for auth in updates.frames() {
            let mut frame = self.header(0xb0, 0);
            frame.extend_from_slice(&[3, 0]);
            frame.extend_from_slice(&auth.seq.to_le_bytes());
            frame.extend_from_slice(&auth.status_code.to_le_bytes());
            frame.extend_from_slice(auth.body());
            if !radio.transmit(self.generation, &frame) {
                return Err(self.close(radio));
            }
        }
        match updates.status {
            SaeStatus::Authenticating => {
                if let Phase::Proving(_, timer) = &mut self.phase {
                    *timer = updates.timeout.map(|token| match *timer {
                        Some((old, since)) if old == token => (old, since),
                        _ => (token, now),
                    });
                }
                Ok(())
            }
            SaeStatus::Accepted => {
                let Phase::Proving(exchange, _) =
                    core::mem::replace(&mut self.phase, Phase::Closed)
                else {
                    return Err(Error::Radio);
                };
                match exchange.finish_software() {
                    Ok(attempt) => self.phase = Phase::Associating(attempt),
                    Err(error) => {
                        radio.close(self.generation);
                        return Err(error);
                    }
                }
                self.asked = now;
                if !self.ask(radio) {
                    return Err(self.close(radio));
                }
                Ok(())
            }
            SaeStatus::Rejected(why) => {
                self.refused = match why {
                    RejectReason::PeerRejected(CHALLENGE_FAILURE) => Some(Refused::Password),
                    RejectReason::PeerRejected(_) => Some(Refused::Association),
                    _ => None,
                };
                Err(self.close(radio))
            }
        }
    }

    /// Protected management frame to the access point
    fn manage(&mut self, kind: u8, body: &[u8], radio: &mut impl Radio) -> bool {
        let header = self.header(kind, 0);
        self.station
            .port()
            .and_then(|port| port.seal_management(&header, body))
            .is_some_and(|frame| radio.transmit(self.generation, &frame))
    }

    /// Management frame while only protected ones count
    fn managed(&mut self, now: u64, mpdu: &mut [u8], radio: &mut impl Radio) -> Result<(), Error> {
        let kind = mpdu[0];
        let ends = matches!(kind, DISASSOCIATION | DEAUTHENTICATION);
        if mpdu[16..22] != self.peer || !ends && kind != ACTION {
            return Ok(());
        }
        if mpdu[4..10] == [255; 6] {
            let genuine = self.station.port().is_some_and(|port| port.shield.genuine(mpdu));
            return if genuine && ends { Err(self.close(radio)) } else { Ok(()) };
        }
        if mpdu[4..10] != self.local {
            return Ok(());
        }
        if mpdu[1] & 0x40 == 0 {
            // Anyone can send this. An access point that lost its session
            // cannot answer the protected question.
            if ends && self.query.is_none() {
                let (query, question) = Query::new(self.sequence ^ now as u16, now);
                self.query = Some(query);
                if !self.manage(ACTION, &question, radio) {
                    return Err(self.close(radio));
                }
            }
            return Ok(());
        }
        let request = match self.station.port().and_then(|port| port.open_management(mpdu)) {
            Some(_) if ends => return Err(self.close(radio)),
            Some(body) => mfp::sa_query(body),
            None => None,
        };
        match request {
            Some(Request::Reply(reply)) if !self.manage(ACTION, &reply, radio) => {
                Err(self.close(radio))
            }
            Some(Request::Answer(id)) => {
                if self.query.as_ref().is_some_and(|q| q.answered(id)) {
                    self.query = None;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn header(&mut self, subtype: u8, flags: u8) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(64);
        bytes.extend_from_slice(&[subtype, flags, 0, 0]);
        bytes.extend_from_slice(&self.peer);
        bytes.extend_from_slice(&self.local);
        bytes.extend_from_slice(&self.peer);
        bytes.extend_from_slice(&(self.sequence << 4).to_le_bytes());
        self.sequence = (self.sequence + 1) & 4095;
        bytes
    }

    /// Leave on request. The AP is told, so that it drops its session now
    /// instead of rejecting the next attempt.
    pub fn disconnect(&mut self, radio: &mut impl Radio) {
        if self.station.shielded() {
            self.manage(DEAUTHENTICATION, &[3, 0], radio);
        } else if !matches!(
            self.phase,
            Phase::Closed | Phase::Authenticating(_) | Phase::Proving(..)
        ) {
            let mut frame = self.header(0xc0, 0);
            frame.extend_from_slice(&[3, 0]);
            radio.transmit(self.generation, &frame);
        }
        self.end(radio);
    }

    fn end(&mut self, radio: &mut impl Radio) {
        if !matches!(self.phase, Phase::Closed) {
            self.phase = Phase::Closed;
            self.station.disconnect();
            radio.close(self.generation);
        }
    }

    fn close(&mut self, radio: &mut impl Radio) -> Error {
        self.end(radio);
        Error::Radio
    }

    pub fn refused(&self) -> Option<Refused> {
        self.refused
    }

    /// See `Station::key_rejected`.
    pub fn key_rejected(&self) -> bool {
        self.station.key_rejected()
    }

    pub fn ready(&self) -> bool {
        matches!(self.phase, Phase::Online(_)) && self.station.ready()
    }

    fn actions(&mut self, now: u64, radio: &mut impl Radio) -> Result<(), Error> {
        while let Some((id, action)) = self.station.pending() {
            match action {
                Action::Transmit(pdu) => {
                    let pdu = pdu.to_vec();
                    // The answer travels as the question did. An access point
                    // that repeats its third message has no key for us yet.
                    let frame = if self.sealed {
                        let mut out = alloc::vec![0; pdu.len() + 64];
                        let sequence = self.sequence;
                        self.sequence = (self.sequence + 1) & 4095;
                        match self.station.protect_reply(&pdu, sequence, &mut out) {
                            Some(n) => out.truncate(n),
                            None => return Err(self.close(radio)),
                        }
                        out
                    } else {
                        let mut frame = self.header(8, 1);
                        frame.extend_from_slice(&EAPOL);
                        frame.extend_from_slice(&pdu);
                        frame
                    };
                    if !radio.transmit(self.generation, &frame) {
                        return Err(self.close(radio));
                    }
                }
                // Station::confirm owns installation for the software port.
                Action::Install(_) | Action::InstallIgtk(_) => {}
                _ => return Err(self.close(radio)),
            }
            if self
                .station
                .confirm(id, Submission::Submitted, now)
                .is_err()
            {
                return Err(self.close(radio));
            }
        }
        if let Phase::Keys(id) = self.phase {
            if self.station.ready() {
                if !radio.authorize(self.generation) {
                    return Err(self.close(radio));
                }
                self.phase = Phase::Online(id);
            }
        }
        Ok(())
    }

    pub fn tick(&mut self, now: u64, radio: &mut impl Radio) -> Result<(), Error> {
        if matches!(self.phase, Phase::Closed) {
            return Err(Error::Radio);
        }
        if !self.ready() && now.saturating_sub(self.started) >= SETUP_TIMEOUT_MS {
            return Err(self.close(radio));
        }
        if matches!(self.phase, Phase::Authenticating(_) | Phase::Associating(_))
            && now.saturating_sub(self.asked) >= RETRY_MS
            && !radio.busy()
        {
            self.asked = now;
            if !self.ask(radio) {
                return Err(self.close(radio));
            }
        }
        if let Phase::Proving(exchange, Some((token, since))) = &mut self.phase {
            if now.saturating_sub(*since) >= RETRY_MS && !radio.busy() {
                let updates = exchange.sae.handle_timeout(*token);
                self.prove(updates, now, radio)?;
            }
        }
        match self.query.as_mut().map(|query| query.tick(now)) {
            Some(Next::Lost) => return Err(self.close(radio)),
            Some(Next::Ask(question)) if !self.manage(ACTION, &question, radio) => {
                return Err(self.close(radio));
            }
            _ => {}
        }
        if matches!(self.phase, Phase::Keys(_) | Phase::Online(_)) {
            if self.station.tick(now).is_err() {
                return Err(self.close(radio));
            }
            self.actions(now, radio)?;
        }
        Ok(())
    }

    /// One message of the key exchange, and everything it asks for
    fn exchange(
        &mut self,
        id: AssociationId,
        now: u64,
        message: &[u8],
        sealed: bool,
        radio: &mut impl Radio,
    ) -> Result<(), Error> {
        self.sealed = sealed;
        if self.station.receive(id, self.peer, message, now).is_err() {
            return Err(self.close(radio));
        }
        self.actions(now, radio)
    }

    /// Consume one complete, ordered MPDU. Only authorized data returns
    /// a nonzero Ethernet length. EAPOL is never forwarded to the IP stack.
    pub fn receive(
        &mut self,
        generation: u64,
        now: u64,
        mpdu: &mut [u8],
        ethernet: &mut [u8],
        radio: &mut impl Radio,
    ) -> Result<usize, Error> {
        if generation != self.generation {
            return Ok(0);
        }
        self.tick(now, radio)?;
        if mpdu.len() < 24 || mpdu[10..16] != self.peer || mpdu[22] & 15 != 0 {
            return Ok(0);
        }
        if self.station.shielded() && mpdu[0] & 0x0f == 0 {
            return self.managed(now, mpdu, radio).map(|()| 0);
        }
        if let Phase::Online(id) = self.phase {
            if mpdu[1] & 0xc7 != 2 {
                return if matches!(mpdu[0], 0xa0 | 0xc0)
                    && mpdu.len() >= 26
                    && mpdu[1] & 0xc7 == 0
                    && mpdu[16..22] == self.peer
                    && (mpdu[4..10] == self.local || mpdu[4..10] == [255; 6])
                {
                    Err(self.close(radio))
                } else {
                    match self.station.open(id, mpdu, ethernet) {
                        Some(Content::Data(n)) => Ok(n),
                        // A new group key, usually once an hour. Without an
                        // answer the access point ends the connection.
                        Some(Content::Keys(n)) => {
                            self.exchange(id, now, &ethernet[14..n], true, radio).map(|()| 0)
                        }
                        Some(Content::Forged) => {
                            if self.station.forged_group_frame(id, now).is_err() {
                                return Err(self.close(radio));
                            }
                            self.sealed = true;
                            self.actions(now, radio).map(|()| 0)
                        }
                        None => Ok(0),
                    }
                };
            }
        }
        if mpdu[4..10] != self.local || mpdu[16..22] != self.peer {
            return Ok(0);
        }
        if mpdu[1] & 0xc7 == 0 {
            match mpdu[0] {
                // An AP ends a session left over from before with the first
                // frame of a new attempt. That says nothing about this one.
                0xa0 | 0xc0
                    if matches!(self.phase, Phase::Authenticating(_) | Phase::Proving(..)) => {}
                0xa0 | 0xc0 if mpdu.len() >= 26 => return Err(self.close(radio)),
                0xb0 if mpdu.len() >= 30 && mpdu[24..26] == [3, 0] => {
                    if let Phase::Proving(exchange, _) = &mut self.phase {
                        let frame = AuthFrameRx {
                            seq: u16::from_le_bytes([mpdu[26], mpdu[27]]),
                            status_code: u16::from_le_bytes([mpdu[28], mpdu[29]]),
                            body: &mpdu[30..],
                        };
                        let updates = exchange.sae.handle_frame(self.peer, frame);
                        self.prove(updates, now, radio)?;
                    }
                }
                0xb0 if matches!(self.phase, Phase::Authenticating(_))
                    && mpdu.len() >= 30
                    && mpdu[24..28] == [0, 0, 2, 0] =>
                {
                    if mpdu[28..30] != [0, 0] {
                        self.refused = Some(Refused::Association);
                        return Err(self.close(radio));
                    }
                    let Phase::Authenticating(attempt) =
                        core::mem::replace(&mut self.phase, Phase::Closed)
                    else {
                        unreachable!()
                    };
                    self.phase = Phase::Associating(attempt);
                    self.asked = now;
                    if !self.ask(radio) {
                        return Err(self.close(radio));
                    }
                }
                0x10 if matches!(self.phase, Phase::Associating(_)) && mpdu.len() >= 30 => {
                    let status = u16::from_le_bytes([mpdu[26], mpdu[27]]);
                    if status == COMEBACK {
                        self.asked = now + comeback(&mpdu[30..]);
                        return Ok(0);
                    }
                    if status != 0 {
                        self.refused = Some(Refused::Association);
                    }
                    let aid = u16::from_le_bytes([mpdu[28], mpdu[29]]) & 0x3fff;
                    if mpdu[24] & 0x13 != 0x11
                        || status != 0
                        || !(1..=2007).contains(&aid)
                        || !radio.associated(generation, aid)
                    {
                        return Err(self.close(radio));
                    }
                    let Phase::Associating(attempt) =
                        core::mem::replace(&mut self.phase, Phase::Closed)
                    else {
                        unreachable!()
                    };
                    match self.station.associated(self.peer, attempt, now) {
                        Ok(id) => self.phase = Phase::Keys(id),
                        Err(error) => {
                            radio.close(generation);
                            return Err(error);
                        }
                    }
                }
                _ => {}
            }
        } else if let Phase::Keys(id) | Phase::Online(id) = self.phase {
            let header = match mpdu[0] {
                8 => 24,
                0x88 if mpdu.len() >= 26 && mpdu[24] & 128 == 0 => 26,
                _ => return Ok(0),
            };
            if mpdu[1] & 0xc7 == 2 && mpdu.get(header..header + 8) == Some(&EAPOL) {
                self.exchange(id, now, &mpdu[header + 8..], false, radio)?;
            }
        }
        Ok(0)
    }

    pub fn send(
        &mut self,
        generation: u64,
        ethernet: &[u8],
        scratch: &mut [u8],
        radio: &mut impl Radio,
    ) -> bool {
        let Phase::Online(id) = self.phase else {
            return false;
        };
        if generation != self.generation {
            return false;
        }
        let Some(n) = self.station.protect(id, ethernet, self.sequence, scratch) else {
            return false;
        };
        self.sequence = (self.sequence + 1) & 4095;
        radio.transmit(generation, &scratch[..n])
    }
}
