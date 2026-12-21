// SPDX-License-Identifier: MIT
//! One explicit, open-network client test per boot. Only the worker touches
//! firmware. Network and control callbacks enqueue bounded requests.
use super::{pause, Bus, Info, Result, Transport, RADIO};
use crate::{
    arch::x86::pit,
    drivers::network,
    net::wifi::{
        self,
        open_station::{Event, Station},
    },
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use libwifi::WifiSecurity;

const NAME: &str = "Intel AX201";
const MAX: usize = 64;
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

pub(super) fn run(
    bus: &mut impl Bus,
    rings: &mut Transport<'_>,
    id: u64,
    bss: wifi::BssInfo,
    local: [u8; 6],
    info: Info,
    limits: [u8; 10],
) -> Result<()> {
    let (mut station, auth) =
        Station::start(local, bss.clone()).ok_or("AX201 station profile rejected")?;
    let clock = pit::elapsed_100ns();
    rings.rescan(bus, Some(bss.bssid))?;
    super::drain(bus, rings, None)?;
    if DATA.lock().active != Some(id) {
        return Err("AX201 connection cancelled");
    }
    rings.prepare_station(
        bus,
        info,
        limits,
        bss.bssid,
        bss.channel,
        &bss.ssid[..bss.ssid_len],
        bss.security,
    )?;
    super::drain(bus, rings, None)?;
    let mut next = Some(Event::Associate(auth.to_vec()));
    let mut confirm = false;
    let mut online = false;
    let mut last_beacon = pit::elapsed_100ns();
    let mut submitted = clock;
    loop {
        if DATA.lock().active != Some(id) {
            return Err("AX201 connection ended");
        }
        if !online && elapsed(clock, 15000) {
            return Err("AX201 association timeout");
        }
        if online && elapsed(last_beacon, 5000) {
            return Err("AX201 beacons lost");
        }
        let mut lost = false;
        rings.pump(bus, |frame, _, ch| {
            if frame[0] == 0x80 {
                if super::super::ax200::client::Target::parse(frame, ch, 0).is_some_and(|t| {
                    t.matches(bss.bssid, ch, &bss.ssid[..bss.ssid_len], bss.security)
                }) {
                    last_beacon = pit::elapsed_100ns();
                } else {
                    lost = true
                }
                return;
            }
            match station.receive_management(frame) {
                Event::Ignore => {
                    if online {
                        if let Some(ethernet) = station.receive_data(frame) {
                            let mut q = DATA.lock();
                            if q.active == Some(id) && q.rx.len() < MAX {
                                q.rx.push_back(ethernet)
                            }
                        }
                    }
                }
                Event::Lost => lost = true,
                event => {
                    if next.replace(event).is_some() {
                        lost = true
                    }
                }
            }
        })?;
        if lost {
            return Err("AX201 AP disconnected or changed");
        }
        if rings.busy() {
            if elapsed(submitted, 1500) {
                return Err("AX201 TX timeout");
            }
            pause(1);
            continue;
        }
        if confirm {
            {
                let mut q = DATA.lock();
                if q.active != Some(id) {
                    return Err("AX201 cancelled before link");
                }
                q.online = true;
            }
            if !network::select_wifi_primary(true) {
                pause(1);
                continue;
            }
            wifi::associated(id, bss.bssid);
            wifi::port_authorized(id, bss.bssid, WifiSecurity::Open);
            if !wifi::is_connected() {
                return Err("AX201 connection superseded");
            }
            confirm = false;
            online = true;
            last_beacon = pit::elapsed_100ns();
        }
        let mut q = DATA.lock();
        if q.active != Some(id) {
            return Err("AX201 connection cancelled");
        }
        match next.take() {
            Some(Event::Associate(frame)) => rings.transmit(bus, &frame)?,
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
                let frame = station
                    .transmit(&packet)
                    .ok_or("AX201 invalid Ethernet packet")?;
                rings.transmit(bus, &frame)?;
            }
        }
        submitted = pit::elapsed_100ns();
    }
}

pub(super) fn connect(
    bus: &mut impl Bus,
    rings: &mut Transport<'_>,
    id: u64,
    bss: wifi::BssInfo,
    local: [u8; 6],
    info: Info,
    limits: [u8; 10],
) -> Result<()> {
    if !network::try_register_wifi(Box::new(Card(local))) {
        cancel(id);
        return Err("AX201 Wi-Fi data slot occupied");
    }
    let result = run(bus, rings, id, bss, local, info, limits);
    cancel(id);
    wifi::link_down(id);
    wifi::detach(&RADIO);
    let end = pit::elapsed_100ns();
    while crate::net::physical_wifi() && !network::select_wifi_primary(false) && !elapsed(end, 500)
    {
        pause(1)
    }
    network::unregister_wifi(NAME);
    let mut q = DATA.lock();
    q.rx.clear();
    q.tx.clear();
    result
}
