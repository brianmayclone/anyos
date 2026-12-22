// SPDX-License-Identifier: MIT
//! Explicit open or WPA2-Personal connection. Only the worker touches
//! firmware. Network and control callbacks enqueue bounded requests.
use super::{pause, Bus, Info, Result, Transport, RADIO};
use crate::{
    arch::x86::pit,
    drivers::network,
    net::wifi::{self, open_station::Event},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use libwifi::wpa_core::EntropyError;
use zeroize::Zeroizing;
#[path = "softmac.rs"]
mod softmac;

fn nonce(out: &mut [u8; 32]) -> core::result::Result<(), EntropyError> {
    if crate::crypto::random::fill_from_rng(out) == out.len() {
        Ok(())
    } else {
        Err(EntropyError)
    }
}
fn now() -> u64 {
    pit::elapsed_100ns() / 10_000
}

const NAME: &str = "Intel Wi-Fi 6";
const MAX: usize = 256;
// Consecutive unacknowledged frames, each already retried by the radio.
const UNANSWERED: u32 = 48;
struct Data {
    active: Option<u64>,
    enabled: bool,
    online: bool,
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
}
static DATA: Spinlock<Data> = Spinlock::new(Data {
    active: None,
    enabled: true,
    online: false,
    rx: VecDeque::new(),
    tx: VecDeque::new(),
});

pub(super) fn cancel(id: u64) {
    let mut q = DATA.lock();
    if q.active == Some(id) {
        q.active = None;
        q.online = false;
    }
}

pub(super) fn reserve(id: u64) -> bool {
    let mut q = DATA.lock();
    if !q.enabled || q.active.is_some() {
        return false;
    }
    q.active = Some(id);
    true
}

struct Card([u8; 6]);
impl network::NetworkDriver for Card {
    fn name(&self) -> &str {
        NAME
    }
    fn driver_name(&self) -> &str {
        "iwl_wifi"
    }
    fn get_mac(&self) -> [u8; 6] {
        self.0
    }
    fn link_up(&self) -> bool {
        DATA.lock().online
    }
    fn transmit(&mut self, packet: &[u8]) -> bool {
        if !(14..=1514).contains(&packet.len())
            || packet[6..12] != self.0
            || packet[12..14] == [0x88, 0x8e]
            || u16::from_be_bytes([packet[12], packet[13]]) < 0x0600
        {
            return false;
        }
        let mut q = DATA.lock();
        if !q.online || q.tx.len() >= MAX {
            return false;
        }
        q.tx.push_back(packet.to_vec());
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        let mut q = DATA.lock();
        if q.online {
            out.extend(q.rx.drain(..))
        }
    }
    fn is_enabled(&self) -> bool {
        DATA.lock().enabled
    }
    fn set_enabled(&mut self, on: bool) {
        let mut q = DATA.lock();
        q.enabled = on;
        if !on {
            q.online = false;
            q.active = None
        }
    }
}
fn elapsed(start: u64, ms: u64) -> bool {
    pit::elapsed_100ns().wrapping_sub(start) >= ms * 10_000
}

fn ended(why: &'static str) -> Result<()> {
    super::super::failure(why);
    Ok(())
}

fn run(
    bus: &mut impl Bus,
    rings: &mut Transport<'_>,
    id: u64,
    bss: wifi::BssInfo,
    local: [u8; 6],
    info: Info,
    board: super::super::ax200::client::Board,
    credential: Zeroizing<Vec<u8>>,
) -> Result<()> {
    let clock = pit::elapsed_100ns();
    rings.rescan(bus, Some(bss.bssid))?;
    super::drain(bus, rings, None)?;
    if DATA.lock().active != Some(id) {
        return ended("Intel WLAN connection cancelled");
    }
    if !rings.selected_profile(
        bss.bssid,
        bss.channel,
        &bss.ssid[..bss.ssid_len],
        bss.security,
    ) {
        return ended("Intel WLAN selected AP or security changed");
    }
    rings.prepare_station(
        bus,
        info,
        board,
        bss.bssid,
        bss.channel,
        &bss.ssid[..bss.ssid_len],
        bss.security,
    )?;
    super::drain(bus, rings, None)?;
    let Some(mut station) = softmac::Session::start(
        id,
        local,
        &bss,
        &rings
            .advertisement()
            .ok_or("Intel WLAN selected beacon unavailable")?,
        &credential,
        nonce,
        now(),
    ) else {
        return ended("Intel WLAN station profile rejected");
    };
    drop(credential);
    let mut confirm = false;
    let mut online = false;
    // Handshake frames get a bounded number of host retries on top of the
    // retries in the radio. A lost data packet is left to upper layers.
    let mut handshake: Option<(Vec<u8>, u8)> = None;
    let mut unanswered = 0u32;
    // Reports not yet acted on, and the last time the radio made progress.
    let mut report = [0u32; 2];
    let mut progress = clock;
    loop {
        if DATA.lock().active != Some(id) || super::super::held() {
            return ended("Intel WLAN connection ended");
        }
        if !online && elapsed(clock, 15000) {
            return ended("Intel WLAN association timeout");
        }
        let mut lost = false;
        rings.pump(bus, |frame, _, ch| {
            if frame[0] == 0x80 {
                if super::super::ax200::client::Target::parse(frame, ch, 0).is_some_and(|t| {
                    t.matches(bss.bssid, ch, &bss.ssid[..bss.ssid_len], bss.security)
                }) {
                    return;
                }
                lost = true;
                return;
            }
            if !lost {
                match station.receive(frame, now()) {
                    Err(()) => lost = true,
                    Ok(Some(ethernet)) if online => {
                        let mut q = DATA.lock();
                        if q.active == Some(id) && q.rx.len() < MAX {
                            q.rx.push_back(ethernet)
                        }
                    }
                    _ => {}
                }
            }
        })?;
        if lost || !station.tick(now()) {
            return ended("Intel WLAN AP disconnected or changed");
        }
        let [failed, answered] = rings.delivered();
        report[0] += failed;
        report[1] += answered;
        if failed + answered > 0 {
            unanswered = if answered > 0 { 0 } else { unanswered + failed };
        }
        if failed + answered > 0 || !rings.busy() {
            progress = pit::elapsed_100ns();
        } else if elapsed(progress, 1500) {
            return Err("Intel WLAN TX timeout");
        }
        // Handshake steps, association changes and their retries run alone.
        // Data may join frames that are still on their way.
        let alone = station.waiting() || handshake.is_some() || confirm || !online;
        if rings.commanding() || rings.busy() && (alone || !rings.room()) {
            pause(1);
            continue;
        }
        if let Some(why) = rings.link_lost() {
            return ended(why);
        }
        let [failed, answered] = core::mem::take(&mut report);
        if failed + answered > 0 {
            let delivered = failed == 0;
            if unanswered >= UNANSWERED {
                return ended("Intel WLAN AP no longer answers");
            }
            match handshake.take() {
                Some((_, 0)) if !delivered => {
                    return ended("Intel WLAN AP did not acknowledge the handshake")
                }
                Some((frame, left)) if !delivered => {
                    let q = DATA.lock();
                    if q.active != Some(id) {
                        return ended("Intel WLAN connection cancelled");
                    }
                    rings.transmit(bus, &frame)?;
                    drop(q);
                    handshake = Some((frame, left - 1));
                    continue;
                }
                _ => {}
            }
        }
        if confirm {
            wifi::associated(id, bss.bssid);
            confirm = false;
        }
        if !online && station.ready() {
            {
                let mut q = DATA.lock();
                if q.active != Some(id) {
                    return ended("Intel WLAN cancelled before link");
                }
                q.online = true;
            }
            if !network::select_wifi_primary(true) {
                pause(1);
                continue;
            }
            wifi::port_authorized(id, bss.bssid, bss.security);
            if !wifi::is_connected() {
                return ended("Intel WLAN connection superseded");
            }
            online = true;
        }
        let mut q = DATA.lock();
        if q.active != Some(id) {
            return ended("Intel WLAN connection cancelled");
        }
        match station.next() {
            Some(Event::Associate(frame)) => {
                rings.transmit(bus, &frame)?;
                handshake = Some((frame, 3));
            }
            Some(Event::Associated(aid)) => {
                rings.associate(bus, aid)?;
                confirm = true;
            }
            _ => {
                let Some(packet) = q.tx.pop_front() else {
                    drop(q);
                    pause(1);
                    continue;
                };
                drop(q);
                let frame = station
                    .transmit(&packet)
                    .ok_or("Intel WLAN invalid Ethernet packet")?;
                let _guard = DATA.lock();
                if _guard.active != Some(id) {
                    return ended("Intel WLAN connection cancelled");
                }
                rings.transmit(bus, &frame)?;
            }
        }
    }
}

pub(super) fn connect(
    bus: &mut impl Bus,
    rings: &mut Transport<'_>,
    id: u64,
    bss: wifi::BssInfo,
    local: [u8; 6],
    info: Info,
    board: super::super::ax200::client::Board,
    credential: Zeroizing<Vec<u8>>,
) -> Result<()> {
    if !network::try_register_wifi(Box::new(Card(local))) {
        cancel(id);
        return Err("Intel WLAN data slot occupied");
    }
    let result = run(bus, rings, id, bss, local, info, board, credential);
    cancel(id);
    wifi::link_down(id);
    wifi::detach(&RADIO);
    let end = pit::elapsed_100ns();
    while crate::net::physical_wifi() && !network::select_wifi_primary(false) && !elapsed(end, 500)
    {
        pause(1)
    }
    let pending = crate::net::physical_wifi();
    network::unregister_wifi(NAME);
    let mut q = DATA.lock();
    q.rx.clear();
    q.tx.clear();
    if pending && result.is_ok() {
        return Err("Intel WLAN interface switch pending");
    }
    result
}
