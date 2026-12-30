// SPDX-License-Identifier: MIT
//! WPA2 SoftMAC station worker. One owner serializes events on one tuned
//! infrastructure channel. No host firmware or OS networking calls.
use super::{Error, Prepared, Station, Target};
use alloc::vec::Vec;
use wpa_core::{Action, AssociationId, NonceSource, Submission};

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

enum Phase {
    Authenticating(Prepared),
    Associating(Prepared),
    Keys(AssociationId),
    Online(AssociationId),
    Closed,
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
}

impl<R: NonceSource> Worker<R> {
    /// Start after the selected BSSID is confirmed on-channel. The caller
    /// provides fresh entropy and discards queued frames from earlier joins.
    pub fn start(
        target: Target<'_>,
        credential: &[u8],
        source: R,
        generation: u64,
        now: u64,
        radio: &mut impl Radio,
    ) -> Result<Self, Error> {
        let ofdm_only = target.radio.ofdm_only;
        let prepared = target.software_wpa2(credential, || true)?;
        let mut worker = Self {
            station: Station::new(source)?,
            phase: Phase::Authenticating(prepared),
            local: target.station,
            peer: target.peer,
            ssid: target.ssid.to_vec(),
            generation,
            sequence: 0,
            started: now,
            asked: now,
            ofdm_only,
        };
        if !worker.ask(radio) {
            return Err(worker.close(radio));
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
        if !matches!(self.phase, Phase::Closed | Phase::Authenticating(_)) {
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
                    let mut frame = self.header(8, 1);
                    frame.extend_from_slice(&EAPOL);
                    frame.extend_from_slice(&pdu);
                    if !radio.transmit(self.generation, &frame) {
                        return Err(self.close(radio));
                    }
                }
                // Station::confirm owns installation for the software port.
                Action::Install(_) => {}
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
        if matches!(self.phase, Phase::Keys(_) | Phase::Online(_)) {
            if self.station.tick(now).is_err() {
                return Err(self.close(radio));
            }
            self.actions(now, radio)?;
        }
        Ok(())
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
                    Ok(self.station.unprotect(id, mpdu, ethernet).unwrap_or(0))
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
                0xa0 | 0xc0 if matches!(self.phase, Phase::Authenticating(_)) => {}
                0xa0 | 0xc0 if mpdu.len() >= 26 => return Err(self.close(radio)),
                0xb0 if matches!(self.phase, Phase::Authenticating(_))
                    && mpdu.len() >= 30
                    && mpdu[24..28] == [0, 0, 2, 0] =>
                {
                    if mpdu[28..30] != [0, 0] {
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
                    let aid = u16::from_le_bytes([mpdu[28], mpdu[29]]) & 0x3fff;
                    if mpdu[24] & 0x13 != 0x11
                        || mpdu[26..28] != [0, 0]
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
                if self
                    .station
                    .receive(id, self.peer, &mpdu[header + 8..], now)
                    .is_err()
                {
                    return Err(self.close(radio));
                }
                self.actions(now, radio)?;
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
