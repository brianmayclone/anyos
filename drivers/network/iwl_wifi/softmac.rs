// SPDX-License-Identifier: MIT
//! Serialized AX201 client. Keep station actions in order until the matching
//! firmware command completes. An association alone never opens the WPA port.
use crate::net::wifi::{
    open_station::{Event, Station},
    BssInfo,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use libwifi::{
    station::{
        worker::{Radio, Refused, Worker},
        Capabilities, Target,
    },
    wpa_core::EntropyError,
    Beacon, WifiSecurity,
};

type Source = fn(&mut [u8; 32]) -> Result<(), EntropyError>;
enum Client {
    Open(Station),
    Protected(Box<Worker<Source>>),
}

struct Pending {
    id: u64,
    queue: VecDeque<Event>,
    authorized: bool,
    closed: bool,
    farewell: bool,
}

impl Pending {
    fn push(&mut self, id: u64, event: Event) -> bool {
        if self.closed || id != self.id || self.queue.len() >= 8 {
            return false;
        }
        self.queue.push_back(event);
        true
    }
}

impl Radio for Pending {
    fn transmit(&mut self, id: u64, mpdu: &[u8]) -> bool {
        mpdu.len() <= 1548 && self.push(id, Event::Associate(mpdu.to_vec()))
    }
    fn associated(&mut self, id: u64, aid: u16) -> bool {
        self.push(id, Event::Associated(aid))
    }
    fn authorize(&mut self, id: u64) -> bool {
        if self.closed || self.id != id {
            return false;
        }
        self.authorized = true;
        true
    }
    fn close(&mut self, id: u64) {
        if id == self.id {
            self.closed = true;
            if !self.farewell {
                self.queue.clear();
            }
            self.authorized = false;
        }
    }
    fn busy(&self) -> bool {
        !self.queue.is_empty()
    }
}

pub(super) struct Session {
    client: Client,
    pending: Pending,
}

impl Session {
    pub(super) fn start(
        id: u64,
        local: [u8; 6],
        bss: &BssInfo,
        advert: &Beacon<'_>,
        credential: &[u8],
        source: Source,
        now: u64,
    ) -> Option<Self> {
        if advert.security() != bss.security
            || !bss.security.accepts(credential)
            || advert.ssid != Some(bss.ssid.get(..bss.ssid_len)?)
        {
            return None;
        }
        let mut pending = Pending {
            id,
            queue: VecDeque::new(),
            authorized: false,
            closed: false,
            farewell: false,
        };
        let client = match bss.security {
            WifiSecurity::Open => {
                let (station, auth) = Station::start(local, bss.clone())?;
                pending.push(id, Event::Associate(auth.to_vec()));
                Client::Open(station)
            }
            WifiSecurity::Wpa2Personal
            | WifiSecurity::Transition
            | WifiSecurity::Wpa3Personal => {
                let target = Target {
                    station: local,
                    peer: bss.bssid,
                    ssid: &bss.ssid[..bss.ssid_len],
                    beacon: advert,
                    radio: Capabilities {
                        // The worker protects data and management frames.
                        ccmp: true,
                        pmf: true,
                        ofdm_only: bss.channel > 14,
                        ..Default::default()
                    },
                };
                let worker =
                    Worker::start(target, credential, source, id, now, &mut pending).ok()?;
                Client::Protected(Box::new(worker))
            }
            _ => return None,
        };
        Some(Self { client, pending })
    }

    pub(super) fn next(&mut self) -> Option<Event> {
        self.pending.queue.pop_front()
    }
    /// A handshake or management step waits for the radio.
    pub(super) fn waiting(&self) -> bool {
        !self.pending.queue.is_empty()
    }
    /// End on request. A farewell frame stays in the queue for the caller.
    #[allow(dead_code)]
    pub(super) fn leave(&mut self) {
        self.pending.queue.clear();
        if let Client::Protected(worker) = &mut self.client {
            self.pending.farewell = true;
            worker.disconnect(&mut self.pending);
        }
    }
    pub(super) fn tick(&mut self, now: u64) -> bool {
        if let Client::Protected(worker) = &mut self.client {
            if worker.tick(now, &mut self.pending).is_err() {
                return false;
            }
        }
        !self.pending.closed
    }
    // Called only when no firmware TX or MAC modification is outstanding.
    pub(super) fn ready(&self) -> bool {
        self.pending.queue.is_empty()
            && !self.pending.closed
            && self.pending.authorized
            && match &self.client {
                Client::Open(_) => true,
                Client::Protected(worker) => worker.ready(),
            }
    }

    pub(super) fn receive(&mut self, frame: &[u8], now: u64) -> Result<Option<Vec<u8>>, ()> {
        let id = self.pending.id;
        match &mut self.client {
            Client::Open(station) => match station.receive_management(frame) {
                Event::Ignore => return Ok(station.receive_data(frame)),
                Event::Lost => return Err(()),
                event => {
                    if matches!(event, Event::Associated(_)) {
                        self.pending.authorized = true
                    }
                    if !self.pending.push(id, event) {
                        return Err(());
                    }
                }
            },
            Client::Protected(worker) => {
                let mut ethernet = [0; 1514];
                let n = worker
                    .receive(
                        id,
                        now,
                        &mut frame.to_vec(),
                        &mut ethernet,
                        &mut self.pending,
                    )
                    .map_err(|_| ())?;
                if n > 0 {
                    return Ok(Some(ethernet[..n].to_vec()));
                }
            }
        }
        Ok(None)
    }
    pub(super) fn transmit(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        if !self.ready() {
            return None;
        }
        match &mut self.client {
            Client::Open(station) => station.transmit(packet),
            Client::Protected(worker) => {
                let mut scratch = [0; 1548];
                if !worker.send(self.pending.id, packet, &mut scratch, &mut self.pending) {
                    return None;
                }
                match self.next()? {
                    Event::Associate(frame) => Some(frame),
                    _ => None,
                }
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Client::Protected(worker) = &mut self.client {
            use crate::net::wifi::{self, Refusal};
            match worker.refused() {
                Some(Refused::Password) => wifi::refuse(self.pending.id, Refusal::Handshake),
                Some(Refused::Association) => wifi::refuse(self.pending.id, Refusal::Association),
                None if worker.key_rejected() => wifi::key_rejected(self.pending.id),
                None => {}
            }
            worker.disconnect(&mut self.pending)
        }
    }
}
