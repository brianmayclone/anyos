// SPDX-License-Identifier: MIT
//! Wi-Fi miniports from the time before WDI ("native 802.11"). Like WDI
//! drivers they scan, associate and encrypt, and leave the key handshake to
//! the system. They know other requests and reports, though, and packets
//! travel as with Ethernet drivers, with an 802.11 header. This file
//! translates the messages of `wdi.rs`, which runs the station on top.
use super::{
    context, cx,
    memory::{self, Run},
    ndis,
    storport::{field, set},
    wdf::{self, Host, NO_MEMORY},
    wdi::{find, word, words, Body},
};
use alloc::{string::String, vec::Vec};

// Kinds of requests
const SET: u32 = 1;
const METHOD: u32 = 12;
const INVALID: u32 = 0xc000_000d;
/// The answer did not fit, its beginning is there.
const CUT: u32 = 0x8000_0005;

// Requests
const OPERATION_MODE: u32 = 0x0d01_0308;
const SCAN: u32 = 0x0d01_030b;
const RESET: u32 = 0x0d01_0310;
const POWER: u32 = 0x0d01_0311;
const PACKET_FILTER: u32 = 0x0001_010e;
const fn station(n: u32) -> u32 {
    0x0e01_0100 | n
}
const AUTOMATIC: u32 = station(120);
const NETWORKS: u32 = station(121);
const NAMES: u32 = station(124);
const ACCESS_POINTS: u32 = station(126);
const KIND: u32 = station(127);
const CONNECT: u32 = station(129);
const ONLY_ENCRYPTED: u32 = station(130);
const EXEMPTIONS: u32 = station(132);
const LOGIN: u32 = station(133);
const CIPHER: u32 = station(135);
const GROUP_CIPHER: u32 = station(137);
const GROUP_KEY: u32 = station(139);
const PAIR_KEY: u32 = station(140);
const DISCONNECT: u32 = station(142);
const RADIOS: u32 = station(145);
const RADIO: u32 = station(146);

const INFRASTRUCTURE: u32 = 1;
const ANY_RADIO: u32 = u32::MAX;
const EAPOL: [u8; 2] = [0x88, 0x8e];

#[derive(Default)]
pub(super) struct State {
    on: bool,
    pub(super) mac: [u8; 6],
    radios: u32,
    scanned: bool,
    peer: [u8; 6],
    /// Packets that the driver has not given back
    pub(super) sent: u32,
}
impl State {
    pub(super) fn present(&self) -> bool {
        self.on
    }
}
fn own() -> &'static mut State {
    &mut wdf::host().state().native
}
/// The driver describes its adapter as one for Wi-Fi.
pub(super) fn found(mac: [u8; 6]) {
    let s = own();
    (s.on, s.mac) = (true, mac);
}
/// Number of radios from the attributes of the adapter
pub(super) unsafe fn describe(attributes: *const u8) {
    own().radios = field::<u32>(attributes, 20);
}

// ---- requests -------------------------------------------------------------------------
/// Returns the status and the buffer, which then holds the answer.
unsafe fn ask(kind: u32, id: u32, data: &[u8], room: usize) -> Result<(u32, Run), u32> {
    let buffer = Run::new(room.max(data.len()).max(64)).ok_or(NO_MEMORY)?;
    buffer.ptr.write_bytes(0, buffer.bytes);
    buffer.ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
    let p = memory::allocate(0x100);
    if p.is_null() {
        return Err(NO_MEMORY);
    }
    set(p, 0x00, 0x00f0_0196u32);
    set(p, 0x04, kind);
    set(p, 0x20, id);
    set(p, 0x28, buffer.ptr as u64);
    set(p, 0x30, data.len() as u32);
    if kind == METHOD {
        set(p, 0x34, buffer.bytes as u32);
    }
    let status = ndis::submit(p);
    crate::serial_verbose_println!("NT driver: Wi-Fi request {:#x} answered with {:#x}", id, status);
    if status == 0x103 {
        // The driver may still use both.
        core::mem::forget(buffer);
        return Err(status);
    }
    memory::free(p);
    Ok((status, buffer))
}
unsafe fn tell(id: u32, data: &[u8]) -> Result<(), u32> {
    match ask(SET, id, data, 0)? {
        (0, _) => Ok(()),
        (status, _) => Err(status),
    }
}
/// A list in the form of all lists: header, entries, room for entries
fn list(count: u32, entries: &[u8]) -> Vec<u8> {
    // Object of the default type, revision 1, size of the structure with one entry
    let size = (12 + entries.len() / count.max(1) as usize).next_multiple_of(4) as u16;
    let mut out = alloc::vec![0x80, 1];
    out.extend_from_slice(&size.to_le_bytes());
    out.extend(words(&[count, count]));
    out.extend_from_slice(entries);
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

// ---- start ------------------------------------------------------------------------------
pub(super) unsafe fn start(h: &'static Host) -> Result<(), String> {
    let fail = |what: &str, code: u32| alloc::format!("Wi-Fi driver refused {} ({:#x})", what, code);
    // An extensible station: the system runs the handshake.
    tell(OPERATION_MODE, &words(&[0, 4])).map_err(|e| fail("the station mode", e))?;
    let s = own();
    let mut reset = words(&[3]);
    reset.extend_from_slice(&s.mac);
    reset.extend_from_slice(&[1, 0]);
    match ask(METHOD, RESET, &reset, 64) {
        Ok((0, _)) => {}
        Ok((code, _)) | Err(code) => {
            crate::serial_println!("NT driver: Wi-Fi reset answered with {:#x}", code);
        }
    }
    power()?;
    h.radio.describe((false, false));
    crate::serial_println!("NT driver: Wi-Fi adapter ready, native 802.11");
    super::running();
    Ok(())
}
/// Switch on each radio. One is enough.
unsafe fn power() -> Result<(), String> {
    let mut last = 0;
    let mut some = false;
    for radio in 0..own().radios.clamp(1, 8) {
        let done = tell(RADIO, &words(&[radio])).and_then(|()| tell(POWER, &[1]));
        match done {
            Ok(()) => some = true,
            Err(code) => last = code,
        }
    }
    if some { Ok(()) } else { Err(alloc::format!("radio stays off ({:#x})", last)) }
}

// ---- messages of the station ----------------------------------------------------------------
pub(super) unsafe fn command(h: &'static Host, id: u16, body: &[u8]) -> Result<Vec<u8>, u32> {
    match id {
        4 => scan(h)?,
        6 => connect(body)?,
        8 => tell(DISCONNECT, &[])?,
        29 => add_key(body)?,
        30 => remove_key(body)?,
        // Radio, exemptions and filter are set with the adapter and the connection.
        _ => {}
    }
    Ok(Vec::new())
}
/// A report of its own for the station, in the form of a WDI message
fn report(h: &Host, id: u16, body: Body) {
    let mut message = alloc::vec![0; 16];
    message.extend(body.0);
    h.state().cx.indications.push((id, message));
}
unsafe fn scan(h: &'static Host) -> Result<(), u32> {
    own().scanned = false;
    // Every network, active where permitted
    let mut wanted = words(&[3]);
    wanted.extend_from_slice(&[255; 6]);
    wanted.extend_from_slice(&[0; 2]);
    wanted.extend(words(&[3]));
    wanted.resize(0x3c, 0);
    // One empty name, for a question to everybody. Offsets count from the buffer.
    set(wanted.as_mut_ptr(), 0x18, 1u32);
    wanted.resize(0x38 + 36, 0);
    tell(SCAN, &wanted)?;
    if !context::wait(Some(10_000), || own().scanned) {
        return Err(0x102);
    }
    let (status, buffer) = ask(METHOD, NETWORKS, &[0; 3], 256 * 1024)?;
    if !matches!(status, 0 | CUT) {
        return Err(status);
    }
    let all = core::slice::from_raw_parts(buffer.ptr, buffer.bytes);
    let n = (word(all, 4) as usize).min(all.len() - 12);
    for network in networks(&all[12..12 + n]) {
        report(h, 62, network);
    }
    report(h, 60, Body::default());
    Ok(())
}
/// Fixed part of a network, in front of its elements
const ENTRY: usize = 0x40;
fn networks(mut all: &[u8]) -> Vec<Body> {
    let fits = |b: &[u8]| {
        b.len() >= ENTRY && matches!(word(b, 0x18), 1..=3) && word(b, 0x3c) as usize <= b.len() - ENTRY
    };
    let mut out = Vec::new();
    while fits(all) {
        let end = ENTRY + word(all, 0x3c) as usize;
        let elements = &all[ENTRY..end];
        let mut frame = all[0x28..0x30].to_vec();
        frame.extend_from_slice(&all[0x26..0x28]);
        frame.extend_from_slice(&all[0x38..0x3a]);
        frame.extend_from_slice(elements);
        if let (INFRASTRUCTURE, Some(channel)) = (word(all, 0x18), channel(word(all, 4), elements)) {
            let signal = words(&[word(all, 0x1c), word(all, 0x20)]);
            let entry = Body::default()
                .add(0x02, &all[0x10..0x16])
                .add(0x0a, &frame)
                .add(0x0b, &signal)
                .add(0x3a, &words(&channel));
            out.push(Body::default().nest(0x08, entry));
        }
        // Some drivers align the next one.
        let next = [end, end.next_multiple_of(4), end.next_multiple_of(8)];
        let Some(rest) = next.iter().filter_map(|n| all.get(*n..)).find(|b| fits(b)) else { break };
        all = rest;
    }
    out
}
/// Channel and band. The element of the access point counts more than the
/// frequency, whose unit differs between drivers.
fn channel(frequency: u32, mut elements: &[u8]) -> Option<[u32; 2]> {
    let mhz = match frequency {
        1_000_000.. => frequency / 1000,
        4_824..=4_968 | 10_000.. => frequency / 2,
        _ => frequency,
    };
    while let [id, n, rest @ ..] = elements {
        let value = rest.get(..usize::from(*n))?;
        if let (3, [number @ 1..=14]) = (*id, value) {
            return Some([(*number).into(), 1]);
        }
        elements = &rest[value.len()..];
    }
    match mhz {
        2484 => Some([14, 1]),
        2412..=2472 => Some([(mhz - 2407) / 5, 1]),
        5005..=5895 => Some([(mhz - 5000) / 5, 2]),
        _ => None,
    }
}
unsafe fn connect(body: &[u8]) -> Result<(), u32> {
    let (profile, target) = (find(body, 0x33).ok_or(INVALID)?, find(body, 0x34).ok_or(INVALID)?);
    let name = find(profile, 0x3b).filter(|n| n.len() <= 32).ok_or(INVALID)?;
    let value = |kind| find(profile, kind).map_or(0, |v| word(v, 0));
    let (login, cipher, group) = (value(0x3c), value(0x3d), value(0x3e));
    let peer: [u8; 6] = find(target, 2).and_then(|b| b.try_into().ok()).ok_or(INVALID)?;
    own().peer = peer;
    let mut ssid = words(&[name.len() as u32]);
    ssid.extend_from_slice(name);
    ssid.resize(36, 0);
    // Handshake frames travel in the clear until their peer has a key.
    let mut exemption = EAPOL.to_vec();
    exemption.extend_from_slice(&[2, 0, 1, 0]);
    let encrypted = cipher != 0;
    for (id, data, needed) in [
        (AUTOMATIC, words(&[3]), false),
        (RADIOS, list(1, &words(&[ANY_RADIO])), false),
        (KIND, words(&[INFRASTRUCTURE]), true),
        (NAMES, list(1, &ssid), true),
        (ACCESS_POINTS, list(1, &peer), true),
        (LOGIN, list(1, &words(&[login])), true),
        (CIPHER, list(1, &words(&[cipher])), true),
        (GROUP_CIPHER, list(1, &words(&[group])), true),
        (ONLY_ENCRYPTED, alloc::vec![encrypted.into()], true),
        (EXEMPTIONS, list(1, &exemption), encrypted),
        // For this station, for groups and for everyone
        (PACKET_FILTER, words(&[0x0d]), true),
        (CONNECT, Vec::new(), true),
    ] {
        if let Err(code) = tell(id, &data) {
            crate::serial_println!("NT driver: Wi-Fi setting {:#x} refused ({:#x})", id, code);
            if needed {
                return Err(code);
            }
        }
    }
    Ok(())
}

// ---- keys -----------------------------------------------------------------------------------
/// Packet number, lengths, key. With TKIP the codes follow, those of the
/// sender on the other side first, as in the handshake.
fn material(entry: &[u8]) -> Option<(u32, zeroize::Zeroizing<Vec<u8>>)> {
    let mut out = zeroize::Zeroizing::new(Vec::with_capacity(64));
    out.extend_from_slice(find(entry, 0x4f)?.get(..6)?);
    out.extend_from_slice(&[0; 2]);
    if let Some(key) = find(entry, 0x50) {
        out.extend(words(&[key.len() as u32]));
        out.extend_from_slice(key);
        return Some((4, out));
    }
    let tkip = find(entry, 0x4b)?;
    let (key, codes) = (find(tkip, 0x49)?, find(tkip, 0x4a)?);
    out.extend(words(&[key.len() as u32, codes.len() as u32]));
    out.extend_from_slice(key);
    out.extend_from_slice(codes);
    Some((2, out))
}
unsafe fn add_key(body: &[u8]) -> Result<(), u32> {
    let entry = find(body, 0x52).ok_or(INVALID)?;
    let (cipher, key) = material(entry).ok_or(INVALID)?;
    let index = find(entry, 0x4d).map_or(0, |v| word(v, 0));
    match find(entry, 0x4c) {
        Some(peer) => pair_key(peer, cipher, &key),
        None if index < 4 => {
            // Of the access point
            let mut out = zeroize::Zeroizing::new(alloc::vec![0x80, 1, 0x18, 0]);
            out.extend(words(&[index, cipher]));
            out.extend_from_slice(&own().peer);
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&(key.len() as u16).to_le_bytes());
            out.extend_from_slice(&key);
            tell(GROUP_KEY, &out)
        }
        None => Err(INVALID),
    }
}
/// An empty key removes the one in use.
unsafe fn pair_key(peer: &[u8], cipher: u32, key: &[u8]) -> Result<(), u32> {
    let mut entry = zeroize::Zeroizing::new(peer.get(..6).ok_or(INVALID)?.to_vec());
    entry.extend_from_slice(&[0; 2]);
    entry.extend(words(&[cipher, 3])); // both directions
    entry.extend_from_slice(&[key.is_empty().into(), 0]);
    entry.extend_from_slice(&(key.len() as u16).to_le_bytes());
    entry.extend_from_slice(key);
    let bytes = entry.len().max(0x18);
    entry.resize(bytes, 0);
    // Bytes are counted here, not entries.
    let mut out = zeroize::Zeroizing::new(alloc::vec![0x80, 1, 0x10, 0]);
    out.extend(words(&[entry.len() as u32; 2]));
    out.extend_from_slice(&entry);
    tell(PAIR_KEY, &out)
}
unsafe fn remove_key(body: &[u8]) -> Result<(), u32> {
    let entry = find(body, 0x53).ok_or(INVALID)?;
    pair_key(find(entry, 0x4c).ok_or(INVALID)?, 4, &[])
}

// ---- reports of the driver ------------------------------------------------------------------
pub(super) fn reported(code: u32, data: &[u8]) {
    let h = wdf::host();
    if !h.state().native.on {
        return;
    }
    match code & 0xffff {
        0 => h.state().native.scanned = true,
        3 => {
            let (Some(peer), status) = (data.get(4..10), word(data, 0x0c)) else { return };
            if data.len() < 0x1c {
                return;
            }
            let from = word(data, 0x14) as usize;
            let request = from.checked_add(word(data, 0x18) as usize).and_then(|to| data.get(from..to));
            let entry = Body::default()
                .add(0x02, peer)
                .add(0x2d, &words(&[status, 0]))
                .add(0x2e, request.unwrap_or(&[]));
            report(h, 76, Body::default().nest(0x35, entry));
        }
        5 => report(h, 64, Body::default()),
        8 if data.len() >= 0x10 => {
            let gone = [&data[4..10], &data[0x0c..0x10]].concat();
            report(h, 51, Body::default().add(0x31, &gone));
        }
        _ => {}
    }
}

// ---- packets ------------------------------------------------------------------------------------
pub(super) fn received(frame: &[u8]) {
    // A part of a packet is no packet.
    if frame.len() >= 24 && frame[1] & 4 == 0 && frame[22] & 15 == 0 {
        let h = wdf::host();
        cx::ethernet(frame, |packet| h.radio.received(packet));
    }
}
/// What goes along with each packet, and where its list points to it
const CONTEXT: usize = 0x3c0;
const MEDIA: usize = 0x90 + 6 * 8;
pub(super) unsafe fn attach(list: *mut u8, handshake: bool) {
    exempt(list, handshake);
    own().sent += 1;
}
pub(super) unsafe fn exempt(list: *mut u8, handshake: bool) {
    let c = list.add(CONTEXT);
    c.write_bytes(0, 0x20);
    set(c, 0, 0x0020_0180u32);
    // In the clear as long as there is no key for the peer
    set(c, 4, if handshake { 2u16 } else { 0 });
    set(c, 8, ANY_RADIO);
    set(list, MEDIA, c as u64);
}
pub(super) fn version() -> u32 {
    0x0001_0000
}
