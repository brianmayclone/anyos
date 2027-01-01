// SPDX-License-Identifier: MIT
//! Class extensions of the driver framework: NetAdapterCx for network
//! adapters and WiFiCx for Wi-Fi devices on top of it. Nothing here depends
//! on a chip or vendor.
//!
//! Packets travel in rings that driver and system share. Each ring has
//! elements between `BEGIN` and `END` that belong to the driver. The driver
//! moves `BEGIN` when it is done with elements, the system moves `END` when
//! it hands over more.
use super::{
    context::Context,
    memory::Run,
    objects,
    storport::{field, set},
    wdi,
    wdf::{self, call, create, hand_out, host, object, Host, DISPATCH, INVALID, NOT_FOUND, NO_MEMORY, OK},
};
use alloc::{string::String, vec::Vec};

/// Elements per ring, a power of two
const RING: u32 = 256;
const FRAME: usize = 2048;
/// Header of a ring, see NET_RING
const STRIDE: usize = 0x02;
const COUNT: usize = 0x04;
const MASK: usize = 0x08;
const END: usize = 0x0c;
const BEGIN: usize = 0x30;
const ELEMENTS: usize = 0x40;
/// A packet element: NET_PACKET, then its extensions
const PACKET: usize = 0x40;
/// A fragment element: NET_FRAGMENT, then its extensions
const FRAGMENT: usize = 0x40;
const VIRTUAL: usize = 0x08;
const LOGICAL: usize = 0x10;
const RETURN: usize = 0x18;
/// Extension of a packet: whether it may leave without encryption
const EXEMPTION: usize = 0x20;

#[derive(Default)]
pub(super) struct State {
    /// WIFI_DEVICE_CONFIG: version, then the driver's three routines
    wifi: Option<[u64; 4]>,
    pub(super) adapter: u64,
    pub(super) queues: Vec<u64>,
    pub(super) indications: Vec<(u16, Vec<u8>)>,
    transaction: u32,
    /// Number of the station port in messages
    port: u16,
    /// A wired adapter that the network knows
    wired: bool,
    pub(super) wdi: wdi::State,
}
pub(super) enum Kind {
    AdapterInit { datapath: [u64; 2] },
    Adapter(Adapter),
    QueueInit { receive: bool },
    Queue(Queue),
    Configuration,
    Request(Request),
    Filter,
}
#[derive(Default)]
pub(super) struct Adapter {
    datapath: [u64; 2],
    pub(super) started: bool,
    pub(super) mac: [u8; 6],
    pub(super) link: bool,
    /// The driver brings its own receive buffers.
    own_buffers: bool,
    give_back: u64,
    frame: usize,
    /// Bytes the driver wants free in front of a packet
    backfill: usize,
    /// Routine that takes a new receive filter
    filter: u64,
}
pub(super) struct Queue {
    receive: bool,
    /// Start, stop, advance, notification, cancel
    run: [u64; 5],
    rings: Run,
    packets: Run,
    fragments: Run,
    /// First element the system has not looked at yet
    seen: [u32; 2],
    notified: bool,
    running: bool,
    /// The last round moved packets, so another one follows.
    active: bool,
    /// Memory for packets to send, one per element
    buffers: Vec<Run>,
}
pub(super) struct Request {
    id: u16,
    buffer: Run,
    input: u32,
    output: u32,
    done: Option<(u32, u32)>,
}

extern "win64" fn nothing() -> u64 {
    0
}
fn adapter(handle: u64) -> &'static mut Adapter {
    match &mut object(handle).kind {
        wdf::Kind::Cx(Kind::Adapter(a)) => a,
        _ => super::context::abandon("driver passed a wrong adapter handle"),
    }
}
fn queue(handle: u64) -> &'static mut Queue {
    match &mut object(handle).kind {
        wdf::Kind::Cx(Kind::Queue(q)) => q,
        _ => super::context::abandon("driver passed a wrong queue handle"),
    }
}
fn request(handle: u64) -> &'static mut Request {
    match &mut object(handle).kind {
        wdf::Kind::Cx(Kind::Request(r)) => r,
        _ => super::context::abandon("driver passed a wrong request handle"),
    }
}

// ---- adapters -------------------------------------------------------------------------
unsafe extern "win64" fn set_datapath(_: u64, init: u64, callbacks: *const u8) {
    if let wdf::Kind::Cx(Kind::AdapterInit { datapath }) = &mut object(init).kind {
        *datapath = [field(callbacks, 0x08), field(callbacks, 0x10)];
    }
}
unsafe extern "win64" fn adapter_create(
    _: u64,
    init: u64,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let wdf::Kind::Cx(Kind::AdapterInit { datapath }) = object(init).kind else { return INVALID };
    let s = host().state();
    let new = Adapter { datapath, frame: FRAME, ..Default::default() };
    let result = create(wdf::Kind::Cx(Kind::Adapter(new)), attributes, s.device);
    if let Ok(handle) = result {
        s.cx.adapter = handle;
    }
    hand_out(result, out)
}
unsafe extern "win64" fn adapter_start(_: u64, handle: u64) -> u32 {
    adapter(handle).started = true;
    crate::serial_println!("NT driver: network adapter started");
    super::running();
    OK
}
unsafe extern "win64" fn set_datapath_limits(_: u64, handle: u64, tx: *const u8, rx: *const u8) {
    let a = adapter(handle);
    a.own_buffers = field::<u32>(rx, 0x08) != 0;
    a.frame = field::<usize>(rx, 0x10);
    a.backfill = field::<usize>(tx, 0x08).min(FRAME / 4);
    a.give_back = if a.own_buffers || field::<u32>(rx, 0x04) != 0 { field(rx, 0x20) } else { 0 };
    crate::serial_verbose_println!(
        "NT driver: receive buffers of the {}, {} bytes",
        if a.own_buffers { "driver" } else { "system" },
        a.frame
    );
}
unsafe extern "win64" fn set_link(_: u64, handle: u64, state: *const u8) {
    let up = field::<u32>(state, 0x18) == 1;
    let a = adapter(handle);
    if core::mem::replace(&mut a.link, up) != up {
        crate::serial_println!("NT driver: link {}", if up { "up" } else { "down" });
    }
}
unsafe extern "win64" fn set_address(_: u64, handle: u64, address: *const u8) {
    if field::<u16>(address, 0) == 6 {
        adapter(handle).mac = field(address, 2);
    }
}
/// Drivers of wired adapters create their adapter themselves.
unsafe extern "win64" fn adapter_init(_: u64, _device: u64) -> u64 {
    let kind = Kind::AdapterInit { datapath: [0; 2] };
    create(wdf::Kind::Cx(kind), core::ptr::null(), 0).unwrap_or(0)
}
unsafe extern "win64" fn adapter_init_free(_: u64, init: u64) {
    wdf::delete(init);
}
unsafe extern "win64" fn adapter_stop(_: u64, handle: u64) {
    adapter(handle).started = false;
}
unsafe extern "win64" fn set_filter(_: u64, handle: u64, data: *const u8) {
    adapter(handle).filter = field(data, 0x10);
}
/// Own address, all multicast and broadcast. The list of groups is empty.
extern "win64" fn filter_flags() -> u32 {
    0x0d
}
extern "win64" fn not_found() -> u32 {
    NOT_FOUND
}
/// Lists of offloads and wake sources. None is ever configured.
unsafe extern "win64" fn empty_list(_: u64, _device: u64, _list: u64) {}

// ---- settings from the registry -------------------------------------------------------------
unsafe extern "win64" fn open_configuration(
    _: u64,
    device: u64,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    hand_out(create(wdf::Kind::Cx(Kind::Configuration), attributes, device), out)
}
unsafe extern "win64" fn close_configuration(_: u64, handle: u64) {
    wdf::delete(handle);
}
unsafe fn value(name: *const u8) -> Option<String> {
    let name = objects::unicode(name);
    let values = &*host().values.get();
    values.iter().find(|(k, _)| k.eq_ignore_ascii_case(&name)).map(|(_, v)| v.clone())
}
unsafe extern "win64" fn query_number(_: u64, _h: u64, flags: u32, name: *const u8, out: *mut u32) -> u32 {
    let Some(text) = value(name) else { return NOT_FOUND };
    let text = text.trim();
    let hex = text.strip_prefix("0x");
    let number = match hex {
        Some(digits) => u32::from_str_radix(digits, 16),
        // The caller asks for hexadecimal text with bit 1.
        None => u32::from_str_radix(text, if flags & 2 != 0 { 16 } else { 10 }),
    };
    match number {
        Ok(n) => {
            out.write(n);
            OK
        }
        Err(_) => 0xc000_0024, // STATUS_OBJECT_TYPE_MISMATCH
    }
}
unsafe extern "win64" fn query_text(
    _: u64,
    _h: u64,
    name: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let Some(text) = value(name) else { return NOT_FOUND };
    hand_out(wdf::text(&text, attributes), out)
}
unsafe fn assign(name: *const u8, text: String) -> u32 {
    let name = objects::unicode(name);
    let values = &mut *host().values.get();
    match values.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
        Some((_, v)) => *v = text,
        None => values.push((name, text)),
    }
    OK
}
unsafe extern "win64" fn assign_number(_: u64, _h: u64, name: *const u8, n: u32) -> u32 {
    assign(name, alloc::format!("{}", n))
}
unsafe extern "win64" fn assign_text(_: u64, _h: u64, name: *const u8, text: *const u8) -> u32 {
    assign(name, objects::unicode(text))
}

// ---- packet queues -----------------------------------------------------------------------------
unsafe extern "win64" fn queue_number(_: u64, _init: u64) -> u32 {
    0
}
fn ring(stride: usize) -> Option<Run> {
    let run = Run::new(ELEMENTS + stride * RING as usize)?;
    unsafe {
        set(run.ptr, STRIDE, stride as u16);
        set(run.ptr, COUNT, RING);
        set(run.ptr, MASK, RING - 1);
    }
    Some(run)
}
unsafe extern "win64" fn queue_create(
    _: u64,
    init: u64,
    attributes: *const u8,
    config: *const u8,
    out: *mut u64,
) -> u32 {
    let wdf::Kind::Cx(Kind::QueueInit { receive }) = object(init).kind else { return INVALID };
    let (Some(rings), Some(packets), Some(fragments)) =
        (Run::new(64), ring(PACKET), ring(FRAGMENT))
    else {
        return NO_MEMORY;
    };
    set(rings.ptr, 0, packets.ptr as u64);
    set(rings.ptr, 8, fragments.ptr as u64);
    let mut run = [0; 5];
    for (i, f) in run.iter_mut().enumerate() {
        *f = field(config, 8 + i * 8);
    }
    let count = if receive { 0 } else { RING };
    let buffers: Vec<Run> = (0..count).map_while(|_| Run::new(4096)).collect();
    if buffers.len() < count as usize {
        return NO_MEMORY;
    }
    let new = Queue {
        receive,
        run,
        rings,
        packets,
        fragments,
        seen: [0; 2],
        notified: true,
        running: false,
        active: false,
        buffers,
    };
    let s = host().state();
    let result = create(wdf::Kind::Cx(Kind::Queue(new)), attributes, s.cx.adapter);
    if let Ok(handle) = result {
        s.cx.queues.push(handle);
    }
    hand_out(result, out)
}
unsafe extern "win64" fn queue_rings(_: u64, handle: u64) -> u64 {
    queue(handle).rings.ptr as u64
}
/// Where the elements hold additional data. Unknown kinds are disabled.
unsafe extern "win64" fn queue_extension(_: u64, handle: u64, query: *const u8, out: *mut u8) {
    let name: *const u16 = field(query, 0x08);
    let mut n = 0;
    while n < 64 && *name.add(n) != 0 {
        n += 1;
    }
    let name = String::from_utf16_lossy(core::slice::from_raw_parts(name, n));
    let q = queue(handle);
    let place = match name.as_str() {
        "ms_fragment_virtualaddress" => Some((&q.fragments, FRAGMENT, VIRTUAL)),
        "ms_fragment_logicaladdress" => Some((&q.fragments, FRAGMENT, LOGICAL)),
        "ms_fragment_returncontext" => Some((&q.fragments, FRAGMENT, RETURN)),
        "ms_packet_checksum" => Some((&q.packets, PACKET, 0x10)),
        "ms_packet_gso" => Some((&q.packets, PACKET, 0x18)),
        "ms_packet_wifiexemptionaction" => Some((&q.packets, PACKET, EXEMPTION)),
        "ms_packet_ieee8021q" => Some((&q.packets, PACKET, 0x24)),
        "ms_packet_hash" => Some((&q.packets, PACKET, 0x28)),
        _ => None,
    };
    out.write_bytes(0, 40);
    match place {
        Some((run, stride, at)) => {
            set(out, 0x00, run.ptr as u64 + (ELEMENTS + at) as u64);
            set(out, 0x08, stride as u64);
            set(out, 0x20, 1u8);
        }
        None => crate::serial_verbose_println!("NT driver: packet extension {} is off", name),
    }
}
unsafe extern "win64" fn queue_notify(_: u64, handle: u64) {
    queue(handle).notified = true;
    host().domain.line.wake();
}

// ---- Wi-Fi ----------------------------------------------------------------------------------------
/// Newest message version that a driver may use
const WDI: u32 = 0x0002_000e;
unsafe extern "win64" fn wdi_version(_: u64, _device: u64) -> u32 {
    WDI
}
unsafe extern "win64" fn wifi_initialize(_: u64, _device: u64, config: *const u8) -> u32 {
    let version = field::<u32>(config, 4);
    host().state().cx.wifi = Some([
        version.into(),
        field(config, 0x08),
        field(config, 0x10),
        field(config, 0x18),
    ]);
    crate::serial_println!(
        "NT driver: Wi-Fi messages {}.{}.{}",
        version >> 16, version >> 8 & 255, version & 255
    );
    OK
}
unsafe extern "win64" fn wifi_indication(_: u64, _device: u64, id: u16, data: u64) {
    if let wdf::Kind::Memory { data, bytes, .. } = object(data).kind {
        let message = core::slice::from_raw_parts(data as *const u8, bytes).to_vec();
        host().state().cx.indications.push((wdi::report(id), message));
    }
}
unsafe extern "win64" fn adapter_kind(_: u64, _adapter: u64) -> u32 {
    1 // station
}
unsafe extern "win64" fn request_buffer(_: u64, handle: u64, input: *mut u32, output: *mut u32) -> u64 {
    let r = request(handle);
    if !input.is_null() {
        input.write(r.input);
    }
    if !output.is_null() {
        output.write(r.buffer.bytes as u32);
    }
    r.buffer.ptr as u64
}
unsafe extern "win64" fn request_id(_: u64, handle: u64) -> u16 {
    request(handle).id
}
unsafe extern "win64" fn request_needs(_: u64, handle: u64, bytes: u32) {
    request(handle).output = bytes;
}
unsafe extern "win64" fn request_complete(_: u64, handle: u64, status: u32, bytes: u32) {
    request(handle).done = Some((status, bytes));
    host().domain.line.wake();
}
/// Send a message and wait for its answer. The body follows the header of 16
/// bytes. An answer may name an error of its own.
pub(super) unsafe fn command(h: &'static Host, id: u16, device: bool, body: &[u8]) -> Result<Vec<u8>, u32> {
    let s = h.state();
    if s.native.present() {
        return super::native::command(h, id, body);
    }
    if 16 + body.len() > 64 * 1024 {
        return Err(INVALID);
    }
    let buffer = Run::new(64 * 1024).ok_or(NO_MEMORY)?;
    s.cx.transaction += 1;
    // Port of the station, or the device as a whole
    set(buffer.ptr, 0x00, if device { u16::MAX } else { s.cx.port });
    set(buffer.ptr, 0x08, s.cx.transaction);
    buffer.ptr.add(16).copy_from_nonoverlapping(body.as_ptr(), body.len());
    let input = 16 + body.len() as u32;
    if s.wdi.present() {
        let (status, bytes) = super::ndis::message(id, buffer.ptr, input, buffer.bytes as u32);
        let n = (bytes as usize).min(buffer.bytes);
        let answer = core::slice::from_raw_parts(buffer.ptr, n).to_vec();
        if status == 0x103 {
            core::mem::forget(buffer); // the driver may still use it
        }
        return judge(id, status, answer);
    }
    let send = s.cx.wifi.ok_or(NOT_FOUND)?[1];
    let new = Request { id, buffer, input, output: 0, done: None };
    let device = s.device;
    let handle = create(wdf::Kind::Cx(Kind::Request(new)), core::ptr::null(), device)?;
    call!(send, device, handle);
    if !super::context::wait(Some(10_000), || request(handle).done.is_some()) {
        // The driver may still use the request.
        crate::serial_println!("NT driver: Wi-Fi message {} got no answer", id);
        return Err(0x102);
    }
    let r = request(handle);
    let (status, bytes) = r.done.unwrap_or((INVALID, 0));
    let answer = core::slice::from_raw_parts(r.buffer.ptr, (bytes as usize).min(r.buffer.bytes));
    let answer = answer.to_vec();
    wdf::delete(handle);
    judge(id, status, answer)
}
/// A request may fail as a whole, or its answer names an error.
fn judge(id: u16, status: u32, answer: Vec<u8>) -> Result<Vec<u8>, u32> {
    let own = answer.get(4..8).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    crate::serial_verbose_println!(
        "NT driver: Wi-Fi message {} answered with {:#x}/{:#x}, {} bytes",
        id, status, own, answer.len()
    );
    let bad = |status: u32| (status as i32) < 0 || status == 0x103;
    match (status, own) {
        (status, _) if bad(status) => Err(status),
        (_, own) if own != 0 => Err(own),
        _ => Ok(answer),
    }
}

// ---- tables -------------------------------------------------------------------------------------------
macro_rules! fill {
    ($t:ident, $($i:literal => $f:expr),* $(,)?) => { $($t[$i] = $f as *const () as usize;)* };
}
/// NetAdapterCx 2.x. Settings for wake-up, power saving and offloads have no
/// effect: the system never turns any of them on.
pub(super) fn adapter_functions() -> Vec<usize> {
    let mut t = wdf::table::<1>(128);
    fill!(t,
        0 => adapter_init,
        1 => adapter_init_free,
        2 => set_datapath,
        3 => adapter_create,
        4 => adapter_start,
        5 => adapter_stop,
        6 => nothing, // speed limits
        7 => nothing, // MTU
        8 => nothing, 9 => nothing, 10 => nothing, 11 => nothing, 12 => nothing, 13 => nothing,
        14 => set_datapath_limits,
        15 => set_link,
        17 => open_configuration,
        18 => nothing, // permanent address
        19 => set_address,
        20 => nothing,
        21 => nothing, 22 => nothing, 23 => nothing,
        24 => nothing, 25 => nothing,
        35 => close_configuration,
        37 => query_number,
        38 => query_text,
        40 => not_found,
        41 => not_found,
        42 => assign_number,
        43 => assign_text,
        46 => nothing, // NetDeviceInitConfig
        47 => open_configuration,
        48 => nothing, 49 => nothing, 50 => nothing,
        51 => nothing, 52 => nothing, 53 => nothing,
        54 => empty_list,
        55 => nothing, 56 => nothing,
        57 => nothing, // receive scaling: one queue
        58 => queue_create,
        59 => queue_notify,
        60 => queue_number,
        61 => queue_rings,
        62 => queue_extension,
        63 => queue_create,
        64 => queue_notify,
        65 => queue_number,
        66 => queue_rings,
        67 => queue_extension,
        68 => nothing, 69 => nothing, 70 => nothing, 71 => nothing,
        72 => empty_list,
        73 => nothing, 74 => nothing, 75 => nothing,
        76 => set_filter,
        77 => filter_flags,
        78 => nothing,
        79 => nothing,
        89 => nothing, 90 => nothing, 91 => nothing, 92 => nothing,
        93 => nothing, 94 => nothing, 95 => nothing, 96 => nothing,
        97 => nothing, 98 => nothing, 99 => nothing, 100 => nothing, 101 => nothing,
        102 => nothing, 103 => nothing, 104 => nothing, 105 => nothing, 106 => nothing,
        112 => nothing, 113 => nothing,
        114 => reset_wanted,
        120 => nothing,
    );
    t
}
extern "win64" fn reset_wanted() {
    super::context::abandon("driver asks for a device reset")
}
pub(super) fn wifi_functions() -> Vec<usize> {
    let mut t = wdf::table::<2>(48);
    fill!(t,
        0 => nothing, // WifiDeviceInitConfig
        1 => wdi_version,
        2 => nothing, 3 => nothing, 4 => nothing, 5 => nothing, 6 => nothing, // capabilities
        7 => wifi_initialize,
        8 => wifi_indication,
        9 => nothing, // WifiAdapterInitialize
        10 => request_buffer,
        11 => request_id,
        12 => request_needs,
        13 => request_complete,
        14 => nothing, 15 => nothing, 16 => nothing,
        19 => nothing, // port of the station
        20 => adapter_kind,
        21 => adapter_kind,
        23 => nothing, // one transmit queue
        24 => nothing, 25 => nothing, 26 => nothing, 27 => nothing,
        28 => nothing, 29 => nothing, 30 => nothing,
        31 => empty_list,
        32 => nothing, 33 => nothing, 34 => nothing, 35 => nothing,
        36 => empty_list,
        37 => nothing, 38 => nothing, 39 => nothing,
    );
    t
}

// ---- life of the adapter ----------------------------------------------------------------------------------
pub(super) unsafe fn prepared(_h: &'static Host) -> Result<(), String> {
    Ok(())
}
pub(super) unsafe fn start(h: &'static Host) -> Result<(), String> {
    let Some(config) = h.state().cx.wifi else {
        // A wired adapter, which its driver has created on its own
        return if h.state().cx.adapter == 0 {
            Err("driver registered no network adapter".into())
        } else {
            Ok(())
        };
    };
    let device = h.state().device;
    let init = create(
        wdf::Kind::Cx(Kind::AdapterInit { datapath: [0; 2] }),
        core::ptr::null(),
        0,
    )
    .map_err(|_| "not enough memory")?;
    let status = call!(config[2], device, init) as u32;
    if status as i32 != 0 {
        return Err(alloc::format!("creating the adapter failed with {:#x}", status));
    }
    crate::serial_println!("NT driver: Wi-Fi adapter created");
    Ok(())
}
/// The first round creates the queues, on the control thread.
pub(super) unsafe fn control(h: &'static Host) {
    let s = h.state();
    if s.cx.queues.is_empty() && adapter(s.cx.adapter).started {
        let own = s.cx.adapter;
        for (i, receive) in [(0, false), (1, true)] {
            let init = create(wdf::Kind::Cx(Kind::QueueInit { receive }), core::ptr::null(), 0);
            let Ok(init) = init else { return };
            let status = call!(adapter(own).datapath[i], own, init) as u32;
            if status != 0 {
                crate::serial_println!("NT driver: packet queue failed with {:#x}", status);
            }
        }
        for handle in h.state().cx.queues.clone() {
            call!(queue(handle).run[0], handle);
            queue(handle).running = true;
        }
    }
    if h.state().cx.is_wifi() {
        return wdi::control(h);
    }
    let own = adapter(h.state().cx.adapter);
    h.radio.set_online(own.started && own.link);
    if own.started && !core::mem::replace(&mut h.state().cx.wired, true) {
        let filter = create(wdf::Kind::Cx(Kind::Filter), core::ptr::null(), h.state().device);
        if let Ok(filter) = filter {
            call!(own.filter, h.state().cx.adapter, filter);
        }
        wdi::register_wired(h, own.mac);
        crate::serial_println!("NT driver: network adapter ready");
    super::running();
    }
}
fn index(run: &Run, at: usize) -> u32 {
    unsafe { (run.ptr.add(at) as *const u32).read_volatile() }
}
fn move_to(run: &Run, at: usize, value: u32) {
    core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    unsafe { (run.ptr.add(at) as *mut u32).write_volatile(value) };
}
fn element(run: &Run, stride: usize, i: u32) -> *mut u8 {
    unsafe { run.ptr.add(ELEMENTS + stride * i as usize) }
}
const WRAP: u32 = RING - 1;

/// Nothing handed to the driver for sending is unfinished.
pub(super) fn sent(h: &Host) -> bool {
    if h.state().native.present() {
        return h.state().native.sent == 0;
    }
    if h.state().wdi.present() {
        return h.state().wdi.idle();
    }
    h.state().cx.queues.iter().map(|q| queue(*q)).filter(|q| !q.receive).all(|q| {
        index(&q.packets, BEGIN) == index(&q.packets, END)
    })
}
/// One round of the packet rings on the service thread
pub(super) unsafe fn serve(h: &'static Host, context: &Context) -> bool {
    let mut busy = false;
    for i in 0.. {
        let Some(handle) = h.state().cx.queues.get(i).copied() else { break };
        let q = queue(handle);
        if !q.running {
            continue;
        }
        let moved = if q.receive { false } else { send(h, q) };
        if !moved && !core::mem::replace(&mut q.notified, false) && !q.active {
            continue;
        }
        if q.receive {
            // All elements but one belong to the driver.
            move_to(&q.packets, END, q.seen[0].wrapping_sub(1) & WRAP);
            move_to(&q.fragments, END, q.seen[1].wrapping_sub(1) & WRAP);
        }
        context.at(DISPATCH, || call!(q.run[2], handle));
        let q = queue(handle);
        q.active = moved || q.receive && receive(h, q, context);
        busy |= q.active;
        if !q.active {
            context.at(DISPATCH, || call!(q.run[3], handle, 1));
        }
    }
    busy
}
unsafe fn send(h: &Host, q: &mut Queue) -> bool {
    let backfill = adapter(h.state().cx.adapter).backfill;
    let wifi = h.state().cx.is_wifi();
    let mut moved = false;
    loop {
        let i = index(&q.packets, END);
        let next = (i + 1) & WRAP;
        if next == index(&q.packets, BEGIN) {
            break;
        }
        let Some((frame, handshake)) = h.radio.next(wifi) else { break };
        let Some(room) = q.buffers.get(i as usize) else { break };
        if backfill + frame.len() > room.bytes {
            continue;
        }
        room.ptr.add(backfill).copy_from_nonoverlapping(frame.as_ptr(), frame.len());
        let f = element(&q.fragments, FRAGMENT, i);
        f.write_bytes(0, FRAGMENT);
        // Length, capacity and offset share one word.
        set(f, 0, frame.len() as u64 | (room.bytes as u64) << 26 | (backfill as u64) << 52);
        set(f, VIRTUAL, room.ptr as u64);
        set(f, LOGICAL, room.physical());
        let p = element(&q.packets, PACKET, i);
        p.write_bytes(0, PACKET);
        set(p, 0, i);
        set(p, 4, 1u16);
        // Ethernet, or 802.11 and its protocol field. Upper layers are not
        // described.
        set(p, 6, if wifi { 32u16 } else { 14 });
        set(p, 9, if wifi { 3u8 } else { 2 });
        // Handshake frames may leave without a key for their peer.
        set(p, EXEMPTION, if handshake { 2u8 } else { 0 });
        move_to(&q.fragments, END, next);
        move_to(&q.packets, END, next);
        moved = true;
    }
    moved
}
unsafe fn receive(h: &Host, q: &mut Queue, context: &Context) -> bool {
    let own = h.state().cx.adapter;
    let end = index(&q.packets, BEGIN);
    let some = q.seen[0] != end;
    while q.seen[0] != end {
        let p = element(&q.packets, PACKET, q.seen[0]);
        let (first, count): (u32, u16) = (field(p, 0), field(p, 4));
        let mut frame = Vec::new();
        for k in 0..u32::from(count).min(RING) {
            let f = element(&q.fragments, FRAGMENT, (first + k) & WRAP);
            let word = field::<u64>(f, 0);
            let (n, offset) = (word as usize & 0x3ff_ffff, (word >> 52) as usize & 0x3ff);
            let data = field::<u64>(f, VIRTUAL);
            if data != 0 && frame.len() + n <= 16 * 1024 {
                frame.extend_from_slice(core::slice::from_raw_parts((data as *const u8).add(offset), n));
            }
            let give_back = adapter(own).give_back;
            context.at(DISPATCH, || call!(give_back, own, field::<u64>(f, RETURN)));
        }
        let (ignored, kind) = (field::<u8>(p, 11) & 1 != 0, field::<u8>(p, 9) & 15);
        if !ignored {
            // Without a kind the medium decides, and that is 802.11 here.
            if kind == 2 || !h.state().cx.is_wifi() {
                h.radio.received(frame);
            } else {
                ethernet(&frame, |frame| h.radio.received(frame));
            }
        }
        p.write_bytes(0, PACKET);
        q.seen[0] = (q.seen[0] + 1) & WRAP;
    }
    q.seen[1] = index(&q.fragments, BEGIN);
    some
}
/// Unpack an 802.11 data frame from the access point into Ethernet frames.
/// Says whether there was anything to unpack.
pub(super) fn ethernet(f: &[u8], mut each: impl FnMut(Vec<u8>)) -> bool {
    const SNAP: [u8; 6] = [0xaa, 0xaa, 3, 0, 0, 0];
    if f.len() < 32 || f[0] & 0x0c != 8 || f[0] & 0x40 != 0 || f[1] & 3 != 2 {
        return false;
    }
    let quality = f[0] & 0x80 != 0;
    let header = 24 + if quality { 2 + usize::from(f[1] >> 7) * 4 } else { 0 };
    // Drivers may align the body by two bytes and may leave the packet number.
    let body = |skip: usize| f.get(header + skip..).unwrap_or(&[]);
    if let Some(body) = [0, 2, 8, 10].into_iter().find_map(|n| body(n).strip_prefix(&SNAP)) {
        each([&f[4..10], &f[16..22], body].concat());
        return true;
    }
    // Several packets in one frame, each behind its addresses and length
    if !quality || f[24] & 0x80 == 0 {
        return false;
    }
    for skip in [0, 2, 8, 10] {
        let (mut rest, mut some) = (body(skip), false);
        while rest.len() >= 20 && rest[14..20] == SNAP {
            let n = usize::from(u16::from_be_bytes([rest[12], rest[13]]));
            let Some(packet) = rest.get(20..14 + n) else { break };
            each([&rest[..12], packet].concat());
            some = true;
            rest = rest.get((14 + n).next_multiple_of(4)..).unwrap_or(&[]);
        }
        if some {
            return true;
        }
    }
    false
}
/// Outside the gate: hand received packets to the network.
pub(super) fn deliver(h: &'static Host) {
    if h.radio.waiting() {
        crate::net::poll_rx();
    }
}
impl State {
    pub(super) fn is_wifi(&self) -> bool {
        self.wifi.is_some()
    }
    pub(super) fn set_port(&mut self, port: u16) {
        self.port = port;
    }
}
/// Version of the messages the driver speaks
pub(super) fn version(h: &Host) -> u32 {
    let s = h.state();
    if s.native.present() {
        return super::native::version();
    }
    if s.wdi.present() { s.wdi.version() } else { s.cx.wifi.map_or(0, |w| w[0] as u32) }
}
pub(super) fn mac(h: &Host) -> [u8; 6] {
    let s = h.state();
    if s.native.present() {
        return s.native.mac;
    }
    if s.wdi.present() { s.wdi.mac } else { adapter(s.cx.adapter).mac }
}
