// SPDX-License-Identifier: MIT
//! Framework objects of USB drivers: requests with their queues, collections,
//! and the USB device with its interfaces and pipes.
use super::{
    context::{self, Context},
    kernel, memory,
    storport::{field, set},
    usb::{self, Engine, Op, What},
    wdf::{self, call, create, hand_out, host, object, Host, Kind, DISPATCH, INVALID, NOT_FOUND, NO_MEMORY, OK},
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};

/// IOCTL_INTERNAL_USB_SUBMIT_URB and its kind of request
const SUBMIT: u32 = 0x0022_0003;
const INTERNAL: u32 = 0x0f;
const NOT_FOR_THIS: u32 = 0xc000_0010; // STATUS_INVALID_DEVICE_REQUEST
const PENDING: u32 = 0x103;

#[derive(Default)]
pub(super) struct Request {
    /// Number of a request from above, or zero for one of the driver
    upper: u64,
    urb: u64,
    queue: u64,
    status: u32,
    pub(super) info: u64,
    routine: u64,
    argument: u64,
    target: u64,
    op: Option<Op>,
    /// Kind of transfer in the numbering of the framework
    kind: u32,
    memory: u64,
    sent: bool,
    irp: u64,
    /// Its result goes up without another look of the driver.
    forget: bool,
    /// Results for the completion routine
    params: [u64; 9],
    usb: [u64; 6],
    /// Request of a peripheral bus, its result, and the routine that stops it
    pub(super) spb: Option<super::spb::Transfer>,
    pub(super) end: Option<u32>,
    pub(super) cancel: u64,
}
pub(super) struct Queue {
    /// Sequential, parallel or manual
    dispatch: u32,
    /// Routines for any request and for internal ones
    any: u64,
    internal: u64,
    waiting: VecDeque<u64>,
    /// Request that a sequential queue handed out
    busy: u64,
    open: bool,
}
impl Queue {
    pub(super) unsafe fn new(config: *const u8) -> Self {
        Self {
            dispatch: field(config, 4),
            any: field(config, 0x10),
            internal: field(config, 0x30),
            waiting: VecDeque::new(),
            busy: 0,
            open: true,
        }
    }
}
#[derive(Default)]
pub(super) struct Pipe {
    endpoint: u8,
    size: u16,
    interval: u8,
    kind: u32,
    /// Length, header and trailer of a repeated input, with its routine
    reader: Option<[u64; 5]>,
    running: bool,
    memory: u64,
}
/// Part of the state of a driver
#[derive(Default)]
pub(super) struct State {
    pub(super) engine: Option<&'static Engine>,
    pub(super) queues: Vec<u64>,
    /// Queue for requests without another one
    pub(super) default: u64,
    interfaces: Vec<u64>,
    /// The driver takes request packets instead of framework objects.
    pub(super) packets: bool,
    /// Attributes for the objects of requests from above
    attributes: Option<[u64; 7]>,
    /// The device object of the bus
    below: u64,
}
fn bus() -> &'static Engine {
    let engine = host().state().usb.engine;
    engine.unwrap_or_else(|| context::abandon("USB call from a driver of another bus"))
}
pub(super) fn request(handle: u64) -> &'static mut Request {
    match &mut object(handle).kind {
        Kind::Request(r) => r,
        _ => context::abandon("driver passed a handle of another kind as a request"),
    }
}
fn queue(handle: u64) -> &'static mut Queue {
    match &mut object(handle).kind {
        Kind::Queue(q) => q,
        _ => context::abandon("driver passed a handle of another kind as a queue"),
    }
}
/// Memory of a request that ends
pub(super) unsafe fn free(r: &Request) {
    memory::free(r.irp as *mut u8);
}
/// An object goes away: its transfers have nobody who waits for them.
pub(super) fn dropped(h: &Host, handle: u64) {
    if let Some(e) = h.state().usb.engine {
        e.forget(handle);
    }
    for q in h.state().usb.queues.clone() {
        if q != handle {
            queue(q).waiting.retain(|r| *r != handle);
        }
    }
    h.state().usb.queues.retain(|q| *q != handle);
}

// ---- way of a request --------------------------------------------------------------------------
/// Send a request down and note who wants to know its end.
unsafe fn send_down(handle: u64) {
    let r = request(handle);
    if let Some(op) = r.op.take() {
        r.sent = true;
        r.status = PENDING;
        bus().submit(op);
    }
}
/// The bus is done with a request.
unsafe fn completed(context: &Context, handle: u64, status: u32, len: usize) {
    if let Kind::Pipe(_) = object(handle).kind {
        return received(context, handle, status, len);
    }
    let r = request(handle);
    r.sent = false;
    r.status = status;
    r.info = len as u64;
    if r.urb != 0 {
        usb::finish(r.urb as *mut u8, status, len);
    }
    if r.forget {
        return up(handle, status);
    }
    if r.routine == 0 {
        return;
    }
    let p = r.params.as_mut_ptr() as *mut u8;
    p.write_bytes(0, 72);
    set(p, 0, 0x48u32);
    set(p, 4, if r.kind == 0 { INTERNAL } else { 0x40 }); // plain or USB
    set(p, 8, u64::from(status));
    set(p, 0x10, len as u64);
    if r.kind == 0 {
        set(p, 0x18, r.urb);
        set(p, 0x28, u64::from(SUBMIT));
    } else {
        let u = r.usb.as_mut_ptr() as *mut u8;
        set(u, 0, if status == 0 { 0 } else { 0xc000_0004u32 });
        set(u, 4, r.kind);
        set(u, 8, r.memory);
        // Behind the setup packet for control transfers
        set(u, if r.kind == 3 { 0x18 } else { 0x10 }, len as u64);
        set(p, 0x18, u as u64);
    }
    let (routine, target, argument) = (r.routine, r.target, r.argument);
    context.at(DISPATCH, || call!(routine, handle, target, p as u64, argument));
}
pub(super) unsafe fn finished(handle: u64, status: u32) {
    up(handle, status);
}
unsafe extern "win64" fn cancel_with(_: u64, handle: u64, routine: u64) -> u32 {
    request(handle).cancel = routine;
    OK
}
/// The request is no longer cancelable, unless that has begun already.
unsafe extern "win64" fn cancel_without(_: u64, handle: u64) -> u32 {
    let r = request(handle);
    if r.spb.is_some() && core::mem::take(&mut r.cancel) == 0 {
        return 0xc000_0120; // STATUS_CANCELLED
    }
    OK
}
/// Give a request from above its result.
unsafe fn up(handle: u64, status: u32) {
    let r = request(handle);
    if r.spb.is_some() {
        r.end = Some(status);
        return;
    }
    for q in host().state().usb.queues.clone() {
        if queue(q).busy == handle {
            queue(q).busy = 0;
        }
    }
    if r.upper != 0 {
        bus().answer(core::mem::take(&mut r.upper), status);
        wdf::delete(handle);
    }
}
/// Results of the bus, on the service thread
pub(super) unsafe fn serve(h: &'static Host, context: &Context) -> bool {
    let Some(e) = h.state().usb.engine else { return false };
    let mut busy = false;
    while let Some((id, status, len)) = e.finished() {
        if h.state().usb.packets {
            super::wdm::done(context, id, status, len);
        } else {
            completed(context, id, status, len);
        }
        busy = true;
    }
    busy | super::wdm::run_timers(h)
}
/// Hands requests to the driver. It may wait inside its routine, so this has
/// a thread of its own.
pub(super) unsafe extern "win64" fn present(_: u64, _: u64) {
    let h = host();
    let e = bus();
    loop {
        while let Some((id, urb)) = { let job = e.jobs.lock().pop_front(); job } {
            let new = Request { upper: id, urb, ..Default::default() };
            let device = h.state().device;
            let attributes = h.state().usb.attributes;
            let attributes = attributes.as_ref().map_or(core::ptr::null(), |a| a.as_ptr().cast());
            let Ok(handle) = create(Kind::Request(Box::new(new)), attributes, device) else {
                e.answer(id, NO_MEMORY);
                continue;
            };
            match h.state().usb.default {
                0 => {
                    request(handle).forget = true;
                    pass(handle);
                }
                q => {
                    request(handle).queue = q;
                    queue(q).waiting.push_back(handle);
                }
            }
            deliver(h);
        }
        deliver(h);
        context::outside(|| context::pause(1));
    }
}
unsafe fn deliver(h: &'static Host) {
    for q in h.state().usb.queues.clone() {
        while h.state().usb.queues.contains(&q) {
            let own = queue(q);
            let manual = !matches!(own.dispatch, 1 | 2);
            if manual || !own.open || (own.dispatch == 1 && own.busy != 0) {
                break;
            }
            let run = if own.internal != 0 { own.internal } else { own.any };
            let Some(handle) = own.waiting.pop_front() else { break };
            if own.dispatch == 1 {
                own.busy = handle;
            }
            if own.internal != 0 {
                call!(run, q, handle, 0, 0, SUBMIT);
            } else if run != 0 {
                call!(run, q, handle);
            } else {
                request(handle).forget = true;
                pass(handle);
            }
        }
    }
}
/// Prepare the request of the level above for the bus, unchanged.
unsafe fn format(handle: u64) {
    let r = request(handle);
    r.kind = 0;
    r.op = usb::parse(bus(), r.urb as *mut u8, handle);
}
unsafe fn pass(handle: u64) {
    format(handle);
    if request(handle).op.is_some() {
        send_down(handle);
    } else {
        usb::finish(request(handle).urb as *mut u8, NOT_FOR_THIS, 0);
        up(handle, NOT_FOR_THIS);
    }
}

// ---- requests ---------------------------------------------------------------------------------------
unsafe extern "win64" fn request_create(_: u64, attributes: *const u8, target: u64, out: *mut u64) -> u32 {
    let new = Request { target, ..Default::default() };
    hand_out(create(Kind::Request(Box::new(new)), attributes, host().state().device), out)
}
unsafe extern "win64" fn request_format(_: u64, handle: u64) {
    format(handle);
}
unsafe extern "win64" fn request_send(_: u64, handle: u64, target: u64, options: *const u8) -> u8 {
    let r = request(handle);
    r.target = target;
    let (flags, limit): (u32, i64) =
        if options.is_null() { (0, 0) } else { (field(options, 4), field(options, 8)) };
    if r.op.is_none() && r.upper != 0 {
        format(handle);
    }
    if r.op.is_none() {
        r.status = NOT_FOR_THIS;
        if flags & 8 != 0 {
            up(handle, NOT_FOR_THIS);
        }
        return 0;
    }
    r.forget = flags & 8 != 0;
    send_down(handle);
    if flags & 2 != 0 {
        // The caller waits, a routine is not called.
        let routine = core::mem::take(&mut r.routine);
        let limit = (flags & 1 != 0).then(|| limit.unsigned_abs() / 10_000);
        if !context::wait(limit, || !request(handle).sent) {
            bus().forget(handle);
            let r = request(handle);
            (r.sent, r.status) = (false, 0xc000_00b5); // STATUS_IO_TIMEOUT
        }
        request(handle).routine = routine;
    }
    1
}
unsafe extern "win64" fn request_status(_: u64, handle: u64) -> u32 {
    request(handle).status
}
unsafe extern "win64" fn request_routine(_: u64, handle: u64, routine: u64, argument: u64) {
    let r = request(handle);
    (r.routine, r.argument) = (routine, argument);
}
unsafe extern "win64" fn request_complete(_: u64, handle: u64, status: u32) {
    up(handle, status);
}
unsafe extern "win64" fn request_complete_with(_: u64, handle: u64, status: u32, info: u64) {
    request(handle).info = info;
    up(handle, status);
}
unsafe extern "win64" fn request_information(_: u64, handle: u64, info: u64) {
    request(handle).info = info;
}
unsafe extern "win64" fn request_parameters(_: u64, handle: u64, out: *mut u8) {
    let size = usize::from(field::<u16>(out, 0)).min(0x28);
    out.add(2).write_bytes(0, size.saturating_sub(2));
    set(out, 4, INTERNAL);
    set(out, 8, request(handle).urb);
    set(out, 0x18, SUBMIT);
}
/// Requests from above carry a USB request, no buffers of a program.
extern "win64" fn no_buffer() -> u32 {
    NOT_FOR_THIS
}
unsafe extern "win64" fn request_forward(_: u64, handle: u64, to: u64) -> u32 {
    let r = request(handle);
    if r.queue != 0 && queue(r.queue).busy == handle {
        queue(r.queue).busy = 0;
    }
    r.queue = to;
    queue(to).waiting.push_back(handle);
    OK
}
unsafe extern "win64" fn request_again(_: u64, handle: u64) -> u32 {
    let q = queue(request(handle).queue);
    if q.busy == handle {
        q.busy = 0;
    }
    q.waiting.push_front(handle);
    OK
}
unsafe extern "win64" fn request_queue(_: u64, handle: u64) -> u64 {
    request(handle).queue
}
/// The same request as an IRP, for drivers that look into its stack location
unsafe extern "win64" fn request_irp(_: u64, handle: u64) -> u64 {
    let r = request(handle);
    if r.irp == 0 {
        let p = memory::allocate(0xd0 + 2 * 0x48);
        if p.is_null() {
            return 0;
        }
        let own = p.add(0xd0 + 0x48);
        set(p, 0x00, 6u16);
        set(p, 0x02, 0x160u16);
        set(p, 0x42, 2u8);
        set(p, 0x43, 2u8);
        set(p, 0xb8, own as u64);
        set(own, 0, INTERNAL as u8);
        set(own, 0x18, SUBMIT);
        r.irp = p as u64;
    }
    set((r.irp as *mut u8).add(0xd0 + 0x48), 8, r.urb);
    r.irp
}
/// Prepare a USB request that the driver itself built.
unsafe fn format_own(handle: u64, urb: u64, memory: u64, kind: u32) -> u32 {
    let r = request(handle);
    (r.kind, r.memory, r.urb) = (kind, memory, urb);
    r.op = usb::parse(bus(), urb as *mut u8, handle);
    if r.op.is_some() { OK } else { NOT_FOR_THIS }
}
unsafe extern "win64" fn format_urb(_: u64, _device: u64, handle: u64, memory: u64, part: *const u64) -> u32 {
    let Some((urb, 1..)) = span(memory, part) else { return INVALID };
    format_own(handle, urb, memory, 4)
}
/// Internal control codes of the bus: a USB request, or a question about the
/// port, which is connected and enabled
unsafe extern "win64" fn format_others(
    _: u64, _target: u64, handle: u64, code: u32, one: u64, part: *const u64, _: u64, _: u64, _: u64, _: u64,
) -> u32 {
    let Some((data, _)) = span(one, part) else { return INVALID };
    others(handle, code, data)
}
unsafe fn others(handle: u64, code: u32, data: u64) -> u32 {
    match code {
        SUBMIT if data != 0 => format_own(handle, data, 0, 0),
        // Port status, and reset of the port
        0x22_0013 | 0x22_0007 => {
            if code == 0x22_0013 && data != 0 {
                (data as *mut u32).write(3);
            }
            request(handle).op = Some(Op { id: handle, what: What::Nothing, data: 0, len: 0 });
            OK
        }
        _ => {
            crate::serial_println!("NT driver: USB control code {:#x} is not supported", code);
            NOT_FOR_THIS
        }
    }
}
unsafe extern "win64" fn send_others(
    _: u64, target: u64, given: u64, code: u32, one: *const u8, _: u64, _: u64, options: *const u8,
    used: *mut u64,
) -> u32 {
    let own = Request { target, ..Default::default() };
    let handle = match given {
        0 => match create(Kind::Request(Box::new(own)), core::ptr::null(), host().state().device) {
            Ok(handle) => handle,
            Err(status) => return status,
        },
        given => given,
    };
    // A buffer, a memory list or a memory object
    let data = match (one.is_null(), if one.is_null() { 0 } else { field::<u32>(one, 0) }) {
        (false, 1) => field(one, 8),
        (false, 2) => field(field::<*const u8>(one, 8), 0x18),
        (false, 3) => span(field(one, 8), field(one, 0x10)).map_or(0, |s| s.0),
        _ => 0,
    };
    let mut status = others(handle, code, data);
    if status == OK {
        // Always wait, with the time limit of the caller.
        let limit: i64 = if options.is_null() { 0 } else { field(options, 8) };
        let mut wait = [0u64; 2];
        let p = wait.as_mut_ptr() as *mut u8;
        set(p, 0, 16u32);
        set(p, 4, 2u32 | u32::from(limit != 0));
        set(p, 8, limit);
        request_send(0, handle, target, p);
        status = request(handle).status;
        if !used.is_null() {
            used.write(request(handle).info);
        }
    }
    if given == 0 {
        wdf::delete(handle);
    }
    status
}
unsafe extern "win64" fn request_attributes(_: u64, _init: u64, attributes: *const [u64; 7]) {
    host().state().usb.attributes = Some(attributes.read_unaligned());
}
unsafe extern "win64" fn device_below(_: u64, _device: u64) -> u64 {
    let s = host().state();
    if s.usb.below == 0 {
        s.usb.below = wdf::device_object(wdf::driver_object(0, s.driver)).unwrap_or(0);
    }
    s.usb.below
}
extern "win64" fn unknown() -> u32 {
    NOT_FOUND
}
extern "win64" fn none() -> u32 {
    EMPTY
}
extern "win64" fn refuse() -> u32 {
    INVALID
}

// ---- queues --------------------------------------------------------------------------------------------
unsafe extern "win64" fn queue_state(_: u64, handle: u64, waiting: *mut u32, owned: *mut u32) -> u32 {
    let q = queue(handle);
    if !waiting.is_null() {
        waiting.write(q.waiting.len() as u32);
    }
    if !owned.is_null() {
        owned.write((q.busy != 0).into());
    }
    let state = if q.open { 3 } else { 0 };
    state | u32::from(q.waiting.is_empty()) << 2 | u32::from(q.busy == 0) << 3
}
const EMPTY: u32 = 0x8000_001a; // STATUS_NO_MORE_ENTRIES
unsafe extern "win64" fn queue_take(_: u64, handle: u64, out: *mut u64) -> u32 {
    out.write(0);
    match queue(handle).waiting.pop_front() {
        Some(r) => hand_out(Ok(r), out),
        None => EMPTY,
    }
}
unsafe extern "win64" fn queue_look(
    _: u64, handle: u64, after: u64, _file: u64, params: *mut u8, out: *mut u64,
) -> u32 {
    let q = queue(handle);
    let from = match after {
        0 => 0,
        after => match q.waiting.iter().position(|r| *r == after) {
            Some(i) => i + 1,
            None => return NOT_FOUND,
        },
    };
    let Some(found) = q.waiting.get(from).copied() else { return EMPTY };
    if !params.is_null() {
        request_parameters(0, found, params);
    }
    wdf::hold(found);
    hand_out(Ok(found), out)
}
unsafe extern "win64" fn queue_take_found(_: u64, handle: u64, found: u64, out: *mut u64) -> u32 {
    let q = queue(handle);
    match q.waiting.iter().position(|r| *r == found) {
        Some(i) => {
            q.waiting.remove(i);
            hand_out(Ok(found), out)
        }
        None => NOT_FOUND,
    }
}
unsafe extern "win64" fn queue_start(_: u64, handle: u64) {
    if let Kind::Queue(q) = &mut object(handle).kind {
        q.open = true;
    }
}
unsafe extern "win64" fn queue_stop(_: u64, handle: u64, routine: u64, argument: u64) {
    queue(handle).open = false;
    call!(routine, handle, argument);
}
unsafe extern "win64" fn queue_purge_now(g: u64, handle: u64) {
    queue_purge(g, handle, 0, 0);
}
unsafe extern "win64" fn queue_purge(_: u64, handle: u64, routine: u64, argument: u64) {
    queue(handle).open = false;
    for r in core::mem::take(&mut queue(handle).waiting) {
        up(r, usb::cancelled());
    }
    call!(routine, handle, argument);
}

// ---- collections ------------------------------------------------------------------------------------------
fn list(handle: u64) -> &'static mut Vec<u64> {
    match &mut object(handle).kind {
        Kind::Collection(all) => all,
        _ => context::abandon("driver passed a handle of another kind as a collection"),
    }
}
unsafe extern "win64" fn list_create(_: u64, attributes: *const u8, out: *mut u64) -> u32 {
    hand_out(create(Kind::Collection(Vec::new()), attributes, host().state().driver), out)
}
unsafe extern "win64" fn list_count(_: u64, handle: u64) -> u32 {
    list(handle).len() as u32
}
unsafe extern "win64" fn list_add(_: u64, handle: u64, item: u64) -> u32 {
    wdf::hold(item);
    list(handle).push(item);
    OK
}
unsafe extern "win64" fn list_remove(_: u64, handle: u64, item: u64) {
    let all = list(handle);
    if let Some(i) = all.iter().position(|o| *o == item) {
        all.remove(i);
        wdf::let_go(item);
    }
}
unsafe extern "win64" fn list_remove_at(_: u64, handle: u64, index: u32) {
    let all = list(handle);
    if (index as usize) < all.len() {
        wdf::let_go(all.remove(index as usize));
    }
}
unsafe extern "win64" fn list_item(_: u64, handle: u64, index: u32) -> u64 {
    list(handle).get(index as usize).copied().unwrap_or(0)
}
unsafe extern "win64" fn list_first(_: u64, handle: u64) -> u64 {
    list(handle).first().copied().unwrap_or(0)
}

// ---- the USB device -----------------------------------------------------------------------------------------
unsafe extern "win64" fn device_create(_: u64, device: u64, attributes: *const u8, out: *mut u64) -> u32 {
    hand_out(create(Kind::Usb, attributes, device), out)
}
unsafe extern "win64" fn device_information(_: u64, _device: u64, out: *mut u8) -> u32 {
    let fast = bus().device.speed != crate::drivers::usb::UsbSpeed::Full;
    set(out, 4, 0x600u32);
    set(out, 8, 0x200u32);
    set(out, 0xc, 1u32);
    set(out, 0x10, 1u32 | if fast { 4 } else { 0 });
    OK
}
unsafe extern "win64" fn device_descriptor(_: u64, _device: u64, out: *mut u8) {
    let d = &bus().device;
    out.write_bytes(0, 18);
    set(out, 0, [18u8, 1]);
    set(out, 2, d.usb_version);
    set(out, 4, d.device_class);
    set(out, 7, d.ep0_descriptor_size);
    set(out, 8, d.vendor_id);
    set(out, 10, d.product_id);
    set(out, 12, d.device_revision);
    set(out, 17, d.num_configs);
}
unsafe extern "win64" fn interface_count(_: u64, _device: u64) -> u8 {
    bus().device.interfaces.iter().filter(|i| i.alternate == 0).count() as u8
}
unsafe extern "win64" fn select(_: u64, device: u64, attributes: *const u8, params: *mut u8) -> u32 {
    let e = bus();
    let s = &mut host().state().usb;
    if s.interfaces.is_empty() {
        for (number, i) in e.device.interfaces.iter().enumerate().filter(|(_, i)| i.alternate == 0) {
            let Ok(own) = create(Kind::UsbInterface(number), core::ptr::null(), device) else {
                return NO_MEMORY;
            };
            for p in &i.endpoints {
                let pipe = Pipe {
                    endpoint: p.address,
                    size: p.max_packet_size,
                    interval: p.interval,
                    kind: u32::from(p.attributes & 3) + 1,
                    ..Default::default()
                };
                if create(Kind::Pipe(Box::new(pipe)), attributes, own).is_err() {
                    return NO_MEMORY;
                }
            }
            s.interfaces.push(own);
        }
    }
    let count = s.interfaces.len() as u8;
    match field::<u32>(params, 4) {
        6 => usb::select(e, field(params, 8)),
        2 => {
            let Some(first) = s.interfaces.first().copied() else { return INVALID };
            set(params, 8, pipes(first).len() as u8);
            set(params, 0x10, first);
        }
        3 | 4 => set(params, 0x18, count),
        _ => {}
    }
    OK
}
fn pipes(interface: u64) -> Vec<u64> {
    let all = object(interface).children().iter().copied();
    all.filter(|c| matches!(object(*c).kind, Kind::Pipe(_))).collect()
}
unsafe extern "win64" fn interface(_: u64, _device: u64, index: u8) -> u64 {
    host().state().usb.interfaces.get(usize::from(index)).copied().unwrap_or(0)
}
unsafe extern "win64" fn pipe_count(_: u64, interface: u64) -> u8 {
    pipes(interface).len() as u8
}
fn pipe(handle: u64) -> &'static mut Pipe {
    match &mut object(handle).kind {
        Kind::Pipe(p) => p,
        _ => context::abandon("driver passed a handle of another kind as a pipe"),
    }
}
unsafe extern "win64" fn pipe_at(_: u64, interface: u64, index: u8, out: *mut u8) -> u64 {
    let Some(handle) = pipes(interface).get(usize::from(index)).copied() else { return 0 };
    if !out.is_null() {
        pipe_information(0, handle, out);
    }
    handle
}
unsafe extern "win64" fn pipe_input(_: u64, handle: u64) -> u8 {
    pipe(handle).endpoint >> 7
}
unsafe extern "win64" fn pipe_output(_: u64, handle: u64) -> u8 {
    1 - (pipe(handle).endpoint >> 7)
}
unsafe extern "win64" fn pipe_kind(_: u64, handle: u64) -> u32 {
    pipe(handle).kind
}
unsafe extern "win64" fn pipe_abort(_: u64, handle: u64, _request: u64, _options: u64) -> u32 {
    bus().abort(pipe(handle).endpoint);
    OK
}
unsafe extern "win64" fn pipe_information(_: u64, handle: u64, out: *mut u8) {
    {
        let p = pipe(handle);
        set(out, 4, u32::from(p.size));
        set(out, 8, p.endpoint);
        set(out, 9, p.interval);
        set(out, 0xa, 0u8);
        set(out, 0xc, p.kind);
        set(out, 0x10, 65536u32);
    }
}
unsafe extern "win64" fn pipe_wdm(_: u64, handle: u64) -> u64 {
    usb::pipe_handle(pipe(handle).endpoint)
}
/// Address and length of a memory object, cut to a part of it
unsafe fn span(handle: u64, part: *const u64) -> Option<(u64, usize)> {
    if handle == 0 {
        return Some((0, 0));
    }
    let Kind::Memory { data, bytes, .. } = object(handle).kind else { return None };
    if part.is_null() {
        return Some((data, bytes));
    }
    let (at, len) = (part.read() as usize, part.add(1).read() as usize);
    let len = if len == 0 { bytes.checked_sub(at)? } else { len };
    (at.checked_add(len)? <= bytes).then_some((data + at as u64, len))
}
unsafe extern "win64" fn format_control(
    _: u64, device: u64, handle: u64, setup: *const [u8; 8], memory: u64, part: *const u64,
) -> u32 {
    let Some((data, len)) = span(memory, part) else { return INVALID };
    let mut setup = setup.read_unaligned();
    setup[6..].copy_from_slice(&(len as u16).to_le_bytes());
    let r = request(handle);
    (r.kind, r.memory, r.target) = (3, memory, device);
    r.op = Some(Op { id: handle, what: What::Control(setup), data, len });
    OK
}
unsafe extern "win64" fn format_write(_: u64, own: u64, handle: u64, memory: u64, part: *const u64) -> u32 {
    let Some((data, len)) = span(memory, part) else { return INVALID };
    let r = request(handle);
    (r.kind, r.memory, r.target) = (5, memory, own);
    r.op = Some(Op { id: handle, what: What::Transfer(pipe(own).endpoint & 0x7f), data, len });
    OK
}
unsafe extern "win64" fn reader(_: u64, handle: u64, config: *const u8) -> u32 {
    let at = |i: usize| field::<u64>(config, i);
    pipe(handle).reader = Some([at(0x08), at(0x10), at(0x18), at(0x30), at(0x38)]);
    OK
}
unsafe fn read(handle: u64) {
    let p = pipe(handle);
    let Some([len, header, trailer, ..]) = p.reader.filter(|_| p.running) else { return };
    let bytes = (len + header + trailer) as usize;
    let data = memory::allocate(bytes) as u64;
    if data == 0 {
        return;
    }
    let kind = Kind::Memory { data, bytes, own: true };
    let Ok(own) = create(kind, core::ptr::null(), handle) else { return };
    p.memory = own;
    let what = What::Transfer(p.endpoint);
    bus().submit(Op { id: handle, what, data: data + header, len: len as usize });
}
unsafe fn received(context: &Context, handle: u64, status: u32, len: usize) {
    let p = pipe(handle);
    let own = core::mem::take(&mut p.memory);
    if let Some([.., run, argument]) = p.reader.filter(|_| status == 0) {
        context.at(DISPATCH, || call!(run, handle, own, len, argument));
    }
    if own != 0 {
        wdf::delete(own);
    }
    if status == 0 {
        read(handle);
    }
}
unsafe extern "win64" fn target_start(_: u64, handle: u64) -> u32 {
    if let Kind::Pipe(p) = &mut object(handle).kind {
        if !core::mem::replace(&mut p.running, true) {
            read(handle);
        }
    }
    OK
}
unsafe extern "win64" fn target_stop(_: u64, handle: u64, _action: u32) {
    if let Kind::Pipe(p) = &mut object(handle).kind {
        p.running = false;
        bus().forget(handle);
        let own = core::mem::take(&mut p.memory);
        if own != 0 {
            wdf::delete(own);
        }
    }
}

// ---- names and children --------------------------------------------------------------------------------------
unsafe extern "win64" fn init_property(
    _: u64, _init: u64, kind: u32, room: u32, out: *mut u8, used: *mut u32,
) -> u32 {
    device_property(kind, room, out, used)
}
pub(super) unsafe fn device_property(kind: u32, room: u32, out: *mut u8, used: *mut u32) -> u32 {
    let p = &host().device;
    if !usb::is(p) {
        if kind != 1 {
            return NOT_FOUND;
        }
        let text = alloc::format!("PCI\\VEN_{:04X}&DEV_{:04X}\0\0", p.vendor_id, p.device_id);
        return property_text(&text, room, out, used);
    }
    let text = match kind {
        // Hardware identifiers, compatible ones, and a description
        1 => usb::ids(&host().device).join("\0") + "\0\0",
        2 => "USB\\Class_E0&SubClass_01&Prot_01\0USB\\Class_E0\0\0".into(),
        0 => "Bluetooth Radio\0".into(),
        5 => "Bluetooth\0".into(),
        6 => "{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\0".into(),
        _ if super::trace::on() => {
            crate::serial_println!("NT driver: device property {} is unknown", kind);
            return NOT_FOUND;
        }
        _ => return NOT_FOUND,
    };
    property_text(&text, room, out, used)
}
unsafe fn property_text(text: &str, room: u32, out: *mut u8, used: *mut u32) -> u32 {
    let units: Vec<u16> = text.encode_utf16().collect();
    if !used.is_null() {
        used.write(units.len() as u32 * 2);
    }
    if out.is_null() || (room as usize) < units.len() * 2 {
        return 0xc000_0023; // STATUS_BUFFER_TOO_SMALL
    }
    out.copy_from_nonoverlapping(units.as_ptr().cast(), units.len() * 2);
    OK
}
unsafe extern "win64" fn child_init(_: u64, _parent: u64) -> u64 {
    create(Kind::Init { pnp: [0; 18], control: true }, core::ptr::null(), 0).unwrap_or(0)
}
unsafe extern "win64" fn reference(_: u64, handle: u64, _tag: u64, _line: u32, _file: u64) {
    wdf::hold(handle);
}
unsafe extern "win64" fn dereference(_: u64, handle: u64, _tag: u64, _line: u32, _file: u64) {
    wdf::let_go(handle);
}
extern "win64" fn nothing() -> u64 {
    0
}

pub(super) fn fill(t: &mut [usize]) {
    macro_rules! entries {
        ($($i:literal => $f:expr),* $(,)?) => { $(t[$i] = $f as *const () as usize;)* };
    }
    entries!(
        13 => list_create,
        14 => list_count,
        15 => list_add,
        16 => list_remove,
        17 => list_remove_at,
        18 => list_item,
        19 => list_first,
        32 => device_below,
        66 => nothing, // kind of device, characteristics and files
        70 => nothing,
        71 => nothing,
        72 => request_attributes,
        78 => nothing,
        137 => nothing,
        139 => nothing,
        155 => queue_stop,
        159 => none,
        164 => queue_purge_now,
        190 => send_others,
        191 => format_others,
        211 => nothing,
        228 => nothing,
        262 => nothing,
        277 => nothing,
        284 => nothing,
        285 => request_irp,
        335 => nothing,
        336 => nothing,
        337 => nothing,
        340 => format_urb,
        341 => pipe_information,
        342 => pipe_input,
        343 => pipe_output,
        344 => pipe_kind,
        351 => pipe_abort,
        433 => unknown,
        435 => nothing,
        29 => nothing, // state for the user interface
        68 => nothing,
        79 => refuse, // no program opens the device
        126 => init_property,
        129 => nothing, // filter: requests reach it from above anyway
        133 => nothing,
        153 => queue_state,
        154 => queue_start,
        158 => queue_take,
        160 => queue_look,
        161 => queue_take_found,
        165 => queue_purge,
        171 => target_start,
        172 => target_stop,
        205 => reference,
        206 => dereference,
        210 => child_init,
        212 => nothing,
        213 => nothing,
        214 => nothing,
        216 => nothing,
        217 => nothing,
        218 => nothing,
        247 => request_create,
        251 => request_format,
        253 => request_send,
        254 => request_status,
        256 => cancel_without,
        260 => request_routine,
        263 => request_complete,
        265 => request_complete_with,
        266 => request_parameters,
        267 => no_buffer,
        268 => no_buffer,
        269 => no_buffer,
        270 => no_buffer,
        275 => request_information,
        281 => request_forward,
        282 => request_queue,
        283 => request_again,
        322 => device_create,
        323 => device_information,
        324 => device_descriptor,
        329 => interface_count,
        330 => select,
        334 => format_control,
        345 => nothing,
        347 => format_write,
        350 => reader,
        353 => nothing,
        362 => interface,
        364 => pipe_count,
        365 => pipe_at,
        366 => pipe_wdm,
        392 => nothing,
        393 => cancel_with,
        395 => refuse,
    );
}
/// Start the thread that hands requests to the driver.
pub(super) fn begin() -> bool {
    kernel::spawn(present as *const () as u64, 0, 0)
}
