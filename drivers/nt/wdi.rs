// SPDX-License-Identifier: MIT
//! Wi-Fi station on top of a Windows driver. Messages consist of a header
//! and nested fields with type and length. The driver scans, authenticates,
//! associates and encrypts. anyOS runs the key handshake and installs the
//! keys. WiFiCx and WDI drivers use the same messages.
use super::{
    context, cx,
    wdf::Host,
    wdisae::{self, Way},
};
use crate::{
    arch::x86::pit,
    drivers::network,
    net::wifi::{self, BssInfo},
    sync::spinlock::Spinlock,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use libwifi::{
    station::{Capabilities, Error, Prepared, Station, Target},
    wpa_core::{Action, AssociationId, Cipher, EntropyError, InstallKey, KeyType, Submission},
    Beacon, WifiSecurity, SCAN_LIMIT,
};
use zeroize::Zeroizing;

const QUEUE: usize = 512;
const EAPOL: [u8; 2] = [0x88, 0x8e];

// Messages
const SCAN: u16 = 4;
const CONNECT: u16 = 6;
const DISCONNECT: u16 = 8;
const RADIO: u16 = 11;
const EXEMPTIONS: u16 = 28;
const ADD_KEYS: u16 = 29;
const DELETE_KEYS: u16 = 30;
const LIST: u16 = 47;
const FILTER: u16 = 36;
const RADIO_DONE: u16 = 22;
const DISASSOCIATED: u16 = 51;
const SCAN_DONE: u16 = 60;
const NETWORKS: u16 = 62;
const CONNECT_DONE: u16 = 64;
const ASSOCIATED: u16 = 76;

// Fields
const BSSID: u16 = 0x02;
const NETWORK: u16 = 0x08;
const PROBE_RESPONSE: u16 = 0x09;
const BEACON: u16 = 0x0a;
const SIGNAL: u16 = 0x0b;
const CONTEXT: u16 = 0x0d;
const CHANNEL: u16 = 0x3a;

// ---- fields ---------------------------------------------------------------------------
#[derive(Default)]
pub(super) struct Body(pub(super) Vec<u8>);
impl Body {
    pub(super) fn add(mut self, kind: u16, value: &[u8]) -> Self {
        self.0.extend_from_slice(&kind.to_le_bytes());
        self.0.extend_from_slice(&(value.len() as u16).to_le_bytes());
        self.0.extend_from_slice(value);
        self
    }
    pub(super) fn some(self, kind: u16, value: Option<&[u8]>) -> Self {
        match value {
            Some(value) => self.add(kind, value),
            None => self,
        }
    }
    pub(super) fn nest(self, kind: u16, inner: Body) -> Self {
        self.add(kind, &inner.0)
    }
}
struct Fields<'a>(&'a [u8]);
impl<'a> Iterator for Fields<'a> {
    type Item = (u16, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let [k0, k1, n0, n1, rest @ ..] = self.0 else { return None };
        let n = usize::from(u16::from_le_bytes([*n0, *n1]));
        let value = rest.get(..n)?;
        self.0 = &rest[n..];
        Some((u16::from_le_bytes([*k0, *k1]), value))
    }
}
pub(super) fn find(fields: &[u8], kind: u16) -> Option<&[u8]> {
    Fields(fields).find(|(k, _)| *k == kind).map(|(_, v)| v)
}
pub(super) fn word(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
/// Several 32-bit values in a row
pub(super) fn words(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

// ---- interface to the system -------------------------------------------------------------
struct Join {
    id: u64,
    bss: BssInfo,
    credential: Zeroizing<Vec<u8>>,
}
#[derive(Default)]
struct Control {
    scan: Option<u64>,
    join: Option<Join>,
    /// Generation that owns the station until it is cancelled or ends
    active: Option<u64>,
    /// The access point of the connection
    peer: [u8; 6],
    disabled: bool,
    /// Protects management frames, can WPA3
    abilities: (bool, bool),
    online: bool,
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
    /// Handshake frames, in and out
    keys_in: VecDeque<Vec<u8>>,
    keys_out: VecDeque<Vec<u8>>,
}
pub(super) struct Adapter(Spinlock<Control>);
impl Adapter {
    pub(super) const fn new() -> Self {
        Self(Spinlock::new(Control {
            scan: None,
            join: None,
            active: None,
            peer: [0; 6],
            disabled: false,
            abilities: (false, false),
            online: false,
            rx: VecDeque::new(),
            tx: VecDeque::new(),
            keys_in: VecDeque::new(),
            keys_out: VecDeque::new(),
        }))
    }
    /// A received Ethernet frame
    pub(super) fn received(&self, frame: Vec<u8>) {
        if frame.len() < 14 {
            return;
        }
        let mut q = self.0.lock();
        if frame[12..14] == EAPOL {
            if q.keys_in.len() < 16 {
                q.keys_in.push_back(frame);
            }
        } else if q.online && q.rx.len() < QUEUE {
            q.rx.push_back(frame);
        }
    }
    /// The next frame to send, handshake first, with an 802.11 header on Wi-Fi
    pub(super) fn next(&self, wifi: bool) -> Option<(Vec<u8>, bool)> {
        let mut q = self.0.lock();
        let handshake = !q.keys_out.is_empty();
        let packet = q.keys_out.pop_front().or_else(|| q.tx.pop_front())?;
        if !wifi {
            return Some((packet, false));
        }
        // Data to the access point, which passes it on
        let mut frame = Vec::with_capacity(packet.len() + 18);
        frame.extend_from_slice(&[8, 1, 0, 0]);
        frame.extend_from_slice(&q.peer);
        frame.extend_from_slice(&packet[6..12]);
        frame.extend_from_slice(&packet[..6]);
        frame.extend_from_slice(&[0, 0, 0xaa, 0xaa, 3, 0, 0, 0]);
        frame.extend_from_slice(&packet[12..]);
        Some((frame, handshake))
    }
    /// Frames to send
    pub(super) fn queued(&self) -> usize {
        let q = self.0.lock();
        q.keys_out.len() + q.tx.len()
    }
    pub(super) fn waiting(&self) -> bool {
        !self.0.lock().rx.is_empty()
    }
    /// For wired adapters, which have no connection to manage
    pub(super) fn set_online(&self, online: bool) {
        self.0.lock().online = online;
    }
    pub(super) fn describe(&self, abilities: (bool, bool)) {
        self.0.lock().abilities = abilities;
    }
    fn wanted(&self, id: u64) -> bool {
        self.0.lock().active == Some(id)
    }
}
impl wifi::Radio for Adapter {
    fn scan(&self, id: u64) -> bool {
        let mut q = self.0.lock();
        if q.scan.is_some() || q.active.is_some() {
            return false;
        }
        q.scan = Some(id);
        true
    }
    fn supports(&self, security: WifiSecurity) -> bool {
        match security {
            WifiSecurity::Open | WifiSecurity::Wpa2Personal | WifiSecurity::Transition => true,
            WifiSecurity::Wpa3Personal => self.0.lock().abilities.1,
            _ => false,
        }
    }
    fn join(&self, id: u64, bss: &BssInfo, credential: &[u8]) -> bool {
        if !bss.security.accepts(credential) || !self.supports(bss.security) {
            return false;
        }
        let mut q = self.0.lock();
        if q.disabled || q.scan.is_some() || q.active.is_some() {
            return false;
        }
        q.active = Some(id);
        q.join = Some(Join {
            id,
            bss: bss.clone(),
            credential: Zeroizing::new(credential.to_vec()),
        });
        true
    }
    fn cancel(&self, id: u64) {
        let mut q = self.0.lock();
        if q.active == Some(id) {
            q.active = None;
            q.join = None;
            q.online = false;
        }
    }
}
struct Card(&'static Host, [u8; 6]);
impl network::NetworkDriver for Card {
    fn place(&self) -> Option<(u8, u8, u8)> {
        let p = &self.0.device;
        Some((p.bus, p.device, p.function))
    }
    fn name(&self) -> &str {
        &self.0.name
    }
    fn driver_name(&self) -> &str {
        &self.0.name
    }
    fn get_mac(&self) -> [u8; 6] {
        self.1
    }
    fn link_up(&self) -> bool {
        self.0.radio.0.lock().online
    }
    fn transmit(&mut self, packet: &[u8]) -> bool {
        if !(14..=1514).contains(&packet.len()) || packet[12..14] == EAPOL {
            return false;
        }
        let mut q = self.0.radio.0.lock();
        if !q.online || q.tx.len() >= QUEUE {
            return false;
        }
        q.tx.push_back(packet.to_vec());
        drop(q);
        self.0.domain.line.wake();
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        out.extend(self.0.radio.0.lock().rx.drain(..));
    }
    fn is_enabled(&self) -> bool {
        !self.0.radio.0.lock().disabled
    }
    fn set_enabled(&mut self, on: bool) {
        let mut q = self.0.radio.0.lock();
        q.disabled = !on;
        if !on {
            q.online = false;
            q.active = None;
        }
    }
}

// ---- station -----------------------------------------------------------------------------------
/// A network of the last scan as the driver described it
struct Heard {
    bssid: [u8; 6],
    channel: [u8; 8],
    signal: [u8; 8],
    /// Frame body without the 802.11 header
    body: Vec<u8>,
    probed: bool,
    context: Option<Vec<u8>>,
}
pub(super) type Source = fn(&mut [u8; 32]) -> Result<(), EntropyError>;
struct Link {
    id: u64,
    bss: BssInfo,
    mac: [u8; 6],
    keys: Option<(Station<Source>, AssociationId)>,
    online: bool,
    since: u64,
    /// Handshake frames received and sent
    steps: (u32, u32),
}
#[derive(Default)]
pub(super) struct State {
    ready: bool,
    heard: Vec<Heard>,
    link: Option<Link>,
}
fn now() -> u64 {
    pit::elapsed_100ns() / 10_000
}
pub(super) fn nonce(out: &mut [u8; 32]) -> Result<(), EntropyError> {
    if crate::crypto::random::fill_from_rng(out) == out.len() {
        Ok(())
    } else {
        Err(EntropyError)
    }
}
/// WiFiCx drivers report the end of a task under the number of the task, WDI
/// drivers under a number of its own.
pub(super) fn report(id: u16) -> u16 {
    match id {
        SCAN => SCAN_DONE,
        CONNECT => CONNECT_DONE,
        _ => id,
    }
}
/// Remove indications of these kinds, oldest first.
fn take(h: &Host, kinds: &[u16]) -> Vec<(u16, Vec<u8>)> {
    let all = &mut h.state().cx.indications;
    let (hit, rest) = core::mem::take(all).into_iter().partition(|(id, _)| kinds.contains(id));
    *all = rest;
    hit
}

/// One round on the control thread, inside the gate
pub(super) unsafe fn control(h: &'static Host) {
    let s = &mut h.state().cx.wdi;
    if !s.ready {
        s.ready = true;
        setup(h);
        if !wifi::attach(&h.radio) {
            crate::serial_println!("NT driver: another Wi-Fi adapter is in use");
        }
    }
    if h.state().cx.wdi.link.is_some() {
        if let Err(why) = keep(h) {
            crate::serial_println!("NT driver: Wi-Fi {}", why);
            if let Some(link) = h.state().cx.wdi.link.as_ref().filter(|l| !l.online) {
                // Tells a wrong password from frames that never arrived.
                let rejected = link.keys.as_ref().is_some_and(|(s, _)| s.key_rejected());
                crate::serial_println!(
                    "NT driver: Wi-Fi handshake ended after {} frames in, {} out, key rejected: {}",
                    link.steps.0, link.steps.1, rejected
                );
                if rejected {
                    wifi::key_rejected(link.id);
                }
            }
            leave(h);
        }
        return;
    }
    let (scan, join) = {
        let mut q = h.radio.0.lock();
        (q.scan, q.join.take())
    };
    if let Some(id) = scan {
        if let Err(status) = sweep(h, id) {
            crate::serial_println!("NT driver: Wi-Fi scan failed with {:#x}", status);
        }
        h.radio.0.lock().scan = None;
        wifi::complete_scan(id);
    } else if let Some(join) = join {
        let id = join.id;
        if let Err(why) = connect(h, join) {
            crate::serial_println!("NT driver: Wi-Fi {}", why);
            if h.state().cx.wdi.link.is_some() {
                leave(h);
            } else {
                finish(h, id);
            }
        }
    }
    // Reports that nobody waits for
    h.state().cx.indications.clear();
}
unsafe fn setup(h: &'static Host) {
    let _ = cx::command(h, RADIO, true, &Body::default().add(0xa0, &[1]).0);
    // Handshake frames travel in the clear until their peer has a key.
    // The type stands there as in the frame. A driver that finds no match
    // drops the first message of the handshake.
    let mut entry = EAPOL.to_vec();
    entry.extend(words(&[2, 1]));
    let body = Body::default().add(0x48, &entry).0;
    let mut answer = cx::command(h, EXEMPTIONS, false, &body);
    if answer.is_err() {
        // MediaTek's drivers refuse every setting until the radio is on.
        context::wait(Some(3000), || h.state().cx.indications.iter().any(|(k, _)| *k == RADIO_DONE));
        answer = cx::command(h, EXEMPTIONS, false, &body);
    }
    if let Err(code) = answer {
        crate::serial_println!("NT driver: Wi-Fi exemption for the handshake refused ({:#x})", code);
    }
}

unsafe fn sweep(h: &'static Host, id: u64) -> Result<(), u32> {
    h.state().cx.wdi.heard.clear();
    take(h, &[SCAN_DONE, NETWORKS]);
    // One pass (zero would repeat it without end), active where permitted,
    // reports as they arrive, by the user
    let mut mode = alloc::vec![1];
    mode.extend(words(&[3]));
    mode.push(1);
    mode.extend(words(&[1]));
    let body = Body::default()
        .add(BSSID, &[255; 6])
        .add(0x3b, &[])
        .add(0x06, &mode)
        .add(0x07, &words(&[30, 110, 4000]));
    cx::command(h, SCAN, false, &body.0)?;
    let mut done = false;
    let end = now() + 12_000;
    while !done && now() < end {
        context::wait(Some(1000), || {
            let all = &h.state().cx.indications;
            all.iter().any(|(k, _)| matches!(*k, SCAN_DONE | NETWORKS))
        });
        for (kind, message) in take(h, &[SCAN_DONE, NETWORKS]) {
            if kind == SCAN_DONE {
                done = true;
            } else {
                collect(h, id, &message);
            }
        }
    }
    if h.state().cx.wdi.heard.is_empty() && cx::command(h, LIST, false, &[]).is_ok() {
        // MediaTek's drivers keep what they hear until somebody asks for it.
        context::wait(Some(500), || h.state().cx.indications.iter().any(|(k, _)| *k == NETWORKS));
        for (_, message) in take(h, &[NETWORKS]) {
            collect(h, id, &message);
        }
    }
    let known = h.state().cx.wdi.heard.len();
    crate::serial_println!("NT driver: Wi-Fi scan found {} access points", known);
    if done { Ok(()) } else { Err(0x102) }
}
fn collect(h: &Host, id: u64, message: &[u8]) {
    for (_, entry) in Fields(message.get(16..).unwrap_or(&[])).filter(|(k, _)| *k == NETWORK) {
        let (Some(bssid), Some(signal), Some(channel)) =
            (find(entry, BSSID), find(entry, SIGNAL), find(entry, CHANNEL))
        else {
            continue;
        };
        let probed = find(entry, PROBE_RESPONSE);
        let Some(body) = probed.or(find(entry, BEACON)) else { continue };
        let (Ok(bssid), Ok(signal), Ok(channel)) = (
            <[u8; 6]>::try_from(bssid),
            <[u8; 8]>::try_from(signal),
            <[u8; 8]>::try_from(channel),
        ) else {
            continue;
        };
        // 2.4 and 5 GHz. Channel numbers of 6 GHz would be ambiguous.
        if !matches!(word(&channel, 4), 1 | 2) || body.len() < 12 {
            continue;
        }
        let mut frame = alloc::vec![if probed.is_some() { 0x50 } else { 0x80 }, 0, 0, 0];
        frame.extend_from_slice(&[255; 6]);
        frame.extend_from_slice(&bssid);
        frame.extend_from_slice(&bssid);
        frame.extend_from_slice(&[0; 2]);
        frame.extend_from_slice(body);
        let rssi = (word(&signal, 0) as i32).clamp(-127, 0) as i8;
        wifi::report_bss(id, &frame, rssi, word(&channel, 0) as u8);
        let new = Heard {
            bssid,
            channel,
            signal,
            body: body.to_vec(),
            probed: probed.is_some(),
            context: find(entry, CONTEXT).map(<[u8]>::to_vec),
        };
        let heard = &mut h.state().cx.wdi.heard;
        match heard.iter().position(|o| o.bssid == bssid) {
            Some(i) => heard[i] = new,
            None if heard.len() < SCAN_LIMIT => heard.push(new),
            None => {}
        }
    }
}

/// Settings of a connection. Newer message versions append switches.
fn settings(version: u32) -> Vec<u8> {
    let mut s = alloc::vec![0; 13];
    let extra = match version {
        0..=0x1_0000 => 0,
        0x1_010d..=0x1_ffff => 2,
        0..=0x2_0006 => 1,
        0x2_0007 => 2,
        0x2_0008..=0x2_0009 => 3,
        0x2_000a..=0x2_000d => 5,
        _ => 6,
    };
    s.resize(13 + extra, 0);
    s
}
unsafe fn connect(h: &'static Host, join: Join) -> Result<(), &'static str> {
    let Join { id, bss, credential } = join;
    let version = cx::version(h);
    let mac = cx::mac(h);
    let name = &bss.ssid[..bss.ssid_len];
    let heard = &h.state().cx.wdi.heard;
    let Some(entry) = heard.iter().find(|n| n.bssid == bss.bssid) else {
        return Err("network is no longer known");
    };
    let capabilities = u16::from_le_bytes([entry.body[10], entry.body[11]]);
    let advert = Beacon::parse(capabilities, &entry.body[12..]).ok_or("network is damaged")?;
    let (protects, _) = h.radio.0.lock().abilities;
    let target = Target {
        station: mac,
        peer: bss.bssid,
        ssid: name,
        beacon: &advert,
        radio: Capabilities { ccmp: true, group_tkip: true, pmf: protects, ..Default::default() },
    };
    let mut way = Way::find(id, &bss, target, &credential)?;
    drop(credential);
    let (login, cipher, group, protects) = way.profile();
    let mut settings = settings(version);
    settings[3] = protects.into();
    let parameters = Body::default()
        .add(0x3f, &settings)
        .add(0x3b, name)
        .add(0x3c, &words(&[login]))
        .add(0x3d, &words(&[cipher]))
        .add(0x3e, &words(&[group]));
    let target = Body::default()
        .add(BSSID, &bss.bssid)
        .add(if entry.probed { PROBE_RESPONSE } else { BEACON }, &entry.body)
        .add(SIGNAL, &entry.signal)
        .add(CHANNEL, &entry.channel)
        .some(CONTEXT, entry.context.as_deref());
    let body = Body::default().nest(0x33, parameters).nest(0x34, target);

    if !network::try_register_wifi(Box::new(Card(h, mac))) {
        return Err("data slot is occupied");
    }
    take(h, &[ASSOCIATED, CONNECT_DONE, DISASSOCIATED, wdisae::NEEDED]);
    {
        let mut q = h.radio.0.lock();
        q.keys_in.clear();
        q.keys_out.clear();
        q.peer = bss.bssid;
    }
    // Without a filter the driver keeps every packet to itself, the handshake
    // included: packets for this station, for groups and for everyone.
    if h.state().wdi.present() {
        let filter = Body::default().add(0x47, &words(&[0x0d]));
        if let Err(code) = cx::command(h, FILTER, false, &filter.0) {
            crate::serial_println!("NT driver: Wi-Fi receive filter refused ({:#x})", code);
        }
    }
    cx::command(h, CONNECT, false, &body.0).map_err(|_| "driver refused the connection")?;
    let mut associated = None;
    let end = now() + 15_000;
    loop {
        context::wait(Some(200), || {
            let all = &h.state().cx.indications;
            all.iter().any(|(k, _)| matches!(*k, ASSOCIATED | CONNECT_DONE | wdisae::NEEDED))
        });
        let mut done = false;
        for (kind, message) in take(h, &[ASSOCIATED, CONNECT_DONE, wdisae::NEEDED]) {
            if kind == CONNECT_DONE {
                done = true;
            } else if kind == wdisae::NEEDED {
                way.serve(h, id, &bss.bssid, &message)?;
            } else {
                associated = result(&message).or(associated);
            }
        }
        // The access point starts the handshake right after the association,
        // sometimes before the driver reports the end of its task.
        if associated.is_some() || done {
            break;
        }
        if now() > end || !h.radio.wanted(id) {
            return Err("connection timed out");
        }
    }
    let Some(request) = associated else { return Err("access point refused the association") };
    let mut link = Link { id, bss, mac, keys: None, online: false, since: now(), steps: (0, 0) };
    wifi::associated(id, link.bss.bssid);
    let prepared = way.finish().map_err(|_| "association without the WPA3 exchange")?;
    if let Some(prepared) = prepared {
        link.keys = Some(start(prepared, &request, link.bss.bssid).map_err(|_| {
            "association does not match the network profile"
        })?);
    }
    h.state().cx.wdi.link = Some(link);
    Ok(())
}
/// The security element of an association request. The frame body starts with
/// four bytes of fixed fields, a repeated association has six more.
fn security_element(request: &[u8]) -> Option<&[u8]> {
    [4, 10].into_iter().find_map(|fixed| {
        let mut rest = request.get(fixed..)?;
        let mut found = None;
        while let [id, n, ..] = *rest {
            let element = rest.get(..2 + usize::from(n))?;
            if id == 0x30 {
                found = Some(element);
            }
            rest = &rest[element.len()..];
        }
        found.filter(|_| rest.is_empty())
    })
}
fn start(mut p: Prepared, request: &[u8], peer: [u8; 6]) -> Result<(Station<Source>, AssociationId), Error> {
    // The handshake repeats the security element of the association request.
    // The driver builds it, so take it from there.
    match security_element(request) {
        Some(element) if element != p.ies() => {
            crate::serial_println!("NT driver: security element of the driver: {:02x?}", element);
            p.adopt(element)?;
        }
        Some(_) => {}
        None => crate::serial_println!("NT driver: association request without a security element"),
    }
    let mut station = Station::new(nonce as Source)?;
    let id = station.associated(peer, p, now())?;
    Ok((station, id))
}
/// The association request after a success
fn result(message: &[u8]) -> Option<Vec<u8>> {
    let body = message.get(16..)?;
    let entry = find(body, 0x35)?;
    let status = find(entry, 0x2d)?;
    if word(status, 0) != 0 {
        crate::serial_println!(
            "NT driver: Wi-Fi association failed with {} and code {}",
            word(status, 0),
            word(status, 4)
        );
        return None;
    }
    Some(find(entry, 0x2e).unwrap_or(&[]).to_vec())
}

/// Install one key of the handshake.
unsafe fn install(h: &'static Host, key: &InstallKey, peer: [u8; 6]) -> bool {
    let pairwise = matches!(key.kind, KeyType::Pairwise);
    let tkip = key.cipher == Cipher::Tkip;
    let mut kind = words(&[if tkip { 2 } else { 4 }, if pairwise { 3 } else { 1 }]);
    kind.push(0);
    kind.extend(words(&[if pairwise { 1 } else { 2 }]));
    let entry = Body::default()
        .some(0x4c, pairwise.then_some(&peer[..]))
        .add(0x4d, &words(&[key.index.into()]))
        .add(0x4e, &kind)
        .add(0x4f, &key.rsc[..6]);
    let entry = if tkip {
        // The key, then its codes for sending and for receiving
        let (key, codes) = key.bytes().split_at(16);
        entry.nest(0x4b, Body::default().add(0x49, key).add(0x4a, codes))
    } else {
        entry.add(0x50, key.bytes())
    };
    add_key(h, entry)
}
unsafe fn add_key(h: &'static Host, entry: Body) -> bool {
    let body = Zeroizing::new(Body::default().nest(0x52, entry).0);
    cx::command(h, ADD_KEYS, false, &body).is_ok()
}
/// Keep a connection alive. Errors end it.
unsafe fn keep(h: &'static Host) -> Result<(), &'static str> {
    let id = h.state().cx.wdi.link.as_ref().map_or(0, |l| l.id);
    if !h.radio.wanted(id) {
        return Err("disconnected");
    }
    let events = take(h, &[DISASSOCIATED, CONNECT_DONE]);
    if let Some((_, message)) = events.iter().find(|(k, _)| *k == DISASSOCIATED) {
        // Address of the peer, then the reason
        let reason = Fields(message.get(16..).unwrap_or(&[]))
            .find(|(_, v)| v.len() >= 10)
            .map_or(0, |(_, v)| word(v, 6));
        let link = h.state().cx.wdi.link.as_ref();
        let (heard, said) = link.map_or((0, 0), |l| l.steps);
        crate::serial_println!(
            "NT driver: Wi-Fi link lost with reason {:#x}, handshake frames {} in, {} out",
            reason, heard, said
        );
        return Err("access point ended the connection");
    }
    h.state().cx.indications.clear();
    loop {
        let Some(link) = &mut h.state().cx.wdi.link else { return Ok(()) };
        let (peer, mac) = (link.bss.bssid, link.mac);
        let Some((station, keys)) = &mut link.keys else { break };
        while let Some(frame) = { h.radio.0.lock().keys_in.pop_front() } {
            link.steps.0 += 1;
            let source = <[u8; 6]>::try_from(&frame[6..12]).unwrap_or(peer);
            station.receive(*keys, source, &frame[14..], now()).map_err(|_| "handshake failed")?;
        }
        station.tick(now()).map_err(|_| "handshake timed out")?;
        let Some((action, work)) = station.pending() else { break };
        let good = match work {
            Action::Transmit(message) => {
                link.steps.1 += 1;
                let mut frame = peer.to_vec();
                frame.extend_from_slice(&mac);
                frame.extend_from_slice(&EAPOL);
                frame.extend_from_slice(message);
                h.radio.0.lock().keys_out.push_back(frame);
                h.domain.line.wake();
                // A key must not take effect before this frame is out.
                context::wait(Some(500), || cx::sent(h) && h.radio.0.lock().keys_out.is_empty())
            }
            Action::Install(key) => install(h, key, peer),
            Action::InstallIgtk(key) => add_key(h, wdisae::management_key(key)),
            _ => false,
        };
        let outcome = if good { Submission::Submitted } else { Submission::Failed };
        station.confirm(action, outcome, now()).map_err(|_| "handshake step failed")?;
    }
    let Some(link) = &mut h.state().cx.wdi.link else { return Ok(()) };
    let ready = link.keys.as_ref().is_none_or(|(s, _)| s.ready());
    if link.online {
        return Ok(());
    }
    if !ready {
        return if now() - link.since > 10_000 { Err("handshake timed out") } else { Ok(()) };
    }
    let (peer, security) = (link.bss.bssid, link.bss.security);
    h.radio.0.lock().online = true;
    // Not while another adapter hands over its frames. The next round tries
    // again; without the switch there would be a connection without a network.
    if !network::select_wifi_primary(true) {
        // Asking ends the attempt when its time is over, also if nobody looks.
        let _ = wifi::get_state();
        return Ok(());
    }
    link.online = true;
    wifi::port_authorized(id, peer, security);
    if !wifi::is_connected() {
        return Err("connection was superseded");
    }
    crate::serial_println!("NT driver: Wi-Fi connected");
    Ok(())
}
unsafe fn leave(h: &'static Host) {
    let Some(link) = h.state().cx.wdi.link.take() else { return };
    h.radio.0.lock().online = false;
    // Three: the station leaves the network.
    let mut target = link.bss.bssid.to_vec();
    target.extend_from_slice(&3u16.to_le_bytes());
    let _ = cx::command(h, DISCONNECT, false, &Body::default().add(0x36, &target).0);
    if link.keys.is_some() {
        let mut kind = words(&[4, 3]);
        kind.push(0);
        kind.extend(words(&[1]));
        let entry = Body::default()
            .add(0x4c, &link.bss.bssid)
            .add(0x4d, &words(&[0]))
            .add(0x4e, &kind);
        let _ = cx::command(h, DELETE_KEYS, false, &Body::default().nest(0x53, entry).0);
    }
    finish(h, link.id);
}
/// Return the interface to the system after any end of a connection.
fn finish(h: &'static Host, id: u64) {
    {
        let mut q = h.radio.0.lock();
        q.online = false;
        if q.active == Some(id) {
            q.active = None;
        }
    }
    wifi::link_down(id);
    let end = now() + 500;
    while crate::net::physical_wifi() && !network::select_wifi_primary(false) && now() < end {
        if h.domain.dead() {
            context::pause(1);
        } else {
            context::outside(|| context::pause(1));
        }
    }
    network::unregister_wifi(&h.name);
    let mut q = h.radio.0.lock();
    q.rx.clear();
    q.tx.clear();
    q.keys_in.clear();
    q.keys_out.clear();
}
pub(super) fn register_wired(h: &'static Host, mac: [u8; 6]) {
    network::register(Box::new(Card(h, mac)));
}
/// The driver is gone: take the adapter away from the system.
pub(super) fn detach(h: &'static Host) {
    let active = {
        let mut q = h.radio.0.lock();
        q.scan = None;
        q.active
    };
    finish(h, active.unwrap_or(0));
    wifi::detach(&h.radio);
}
