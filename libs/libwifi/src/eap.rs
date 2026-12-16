// SPDX-License-Identifier: MIT
//! Client side of EAP-TLS (RFC 5216), carried by IEEE 802.1X EAPOL.
//! RADIUS and its shared secret belong to the AP and authentication server.
use alloc::vec::Vec;

#[derive(Debug)]
pub struct TlsError;

pub trait TlsClient {
    /// An empty input starts TLS, subsequent calls consume complete TLS flights.
    fn exchange(&mut self, input: &[u8]) -> Result<Vec<u8>, TlsError>;
    /// Available only after mutual TLS authentication, including name and CA.
    fn export_msk(&self, out: &mut [u8; 64]) -> Result<(), TlsError>;
}

use alloc::vec;
use zeroize::Zeroizing;

const START: u8 = 0x20;
const MORE: u8 = 0x40;
const LENGTH: u8 = 0x80;
const TLS: u8 = 13;
const MAX_FLIGHT: usize = 65536;
const FRAGMENT: usize = 1024;
const MAX_REQUEST: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Rejected,
    Tls,
    Expired,
}

pub enum Response {
    Ignore,
    /// Complete EAPOL packet, excluding Ethernet or LLC header.
    Send(Vec<u8>),
    /// First 32 bytes of MSK for the subsequent RSN enterprise key exchange.
    /// The ordinary data port must remain closed at this point.
    Authenticated(Zeroizing<[u8; 32]>),
}

/// One instance per association. Only TLS is accepted, with no password fallback.
pub struct Session<T> {
    tls: T,
    peer: [u8; 6],
    identity: Vec<u8>,
    deadline: u64,
    started: bool,
    done: bool,
    last: Vec<u8>,
    reply: Vec<u8>,
    incoming: Vec<u8>,
    expected: usize,
    outgoing: Vec<u8>,
    offset: usize,
}

impl<T: TlsClient> Session<T> {
    pub fn new(tls: T, peer: [u8; 6], identity: &[u8], now_ms: u64) -> Result<Self, Error> {
        if peer == [0; 6] || peer[0] & 1 != 0 || !(1..=253).contains(&identity.len()) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            tls,
            peer,
            identity: identity.to_vec(),
            deadline: now_ms.saturating_add(60000),
            started: false,
            done: false,
            last: Vec::new(),
            reply: Vec::new(),
            incoming: Vec::new(),
            expected: 0,
            outgoing: Vec::new(),
            offset: 0,
        })
    }

    pub const EAPOL_START: [u8; 4] = [2, 1, 0, 0];

    pub fn tick(&mut self, now_ms: u64) -> Result<(), Error> {
        if self.done || now_ms >= self.deadline {
            self.done = true;
            return Err(Error::Expired);
        }
        Ok(())
    }

    pub fn receive(
        &mut self,
        source: [u8; 6],
        frame: &[u8],
        now_ms: u64,
    ) -> Result<Response, Error> {
        self.tick(now_ms)?;
        if source != self.peer || frame.len() < 8 || !matches!(frame[0], 1..=3) || frame[1] != 0 {
            return Ok(Response::Ignore);
        }
        let length = usize::from(u16::from_be_bytes([frame[2], frame[3]]));
        // Ethernet can add padding after the declared EAPOL body.
        if !(4..=MAX_REQUEST).contains(&length)
            || frame.len() < length + 4
            || frame[2..4] != frame[6..8]
        {
            return Ok(Response::Ignore);
        }
        let eap = &frame[4..4 + length];
        let id = eap[1];
        let same = self.last.get(1) == Some(&id);
        match eap[0] {
            1 if same && eap == self.last => Ok(Response::Send(self.reply.clone())),
            1 if !same && eap.len() > 4 => {
                let body = self.request(&eap[4..]).inspect_err(|_| self.done = true)?;
                let [hi, lo] = ((4 + body.len()) as u16).to_be_bytes();
                self.reply = vec![2, 0, hi, lo, 2, id, hi, lo];
                self.reply.extend_from_slice(&body);
                self.last = eap.to_vec();
                Ok(Response::Send(self.reply.clone()))
            }
            3 if same
                && length == 4
                && self.started
                && self.expected == 0
                && self.outgoing.is_empty() =>
            {
                self.done = true;
                let mut msk = Zeroizing::new([0; 64]);
                self.tls.export_msk(&mut msk).map_err(|_| Error::Tls)?;
                let mut pmk = Zeroizing::new([0; 32]);
                pmk.copy_from_slice(&msk[..32]);
                Ok(Response::Authenticated(pmk))
            }
            4 if same && length == 4 => {
                self.done = true;
                Err(Error::Rejected)
            }
            _ => Ok(Response::Ignore),
        }
    }

    fn request(&mut self, method: &[u8]) -> Result<Vec<u8>, Error> {
        if !self.started {
            match method {
                [1, ..] => {
                    let mut out = vec![1];
                    out.extend_from_slice(&self.identity);
                    return Ok(out);
                }
                [TLS, START] => {
                    self.started = true;
                    return self.exchange();
                }
                [TLS, ..] => return Err(Error::Invalid),
                _ => return Ok(vec![3, TLS]), // Legacy Nak. Propose EAP-TLS only.
            }
        }

        if !self.outgoing.is_empty() {
            if method != [TLS, 0] {
                return Err(Error::Invalid);
            }
            return Ok(self.fragment());
        }

        let [TLS, flags, rest @ ..] = method else {
            return Err(Error::Invalid);
        };
        let mut bytes = rest;
        if flags & !(LENGTH | MORE) != 0 {
            return Err(Error::Invalid);
        }
        if flags & LENGTH != 0 {
            if self.expected != 0 || bytes.len() < 4 {
                return Err(Error::Invalid);
            }
            self.expected = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
            bytes = &bytes[4..];
        } else if self.expected == 0 {
            if flags & MORE != 0 {
                return Err(Error::Invalid);
            }
            self.expected = bytes.len();
        }
        let new_len = self.incoming.len() + bytes.len();
        if bytes.is_empty()
            || self.expected > MAX_FLIGHT
            || new_len > self.expected
            || (flags & MORE != 0) != (new_len < self.expected)
        {
            return Err(Error::Invalid);
        }
        self.incoming.extend_from_slice(bytes);
        if flags & MORE != 0 {
            return Ok(vec![TLS, 0]);
        }
        self.exchange()
    }

    fn exchange(&mut self) -> Result<Vec<u8>, Error> {
        self.outgoing = self.tls.exchange(&self.incoming).map_err(|_| Error::Tls)?;
        self.incoming.clear();
        self.expected = 0;
        self.offset = 0;
        if self.outgoing.len() > MAX_FLIGHT {
            return Err(Error::Invalid);
        }
        Ok(self.fragment())
    }

    fn fragment(&mut self) -> Vec<u8> {
        let total = self.outgoing.len();
        let end = total.min(self.offset + FRAGMENT);
        let mut out = vec![TLS, if end < total { MORE } else { 0 }];
        if self.offset == 0 && end < total {
            out[1] |= LENGTH;
            out.extend_from_slice(&(total as u32).to_be_bytes());
        }
        out.extend_from_slice(&self.outgoing[self.offset..end]);
        self.offset = end;
        if end == total {
            self.outgoing.clear();
        }
        out
    }
}
