// SPDX-License-Identifier: MIT
//! WDI miniports: NDIS drivers for Wi-Fi that leave the station to the
//! system. Messages travel as NDIS requests and status reports. Packets do
//! not: the driver asks for frames to send, and says when it has received
//! some. `wdi.rs` runs the station on top, as for WiFiCx drivers.
//!
//! The function tables between both sides are packed, so their pointers
//! start right behind the header of four bytes.
use super::{
    context::Context,
    cx,
    memory::{self, Run},
    native,
    ndis::{describe, gather, wire},
    storport::{field, set},
    wdf::{self, call, Host, DISPATCH, NO_MEMORY},
    wdi, wdisae,
};
use alloc::{collections::VecDeque, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

/// Message version of the Windows build that anyOS reports, 1.1.8
const VERSION: u32 = 0x0001_0108;
const GET_CAPABILITIES: u16 = 37;
const CONFIGURE: u16 = 85;
const CREATE_PORT: u16 = 12;
const PORT_CREATED: u16 = 68;
const OPENED: u16 = 95;
/// Frames without a class of service
const PLAIN: u8 = 16;

// Handlers of the driver for its packets
const DESCRIBE: usize = 1;
const UNDESCRIBE: usize = 2;
const SEND: usize = 3;
const SEND_BY_TARGET: usize = 4;
const GET_RECEIVED: usize = 11;
const RETURN: usize = 12;
const START: usize = 16;
const ADD_PORT: usize = 18;
const PEER: usize = 22;
const PEER_GONE: usize = 23;

/// A frame on its way: list and buffer, its data, and the data's descriptor
const DESCRIPTOR: usize = 0x500;
const DATA: usize = 0x600;
const METADATA: usize = 0x60;

#[derive(Default)]
pub(super) struct State {
    /// Version, then thirteen routines
    driver: [u64; 14],
    pub(super) adapter: u64,
    pub(super) mac: [u8; 6],
    /// Context and handlers for packets
    path: u64,
    handlers: [u64; 25],
    extra: usize,
    backfill: usize,
    by_target: bool,
    port: u16,
    peer: Option<u16>,
    paused: u32,
    /// Lists that the driver has not given back, by frame number
    sent: Vec<(u16, u64, bool)>,
    next: u16,
    free: VecDeque<Run>,
    opened: Option<u32>,
}
impl State {
    pub(super) fn present(&self) -> bool {
        self.driver[0] != 0
    }
    pub(super) fn version(&self) -> u32 {
        self.driver[0] as u32
    }
    pub(super) fn idle(&self) -> bool {
        self.sent.is_empty()
    }
}
fn own() -> &'static mut State {
    &mut wdf::host().state().wdi
}
pub(super) unsafe fn registered(characteristics: *const u8) {
    let s = own();
    s.driver[0] = field::<u32>(characteristics, 4).into();
    for i in 1..14 {
        s.driver[i] = field(characteristics, i * 8);
    }
    let v = s.version();
    crate::serial_println!("NT driver: WDI {}.{}.{}", v >> 16, v >> 8 & 255, v & 255);
}

// ---- start ----------------------------------------------------------------------------
unsafe extern "win64" fn opened(_: u64, status: u32) {
    own().opened = Some(status);
}
extern "win64" fn nothing() {}
fn step(what: &str, status: u32) -> Result<(), String> {
    match status {
        0 => Ok(()),
        status => Err(alloc::format!("{} failed with {:#x}", what, status)),
    }
}
/// The sequence of Windows: allocate, open, connect the packet path, ask for
/// capabilities, start the packet path, configure, start, create the port of
/// the station. Intel's drivers answer the question about capabilities from
/// data that connecting the packet path creates.
pub(super) unsafe fn start(
    h: &'static Host,
    handle: u64,
    context: u64,
    parameters: u64,
    attributes: impl Fn(*const u8),
) -> Result<(), String> {
    let page = Run::new(4096).ok_or("not enough memory")?;
    let (init, registration) = (page.ptr, page.ptr.add(0x100));
    set(init, 0, 0x0028_01c3u32);
    set(init, 4, VERSION);
    for (at, f) in [
        (0x08, opened as *const () as u64),
        (0x10, opened as *const () as u64),
        (0x18, nothing as *const () as u64),
        (0x20, nothing as *const () as u64),
    ] {
        set(init, at, f);
    }
    set(registration, 0, 0x0020_029eu32);
    let s = &mut h.state().wdi;
    let status = call!(s.driver[1], handle, context, parameters, init, registration) as u32;
    step("allocating the adapter", status)?;
    attributes(registration);
    let adapter = field::<u64>(registration, 8);
    core::mem::forget(page);
    let s = &mut h.state().wdi;
    s.adapter = adapter;
    s.opened = None;
    let status = call!(s.driver[3], adapter, parameters) as u32;
    if !matches!(status, 0 | 0x103) {
        step("opening the adapter", status)?;
    }
    // The end comes through the routine above or as a report.
    let done = super::context::wait(Some(10_000), || {
        let reported = h.state().cx.indications.iter().any(|(id, _)| *id == OPENED);
        reported || h.state().wdi.opened.is_some()
    });
    if !done {
        return Err("adapter did not open".into());
    }
    step("opening the adapter", h.state().wdi.opened.unwrap_or(0))?;

    let page = connect_path(h)?;
    let answer = cx::command(h, GET_CAPABILITIES, true, &[])
        .map_err(|e| alloc::format!("driver names no capabilities ({:#x})", e))?;
    let fields = answer.get(16..).unwrap_or(&[]);
    let config = capabilities(h, fields)?;
    let (protects, wpa3) = wdisae::abilities(fields);
    crate::serial_println!("NT driver: Wi-Fi protects management: {}, WPA3: {}", protects, wpa3);
    h.radio.describe((protects, wpa3));
    start_path(h, page, &config)?;

    // Three ranges of signal quality for the display, no recovery by reset
    let bars = [0, 33, 1, 34, 66, 2, 67, 100, 3];
    let body = wdi::Body::default().add(0xd8, &bars).add(0x11a, &[0]);
    cx::command(h, CONFIGURE, true, &body.0)
        .map_err(|e| alloc::format!("driver refused its configuration ({:#x})", e))?;
    let s = &mut h.state().wdi;
    step("starting the adapter", call!(s.driver[5], adapter) as u32)?;

    let mut port = 1u16.to_le_bytes().to_vec();
    port.extend_from_slice(&0u32.to_le_bytes());
    cx::command(h, CREATE_PORT, true, &wdi::Body::default().add(0x28, &port).0)
        .map_err(|e| alloc::format!("driver refused the station port ({:#x})", e))?;
    super::context::wait(Some(5000), || {
        h.state().cx.indications.iter().any(|(id, _)| *id == PORT_CREATED)
    });
    let report = h.state().cx.indications.iter().rfind(|(id, _)| *id == PORT_CREATED);
    let port = report.and_then(|(_, m)| wdi::find(m.get(16..)?, 0x29)?.get(..8));
    let Some(port) = port else { return Err("driver created no station port".into()) };
    let s = &mut h.state().wdi;
    s.mac = port[..6].try_into().unwrap_or([0; 6]);
    s.port = u16::from_le_bytes([port[6], port[7]]);
    h.state().cx.set_port(s.port);
    call!(s.handlers[ADD_PORT], s.path, s.port, 1);
    crate::serial_println!("NT driver: Wi-Fi adapter ready");
    super::running();
    Ok(())
}
/// WDI_TXRX_TARGET_CONFIGURATION from the answer of the driver
fn capabilities(h: &Host, fields: &[u8]) -> Result<[u8; 0x1c], String> {
    let s = &mut h.state().wdi;
    let interface = wdi::find(fields, 0x21).and_then(|f| wdi::find(f, 0x0f));
    let Some(interface) = interface.filter(|f| f.len() >= 16) else {
        return Err("driver describes no interface".into());
    };
    s.backfill = usize::from(u16::from_le_bytes([interface[8], interface[9]])).min(0x200);
    s.mac = interface[10..16].try_into().unwrap_or([0; 6]);
    let mut out = [0u8; 0x1c];
    out[0x18] = 1; // one port
    out[0x19] = 32;
    let path = wdi::find(fields, 0xb8).and_then(|f| wdi::find(f, 0xb9));
    if let Some(p) = path.filter(|p| p.len() >= 18) {
        out[..4].copy_from_slice(&p[..4]);
        if p[4] != 0 {
            out[0x19] = p[4];
        }
        s.by_target = p[5] != 0;
        out[4] = p[5];
        out[6..8].copy_from_slice(&p[6..8]);
        out[8] = p[8];
        out[0x0a..0x0e].copy_from_slice(&p[9..13]);
        out[0x10] = p[13];
        out[0x14..0x18].copy_from_slice(&p[14..18]);
    }
    Ok(out)
}
/// The driver may keep the tables in the page.
unsafe fn connect_path(h: &'static Host) -> Result<*mut u8, String> {
    let run = Run::new(4096).ok_or("not enough memory")?;
    let page = run.ptr;
    core::mem::forget(run);
    let (api, handlers, more) = (page, page.add(0x200), page.add(0x400));
    set(api, 0, 0x008c_02c2u32);
    for (i, f) in [
        dequeue as *const () as u64,
        transferred as *const () as u64,
        completed as *const () as u64,
        queue_state as *const () as u64,
        pause as *const () as u64,
        restart as *const () as u64,
        release as *const () as u64,
        inject as *const () as u64,
        nothing as *const () as u64, // end of an abort
        received as *const () as u64,
        nothing as *const () as u64, // end of a stop
        nothing as *const () as u64, // end of a flush
        peer_created as *const () as u64,
        peer_deleted as *const () as u64,
        metadata as *const () as u64,
        metadata_free as *const () as u64,
        suspect as *const () as u64,
    ]
    .into_iter()
    .enumerate()
    {
        set(api, 4 + i * 8, f);
    }
    set(handlers, 0, 0x00cc_02c1u32);
    let s = &mut h.state().wdi;
    let status = call!(
        s.driver[10], s.adapter, h as *const Host as u64, api, more, handlers, more.add(16)
    );
    step("connecting the packet path", status as u32)?;
    let s = &mut h.state().wdi;
    s.path = field(more, 0);
    s.extra = field::<u32>(more, 16) as usize;
    let bytes = usize::from(field::<u16>(handlers, 2));
    for i in 0..s.handlers.len() {
        if 12 + i * 8 <= bytes {
            s.handlers[i] = field(handlers, 4 + i * 8);
        }
    }
    Ok(page)
}
unsafe fn start_path(h: &'static Host, page: *mut u8, config: &[u8; 0x1c]) -> Result<(), String> {
    let s = &mut h.state().wdi;
    let more = page.add(0x400);
    let settings = more.add(0x40);
    settings.copy_from_nonoverlapping(config.as_ptr(), config.len());
    let status = call!(s.handlers[START], s.path, settings, more.add(0x80)) as u32;
    step("starting the packet path", status)
}

// ---- frames to send ----------------------------------------------------------------------
unsafe extern "win64" fn metadata(_: u64) -> *mut u8 {
    memory::allocate(METADATA + own().extra)
}
unsafe extern "win64" fn metadata_free(_: u64, p: *mut u8) {
    memory::free(p);
}
unsafe fn build(s: &mut State, frame: &[u8], handshake: bool) -> Option<u64> {
    if DATA + s.backfill + frame.len() > 4096 {
        return None;
    }
    let run = s.free.pop_front().or_else(|| Run::new(4096))?;
    let p = run.ptr;
    p.write_bytes(0, DATA);
    let room = p.add(DATA);
    room.add(s.backfill).copy_from_nonoverlapping(frame.as_ptr(), frame.len());
    describe(p.add(DESCRIPTOR), room as u64, (s.backfill + frame.len()) as u32);
    wire(p, 0, p.add(DESCRIPTOR), s.backfill as u32, frame.len() as u64);
    let m = memory::allocate(METADATA + s.extra);
    if m.is_null() {
        s.free.push_back(run);
        return None;
    }
    s.next = s.next.wrapping_add(1).max(1);
    set(m, 0x10, p as u64);
    set(m, 0x18, s.next);
    set(m, 0x20, s.port);
    set(m, 0x22, s.peer.unwrap_or(u16::MAX));
    set(m, 0x24, PLAIN);
    set(m, 0x25, 1u8); // to the access point
    set(m, 0x26, u8::from(handshake));
    // As it stands in the frame, behind the header and its extension
    set(m, 0x28, u16::from_be_bytes([frame[30], frame[31]]));
    set(m, 0x2c, frame.len() as u16);
    set(m, 0x30, if handshake { 2u32 } else { 0 });
    set(p, 0x60, m as u64);
    // Windows keeps marks of its own here. MediaTek's driver takes a list
    // without any for one that is gone, and neither sends nor returns it.
    set(p, 0x88, 1u32);
    // It learns only here, as drivers from before WDI, that a frame of the
    // login goes out before there is a key.
    native::exempt(p, handshake);
    s.sent.push((s.next, p as u64, handshake));
    core::mem::forget(run);
    Some(p as u64)
}
/// The driver takes up to `count` frames as a linked list.
unsafe fn take(count: usize) -> u64 {
    let h = wdf::host();
    let mut first = 0u64;
    let mut last = 0u64;
    for _ in 0..count.min(64) {
        let s = &mut h.state().wdi;
        if s.peer.is_none() || s.sent.len() >= 256 {
            break;
        }
        let Some((frame, handshake)) = h.radio.next(true) else { break };
        let Some(list) = build(s, &frame, handshake) else { continue };
        let mut status = 0u32;
        call!(s.handlers[DESCRIBE], s.path, list, &mut status as *mut u32);
        if status != 0 {
            finish(list, false);
            continue;
        }
        if first == 0 {
            first = list;
        } else {
            set(last as *mut u8, 0, list);
        }
        last = list;
    }
    first
}
unsafe extern "win64" fn dequeue(_: u64, _quantum: u32, count: u8, credit: u16, out: *mut u64) {
    // All bits set mean no limit.
    let limit = if credit == u16::MAX { usize::MAX } else { credit.into() };
    out.write(take(usize::from(count).min(limit)));
}
unsafe extern "win64" fn release(
    _: u64, _port: u16, _peer: u16, _classes: u32, count: u8, credit: u16, out: *mut u64,
) {
    dequeue(0, 0, count, credit, out);
}
unsafe fn finish(list: u64, described: bool) {
    let s = own();
    let Some(i) = s.sent.iter().position(|(_, l, _)| *l == list) else { return };
    s.sent.swap_remove(i);
    if described {
        call!(s.handlers[UNDESCRIBE], s.path, list);
    }
    let p = list as *mut u8;
    memory::free(field(p, 0x60));
    let run = Run { ptr: p, bytes: 4096 };
    let s = own();
    if s.free.len() < 64 {
        s.free.push_back(run);
    }
}
/// The device has read the frames. No frame asks for its acknowledgement.
unsafe extern "win64" fn transferred(_: u64, _status: u32, mut list: u64) {
    while list != 0 {
        let next = field::<u64>(list as *const u8, 0);
        finish(list, true);
        list = next;
    }
}
unsafe extern "win64" fn completed(_: u64, _status: u32, count: u16, ids: *const u16, _: u64) {
    for i in 0..usize::from(count) {
        let id = ids.add(i).read_unaligned();
        let list = own().sent.iter().find(|(n, _, _)| *n == id).map(|(_, l, _)| *l);
        if let Some(list) = list {
            finish(list, true);
        }
    }
}
unsafe extern "win64" fn queue_state(
    _: u64, _port: u16, _peer: u16, _class: u8, status: *mut u32, length: *mut u16,
) {
    status.write(0);
    length.write(wdf::host().radio.queued().min(u16::MAX.into()) as u16);
}
unsafe extern "win64" fn pause(_: u64, _port: u16, _peer: u16, _classes: u32, reason: u32) {
    own().paused |= reason;
}
unsafe extern "win64" fn restart(_: u64, _port: u16, _peer: u16, _classes: u32, reason: u32) {
    own().paused &= !reason;
    wdf::host().domain.line.wake();
}
/// Frames that the driver makes itself go straight back to it as finished.
unsafe extern "win64" fn inject(
    _: u64, _port: u16, _peer: u16, _class: u8, list: u64, _: u8, _: u8, _: u16, _: u32,
) {
    crate::serial_verbose_println!("NT driver: own frame of the driver dropped");
    let s = own();
    call!(s.handlers[5], s.path, list, 1);
}
unsafe extern "win64" fn suspect(
    _: u64, _context: u64, _list: u64, transfer: *mut u8, send: *mut u8, status: *mut u32,
) {
    transfer.write(0);
    send.write(0);
    status.write(0);
}

// ---- received frames and peers ----------------------------------------------------------------
unsafe extern "win64" fn received(
    _: u64, _level: u32, peer: u16, class: u8, _throttle: u64, status: *mut u32,
) {
    let h = wdf::host();
    let s = &h.state().wdi;
    let (path, get, back) = (s.path, s.handlers[GET_RECEIVED], s.handlers[RETURN]);
    let mut first = 0u64;
    call!(get, path, peer, class, &mut first as *mut u64);
    let mut list = first as *const u8;
    while !list.is_null() {
        let mut b = field::<*const u8>(list, 0x08);
        while !b.is_null() {
            let mut frame = alloc::vec![0u8; (field::<u64>(b, 0x18) as usize).min(16 * 1024)];
            let n = gather(b, 0, frame.as_mut_ptr(), frame.len());
            frame.truncate(n);
            if !cx::ethernet(&frame, |frame| h.radio.received(frame)) {
                unread(&frame);
            }
            b = field(b, 0);
        }
        list = field(list, 0);
    }
    if first != 0 {
        call!(back, path, first);
    }
    status.write(0);
}
/// Note the shape of the first frames nobody could read, without addresses.
fn unread(f: &[u8]) {
    static SEEN: AtomicU32 = AtomicU32::new(0);
    // Data frames without a body only save power.
    let empty = f.len() >= 2 && f[0] & 0x4c == 0x48;
    if !empty && SEEN.fetch_add(1, Ordering::Relaxed) < 6 {
        crate::serial_println!(
            "NT driver: Wi-Fi frame of {} bytes not understood, type {:02x?}, body {:02x?}",
            f.len(), f.get(..2).unwrap_or(&[]), f.get(24..28).unwrap_or(&[])
        );
    }
}
/// The address, behind a pointer, is that of the access point.
unsafe extern "win64" fn peer_created(_: u64, port: u16, peer: u16, _address: u64) {
    let s = own();
    s.peer = Some(peer);
    s.paused = 0;
    let config = [0u32; 2];
    call!(s.handlers[PEER], s.path, port, peer, config.as_ptr());
}
unsafe extern "win64" fn peer_deleted(_: u64, port: u16, peer: u16, status: *mut u32) {
    let s = own();
    if s.peer == Some(peer) {
        s.peer = None;
    }
    status.write(0);
    call!(s.handlers[PEER_GONE], s.path, port, peer);
}
/// Tell the driver about waiting frames, on the service thread.
pub(super) unsafe fn serve(h: &'static Host, context: &Context) -> bool {
    let s = &h.state().wdi;
    let waiting = h.radio.queued();
    let (Some(peer), true) = (s.peer, waiting > 0 && s.paused == 0 && s.sent.len() < 256) else {
        return false;
    };
    let index = if s.by_target || s.handlers[SEND_BY_TARGET] == 0 { SEND } else { SEND_BY_TARGET };
    let (path, port, active) = (s.path, s.port, s.sent.len() as u32);
    let count = waiting.min(u16::MAX.into()) as u16;
    context.at(DISPATCH, || {
        call!(h.state().wdi.handlers[index], path, port, peer, PLAIN, count, active, 0)
    });
    h.radio.queued() < waiting
}
/// Send a message as an NDIS request. The answer replaces the question.
pub(super) unsafe fn command(
    request: u64,
    adapter: u64,
    id: u16,
    buffer: *mut u8,
    input: u32,
    room: u32,
) -> Result<(*mut u8, u32), u32> {
    let p = memory::allocate(0x100);
    if p.is_null() {
        return Err(NO_MEMORY);
    }
    set(p, 0x00, 0x00f0_0196u32);
    set(p, 0x04, 12u32); // method
    set(p, 0x20, 0xe440_0000 | u32::from(id));
    set(p, 0x28, buffer as u64);
    set(p, 0x30, input);
    set(p, 0x34, room);
    Ok((p, call!(request, adapter, p) as u32))
}
