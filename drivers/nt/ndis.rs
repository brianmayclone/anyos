// SPDX-License-Identifier: MIT
//! NDIS 6 for miniport drivers of Ethernet adapters. One thread initializes
//! and controls the adapter, a second one runs its interrupts, deferred
//! calls, sending and returned buffers. Offsets are those of the 64-bit
//! Windows structures. The handles of driver and adapter are the same value,
//! because every device has its own copy of the driver.
use super::{
    context::{self, Context, Domain},
    interrupt::{self, Message},
    kernel,
    memory::{self, Run},
    objects,
    storport::{field, set},
};
use crate::{
    arch::x86::pad_host::DeviceMapping,
    drivers::{
        network,
        pci::{self, PciDevice},
    },
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

const QUEUE: usize = 512;
const PACKETS: usize = 256;
const DISPATCH: u8 = 2;
const DEVICE: u8 = 5;
const PENDING: u32 = 0x103;
const FAILURE: u32 = 0xc000_0001;
const NO_MEMORY: u32 = 0xc000_009a;
const UNSUPPORTED: u32 = 0xc000_00bb;
/// NDIS 6.30, as in Windows 8. Newer drivers reduce themselves to it.
const VERSION: u32 = 0x0006_001e;

/// Everything here belongs to the thread inside the gate.
#[derive(Default)]
struct State {
    driver: [u64; 24],
    driver_context: u64,
    options: [u64; 5],
    add_context: u64,
    adapter: u64,
    interrupt: [u64; 12],
    interrupt_context: u64,
    messages: Vec<Message>,
    table: Option<Run>,
    maps: Vec<DeviceMapping>,
    shared: Vec<Run>,
    calls: Vec<(u32, u64)>,
    returns: Vec<u64>,
    packets: Vec<usize>,
    answer: Option<u32>,
    value: Option<Run>,
    timers: Vec<Timer>,
    mac: [u8; 6],
    /// Device object, created when the driver asks for it
    object: u64,
}
struct Timer {
    key: u64,
    routine: u64,
    argument: u64,
    /// Due time in ms, or zero while it is not set
    due: u64,
    period: u32,
}
pub(super) struct Nic {
    pub(super) domain: Domain,
    /// Imports the WDI registration
    wifi: bool,
    device: PciDevice,
    /// Shown to the user, and tells Windows drivers from built-in ones
    name: String,
    values: UnsafeCell<Vec<(String, String)>>,
    state: UnsafeCell<State>,
    rx: Spinlock<VecDeque<Vec<u8>>>,
    tx: Spinlock<VecDeque<Vec<u8>>>,
    link: AtomicBool,
    running: AtomicBool,
    dropped: AtomicU32,
}
unsafe impl Sync for Nic {}
unsafe impl Send for Nic {}
static NICS: Spinlock<Vec<&'static Nic>> = Spinlock::new(Vec::new());

type Call1 = unsafe extern "win64" fn(u64) -> u32;
type Call2 = unsafe extern "win64" fn(u64, u64) -> u32;
type Call3 = unsafe extern "win64" fn(u64, u64, u64) -> u32;
type Call4 = unsafe extern "win64" fn(u64, u64, u64, u64) -> u32;
type Call5 = unsafe extern "win64" fn(u64, u64, u64, u64, u64) -> u32;
/// A handler as a function, or `None` when the driver has none.
fn routine<T: Copy>(address: u64) -> Option<T> {
    assert!(core::mem::size_of::<T>() == 8);
    (address != 0).then(|| unsafe { core::mem::transmute_copy(&address) })
}

impl Nic {
    #[allow(clippy::mut_from_ref)]
    fn state(&self) -> &mut State {
        unsafe { &mut *self.state.get() }
    }
    fn handle(&'static self) -> u64 {
        self as *const Nic as u64
    }
    unsafe fn of(handle: u64) -> &'static Nic {
        &*(handle as *const Nic)
    }
}

// ---- interface to the system --------------------------------------------------
struct Card(&'static Nic, [u8; 6]);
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
        self.0.link.load(Ordering::Acquire) && !self.0.domain.dead()
    }
    fn transmit(&mut self, packet: &[u8]) -> bool {
        if !(14..=1514).contains(&packet.len()) || !self.link_up() {
            return false;
        }
        let mut q = self.0.tx.lock();
        if q.len() >= QUEUE {
            return false;
        }
        q.push_back(packet.to_vec());
        drop(q);
        self.0.domain.line.wake();
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        out.extend(self.0.rx.lock().drain(..));
    }
    fn health(&self) -> Option<crate::net::health::ChipHealth> {
        Some(crate::net::health::ChipHealth {
            interrupts: self.0.domain.line.count.load(Ordering::Relaxed),
            unread: self.0.rx.lock().len() as u32,
            unsent: self.0.tx.lock().len() as u32,
            ..Default::default()
        })
    }
}
pub(super) fn quarantine(domain: &Domain) {
    let nic = NICS.lock().iter().copied().find(|n| core::ptr::eq(&n.domain, domain));
    if let Some(nic) = nic {
        nic.link.store(false, Ordering::Release);
        nic.tx.lock().clear();
    }
}

// ---- driver and adapter registration -------------------------------------------
unsafe extern "win64" fn register(
    _object: u64,
    _path: u64,
    context: u64,
    data: *const u8,
    handle: *mut u64,
) -> u32 {
    let Some(nic) = own() else { return FAILURE };
    if field::<u8>(data, 4) != 6 {
        crate::serial_println!("NT driver: NDIS {} is not supported", field::<u8>(data, 4));
        return 0xc001_0004; // NDIS_STATUS_BAD_VERSION
    }
    let s = nic.state();
    let bytes = usize::from(field::<u16>(data, 2)).min(core::mem::size_of_val(&s.driver));
    s.driver.as_mut_ptr().cast::<u8>().copy_from_nonoverlapping(data, bytes);
    s.driver_context = context;
    handle.write(nic.handle());
    match routine::<Call2>(s.driver[2]) {
        Some(options) => options(nic.handle(), context),
        None => 0,
    }
}
/// A Wi-Fi driver with the WDI interface. Its other routines are the same.
unsafe extern "win64" fn register_wdi(
    object: u64,
    path: u64,
    context: u64,
    data: *const u8,
    wifi: *const u8,
    handle: *mut u64,
) -> u32 {
    super::wdinic::registered(wifi);
    register(object, path, context, data, handle)
}
/// A Wi-Fi message as a request, its status and the length of the answer
pub(super) unsafe fn message(id: u16, buffer: *mut u8, input: u32, room: u32) -> (u32, u32) {
    let Some(nic) = own() else { return (FAILURE, 0) };
    let s = nic.state();
    s.answer = None;
    // Urgent requests have an entrance of their own, if the driver names one.
    let direct = id == super::wdisae::ANSWER && s.driver[17] != 0;
    let entrance = s.driver[if direct { 17 } else { 8 }];
    let sent = super::wdinic::command(entrance, s.adapter, id, buffer, input, room);
    let (p, mut status) = match sent {
        Ok(sent) => sent,
        Err(status) => return (status, 0),
    };
    if status == PENDING {
        if !context::wait(Some(10_000), || nic.state().answer.is_some()) {
            crate::serial_println!("NT driver: Wi-Fi message {} got no answer", id);
            return (PENDING, 0);
        }
        status = nic.state().answer.take().unwrap_or(FAILURE);
    }
    let bytes = field::<u32>(p, 0x3c);
    memory::free(p);
    (status, bytes)
}
unsafe extern "win64" fn set_options(handle: u64, data: *const u8) -> u32 {
    // Plug and play handlers. Others are accepted and stay unused.
    if field::<u8>(data, 0) == 0x92 {
        let s = Nic::of(handle).state();
        for i in 1..5 {
            s.options[i] = field(data, i * 8);
        }
    }
    0
}
unsafe extern "win64" fn set_attributes(handle: u64, data: *const u8) -> u32 {
    let s = Nic::of(handle).state();
    match field::<u8>(data, 0) {
        0xa4 => s.add_context = field(data, 8),
        0x9e => s.adapter = field(data, 8),
        0x9f => {
            s.mac = field(data, 0x7e);
            match field::<u32>(data, 8) {
                0 => {}
                16 => super::native::found(s.mac),
                _ => return UNSUPPORTED, // neither Ethernet nor Wi-Fi
            }
            link(Nic::of(handle), field(data, 0x38));
        }
        0xa1 => super::native::describe(data),
        // Offloads and other capabilities stay unused.
        _ => {}
    }
    0
}
fn link(nic: &Nic, state: u32) {
    // Unknown counts as connected: the adapter cannot tell.
    let up = state != 2;
    if nic.link.swap(up, Ordering::AcqRel) != up {
        crate::serial_println!("NT driver: link {}", if up { "up" } else { "down" });
    }
}
unsafe extern "win64" fn status(handle: u64, data: *const u8) {
    let (code, buffer, bytes): (u32, *const u8, u32) =
        (field(data, 0x14), field(data, 0x30), field(data, 0x38));
    if code == 0x4001_0017 && bytes >= 8 && !buffer.is_null() {
        link(Nic::of(handle), field(buffer, 4));
    }
    if code >> 16 == 0x4003 {
        let data = if buffer.is_null() { &[][..] } else { core::slice::from_raw_parts(buffer, bytes as usize) };
        super::native::reported(code, data);
    }
    // Reports of WDI drivers carry the number of the message.
    if code >> 16 == 0x4005 && !buffer.is_null() {
        let message = core::slice::from_raw_parts(buffer, bytes as usize).to_vec();
        let id = super::wdi::report(code as u16);
        super::wdf::host().state().cx.indications.push((id, message));
    }
}
unsafe extern "win64" fn remove(handle: u64) {
    crate::serial_println!("NT driver: driver gives up its device");
    Nic::of(handle).domain.stop();
}
fn own() -> Option<&'static Nic> {
    let domain = context::domain()?;
    NICS.lock().iter().copied().find(|n| core::ptr::eq(&n.domain, domain))
}

// ---- interrupts ------------------------------------------------------------------
unsafe extern "win64" fn register_interrupt(
    handle: u64,
    context: u64,
    data: *mut u8,
    out: *mut u64,
) -> u32 {
    let s = Nic::of(handle).state();
    s.interrupt_context = context;
    for (i, v) in s.interrupt.iter_mut().enumerate().take(10) {
        *v = field(data, i * 8);
    }
    let by_message = field::<u8>(data, 0x28) != 0 && !s.messages.is_empty();
    if by_message {
        let Some(table) = Run::new(4096) else { return NO_MEMORY };
        set(table.ptr, 0, DEVICE);
        set(table.ptr, 4, s.messages.len() as u32);
        for (i, m) in s.messages.iter().enumerate() {
            let entry = table.ptr.add(8 + i * 0x30);
            set(entry, 0x00, u64::from(m.address));
            set(entry, 0x08, 1u64);
            set(entry, 0x18, u32::from(m.vector));
            set(entry, 0x1c, u32::from(m.vector));
            set(entry, 0x20, DEVICE);
            set(entry, 0x24, 1u32);
        }
        set(data, 0x58, table.ptr as u64);
        s.table = Some(table);
    } else {
        // Zero marks the other kind for the service thread.
        s.interrupt[6] = 0;
    }
    set(data, 0x50, if by_message { 2u32 } else { 1u32 });
    out.write(handle);
    0
}
unsafe extern "win64" fn unregister_interrupt(handle: u64) {
    Nic::of(handle).state().interrupt = [0; 12];
}
unsafe extern "win64" fn queue_call(handle: u64, message: u32, _cpu: u64, context: u64) -> u32 {
    let nic = Nic::of(handle);
    let calls = &mut nic.state().calls;
    if calls.iter().any(|(m, _)| *m == message) {
        return 0;
    }
    calls.push((message, context));
    nic.domain.line.wake();
    1
}
unsafe extern "win64" fn with_interrupt(_: u64, _: u32, run: u64, argument: u64) -> u8 {
    let old = context::raise(DEVICE);
    let result = routine::<Call1>(run).map_or(0, |run| run(argument));
    context::lower(old);
    result as u8
}

// ---- hardware ----------------------------------------------------------------------
unsafe extern "win64" fn bus_data(h: u64, _: u32, at: u32, out: *mut u8, bytes: u32) -> u32 {
    objects::read_config(&Nic::of(h).device, at, out, bytes)
}
unsafe extern "win64" fn set_bus_data(h: u64, _: u32, at: u32, from: *const u8, bytes: u32) -> u32 {
    objects::write_config(&Nic::of(h).device, at, from, bytes)
}
/// Address registers as they read after writing ones: size and kind.
unsafe extern "win64" fn probed_bars(h: u64, out: *mut u32) -> u32 {
    let p = &Nic::of(h).device;
    for i in 0..6 {
        out.add(i).write(0);
    }
    for i in 0..6 {
        if let Some(bar) = pci::bar(p, i) {
            let mask = !(bar.bytes as u64 - 1);
            out.add(i).write(mask as u32 | p.bars[i] & if bar.io { 3 } else { 15 });
            if p.bars[i] & 7 == 4 {
                out.add(i + 1).write((mask >> 32) as u32);
            }
        }
    }
    0
}

// ---- timers -------------------------------------------------------------------------
fn now_ms() -> u64 {
    crate::arch::x86::pit::elapsed_100ns() / 10_000
}
unsafe extern "win64" fn init_timer(key: u64, h: u64, routine: u64, argument: u64) {
    let timers = &mut Nic::of(h).state().timers;
    timers.retain(|t| t.key != key);
    timers.push(Timer { key, routine, argument, due: 0, period: 0 });
}
fn arm(key: u64, ms: u32, period: u32) -> bool {
    let Some(nic) = own() else { return false };
    let Some(t) = nic.state().timers.iter_mut().find(|t| t.key == key) else { return false };
    let was = t.due != 0;
    t.due = now_ms() + u64::from(ms.max(1));
    t.period = period;
    was
}
extern "win64" fn set_timer(key: u64, ms: u32) {
    arm(key, ms, 0);
}
extern "win64" fn set_periodic(key: u64, ms: u32) {
    arm(key, ms, ms.max(1));
}
unsafe extern "win64" fn cancel_timer(key: u64, out: *mut u8) {
    let timer = own().and_then(|n| n.state().timers.iter_mut().find(|t| t.key == key));
    let was = timer.is_some_and(|t| {
        t.period = 0;
        core::mem::replace(&mut t.due, 0) != 0
    });
    if !out.is_null() {
        out.write(was.into());
    }
}
/// NDIS_OBJECT_HEADER, function, tag and context of a timer object
unsafe extern "win64" fn new_timer(h: u64, data: *const u8, out: *mut u64) -> u32 {
    let Some(p) = heap(16) else { return NO_MEMORY };
    set(p, 0, field::<u64>(data, 0x10));
    init_timer(p as u64, h, field(data, 0x08), field(data, 0x10));
    out.write(p as u64);
    0
}
unsafe extern "win64" fn set_timer_object(key: u64, due: i64, period: u32, argument: u64) -> u8 {
    let ms = if due < 0 { due.unsigned_abs().div_ceil(10_000) } else { 1 };
    if let Some(t) = own().and_then(|n| n.state().timers.iter_mut().find(|t| t.key == key)) {
        t.argument = if argument != 0 { argument } else { field(key as *const u8, 0) };
    }
    arm(key, ms.min(u32::MAX.into()) as u32, period).into()
}
unsafe extern "win64" fn cancel_timer_object(key: u64) -> u8 {
    let mut was = 0;
    cancel_timer(key, &mut was);
    was
}
unsafe extern "win64" fn free_timer(key: u64) {
    if let Some(nic) = own() {
        nic.state().timers.retain(|t| t.key != key);
    }
    memory::free(key as *mut u8);
}
unsafe fn run_timers(nic: &'static Nic, context: &Context) -> bool {
    let now = now_ms();
    let mut busy = false;
    let mut i = 0;
    while let Some(t) = nic.state().timers.get_mut(i) {
        i += 1;
        if t.due == 0 || t.due > now {
            continue;
        }
        t.due = if t.period != 0 { now + u64::from(t.period) } else { 0 };
        if let Some(run) = routine::<Call4>(t.routine) {
            let argument = t.argument;
            context.at(DISPATCH, || run(0, argument, 0, 0));
        }
        busy = true;
    }
    busy
}
unsafe extern "win64" fn map_io(out: *mut u64, handle: u64, address: u64, bytes: u32) -> u32 {
    let page = address & !4095;
    let span = (address - page + u64::from(bytes)).next_multiple_of(4096) as usize;
    let Some(map) = DeviceMapping::new(page, span) else { return NO_MEMORY };
    out.write(map.base() + (address - page));
    Nic::of(handle).state().maps.push(map);
    0
}
unsafe extern "win64" fn ports(out: *mut u64, _: u64, first: u32, _count: u32) -> u32 {
    out.write(first.into());
    0
}
unsafe extern "win64" fn shared(h: u64, bytes: u32, _: u8, va: *mut u64, pa: *mut u64) {
    va.write(0);
    pa.write(0);
    if let Some(run) = Run::new(bytes as usize) {
        va.write(run.ptr as u64);
        pa.write(run.physical());
        Nic::of(h).state().shared.push(run);
    }
}
unsafe extern "win64" fn free_shared(h: u64, _: u32, _: u8, va: u64, _: u64) {
    let runs = &mut Nic::of(h).state().shared;
    if let Some(i) = runs.iter().position(|r| r.ptr as u64 == va) {
        runs.swap_remove(i);
    }
}
/// Shared memory with its list of physical pieces, always one here
unsafe extern "win64" fn allocate_shared(h: u64, p: *mut u8, out: *mut u64) -> u32 {
    out.write(0);
    let bytes = field::<u32>(p, 0x20);
    let list: *mut u8 = field(p, 0x38);
    if bytes == 0 || list.is_null() || field::<u32>(p, 0x30) < 0x28 {
        return 0xc000_000d; // STATUS_INVALID_PARAMETER
    }
    let Some(run) = Run::new(bytes as usize) else { return NO_MEMORY };
    let address = run.ptr as u64;
    set(list, 0x00, 1u32);
    set(list, 0x10, run.physical());
    set(list, 0x18, bytes);
    set(p, 0x10, address);
    set(p, 0x28, address);
    out.write(address);
    Nic::of(h).state().shared.push(run);
    0
}
unsafe extern "win64" fn free_shared_handle(h: u64, address: u64) {
    free_shared(h, 0, 0, address, 0);
}
unsafe extern "win64" fn register_dma(handle: u64, data: *mut u8, out: *mut u64) -> u32 {
    // The handler for transfer lists stays with the handle.
    let Some(dma) = heap(16) else { return NO_MEMORY };
    set(dma, 0, field::<u64>(data, 0x10));
    set(dma, 8, handle);
    set(data, 0x20, 0x10 + 24 * 20u32);
    out.write(dma as u64);
    0
}
unsafe extern "win64" fn free_block(p: *mut u8) {
    memory::free(p);
}
fn heap(bytes: usize) -> Option<*mut u8> {
    let p = memory::allocate(bytes);
    (!p.is_null()).then_some(p)
}

/// Physical pieces of `length` bytes, starting `offset` bytes into a chain of
/// memory descriptors.
pub(super) unsafe fn pieces(mut mdl: *const u8, mut offset: usize, mut length: usize) -> Option<Vec<(u64, usize)>> {
    let mut out: Vec<(u64, usize)> = Vec::new();
    while length > 0 {
        if mdl.is_null() {
            return None;
        }
        let count = field::<u32>(mdl, 0x28) as usize;
        if offset < count {
            let mut at = field::<u64>(mdl, 0x18) + offset as u64;
            let mut left = (count - offset).min(length);
            length -= left;
            while left > 0 {
                let n = left.min(4096 - (at as usize & 4095));
                let physical = memory::physical(at)?;
                match out.last_mut() {
                    Some((start, bytes)) if *start + *bytes as u64 == physical => *bytes += n,
                    _ => out.push((physical, n)),
                }
                at += n as u64;
                left -= n;
            }
            offset = 0;
        } else {
            offset -= count;
        }
        mdl = field(mdl, 0);
    }
    Some(out)
}
/// The list starts with the memory descriptor, not with the frame. The driver
/// skips the offset itself.
unsafe extern "win64" fn transfer_list(dma: *const u8, buffer: *const u8, context: u64) -> u32 {
    let (mdl, offset, length) =
        (field(buffer, 0x08), field::<u32>(buffer, 0x10), field::<u32>(buffer, 0x18));
    let Some(list) = pieces(mdl, 0, offset as usize + length as usize) else { return FAILURE };
    let Some(p) = heap(16 + list.len() * 24) else { return NO_MEMORY };
    set(p, 0, list.len() as u32);
    for (i, (address, bytes)) in list.iter().enumerate() {
        set(p, 16 + i * 24, *address);
        set(p, 24 + i * 24, *bytes as u32);
    }
    let Some(run) = routine::<Call4>(field(dma, 0)) else { return FAILURE };
    let old = context::raise(DISPATCH);
    run(0, 0, p as u64, context);
    context::lower(old);
    0
}
unsafe extern "win64" fn free_transfer_list(_dma: u64, list: *mut u8, _buffer: u64) {
    memory::free(list);
}

// ---- memory and buffers ---------------------------------------------------------------
extern "win64" fn allocate(_: u64, bytes: u32, _tag: u32, _priority: u32) -> *mut u8 {
    memory::allocate(bytes as usize)
}
unsafe extern "win64" fn release(p: *mut u8, _bytes: u32, _flags: u32) {
    memory::free(p);
}
unsafe extern "win64" fn release_tagged(_: u64, p: *mut u8, _tag: u32) {
    memory::free(p);
}
pub(super) unsafe fn describe(mdl: *mut u8, address: u64, bytes: u32) {
    let pages = ((address & 4095) + u64::from(bytes)).div_ceil(4096) as usize;
    set(mdl, 0x08, (0x30 + pages * 8) as u16);
    set(mdl, 0x0a, 5u16); // mapped, nonpaged
    set(mdl, 0x18, address);
    set(mdl, 0x20, address & !4095);
    set(mdl, 0x28, bytes);
    set(mdl, 0x2c, (address & 4095) as u32);
    for i in 0..pages {
        let page = memory::physical((address & !4095) + i as u64 * 4096).unwrap_or(0);
        set(mdl, 0x30 + i * 8, page >> 12);
    }
}
unsafe extern "win64" fn allocate_mdl(_: u64, address: u64, bytes: u32) -> *mut u8 {
    let pages = ((address & 4095) + u64::from(bytes)).div_ceil(4096) as usize;
    let p = memory::allocate(0x30 + pages.max(1) * 8);
    if !p.is_null() {
        describe(p, address, bytes);
    }
    p
}
unsafe extern "win64" fn allocate_pool(_: u64, data: *const u8) -> *mut u8 {
    let p = memory::allocate(16);
    if !p.is_null() {
        p.copy_from_nonoverlapping(data, 16);
    }
    p
}
/// A buffer list and one buffer in a single block
const BUFFER: usize = 0x300;
const EXTRA: usize = 0x3c0;
pub(super) unsafe fn wire(p: *mut u8, pool: u64, mdl: *const u8, offset: u32, bytes: u64) {
    let b = p.add(BUFFER);
    set(p, 0x08, b as u64);
    set(p, 0x20, pool);
    fill_buffer(b, mdl, offset, bytes);
}
unsafe fn fill_buffer(b: *mut u8, mdl: *const u8, offset: u32, bytes: u64) {
    // The position within the chain as well as from its start
    let (mut current, mut inside) = (mdl, offset);
    while !current.is_null() && inside > 0 && inside >= field::<u32>(current, 0x28) {
        inside -= field::<u32>(current, 0x28);
        current = field(current, 0);
    }
    set(b, 0x08, current as u64);
    set(b, 0x10, inside);
    set(b, 0x18, bytes);
    set(b, 0x20, mdl as u64);
    set(b, 0x28, offset);
}
unsafe extern "win64" fn allocate_list(
    pool: u64,
    context: u16,
    fill: u16,
    mdl: *const u8,
    offset: u32,
    bytes: u64,
) -> *mut u8 {
    let extra = usize::from(context) + usize::from(fill);
    let p = memory::allocate(EXTRA + 16 + extra);
    if !p.is_null() {
        wire(p, pool, mdl, offset, bytes);
        if extra != 0 {
            let c = p.add(EXTRA);
            set(p, 0x10, c as u64);
            set(c, 8, extra as u16);
            set(c, 10, fill);
        }
    }
    p
}

// ---- data path ------------------------------------------------------------------------
unsafe extern "win64" fn received(h: u64, list: u64, _port: u32, _count: u32, flags: u32) {
    let nic = Nic::of(h);
    let wifi = super::wdf::host().state().native.present();
    let longest = if wifi { 8192 } else { 1518 };
    let mut p = list as *const u8;
    while !p.is_null() {
        let mut buffer: *const u8 = field(p, 0x08);
        while !buffer.is_null() {
            let length = field::<u32>(buffer, 0x18) as usize;
            let mut mdl: *const u8 = field(buffer, 0x08);
            let mut offset = field::<u32>(buffer, 0x10) as usize;
            // Frames the stack cannot take are counted and left out.
            if (14..=longest).contains(&length) {
                let mut frame = Vec::with_capacity(length);
                while !mdl.is_null() && frame.len() < length {
                    let count = field::<u32>(mdl, 0x28) as usize;
                    let n = count.saturating_sub(offset).min(length - frame.len());
                    let from = (field::<u64>(mdl, 0x18) + offset as u64) as *const u8;
                    frame.extend_from_slice(core::slice::from_raw_parts(from, n));
                    offset = 0;
                    mdl = field(mdl, 0);
                }
                if wifi {
                    if frame.len() == length {
                        super::native::received(&frame);
                    }
                    buffer = field(buffer, 0);
                    continue;
                }
                let mut q = nic.rx.lock();
                if frame.len() == length && q.len() < 2 * QUEUE {
                    q.push_back(frame);
                } else {
                    nic.dropped.fetch_add(1, Ordering::Relaxed);
                }
            } else {
                nic.dropped.fetch_add(1, Ordering::Relaxed);
            }
            buffer = field(buffer, 0);
        }
        p = field(p, 0);
    }
    // With the resources flag the driver keeps its buffers. Otherwise they
    // go back once it has left this call.
    if flags & 2 == 0 && list != 0 {
        nic.state().returns.push(list);
    }
}
unsafe extern "win64" fn sent(h: u64, list: u64, _flags: u32) {
    let packets = &mut Nic::of(h).state().packets;
    let wifi = &mut super::wdf::host().state().native;
    let mut p = list;
    while p != 0 {
        let next = field(p as *const u8, 0);
        packets.push(p as usize);
        wifi.sent = wifi.sent.saturating_sub(1);
        p = next;
    }
}
/// Packets are one page each: descriptions in the first half, data after it.
unsafe fn send(nic: &'static Nic) -> bool {
    let s = nic.state();
    let host = super::wdf::host();
    let wifi = host.state().native.present();
    let (mut first, mut last) = (0u64, core::ptr::null_mut::<u8>());
    while let Some(packet) = s.packets.pop() {
        let next = if wifi { host.radio.next(true) } else { nic.tx.lock().pop_front().map(|d| (d, false)) };
        let Some((data, handshake)) = next else {
            s.packets.push(packet);
            break;
        };
        let p = packet as *mut u8;
        p.write_bytes(0, 0x800);
        let bytes = data.len().max(if wifi { 0 } else { 60 });
        p.add(0x800).write_bytes(0, 60);
        p.add(0x800).copy_from_nonoverlapping(data.as_ptr(), data.len());
        let mdl = p.add(0x400);
        describe(mdl, p as u64 + 0x800, bytes as u32);
        wire(p, 0, mdl, 0, bytes as u64);
        // The sender. Drivers take packets with their own handle for theirs.
        set(p, 0x78, nic.handle() + 8);
        if wifi {
            super::native::attach(p, handshake);
        }
        if last.is_null() {
            first = p as u64;
        } else {
            set(last, 0, p as u64);
        }
        last = p;
    }
    if first == 0 {
        return false;
    }
    if let Some(run) = routine::<Call4>(s.driver[9]) {
        // The flag says that the caller is at DISPATCH_LEVEL.
        run(s.adapter, first, 0, 1);
    }
    true
}

/// One round of the service thread inside the gate
unsafe fn serve(nic: &'static Nic, context: &Context) -> bool {
    let s = nic.state();
    let mut busy = false;
    let own = s.interrupt_context;
    let mut later = [0u8; 8];
    if s.interrupt[6] != 0 {
        let pending = nic.domain.line.pending.swap(0, Ordering::AcqRel);
        for i in 0..4 {
            if pending & 1 << i != 0 {
                let run: Call4 = routine(s.interrupt[6]).unwrap();
                let p = later.as_mut_ptr();
                context.at(DEVICE, || run(own, i.into(), p as u64, p as u64 + 4));
                if later[0] != 0 {
                    queue_call(nic.handle(), i, 0, 0);
                }
                busy = true;
            }
        }
    } else if let Some(run) = routine::<Call3>(s.interrupt[1]) {
        let p = later.as_mut_ptr();
        context.at(DEVICE, || run(own, p as u64, p as u64 + 4));
        if later[0] != 0 {
            queue_call(nic.handle(), 0, 0, 0);
            busy = true;
        }
    }
    busy |= run_timers(nic, context);
    busy |= super::system::run_timers(&nic.domain, context);
    busy |= super::wdf::assist(&nic.domain, context);
    let host = super::wdf::host();
    if host.state().wdi.present() {
        busy |= super::wdinic::serve(host, context);
    }
    while let Some((dpc, a, b)) = nic.domain.call() {
        context.at(DISPATCH, || kernel::run_dpc(dpc, a, b));
        busy = true;
    }
    for (message, argument) in core::mem::take(&mut nic.state().calls) {
        // Receive limit of one call, and a flag for more
        let mut limit = [256u32, 0];
        let limit = limit.as_mut_ptr() as u64;
        let s = nic.state();
        context.at(DISPATCH, || {
            if s.interrupt[6] != 0 {
                if let Some(run) = routine::<Call5>(s.interrupt[7]) {
                    run(own, message.into(), argument, limit, 0);
                }
            } else if let Some(run) = routine::<Call4>(s.interrupt[2]) {
                run(own, argument, limit, 0);
            }
        });
        busy = true;
    }
    if nic.running.load(Ordering::Acquire) {
        busy |= context.at(DISPATCH, || send(nic));
    }
    for list in core::mem::take(&mut nic.state().returns) {
        let s = nic.state();
        if let Some(run) = routine::<Call3>(s.driver[10]) {
            context.at(DISPATCH, || run(s.adapter, list, 1));
        }
        busy = true;
    }
    busy
}
static SERVICE: Spinlock<Vec<&'static Nic>> = Spinlock::new(Vec::new());
extern "C" fn service() {
    let nic = SERVICE.lock().pop();
    if let Some(nic) = nic.filter(|_| memory::leave_low_memory()) {
        nic.domain.line.thread.store(scheduler::current_tid(), Ordering::Release);
        let context = Context::join(&nic.domain);
        let host = super::wdf::host();
        let mut idle = 0u32;
        while !nic.domain.dead() {
            let busy = unsafe { serve(nic, context) };
            let polled = nic.state().interrupt[6] == 0;
            nic.domain.exit();
            super::cx::deliver(host);
            if !nic.rx.lock().is_empty() {
                // Like a receive interrupt. No lock is held.
                crate::net::poll_rx();
            }
            idle = if busy { 0 } else { idle + 1 };
            if idle > 64 {
                context::pause(if polled { 1 } else { 10 });
            } else if idle > 0 {
                core::hint::spin_loop();
            }
            nic.domain.enter();
        }
        nic.domain.exit();
        context::leave();
    }
    scheduler::exit_current(0);
}

// ---- configuration and work -------------------------------------------------------------
unsafe extern "win64" fn open_configuration(data: *const u8, out: *mut u64) -> u32 {
    out.write(field(data, 8));
    if field::<u8>(data, 0) == 0 { FAILURE } else { 0 }
}
unsafe extern "win64" fn open_key(status: *mut u32, _: u64, _name: u64, out: *mut u64) {
    status.write(FAILURE);
    out.write(0);
}
unsafe extern "win64" fn read_value(
    status: *mut u32,
    out: *mut u64,
    _handle: u64,
    name: *const u8,
    kind: u32,
) {
    status.write(FAILURE);
    out.write(0);
    let Some(nic) = own() else { return };
    let n = usize::from(field::<u16>(name, 0)) / 2;
    let text = field::<*const u16>(name, 8);
    let same = |key: &str| {
        key.len() == n
            && key.bytes().enumerate().all(|(i, c)| {
                (text.add(i).read_unaligned() as u8).eq_ignore_ascii_case(&c)
            })
    };
    let Some((_, value)) = (*nic.values.get()).iter().find(|(key, _)| same(key)) else { return };
    let s = nic.state();
    if s.value.is_none() {
        s.value = Run::new(4096);
    }
    if let Some(run) = &s.value {
        set(run.ptr, 0, kind);
        // Integers are decimal, or hexadecimal on request. The rest is text.
        if kind < 2 {
            let base = if kind == 1 { 16 } else { 10 };
            let Ok(number) = u32::from_str_radix(value, base) else { return };
            set(run.ptr, 8, number);
        } else {
            let text = run.ptr.add(32);
            let mut n = 0;
            for c in value.encode_utf16().take(1000) {
                set(text, n, c);
                n += 2;
            }
            set(text, n, 0u32);
            set(run.ptr, 8, n as u16);
            set(run.ptr, 10, n as u16 + 2);
            set(run.ptr, 16, text as u64);
        }
        out.write(run.ptr as u64);
        status.write(0);
    }
}
/// Settings last until the driver ends.
unsafe extern "win64" fn write_value(status: *mut u32, _: u64, name: *const u8, value: *const u8) {
    let Some(nic) = own() else { return status.write(FAILURE) };
    let text = match field::<u32>(value, 0) {
        0 | 1 => alloc::format!("{}", field::<u32>(value, 8)),
        2 => objects::unicode(value.add(8)),
        _ => return status.write(UNSUPPORTED),
    };
    let name = objects::unicode(name);
    let values = &mut *nic.values.get();
    match values.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&name)) {
        Some((_, v)) => *v = text,
        None => values.push((name, text)),
    }
    status.write(0);
}
unsafe extern "win64" fn read_address(status: *mut u32, out: *mut u64, n: *mut u32, _: u64) {
    status.write(FAILURE);
    out.write(0);
    n.write(0);
}
unsafe extern "win64" fn init_string(out: *mut u8, text: *const u8) {
    let mut n = 0;
    while n < 1024 && *text.add(n) != 0 {
        n += 1;
    }
    let p = memory::allocate(n * 2 + 2);
    if p.is_null() {
        n = 0;
    }
    for i in 0..n {
        set(p, i * 2, u16::from(*text.add(i)));
    }
    set(out, 0, n as u16 * 2);
    set(out, 2, n as u16 * 2 + 2);
    set(out, 8, p as u64);
}
extern "win64" fn work_item(_: u64) -> *mut u8 {
    memory::allocate(16)
}
extern "win64" fn queue_work(item: u64, run: u64, argument: u64) {
    if !kernel::spawn(run, argument, item) {
        crate::serial_println!("NT driver: no thread for a work item");
    }
}
extern "win64" fn sleep(us: u32) {
    context::outside(|| context::pause(us.div_ceil(1000).max(1)));
}
unsafe extern "win64" fn answered(handle: u64, _request: u64, status: u32) {
    Nic::of(handle).state().answer = Some(status);
}
unsafe extern "win64" fn finished(handle: u64, status: u32) {
    Nic::of(handle).state().answer = Some(status);
}
/// The values are variable arguments. Only the first `count` mean something.
unsafe extern "win64" fn log_error(
    _: u64, code: u32, count: u32, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32, g: u32, i: u32, j: u32,
) {
    let all = [a, b, c, d, e, f, g, i, j];
    let values = &all[..all.len().min(count as usize)];
    crate::serial_println!("NT driver: event {:#x} ({}: {:x?})", code, count, values);
}
/// Physical, own and next lower device object. One object stands for all.
unsafe extern "win64" fn properties(
    h: u64,
    physical: *mut u64,
    own: *mut u64,
    next: *mut u64,
    _resources: *mut u64,
    _translated: *mut u64,
) {
    let s = Nic::of(h).state();
    if s.object == 0 {
        objects::new_device(0, 0, 0, 0x17, 0, 0, &mut s.object);
    }
    for out in [physical, own, next] {
        if !out.is_null() {
            out.write(s.object);
        }
    }
}
/// Control device for tools of the vendor. Nobody can open it yet, but
/// drivers keep data in its extension.
unsafe extern "win64" fn control_device(_: u64, _: u64, object: *mut u64, handle: *mut u64) -> u32 {
    let Some(p) = heap(4096) else { return NO_MEMORY };
    object.write(p as u64);
    handle.write(p as u64);
    0
}
extern "win64" fn control_extension(object: u64) -> u64 {
    object + 0x400
}
unsafe extern "win64" fn protocol(_context: u64, _data: u64, out: *mut u64) -> u32 {
    // Accepted, but no adapter will ever be bound to it.
    out.write(1);
    0
}
unsafe extern "win64" fn old_lock(_: u64, _write: u8, state: *mut u8) {
    state.add(2).write(context::raise(DISPATCH));
}
unsafe extern "win64" fn old_unlock(_: u64, state: *const u8) {
    context::lower(state.add(2).read());
}
unsafe extern "win64" fn clear(p: *mut u64) {
    p.write(0);
    p.add(1).write(0);
}
unsafe extern "win64" fn allocate_old(out: *mut *mut u8, bytes: u32, _tag: u32) -> u32 {
    let p = memory::allocate(bytes as usize);
    out.write(p);
    if p.is_null() { NO_MEMORY } else { 0 }
}
unsafe extern "win64" fn allocate_empty(pool: u64, context: u16, fill: u16) -> *mut u8 {
    allocate_list(pool, context, fill, core::ptr::null(), 0, 0)
}
unsafe extern "win64" fn routine_address(name: *const u8) -> u64 {
    let n = (usize::from(field::<u16>(name, 0)) / 2).min(64);
    let text = field::<*const u16>(name, 8);
    let ascii: String = (0..n).map(|i| text.add(i).read_unaligned() as u8 as char).collect();
    let found = find(&ascii);
    if found.is_none() {
        crate::serial_verbose_println!("NT driver: optional function {} absent", ascii);
    }
    found.map_or(0, |f| super::calls::follow_found(&ascii, f))
}
unsafe extern "win64" fn instance_name(out: *mut u8, _: u64) -> u32 {
    init_string(out, b"Network adapter\0".as_ptr());
    0
}
/// Move the start of the data back into room before it.
unsafe extern "win64" fn retreat(b: *mut u8, bytes: u32, _fill: u32, _allocate: u64) -> u32 {
    let (inside, offset) = (field::<u32>(b, 0x10), field::<u32>(b, 0x28));
    if inside < bytes || offset < bytes {
        return NO_MEMORY;
    }
    set(b, 0x10, inside - bytes);
    set(b, 0x28, offset - bytes);
    set(b, 0x18, field::<u32>(b, 0x18) + bytes);
    0
}
unsafe extern "win64" fn retreat_all(list: *const u8, bytes: u32, fill: u32, a: u64, _: u64) -> u32 {
    let mut b = field::<*mut u8>(list, 0x08);
    while !b.is_null() {
        let status = retreat(b, bytes, fill, a);
        if status != 0 {
            return status;
        }
        b = field(b, 0);
    }
    0
}
unsafe extern "win64" fn advance(b: *mut u8, bytes: u32, _free: u8, _: u64) {
    let mdl = field::<*const u8>(b, 0x20);
    let left = field::<u64>(b, 0x18).saturating_sub(bytes.into());
    fill_buffer(b, mdl, field::<u32>(b, 0x28) + bytes, left);
}
/// Packet data in one piece: in place if it lies so, else in the caller's room
unsafe extern "win64" fn data_buffer(
    b: *const u8,
    bytes: u32,
    room: *mut u8,
    align: u32,
    offset: u32,
) -> *mut u8 {
    if u64::from(bytes) > field::<u64>(b, 0x18) {
        return core::ptr::null_mut();
    }
    let mdl = field::<*const u8>(b, 0x08);
    let inside = field::<u32>(b, 0x10);
    if !mdl.is_null() && inside + bytes <= field::<u32>(mdl, 0x28) {
        let p = field::<u64>(mdl, 0x18) + u64::from(inside);
        if align < 2 || p % u64::from(align) == u64::from(offset) {
            return p as *mut u8;
        }
    }
    if !room.is_null() && gather(b, 0, room, bytes as usize) == bytes as usize {
        return room;
    }
    core::ptr::null_mut()
}
/// Copy from a position in the data. Returns the bytes that were there.
pub(super) unsafe fn gather(b: *const u8, from: usize, out: *mut u8, bytes: usize) -> usize {
    let bytes = bytes.min((field::<u64>(b, 0x18) as usize).saturating_sub(from));
    let mut mdl = field::<*const u8>(b, 0x20);
    let mut skip = field::<u32>(b, 0x28) as usize + from;
    let mut done = 0;
    while !mdl.is_null() && done < bytes {
        let n = field::<u32>(mdl, 0x28) as usize;
        if skip < n {
            let k = (n - skip).min(bytes - done);
            let source = (field::<u64>(mdl, 0x18) as *const u8).add(skip);
            out.add(done).copy_from_nonoverlapping(source, k);
            (done, skip) = (done + k, 0);
        } else {
            skip -= n;
        }
        mdl = field(mdl, 0);
    }
    done
}
unsafe extern "win64" fn copy_buffer(
    to: *mut u8,
    to_offset: u32,
    bytes: u32,
    from: *const u8,
    from_offset: u32,
    copied: *mut u32,
) -> u32 {
    copied.write(0);
    let room = (field::<u64>(to, 0x18) as usize).saturating_sub(to_offset as usize);
    let mut data = alloc::vec![0u8; (bytes as usize).min(room)];
    let n = gather(from, from_offset as usize, data.as_mut_ptr(), data.len());
    let mut mdl = field::<*const u8>(to, 0x20);
    let mut skip = (field::<u32>(to, 0x28) + to_offset) as usize;
    let mut done = 0;
    while !mdl.is_null() && done < n {
        let size = field::<u32>(mdl, 0x28) as usize;
        if skip < size {
            let k = (size - skip).min(n - done);
            let target = (field::<u64>(mdl, 0x18) as *mut u8).add(skip);
            target.copy_from_nonoverlapping(data.as_ptr().add(done), k);
            (done, skip) = (done + k, 0);
        } else {
            skip -= size;
        }
        mdl = field(mdl, 0);
    }
    copied.write(done as u32);
    0
}
unsafe extern "win64" fn allocate_buffer(pool: u64, mdl: *const u8, offset: u32, bytes: u64) -> *mut u8 {
    let b = memory::allocate(0x100);
    if !b.is_null() {
        set(b, 0x40, pool);
        fill_buffer(b, mdl, offset, bytes);
    }
    b
}
/// A buffer of a pool that was created with a data size: list entry,
/// description and data in one block, which `free_block` returns
unsafe extern "win64" fn allocate_filled(pool: u64) -> *mut u8 {
    let bytes = field::<u32>(pool as *const u8, 8);
    // Even unaligned data covers one more page only.
    let start = (0x100 + 0x30 + (bytes as usize / 4096 + 2) * 8).next_multiple_of(64);
    let b = memory::allocate(start + bytes as usize);
    if !b.is_null() {
        let mdl = b.add(0x100);
        describe(mdl, b as u64 + start as u64, bytes);
        set(b, 0x40, pool);
        fill_buffer(b, mdl, 0, bytes.into());
    }
    b
}
/// In how many pieces the data can lie in memory at most: one per page
unsafe extern "win64" fn piece_count(b: *const u8) -> u32 {
    let mut mdl = field::<*const u8>(b, 0x08);
    let mut inside = field::<u32>(b, 0x10);
    let mut left = field::<u64>(b, 0x18);
    let mut count = 0;
    while !mdl.is_null() && left > 0 {
        let n = u64::from(field::<u32>(mdl, 0x28).saturating_sub(inside)).min(left);
        if n > 0 {
            let first = field::<u64>(mdl, 0x18) + u64::from(inside);
            count += (((first & 4095) + n).div_ceil(4096)) as u32;
        }
        (left, inside) = (left - n, 0);
        mdl = field(mdl, 0);
    }
    count
}
/// The one processor that drivers see, with one core and one thread
unsafe extern "win64" fn processor_info(p: *mut u8) -> u32 {
    const NEED: usize = 0x30 + 64 * 16;
    if usize::from(field::<u16>(p, 2)) < NEED {
        return 0xc001_0016; // NDIS_STATUS_BUFFER_TOO_SHORT
    }
    let list = field::<*mut u8>(p, 0x28);
    p.add(4).write_bytes(0, NEED - 4);
    for at in [0x0c, 0x10, 0x14, 0x18, 0x20] {
        set(p, at, 1u32);
    }
    set(p, 0x28, list);
    if !list.is_null() {
        list.write(0);
    }
    0
}
extern "win64" fn processor_number(_index: u32) -> u32 {
    0
}
/// Point an entry of the message table to one of the messages, or mask it.
unsafe extern "win64" fn configure_message(handle: u64, p: *const u8) -> u32 {
    let nic = Nic::of(handle);
    let (entry, message) = (field::<u32>(p, 8), field::<u32>(p, 12));
    let message = nic.state().messages.get(message as usize);
    let done = match field::<u32>(p, 4) {
        0 => message.is_some_and(|m| interrupt::route(&nic.device, entry, Some(m), None)),
        1 => interrupt::route(&nic.device, entry, None, Some(true)),
        2 => interrupt::route(&nic.device, entry, None, Some(false)),
        _ => false,
    };
    if done { 0 } else { FAILURE }
}
unsafe extern "win64" fn uptime(out: *mut u64) {
    out.write(now_ms());
}
unsafe extern "win64" fn new_port(_: u64, port: *mut u8) -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    set(port, 4, NEXT.fetch_add(1, Ordering::Relaxed));
    0
}
extern "win64" fn cache_line() -> u32 {
    64
}
extern "win64" fn failure() -> u32 {
    FAILURE
}
unsafe extern "win64" fn read_lock(_: u64, state: *mut u8, _: u8) {
    state.write(context::raise(DISPATCH));
}
unsafe extern "win64" fn unlock(_: u64, state: *mut u8) {
    context::lower(state.read());
}
/// A table with one processor, or the size it needs
unsafe fn table(out: *mut u8, size: *mut u64, need: usize, fill: impl FnOnce(*mut u8)) -> u32 {
    let room = size.read();
    size.write(need as u64);
    if out.is_null() || room < need as u64 {
        return 0xc001_0016; // NDIS_STATUS_BUFFER_TOO_SHORT
    }
    out.write_bytes(0, need);
    fill(out);
    0
}
unsafe extern "win64" fn processor_table(_: u64, out: *mut u8, size: *mut u64) -> u32 {
    table(out, size, 0x28 + 0x14, |p| {
        set(p, 0x00, 0x0028_0180u32);
        for at in [0x08, 0x0c, 0x10, 0x14, 0x18] {
            set(p, at, 1u32);
        }
        // Offset, number and size of the entries
        set(p, 0x1c, 0x28u32);
        set(p, 0x20, 1u32);
        set(p, 0x24, 0x14u32);
    })
}
unsafe extern "win64" fn receive_processors(_: u64, out: *mut u8, size: *mut u64) -> u32 {
    table(out, size, 0x28 + 8, |p| {
        set(p, 0x00, 0x0028_02b1u32);
        set(p, 0x0c, 1u32);
        set(p, 0x14, 0x28u32);
        set(p, 0x18, 1u32);
        set(p, 0x1c, 8u32);
        // The nearest processors come first.
        set(p, 0x24, 1u32);
    })
}
/// Wi-Fi drivers need the version of the reported Windows build. Others work
/// with the older one and leave out offloads that anyOS lacks.
extern "win64" fn version() -> u32 {
    match own() {
        Some(nic) if nic.wifi => 0x0006_0053,
        _ => VERSION,
    }
}
extern "win64" fn nothing() -> u64 {
    0
}
extern "win64" fn refuse() -> u32 {
    UNSUPPORTED
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "NdisMRegisterMiniportDriver" => register as *const () as usize,
        "NdisMRegisterWdiMiniportDriver" => register_wdi as *const () as usize,
        "NdisMDeregisterWdiMiniportDriver" => nothing as *const () as usize,
        "NdisSetOptionalHandlers" => set_options as *const () as usize,
        "NdisMSetMiniportAttributes" => set_attributes as *const () as usize,
        "NdisMIndicateStatusEx" => status as *const () as usize,
        "NdisMRemoveMiniport" => remove as *const () as usize,
        "NdisMRegisterInterruptEx" => register_interrupt as *const () as usize,
        "NdisMDeregisterInterruptEx" => unregister_interrupt as *const () as usize,
        "NdisMQueueDpcEx" => queue_call as *const () as usize,
        "NdisMSynchronizeWithInterruptEx" => with_interrupt as *const () as usize,
        "NdisMGetBusData" => bus_data as *const () as usize,
        "NdisMSetBusData" => set_bus_data as *const () as usize,
        "NdisMQueryProbedBars" => probed_bars as *const () as usize,
        "NdisMQueryAdapterInstanceName" => instance_name as *const () as usize,
        "NdisMInitializeTimer" => init_timer as *const () as usize,
        "NdisSetTimer" => set_timer as *const () as usize,
        "NdisMSetPeriodicTimer" => set_periodic as *const () as usize,
        "NdisMCancelTimer" => cancel_timer as *const () as usize,
        "NdisAllocateTimerObject" => new_timer as *const () as usize,
        "NdisSetTimerObject" | "NdisSetCoalescableTimerObject" => {
            set_timer_object as *const () as usize
        }
        "NdisCancelTimerObject" => cancel_timer_object as *const () as usize,
        "NdisFreeTimerObject" => free_timer as *const () as usize,
        "NdisInitializeReadWriteLock" => clear as *const () as usize,
        "NdisAcquireReadWriteLock" => old_lock as *const () as usize,
        "NdisReleaseReadWriteLock" => old_unlock as *const () as usize,
        "NdisAllocateMemoryWithTag" => allocate_old as *const () as usize,
        "NdisAllocateNetBufferList" => allocate_empty as *const () as usize,
        "NdisGetRoutineAddress" => routine_address as *const () as usize,
        "NdisRetreatNetBufferDataStart" => retreat as *const () as usize,
        "NdisRetreatNetBufferListDataStart" => retreat_all as *const () as usize,
        "NdisAdvanceNetBufferDataStart" => advance as *const () as usize,
        "NdisGetDataBuffer" => data_buffer as *const () as usize,
        "NdisCopyFromNetBufferToNetBuffer" => copy_buffer as *const () as usize,
        "NdisAllocateNetBufferPool" => allocate_pool as *const () as usize,
        "NdisAllocateNetBuffer" => allocate_buffer as *const () as usize,
        "NdisAllocateNetBufferMdlAndData" => allocate_filled as *const () as usize,
        "NdisQueryNetBufferPhysicalCount" => piece_count as *const () as usize,
        "NdisMConfigMSIXTableEntry" => configure_message as *const () as usize,
        "NdisSystemActiveProcessorCount" => kernel::processors as *const () as usize,
        "NdisCurrentProcessorIndex" | "NdisProcessorIndexToNumber" => processor_number as *const () as usize,
        "NdisGetProcessorInformation" => processor_info as *const () as usize,
        "NdisSystemProcessorCount" => kernel::processors as *const () as usize,
        "NdisFreeNetBufferPool" | "NdisFreeNetBuffer" => free_block as *const () as usize,
        "NdisWriteConfiguration" => write_value as *const () as usize,
        "NdisGetSystemUpTimeEx" => uptime as *const () as usize,
        "NdisMAllocatePort" => new_port as *const () as usize,
        "NdisMGetDmaAlignment" | "NdisGetSharedDataAlignment" => cache_line as *const () as usize,
        "NdisGroupMaxProcessorCount" => kernel::processors as *const () as usize,
        // The event log has no reader, and no protocol asks for events.
        "NdisWriteEventLogEntry" | "NdisMNetPnPEvent" | "NdisMFreePort" => {
            nothing as *const () as usize
        }
        "NdisMPauseComplete" | "NdisMRestartComplete" => finished as *const () as usize,
        "NdisMDirectOidRequestComplete" => answered as *const () as usize,
        "NdisMAllocateSharedMemoryAsync" => failure as *const () as usize,
        "NdisMMapIoSpace" => map_io as *const () as usize,
        "NdisMRegisterIoPortRange" => ports as *const () as usize,
        "NdisAllocateSharedMemory" => allocate_shared as *const () as usize,
        "NdisFreeSharedMemory" => free_shared_handle as *const () as usize,
        "NdisMAllocateSharedMemory" => shared as *const () as usize,
        "NdisMFreeSharedMemory" => free_shared as *const () as usize,
        "NdisMRegisterScatterGatherDma" => register_dma as *const () as usize,
        "NdisMAllocateNetBufferSGList" => transfer_list as *const () as usize,
        "NdisMFreeNetBufferSGList" => free_transfer_list as *const () as usize,
        "NdisAllocateMemoryWithTagPriority" => allocate as *const () as usize,
        "NdisFreeMemory" => release as *const () as usize,
        "NdisFreeMemoryWithTagPriority" => release_tagged as *const () as usize,
        "NdisAllocateMdl" => allocate_mdl as *const () as usize,
        "NdisAllocateNetBufferListPool" => allocate_pool as *const () as usize,
        "NdisAllocateNetBufferAndNetBufferList" => allocate_list as *const () as usize,
        "NdisFreeMdl"
        | "NdisFreeNetBufferList"
        | "NdisFreeNetBufferListPool"
        | "NdisFreeIoWorkItem"
        | "NdisMDeregisterScatterGatherDma" => free_block as *const () as usize,
        "NdisMIndicateReceiveNetBufferLists" => received as *const () as usize,
        "NdisMSendNetBufferListsComplete" => sent as *const () as usize,
        "NdisMOidRequestComplete" => answered as *const () as usize,
        "NdisOpenConfigurationEx" => open_configuration as *const () as usize,
        "NdisOpenConfigurationKeyByName" => open_key as *const () as usize,
        "NdisReadConfiguration" => read_value as *const () as usize,
        "NdisReadNetworkAddress" => read_address as *const () as usize,
        "NdisInitializeString" => init_string as *const () as usize,
        "NdisAllocateIoWorkItem" => work_item as *const () as usize,
        "NdisQueueIoWorkItem" => queue_work as *const () as usize,
        "NdisMSleep" => sleep as *const () as usize,
        "NdisWriteErrorLogEntry" => log_error as *const () as usize,
        "NdisMGetDeviceProperty" => properties as *const () as usize,
        "NdisRegisterDeviceEx" => control_device as *const () as usize,
        "NdisGetDeviceReservedExtension" => control_extension as *const () as usize,
        "NdisRegisterProtocolDriver" => protocol as *const () as usize,
        "NdisInitializeEvent" => kernel::init_event as *const () as usize,
        "NdisSetEvent" => kernel::set_event as *const () as usize,
        "NdisResetEvent" => kernel::reset_event as *const () as usize,
        "NdisWaitEvent" => kernel::wait_event as *const () as usize,
        "NdisAllocateRWLock" => work_item as *const () as usize,
        "NdisFreeRWLock" => free_block as *const () as usize,
        "NdisAcquireRWLockRead" | "NdisAcquireRWLockWrite" => read_lock as *const () as usize,
        "NdisReleaseRWLock" => unlock as *const () as usize,
        "NdisGetProcessorInformationEx" => processor_table as *const () as usize,
        "NdisGetRssProcessorInformation" => receive_processors as *const () as usize,
        "NdisGroupActiveProcessorCount" => kernel::processors as *const () as usize,
        "NdisProcessorNumberToIndex" => return kernel::find("KeGetProcessorIndexFromNumber"),
        "NdisGetVersion" => version as *const () as usize,
        // Nothing to undo: the system frees these with the device.
        "NdisMDeregisterMiniportDriver"
        | "NdisMDeregisterIoPortRange"
        | "NdisMUnmapIoSpace"
        | "NdisCloseConfiguration"
        | "NdisDeregisterDeviceEx"
        | "NdisDeregisterProtocolDriver"
        | "NdisFreeCloneNetBufferList"
        // No clone and no polling interface: drivers go without.
        | "NdisAllocateCloneNetBufferList"
        | "NdisDeregisterPoll"
        | "NdisRequestPoll"
        | "NdisSetPollAffinity"
        | "NdisMIdleNotificationComplete"
        | "NdisMIdleNotificationConfirm"
        // Resets run on the control thread, which waits for the driver itself.
        | "NdisMResetComplete"
        | "NdisMResetMiniport"
        // Reached only through a bound protocol
        | "NdisReturnNetBufferLists"
        | "NdisSendNetBufferLists" => nothing as *const () as usize,
        // No virtual functions
        "NdisMEnableVirtualization"
        | "NdisMGetVirtualFunctionBusData"
        | "NdisMGetVirtualFunctionLocation"
        | "NdisMSetVirtualFunctionBusData"
        | "NdisRegisterPoll" | "NdisOpenAdapterEx" | "NdisCloseAdapterEx" | "NdisOidRequest" => {
            refuse as *const () as usize
        }
        _ => return None,
    };
    Some(f as u64)
}

// ---- adapter life ------------------------------------------------------------------------
/// Before DriverEntry, because the driver registers itself there.
pub(super) fn prepare(
    device: &PciDevice,
    service: &str,
    values: &[(String, String)],
    wifi: bool,
) -> &'static Nic {
    let nic: &'static Nic = Box::leak(Box::new(Nic {
        domain: Domain::new(),
        wifi,
        device: device.clone(),
        name: alloc::format!("Windows: {}", service),
        values: UnsafeCell::new(values.to_vec()),
        state: UnsafeCell::new(State::default()),
        rx: Spinlock::new(VecDeque::new()),
        tx: Spinlock::new(VecDeque::new()),
        link: AtomicBool::new(false),
        running: AtomicBool::new(false),
        dropped: AtomicU32::new(0),
    }));
    NICS.lock().push(nic);
    nic
}

/// Set or query one value of the adapter.
/// Hand a request to the driver and wait for its end.
pub(super) unsafe fn submit(p: *mut u8) -> u32 {
    let Some(nic) = own() else { return FAILURE };
    let s = nic.state();
    let Some(run) = routine::<Call2>(s.driver[8]) else { return UNSUPPORTED };
    s.answer = None;
    let status = run(s.adapter, p as u64);
    if status != PENDING {
        return status;
    }
    if !context::wait(Some(10_000), || nic.state().answer.is_some()) {
        return PENDING;
    }
    nic.state().answer.take().unwrap_or(FAILURE)
}
unsafe fn request(nic: &'static Nic, id: u32, data: &mut [u8], write: bool) -> Result<(), u32> {
    let s = nic.state();
    let run: Call2 = routine(s.driver[8]).ok_or(UNSUPPORTED)?;
    let page = Run::new(4096).ok_or(NO_MEMORY)?;
    let (p, buffer) = (page.ptr, page.ptr.add(2048));
    let n = data.len().min(2048);
    buffer.copy_from_nonoverlapping(data.as_ptr(), n);
    set(p, 0x00, 0x00f0_0196u32);
    set(p, 0x04, u32::from(write));
    set(p, 0x20, id);
    set(p, 0x28, buffer as u64);
    set(p, 0x30, n as u32);
    s.answer = None;
    let mut status = run(s.adapter, p as u64);
    if status == PENDING {
        if !context::wait(Some(5000), || nic.state().answer.is_some()) {
            core::mem::forget(page); // the driver may still use it
            return Err(PENDING);
        }
        status = nic.state().answer.take().unwrap_or(FAILURE);
    }
    if status != 0 {
        return Err(status);
    }
    data[..n].copy_from_slice(core::slice::from_raw_parts(buffer, n));
    Ok(())
}

/// Runs on the control thread after DriverEntry, inside the gate.
pub(super) fn control(nic: &'static Nic) -> String {
    match unsafe { start(nic) } {
        Err(why) => why,
        Ok(()) => {
            let mut rounds = 0u32;
            let host = super::wdf::host();
            while (host.state().wdi.present() || host.state().native.present()) && !nic.domain.dead() {
                unsafe { super::wdi::control(host) };
                context::outside(|| context::pause(5));
            }
            while !nic.domain.dead() {
                context::outside(|| context::pause(1000));
                rounds += 1;
                let s = nic.state();
                if rounds % 4 != 0 || nic.domain.dead() {
                    continue;
                }
                // The driver decides whether its device hangs.
                let hangs = routine::<Call1>(s.driver[12])
                    .is_some_and(|run| unsafe { run(s.adapter) } as u8 != 0);
                if hangs {
                    crate::serial_println!("NT driver: resetting the adapter");
                    let mut again = 0u64;
                    if let Some(run) = routine::<Call2>(s.driver[13]) {
                        unsafe { run(s.adapter, &mut again as *mut u64 as u64) };
                    }
                }
            }
            "device stopped".into()
        }
    }
}

/// Plug and play request packet with one stack location
struct Irp(Run);
const STACK: usize = 0x100;
impl Irp {
    unsafe fn new(minor: u8) -> Option<Self> {
        let run = Run::new(4096)?;
        set(run.ptr, 0x00, 6u16);
        set(run.ptr, 0x02, 0x118u16);
        set(run.ptr, 0x42, 1u8);
        set(run.ptr, 0x43, 1u8);
        set(run.ptr, 0xb8, run.ptr as u64 + STACK as u64);
        set(run.ptr, STACK, 0x1bu8);
        set(run.ptr, STACK + 1, minor);
        Some(Self(run))
    }
}
/// Ask the driver which resources it wants. It may change the number of
/// messages, and replaces the list in the packet then.
unsafe fn filter_resources(nic: &'static Nic, offered: usize) -> Result<usize, String> {
    let s = nic.state();
    let Some(run) = routine::<Call2>(s.options[3]) else { return Ok(offered) };
    let p = &nic.device;
    let bars: Vec<_> = (0..6).filter_map(|i| pci::bar(p, i)).collect();
    let count = bars.len() + offered.max(1);
    let list = heap(0x28 + count * 32).ok_or("not enough memory")?;
    set(list, 0x00, (0x28 + count * 32) as u32);
    set(list, 0x04, 5u32);
    set(list, 0x08, u32::from(p.bus));
    set(list, 0x0c, u32::from(p.device) | u32::from(p.function) << 5);
    set(list, 0x1c, 1u32);
    set(list, 0x20, 0x0001_0001u32);
    set(list, 0x24, count as u32);
    for i in 0..count {
        let e = list.add(0x28 + i * 32);
        if let Some(bar) = bars.get(i) {
            set(e, 0x01, if bar.io { 1u8 } else { 3 });
            set(e, 0x02, 1u8);
            set(e, 0x04, u16::from(bar.io));
            set(e, 0x08, bar.bytes as u32);
            set(e, 0x0c, bar.bytes as u32);
            set(e, 0x10, bar.base);
            set(e, 0x18, bar.base + bar.bytes as u64 - 1);
        } else {
            set(e, 0x01, 2u8);
            set(e, 0x02, 1u8);
            // Message and latched, or a shared line
            set(e, 0x04, if offered > 0 { 3u16 } else { 0 });
            let vector = if offered > 0 { 0xffff_fffe } else { u32::from(p.interrupt_line) };
            set(e, 0x08, vector);
            set(e, 0x0c, vector);
            set(e, 0x18, 1u64);
        }
    }
    let irp = Irp::new(0x0d).ok_or("not enough memory")?;
    set(irp.0.ptr, STACK + 0x08, list as u64);
    set(irp.0.ptr, 0x38, list as u64);
    let status = run(s.add_context, irp.0.ptr as u64);
    if status != 0 {
        return Err(alloc::format!("driver refused the choice of resources with {:#x}", status));
    }
    let list: *mut u8 = field(irp.0.ptr, 0x38);
    let mut messages = 0;
    if !list.is_null() {
        for i in 0..field::<u32>(list, 0x24).min(256) as usize {
            let e = list.add(0x28 + i * 32);
            let message = field::<u8>(e, 1) == 2 && field::<u16>(e, 4) & 2 != 0;
            messages += usize::from(message);
        }
        memory::free(list);
    }
    Ok(messages.min(offered))
}

/// Resource list with one entry per address range and interrupt
pub(super) unsafe fn resources(list: *mut u8, p: &PciDevice, messages: &[Message]) -> usize {
    set(list, 0, 0x0001_0001u32);
    let mut n = 0;
    let mut add = |kind: u8, flags: u16, start: u64, bytes: u32| {
        let e = list.add(8 + n * 20);
        set(e, 0, kind);
        set(e, 2, flags);
        set(e, 4, start);
        set(e, 12, bytes);
        n += 1;
        set(list, 4, n as u32);
    };
    for i in 0..6 {
        if let Some(bar) = pci::bar(p, i) {
            crate::serial_println!("NT driver: range {} at {:#x}, {:#x} bytes", i, bar.base, bar.bytes);
            // Graphics cards have ranges beyond 4 GiB, coded in larger units.
            let Some((kind, flags, units)) = super::rtl::range(bar.bytes as u64) else { continue };
            // Drivers of Intel tell the picture memory from the registers by this.
            let prefetchable = if p.bars[i] & 8 != 0 { 4 } else { 0 };
            match bar.io {
                // Ports with positive decoding
                true => add(1, 0x21, bar.base, units),
                false => add(kind, flags | prefetchable, bar.base, units),
            }
        }
    }
    if messages.is_empty() {
        add(2, 0, u64::from(p.interrupt_line) << 32 | u64::from(DEVICE), 1);
    }
    for m in messages {
        // Level and vector, then the processor mask
        add(2, 3, u64::from(m.vector) << 32 | u64::from(DEVICE), 1);
    }
    n
}

unsafe fn start(nic: &'static Nic) -> Result<(), String> {
    let s = nic.state();
    if s.driver[3] == 0 && !super::wdf::host().state().wdi.present() {
        return Err("driver registered no NDIS miniport".into());
    }
    let p = &nic.device;
    pci::bus_master(p, true);
    for _ in 0..PACKETS {
        let Some(run) = Run::new(4096) else { break };
        s.packets.push(run.ptr as usize);
        core::mem::forget(run);
    }
    if s.packets.is_empty() {
        return Err("not enough memory".into());
    }
    if let Some(add) = routine::<Call2>(s.options[1]) {
        let status = add(nic.handle(), s.driver_context);
        if status != 0 {
            return Err(alloc::format!("driver refused the device with {:#x}", status));
        }
    }
    let wanted = filter_resources(nic, interrupt::available(p))?;
    if wanted > 0 {
        if let Some((messages, map)) = interrupt::enable(p, &nic.domain.line, wanted) {
            s.messages = messages;
            s.maps.extend(map);
        }
    }
    // Resources: a counted list of 20 byte entries
    let page = Run::new(4096).ok_or("not enough memory")?;
    let list = page.ptr.add(256);
    let n = resources(list, p, &s.messages);
    if let Some(run) = routine::<Call2>(s.options[4]) {
        // The same list once more, with the bus in front
        let all = page.ptr.add(2048);
        set(all, 0, 1u32);
        set(all, 4, 5u32);
        set(all, 8, u32::from(p.bus));
        all.add(12).copy_from_nonoverlapping(list, 8 + n * 20);
        let irp = Irp::new(0).ok_or("not enough memory")?;
        set(irp.0.ptr, STACK + 0x08, all as u64);
        set(irp.0.ptr, STACK + 0x10, all as u64);
        let status = run(s.add_context, irp.0.ptr as u64);
        if status != 0 {
            return Err(alloc::format!("driver refused its resources with {:#x}", status));
        }
    }
    let parameters = page.ptr;
    set(parameters, 0, 0x0040_0181u32);
    set(parameters, 0x08, list as u64);
    set(parameters, 0x18, s.add_context);
    set(parameters, 0x20, 1u32);
    SERVICE.lock().push(nic);
    if scheduler::spawn_worker(service, context::DRIVERS, "nt_ndis") == 0 {
        SERVICE.lock().retain(|n| !core::ptr::eq(*n, nic));
        return Err("no thread for the adapter".into());
    }
    let host = super::wdf::host();
    if host.state().wdi.present() {
        let handle = nic.handle();
        let context = s.driver_context;
        let attributes = |a: *const u8| {
            set_attributes(handle, a);
        };
        let result = super::wdinic::start(host, handle, context, parameters as u64, attributes);
        core::mem::forget(page);
        if result.is_err() {
            nic.domain.stop();
        }
        return result;
    }
    let begin: Call3 = routine(s.driver[3]).unwrap();
    let status = begin(nic.handle(), s.driver_context, parameters as u64);
    core::mem::forget(page);
    if status != 0 {
        nic.domain.stop();
        return Err(alloc::format!("driver could not initialize the device ({:#x})", status));
    }
    if let Some(run) = routine::<Call2>(nic.state().driver[7]) {
        let page = Run::new(4096).ok_or("not enough memory")?;
        set(page.ptr, 0, 0x0018_0193u32);
        nic.state().answer = None;
        let mut status = run(nic.state().adapter, page.ptr as u64);
        if status == PENDING {
            context::wait(Some(3000), || nic.state().answer.is_some());
            status = nic.state().answer.take().unwrap_or(0);
        }
        if status != 0 {
            nic.domain.stop();
            return Err(alloc::format!("adapter did not start ({:#x})", status));
        }
    }
    if host.state().native.present() {
        let result = super::native::start(host);
        nic.running.store(result.is_ok(), Ordering::Release);
        if result.is_err() {
            nic.domain.stop();
        }
        return result;
    }
    // Own address, all multicast, broadcast
    let mut filter = 0x0du32.to_le_bytes();
    if let Err(code) = request(nic, 0x0001_010e, &mut filter, true) {
        nic.domain.stop();
        return Err(alloc::format!("adapter refused the packet filter ({:#x})", code));
    }
    let mac = nic.state().mac;
    nic.running.store(true, Ordering::Release);
    network::register(Box::new(Card(nic, mac)));
    crate::serial_println!("NT driver: network adapter ready");
    super::running();
    Ok(())
}
