// SPDX-License-Identifier: MIT
//! Kernel-mode driver framework (KMDF) for PCI function drivers. A driver
//! binds to a table of functions and refers to entries by number. An entry
//! that anyOS lacks stops the driver and names its number.
//!
//! The behaviour follows Microsoft's published framework source (MIT). The
//! class extensions for network adapters and Wi-Fi are in `cx.rs`.
pub(super) use super::wdfio::setting;
use super::{
    context::{self, Context, Domain},
    cx,
    interrupt::{self, Message},
    kernel,
    memory::{self, Run},
    ndis, objects, usb, wdfusb, wdi,
    storport::{field, set},
};
use crate::{
    arch::x86::{pad_host::DeviceMapping, pit},
    drivers::pci::{self, PciDevice},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{cell::UnsafeCell, sync::atomic::Ordering};

pub(super) const DISPATCH: u8 = 2;
const DEVICE: u8 = 5;
pub(super) const OK: u32 = 0;
pub(super) const NO_MEMORY: u32 = 0xc000_009a;
pub(super) const UNSUPPORTED: u32 = 0xc000_00bb;
pub(super) const INVALID: u32 = 0xc000_000d;
pub(super) const NOT_FOUND: u32 = 0xc000_0034;

/// Call a routine of the driver by address. Zero means that it has none.
macro_rules! call {
    (@slot $a:expr) => { u64 };
    ($f:expr $(, $a:expr)* $(,)?) => {{
        let f: u64 = $f;
        if f == 0 {
            0u64
        } else {
            #[allow(clippy::missing_transmute_annotations)]
            let run: unsafe extern "win64" fn($(call!(@slot $a)),*) -> u64 =
                core::mem::transmute(f);
            run($($a as u64),*)
        }
    }};
}
pub(super) use call;

/// Everything here belongs to the thread inside the gate.
#[derive(Default)]
pub(super) struct State {
    globals: u64,
    pub(super) driver: u64,
    add: u64,
    /// The device object of the driver for its PCI device
    pub(super) device: u64,
    pub(super) messages: Vec<Message>,
    map: Option<DeviceMapping>,
    pub(super) interrupts: Vec<u64>,
    calls: Vec<u64>,
    timers: Vec<u64>,
    /// Descriptors for the driver, while its resource callback runs
    resources: u64,
    pub(super) cx: cx::State,
    pub(super) wdi: super::wdinic::State,
    pub(super) native: super::native::State,
    pub(super) usb: wdfusb::State,
    pub(super) wdm: super::wdm::State,
    pub(super) spb: super::spb::State,
}
pub(super) struct Host {
    pub(super) domain: &'static Domain,
    pub(super) device: PciDevice,
    pub(super) name: String,
    pub(super) radio: wdi::Adapter,
    state: UnsafeCell<State>,
    pub(super) values: UnsafeCell<Vec<(String, String)>>,
    /// DriverEntry object and immutable parameters for this display domain.
    pub(super) parameters: super::parameters::Parameters,
}
unsafe impl Sync for Host {}
unsafe impl Send for Host {}
static HOSTS: Spinlock<Vec<&'static Host>> = Spinlock::new(Vec::new());
static SERVICE: Spinlock<Vec<&'static Host>> = Spinlock::new(Vec::new());

impl Host {
    #[allow(clippy::mut_from_ref)]
    pub(super) fn state(&self) -> &mut State {
        unsafe { &mut *self.state.get() }
    }
}
/// The device whose driver runs on this thread
pub(super) fn host() -> &'static Host {
    let own = context::domain();
    let found = own.and_then(|d| {
        HOSTS.lock().iter().copied().find(|h| core::ptr::eq(h.domain, d))
    });
    found.unwrap_or_else(|| context::abandon("framework call from an unknown thread"))
}
pub(super) fn quarantine(domain: &Domain) {
    let host = HOSTS.lock().iter().copied().find(|h| core::ptr::eq(h.domain, domain));
    if let Some(h) = host.filter(|h| h.state().cx.is_wifi() || h.state().wdi.present() || h.state().native.present()) {
        wdi::detach(h);
    }
}
/// `domain` is that of an NDIS driver, which uses only parts of the framework.
pub(super) fn prepare(
    device: &PciDevice,
    service: &str,
    values: &[(String, String)],
    domain: Option<&'static Domain>,
) -> &'static Host {
    let host: &'static Host = Box::leak(Box::new(Host {
        domain: domain.unwrap_or_else(|| Box::leak(Box::new(Domain::new()))),
        device: device.clone(),
        name: alloc::format!("Windows: {}", service),
        radio: wdi::Adapter::new(),
        state: Default::default(),
        values: UnsafeCell::new(values.to_vec()),
        parameters: super::parameters::Parameters::new(),
    }));
    HOSTS.lock().push(host);
    host
}

// ---- objects ------------------------------------------------------------------------
pub(super) enum Kind {
    Driver { object: u64 },
    /// Collects settings until the device is created.
    Init { pnp: [u64; 18], control: bool },
    Device { pnp: [u64; 18], object: u64, control: bool },
    Interrupt { config: [u64; 8], lock: u8 },
    Timer { run: u64, period: u32, due: u64, passive: bool },
    Work { run: u64, queued: bool },
    Lock { level: u8 },
    WaitLock { held: bool },
    Memory { data: u64, bytes: usize, own: bool },
    Text { counted: [u64; 2] },
    Buffer { run: Run },
    Resources { list: u64, count: u32 },
    Dma { longest: usize },
    Transaction(Box<super::dma::Transaction>),
    Target,
    Key,
    Queue(Box<wdfusb::Queue>),
    Request(Box<wdfusb::Request>),
    Collection(Vec<u64>),
    Usb,
    /// Position in the list of the device
    UsbInterface(usize),
    Pipe(Box<wdfusb::Pipe>),
    /// Connection of a device on a peripheral bus
    SpbTarget(Vec<u8>),
    Call { run: u64, block: u64 },
    /// Blocks of one size, with the attributes of their objects
    Pool { bytes: usize, inner: [u8; 0x38] },
    Cx(cx::Kind),
}
pub(super) struct Object {
    magic: u32,
    pub(super) kind: Kind,
    pub(super) parent: u64,
    children: Vec<u64>,
    /// Memory of the driver per type
    contexts: Vec<(u64, u64)>,
    cleanup: Vec<u64>,
    destroy: Vec<u64>,
    /// References beside the one that deleting takes away
    held: u32,
    deleted: bool,
    /// Somebody inside the driver has the lock of the object.
    pub(super) locked: bool,
}
const MAGIC: u32 = 0x4657_444b;
impl Object {
    pub(super) fn children(&self) -> &[u64] {
        &self.children
    }
}

/// The object behind a handle
pub(super) fn object(handle: u64) -> &'static mut Object {
    let p = handle as *mut Object;
    let valid = handle >= 0xffff_8000_0000_0000
        && handle % core::mem::align_of::<Object>() as u64 == 0
        && unsafe { (&raw const (*p).magic).read_volatile() } == MAGIC;
    if !valid {
        crate::serial_println!("NT driver: {:#x} is no framework handle", handle);
        context::show_callers();
        context::abandon("driver passed an invalid framework handle");
    }
    unsafe { &mut *p }
}
unsafe fn add_context(o: &mut Object, attributes: *const u8) -> Result<u64, u32> {
    if attributes.is_null() {
        return Ok(0);
    }
    for (list, at) in [(&mut o.cleanup, 0x08), (&mut o.destroy, 0x10)] {
        let f = field::<u64>(attributes, at);
        if f != 0 {
            list.push(f);
        }
    }
    let info: *const u8 = field(attributes, 0x30);
    if info.is_null() {
        return Ok(0);
    }
    let unique = match field::<u64>(info, 0x18) {
        0 => info as u64,
        unique => unique,
    };
    if o.contexts.iter().any(|(t, _)| *t == unique) {
        return Err(0x4000_0000); // STATUS_OBJECT_NAME_EXISTS
    }
    let bytes = field::<usize>(info, 0x10).max(field(attributes, 0x28));
    let p = memory::allocate(bytes);
    if p.is_null() {
        return Err(NO_MEMORY);
    }
    o.contexts.push((unique, p as u64));
    Ok(p as u64)
}
/// Create an object with the attributes of the caller. Without a parent in
/// them it belongs to `parent`.
pub(super) unsafe fn create(kind: Kind, attributes: *const u8, parent: u64) -> Result<u64, u32> {
    let wanted = if attributes.is_null() { 0 } else { field(attributes, 0x20) };
    let parent = if wanted != 0 { wanted } else { parent };
    let mut o = Box::new(Object {
        magic: MAGIC,
        kind,
        parent,
        children: Vec::new(),
        contexts: Vec::new(),
        cleanup: Vec::new(),
        destroy: Vec::new(),
        held: 0,
        deleted: false,
        locked: false,
    });
    add_context(&mut o, attributes)?;
    let handle = Box::into_raw(o) as u64;
    if parent != 0 {
        object(parent).children.push(handle);
    }
    Ok(handle)
}
/// Store the handle or return the error.
pub(super) unsafe fn hand_out(result: Result<u64, u32>, out: *mut u64) -> u32 {
    match result {
        Ok(handle) => {
            out.write(handle);
            OK
        }
        Err(status) => status,
    }
}
pub(super) unsafe fn delete(handle: u64) {
    let parent = object(handle).parent;
    if parent != 0 {
        object(parent).children.retain(|c| *c != handle);
    }
    dispose(handle);
}
pub(super) fn hold(handle: u64) {
    object(handle).held += 1;
}
/// Give a reference back. The last one frees a deleted object.
pub(super) unsafe fn let_go(handle: u64) {
    let o = object(handle);
    o.held = o.held.saturating_sub(1);
    if o.deleted && o.held == 0 {
        dispose_rest(handle);
    }
}
unsafe fn dispose(handle: u64) {
    if core::mem::replace(&mut object(handle).deleted, true) {
        return;
    }
    for f in core::mem::take(&mut object(handle).cleanup) {
        call!(f, handle);
    }
    for child in core::mem::take(&mut object(handle).children) {
        dispose(child);
    }
    if object(handle).held == 0 {
        dispose_rest(handle);
    }
}
unsafe fn dispose_rest(handle: u64) {
    for f in core::mem::take(&mut object(handle).destroy) {
        call!(f, handle);
    }
    if matches!(object(handle).kind, Kind::Request(_) | Kind::Queue(_) | Kind::Pipe(_)) {
        wdfusb::dropped(host(), handle);
    }
    let s = host().state();
    for list in [&mut s.interrupts, &mut s.calls, &mut s.timers] {
        list.retain(|h| *h != handle);
    }
    let o = object(handle);
    o.magic = 0;
    for (_, p) in o.contexts.drain(..) {
        memory::free(p as *mut u8);
    }
    match o.kind {
        Kind::Memory { data, own: true, .. } => memory::free(data as *mut u8),
        Kind::Text { counted } => memory::free(counted[1] as *mut u8),
        Kind::Request(ref r) => wdfusb::free(r),
        Kind::Call { block, .. } => context::forget(block as usize, || memory::free(block as *mut u8)),
        _ => {}
    }
    drop(Box::from_raw(handle as *mut Object));
}
unsafe extern "win64" fn object_delete(_: u64, handle: u64) {
    delete(handle);
}
unsafe extern "win64" fn object_context(_: u64, handle: u64, info: *const u8) -> u64 {
    let unique = match field::<u64>(info, 0x18) {
        0 => info as u64,
        unique => unique,
    };
    object(handle).contexts.iter().find(|(t, _)| *t == unique).map_or(0, |(_, p)| *p)
}
unsafe extern "win64" fn object_add_context(
    _: u64,
    handle: u64,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    match add_context(object(handle), attributes) {
        Ok(p) => {
            if !out.is_null() {
                out.write(p);
            }
            OK
        }
        Err(status) => status,
    }
}

// ---- driver and device -----------------------------------------------------------------
unsafe extern "win64" fn driver_create(
    _: u64,
    driver: u64,
    _path: u64,
    attributes: *const u8,
    config: *const u8,
    out: *mut u64,
) -> u32 {
    let s = host().state();
    match create(Kind::Driver { object: driver }, attributes, 0) {
        Ok(handle) => {
            s.driver = handle;
            s.add = field(config, 0x08);
            set(s.globals as *mut u8, 0, handle);
            if !out.is_null() {
                out.write(handle);
            }
            OK
        }
        Err(status) => status,
    }
}
pub(super) unsafe extern "win64" fn driver_object(_: u64, driver: u64) -> u64 {
    match object(driver).kind {
        Kind::Driver { object } => object,
        _ => 0,
    }
}
unsafe extern "win64" fn control_init(_: u64, _driver: u64, _security: u64) -> u64 {
    create(Kind::Init { pnp: [0; 18], control: true }, core::ptr::null(), 0).unwrap_or(0)
}
unsafe extern "win64" fn init_free(_: u64, init: u64) {
    delete(init);
}
unsafe extern "win64" fn init_callbacks(_: u64, init: u64, callbacks: *const u8) {
    if let Kind::Init { pnp, .. } = &mut object(init).kind {
        let count = (field::<u32>(callbacks, 0) as usize / 8).min(pnp.len());
        for (i, f) in pnp.iter_mut().enumerate().take(count).skip(1) {
            *f = field(callbacks, i * 8);
        }
    }
}
/// A DEVICE_OBJECT that names its driver. No request queue stands behind it.
pub(super) unsafe fn device_object(driver: u64) -> Option<u64> {
    let p = memory::allocate(0x150);
    (!p.is_null()).then(|| {
        set(p, 0x00, 3u16);
        set(p, 0x02, 0x150u16);
        set(p, 0x04, 1u32);
        set(p, 0x08, driver);
        set(p, 0x4c, 1u8);
        p as u64
    })
}
unsafe extern "win64" fn device_create(
    _: u64,
    init: *mut u64,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let s = host().state();
    let Kind::Init { pnp, control } = object(init.read()).kind else { return INVALID };
    let Some(wdm) = device_object(driver_object(0, s.driver)) else { return NO_MEMORY };
    let result = create(Kind::Device { pnp, object: wdm, control }, attributes, s.driver);
    if let Ok(handle) = result {
        if !control {
            s.device = handle;
            delete(init.read());
            init.write(0);
        } else {
            delete(init.read());
            init.write(0);
        }
    }
    hand_out(result, out)
}
unsafe extern "win64" fn device_object_of(_: u64, device: u64) -> u64 {
    match object(device).kind {
        Kind::Device { object, .. } => object,
        _ => 0,
    }
}
unsafe extern "win64" fn device_target(_: u64, device: u64) -> u64 {
    create(Kind::Target, core::ptr::null(), device).unwrap_or(0)
}
unsafe extern "win64" fn query_interface(
    _: u64,
    _device: u64,
    guid: *const u8,
    out: *mut u8,
    size: u16,
    version: u16,
    _data: u64,
) -> u32 {
    bus_interface(guid, out, size, version)
}
extern "win64" fn nothing() -> u64 {
    0
}
extern "win64" fn yes() -> u64 {
    1
}
extern "win64" fn unsupported() -> u32 {
    UNSUPPORTED
}

/// The interface of a PCI bus to the configuration space of the device.
/// Others, for example for slot power, do not exist.
pub(super) unsafe fn bus_interface(guid: *const u8, out: *mut u8, size: u16, version: u16) -> u32 {
    const STANDARD: [u8; 16] = [
        0x80, 0x82, 0x6b, 0x49, 0x25, 0x6f, 0xd0, 0x11, 0xbe, 0xaf, 0x08, 0x00, 0x2b, 0xe2, 0x09, 0x2f,
    ];
    let guid = core::slice::from_raw_parts(guid, 16);
    if guid != STANDARD || size < 0x40 || out.is_null() {
        crate::serial_verbose_println!(
            "NT driver: bus interface {:02x}{:02x}{:02x}{:02x} is absent",
            guid[3], guid[2], guid[1], guid[0]
        );
        return UNSUPPORTED;
    }
    set(out, 0x00, 0x40u16);
    set(out, 0x02, version);
    set(out, 0x08, host() as *const Host as u64);
    for at in [0x10, 0x18, 0x20, 0x28] {
        set(out, at, nothing as *const () as usize);
    }
    set(out, 0x30, set_bus as *const () as usize);
    set(out, 0x38, get_bus as *const () as usize);
    OK
}
unsafe extern "win64" fn get_bus(h: u64, kind: u32, out: *mut u8, at: u32, bytes: u32) -> u32 {
    if kind != 0 {
        return 0;
    }
    objects::read_config(&(*(h as *const Host)).device, at, out, bytes)
}
unsafe extern "win64" fn set_bus(h: u64, kind: u32, from: *const u8, at: u32, bytes: u32) -> u32 {
    if kind != 0 {
        return 0;
    }
    objects::write_config(&(*(h as *const Host)).device, at, from, bytes)
}

// ---- interrupts ---------------------------------------------------------------------------
unsafe extern "win64" fn interrupt_create(
    _: u64,
    device: u64,
    config: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let mut c = [0; 8];
    for (i, v) in c.iter_mut().enumerate() {
        *v = field(config, i * 8);
    }
    if field::<u8>(config, 0x58) != 0 {
        crate::serial_println!("NT driver: interrupts at passive level are not supported");
        return UNSUPPORTED;
    }
    let result = create(Kind::Interrupt { config: c, lock: 0 }, attributes, device);
    if let Ok(handle) = result {
        host().state().interrupts.push(handle);
    }
    hand_out(result, out)
}
unsafe extern "win64" fn interrupt_defer(_: u64, handle: u64) -> u8 {
    let h = host();
    let calls = &mut h.state().calls;
    if calls.contains(&handle) {
        return 0;
    }
    calls.push(handle);
    h.domain.line.wake();
    1
}
unsafe extern "win64" fn interrupt_with(_: u64, handle: u64, run: u64, argument: u64) -> u8 {
    let old = context::raise(DEVICE);
    let result = call!(run, handle, argument) as u8;
    context::lower(old);
    result
}
unsafe extern "win64" fn interrupt_lock(_: u64, handle: u64) {
    if let Kind::Interrupt { lock, .. } = &mut object(handle).kind {
        *lock = context::raise(DEVICE);
    }
}
unsafe extern "win64" fn interrupt_unlock(_: u64, handle: u64) {
    if let Kind::Interrupt { lock, .. } = object(handle).kind {
        context::lower(lock);
    }
}
extern "win64" fn same(_: u64, handle: u64) -> u64 {
    handle
}

// ---- timers, work items, locks ---------------------------------------------------------------
pub(super) fn now_ms() -> u64 {
    pit::elapsed_100ns() / 10_000
}
unsafe extern "win64" fn timer_create(
    _: u64,
    config: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let level = if attributes.is_null() { 0 } else { field::<u32>(attributes, 0x18) };
    let kind = Kind::Timer {
        run: field(config, 0x08),
        period: field(config, 0x10),
        due: 0,
        passive: level == 2,
    };
    let result = create(kind, attributes, 0);
    if let Ok(handle) = result {
        host().state().timers.push(handle);
    }
    hand_out(result, out)
}
unsafe extern "win64" fn timer_start(_: u64, handle: u64, time: i64) -> u8 {
    let Kind::Timer { due, .. } = &mut object(handle).kind else { return 0 };
    let ms = if time < 0 { time.unsigned_abs().div_ceil(10_000) } else { 1 };
    let was = core::mem::replace(due, now_ms() + ms.max(1));
    host().domain.line.wake();
    (was != 0).into()
}
unsafe extern "win64" fn timer_stop(_: u64, handle: u64, _wait: u8) -> u8 {
    let Kind::Timer { due, .. } = &mut object(handle).kind else { return 0 };
    (core::mem::replace(due, 0) != 0).into()
}
pub(super) unsafe extern "win64" fn parent_of(_: u64, handle: u64) -> u64 {
    object(handle).parent
}
unsafe extern "win64" fn work_create(
    _: u64,
    config: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let kind = Kind::Work { run: field(config, 0x08), queued: false };
    hand_out(create(kind, attributes, 0), out)
}
unsafe extern "win64" fn work_queue(_: u64, handle: u64) {
    if let Kind::Work { queued, .. } = &mut object(handle).kind {
        if !*queued {
            *queued = kernel::spawn(work_run as *const () as u64, handle, 0);
        }
    }
}
unsafe extern "win64" fn work_run(handle: u64, _: u64) {
    if let Kind::Work { run, queued } = &mut object(handle).kind {
        *queued = false;
        let run = *run;
        call!(run, handle);
    }
}
unsafe extern "win64" fn work_flush(_: u64, handle: u64) {
    context::wait(None, || !matches!(object(handle).kind, Kind::Work { queued: true, .. }));
}
unsafe extern "win64" fn lock_create(_: u64, attributes: *const u8, out: *mut u64) -> u32 {
    hand_out(create(Kind::Lock { level: 0 }, attributes, 0), out)
}
unsafe extern "win64" fn lock(_: u64, handle: u64) {
    let old = context::raise(DISPATCH);
    if let Kind::Lock { level } = &mut object(handle).kind {
        *level = old;
    }
}
unsafe extern "win64" fn unlock(_: u64, handle: u64) {
    if let Kind::Lock { level } = object(handle).kind {
        context::lower(level);
    }
}
unsafe extern "win64" fn wait_lock_create(_: u64, attributes: *const u8, out: *mut u64) -> u32 {
    hand_out(create(Kind::WaitLock { held: false }, attributes, 0), out)
}
unsafe extern "win64" fn wait_lock(_: u64, handle: u64, limit: *const i64) -> u32 {
    let taken = context::wait(kernel::limit(limit), || match &mut object(handle).kind {
        Kind::WaitLock { held } => !core::mem::replace(held, true),
        _ => true,
    });
    if taken { OK } else { 0x102 }
}
unsafe extern "win64" fn wait_unlock(_: u64, handle: u64) {
    if let Kind::WaitLock { held } = &mut object(handle).kind {
        *held = false;
    }
}

// ---- memory, strings, resources ------------------------------------------------------------------
unsafe extern "win64" fn memory_create(
    _: u64,
    attributes: *const u8,
    _pool: u32,
    _tag: u32,
    bytes: usize,
    out: *mut u64,
    buffer: *mut u64,
) -> u32 {
    let data = memory::allocate(bytes) as u64;
    if data == 0 {
        return NO_MEMORY;
    }
    if !buffer.is_null() {
        buffer.write(data);
    }
    hand_out(create(Kind::Memory { data, bytes, own: true }, attributes, host().state().driver), out)
}
unsafe extern "win64" fn memory_wrap(
    _: u64,
    attributes: *const u8,
    data: u64,
    bytes: usize,
    out: *mut u64,
) -> u32 {
    hand_out(create(Kind::Memory { data, bytes, own: false }, attributes, host().state().driver), out)
}
unsafe extern "win64" fn memory_buffer(_: u64, handle: u64, size: *mut usize) -> u64 {
    let Kind::Memory { data, bytes, .. } = object(handle).kind else { return 0 };
    if !size.is_null() {
        size.write(bytes);
    }
    data
}
pub(super) unsafe fn text(value: &str, attributes: *const u8) -> Result<u64, u32> {
    let p = memory::allocate(value.len() * 2 + 2);
    if p.is_null() {
        return Err(NO_MEMORY);
    }
    let mut n = 0;
    for c in value.encode_utf16() {
        set(p, n, c);
        n += 2;
    }
    let counted = [n as u64 | (n as u64 + 2) << 16, p as u64];
    create(Kind::Text { counted }, attributes, host().state().driver)
}
unsafe extern "win64" fn string_get(_: u64, handle: u64, out: *mut [u64; 2]) {
    if let Kind::Text { counted } = object(handle).kind {
        out.write(counted);
    }
}
unsafe extern "win64" fn dma_create(
    _: u64,
    device: u64,
    config: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let longest = field(config, 0x08);
    hand_out(create(Kind::Dma { longest }, attributes, device), out)
}
unsafe extern "win64" fn buffer_create(
    _: u64,
    dma: u64,
    bytes: usize,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    let Some(run) = Run::new(bytes) else { return NO_MEMORY };
    hand_out(create(Kind::Buffer { run }, attributes, dma), out)
}
unsafe extern "win64" fn buffer_create_with(
    _: u64,
    dma: u64,
    bytes: usize,
    config: *const u8,
    attributes: *const u8,
    out: *mut u64,
) -> u32 {
    // Memory starts at a page. The driver gives the wanted boundary less one.
    if !config.is_null() && field::<u32>(config, 4) > 4095 {
        return UNSUPPORTED;
    }
    buffer_create(0, dma, bytes, attributes, out)
}
unsafe extern "win64" fn buffer_address(_: u64, handle: u64) -> u64 {
    match &object(handle).kind {
        Kind::Buffer { run } => run.ptr as u64,
        _ => 0,
    }
}
unsafe extern "win64" fn buffer_physical(_: u64, handle: u64) -> u64 {
    match &object(handle).kind {
        Kind::Buffer { run } => run.physical(),
        _ => 0,
    }
}
unsafe extern "win64" fn resource_count(_: u64, handle: u64) -> u32 {
    match object(handle).kind {
        Kind::Resources { count, .. } => count,
        _ => 0,
    }
}
unsafe extern "win64" fn resource(_: u64, handle: u64, index: u32) -> u64 {
    match object(handle).kind {
        Kind::Resources { list, count } if index < count => list + u64::from(index) * 20,
        _ => 0,
    }
}

// ---- function table and binding ---------------------------------------------------------------------
extern "win64" fn absent<const TABLE: usize, const HIGH: usize, const LOW: usize>() -> ! {
    let table = ["KMDF", "NetAdapterCx", "WiFiCx"][TABLE];
    crate::serial_println!("NT driver: {} function {} is missing", table, HIGH * 16 + LOW);
    context::abandon("driver needs a missing framework function")
}
fn row<const T: usize, const H: usize>() -> [usize; 16] {
    macro_rules! cells {
        ($($l:literal)*) => { [$(absent::<T, H, $l> as *const () as usize),*] };
    }
    cells!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)
}
/// A table in which every entry stops the driver
pub(super) fn table<const T: usize>(size: usize) -> Vec<usize> {
    macro_rules! rows {
        ($($h:literal)*) => { [$(row::<T, $h>()),*].concat() };
    }
    let mut all = rows!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29);
    all.truncate(size);
    all
}
pub(super) const ENTRIES: usize = 480;

fn functions() -> Vec<usize> {
    let mut t = table::<0>(ENTRIES);
    macro_rules! fill {
        ($($i:literal => $f:expr),* $(,)?) => { $(t[$i] = $f as *const () as usize;)* };
    }
    fill!(
        21 => buffer_create,
        22 => buffer_address,
        23 => buffer_physical,
        25 => control_init,
        27 => nothing, // WdfControlFinishInitializing
        31 => device_object_of,
        33 => device_object_of, // physical device object
        42 => device_target,
        46 => nothing, // idle and wake settings: the device stays on
        47 => nothing,
        53 => nothing, // alignment
        54 => init_free,
        55 => init_callbacks,
        56 => nothing,
        67 => nothing, // names, links and preprocessing: no one opens the device
        73 => nothing,
        75 => device_create,
        80 => nothing,
        83 => nothing,
        84 => nothing,
        94 => dma_create,
        116 => driver_create,
        118 => driver_object,
        131 => query_interface,
        141 => interrupt_create,
        142 => interrupt_defer,
        143 => interrupt_with,
        144 => interrupt_lock,
        145 => interrupt_unlock,
        148 => same, // KINTERRUPT, only passed on
        186 => unsupported, // requests to the bus driver
        192 => memory_create,
        193 => memory_wrap,
        194 => memory_buffer,
        201 => nothing, // WdfDriverMiniportUnload
        202 => object_context,
        203 => object_add_context,
        208 => object_delete,
        304 => resource_count,
        305 => resource,
        309 => string_get,
        312 => wait_lock_create,
        313 => wait_lock,
        314 => wait_unlock,
        315 => lock_create,
        316 => lock,
        317 => unlock,
        318 => timer_create,
        319 => timer_start,
        320 => timer_stop,
        321 => parent_of,
        379 => work_create,
        380 => work_queue,
        381 => parent_of,
        382 => work_flush,
        383 => buffer_create_with,
        388 => nothing, // no change of the system power state
        438 => nothing, // power references: the device stays on
        439 => nothing,
    );
    super::wdfio::fill(&mut t);
    super::dma::fill(&mut t);
    // Drivers of buses have requests and queues, on USB and for I2C.
    let p = &host().device;
    if usb::is(p) || (p.class_code, p.subclass) == (0x0c, 0x80) {
        wdfusb::fill(&mut t);
    }
    t
}
unsafe extern "win64" fn bind(_driver: u64, _path: u64, info: *mut u8, out: *mut u64) -> u32 {
    let h = host();
    let (major, minor, count): (u32, u32, u32) =
        (field(info, 0x10), field(info, 0x14), field(info, 0x1c));
    if major != 1 || count as usize > ENTRIES {
        crate::serial_println!("NT driver: KMDF {}.{} is not supported", major, minor);
        return 0xc000_0059; // STATUS_REVISION_MISMATCH
    }
    crate::serial_println!("NT driver: KMDF {}.{}", major, minor);
    let globals = memory::allocate(0x40);
    if globals.is_null() {
        return NO_MEMORY;
    }
    let name = h.name.bytes().skip("Windows: ".len()).take(31);
    name.enumerate().for_each(|(i, c)| set(globals, 0x10 + i, c));
    set(globals, 0x0c, 0x5746_4457u32);
    h.state().globals = globals as u64;
    let table = functions().leak();
    if minor < 15 {
        // Older drivers hold the table itself, newer ones an address of it.
        let own: *mut usize = field(info, 0x20);
        own.copy_from_nonoverlapping(table.as_ptr(), count as usize);
    } else {
        field::<*mut u64>(info, 0x20).write(table.as_ptr() as u64);
    }
    // Newer drivers ask what of their version exists. All of it, as far as
    // they can tell: a missing function stops them with its number.
    if field::<u32>(info, 0) >= 0x50 {
        let newer: *mut u8 = field(info, 0x38);
        if !newer.is_null() {
            newer.write(0);
        }
        let functions: *mut u32 = field(info, 0x40);
        if !functions.is_null() {
            functions.write(count);
        }
    }
    out.write(globals as u64);
    OK
}
unsafe extern "win64" fn bind_class(_bind: u64, globals: u64, info: *mut u8) -> u32 {
    let name: *const u16 = field(info, 0x08);
    let mut n = 0;
    while n < 40 && *name.add(n) != 0 {
        n += 1;
    }
    let name = String::from_utf16_lossy(core::slice::from_raw_parts(name, n));
    let (major, minor, count): (u32, u32, u32) =
        (field(info, 0x10), field(info, 0x14), field(info, 0x28));
    let table = match (name.as_str(), major) {
        ("NetAdapterCx", 2) => cx::adapter_functions(),
        ("WifiCx", 1) => cx::wifi_functions(),
        ("SPBCx", 1) => super::spb::functions(),
        _ => {
            crate::serial_println!("NT driver: {} {}.{} is not supported", name, major, minor);
            return 0xc000_0059;
        }
    };
    if count as usize > table.len() {
        return 0xc000_0059;
    }
    crate::serial_println!("NT driver: {} {}.{}", name, major, minor);
    field::<*mut usize>(info, 0x20).copy_from_nonoverlapping(table.as_ptr(), count as usize);
    // The driver passes this value back with every call.
    let own: *mut u64 = field(info, 0x30);
    if !own.is_null() {
        own.write(globals);
    }
    OK
}
pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "WdfVersionBind" => bind as *const () as usize,
        "WdfVersionBindClass" => bind_class as *const () as usize,
        "WdfVersionUnbind" | "WdfVersionUnbindClass" => nothing as *const () as usize,
        "WdfLdrQueryInterface" => unsupported as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}

// ---- service thread ------------------------------------------------------------------------------------
unsafe fn serve(h: &'static Host, context: &Context) -> bool {
    let mut busy = false;
    let s = h.state();
    // Without interrupt objects the messages belong to somebody else.
    let line = &h.domain.line.pending;
    let pending = if s.interrupts.is_empty() { 0 } else { line.swap(0, Ordering::AcqRel) };
    if pending != 0 {
        for i in (0..4).filter(|i| pending & 1 << i != 0) {
            // Messages belong to the interrupt objects in their order.
            let handle = s.interrupts[i.min(s.interrupts.len() - 1)];
            if let Kind::Interrupt { config, .. } = object(handle).kind {
                context.at(DEVICE, || call!(config[3], handle, i));
            }
        }
        busy = true;
    }
    if s.spb.polled && s.spb.active {
        for handle in s.interrupts.clone() {
            if let Kind::Interrupt { config, .. } = object(handle).kind {
                busy |= context.at(DEVICE, || call!(config[3], handle, 0)) as u8 != 0;
            }
        }
    }
    for handle in core::mem::take(&mut h.state().calls) {
        if let Kind::Interrupt { config, .. } = object(handle).kind {
            let parent = object(handle).parent;
            context.at(DISPATCH, || call!(config[4], handle, parent));
        }
        busy = true;
    }
    while let Some((dpc, a, b)) = h.domain.call() {
        context.at(DISPATCH, || kernel::run_dpc(dpc, a, b));
        busy = true;
    }
    let now = now_ms();
    for i in 0.. {
        let Some(handle) = h.state().timers.get(i).copied() else { break };
        if let Kind::Timer { run, period, due, passive } = &mut object(handle).kind {
            if *due != 0 && *due <= now {
                *due = if *period != 0 { now + u64::from(*period) } else { 0 };
                let (run, passive) = (*run, *passive);
                if passive {
                    kernel::spawn(run, handle, 0);
                } else {
                    context.at(DISPATCH, || call!(run, handle));
                }
                busy = true;
            }
        }
    }
    busy | wdfusb::serve(h, context) | super::system::run_timers(h.domain, context)
}
/// Timers and calls of the framework on the service thread of another driver
/// model
pub(super) unsafe fn assist(domain: &Domain, context: &Context) -> bool {
    let host = HOSTS.lock().iter().copied().find(|h| core::ptr::eq(h.domain, domain));
    host.is_some_and(|h| h.state().globals != 0 && serve(h, context))
}
extern "C" fn service() {
    let host = SERVICE.lock().pop();
    if let Some(h) = host.filter(|_| memory::leave_low_memory()) {
        h.domain.line.thread.store(scheduler::current_tid(), Ordering::Release);
        let context = Context::join(h.domain);
        let mut idle = 0u32;
        while !h.domain.dead() {
            let busy = unsafe { serve(h, context) | cx::serve(h, context) };
            h.domain.exit();
            cx::deliver(h);
            idle = if busy { 0 } else { idle + 1 };
            if idle > 64 {
                context::pause(1);
            } else if idle > 0 {
                core::hint::spin_loop();
            }
            h.domain.enter();
        }
        h.domain.exit();
        context::leave();
    }
    scheduler::exit_current(0);
}

// ---- device life ------------------------------------------------------------------------------------------
fn failed(what: &str, status: u64) -> Result<(), String> {
    match status as u32 as i32 {
        0.. => Ok(()),
        status => Err(alloc::format!("{} failed with {:#x}", what, status)),
    }
}
/// Runs on the control thread after DriverEntry, inside the gate.
/// `driver` is the object of a driver without the framework, or null.
pub(super) fn control(h: &'static Host, driver: *mut u8) -> String {
    let started = unsafe {
        let started = if driver.is_null() { start(h) } else { super::wdm::start(h, driver) };
        started.and_then(|_| match h.state().usb.engine {
            Some(engine) => usb::bring_up(h, engine).map(|_| super::running()),
            None if h.state().spb.present() => Ok(super::running()),
            None => cx::start(h),
        })
    };
    if let Err(why) = started {
        h.domain.stop();
        return why;
    }
    while !h.domain.dead() {
        if h.state().usb.engine.is_none() && !h.state().spb.present() {
            unsafe { cx::control(h) };
        }
        context::outside(|| context::pause(5));
    }
    "device stopped".into()
}
/// Start the thread for calls, timers and results of the device.
pub(super) fn serve_with(h: &'static Host) -> Result<(), String> {
    SERVICE.lock().push(h);
    if scheduler::spawn_worker(service, context::DRIVERS, "nt_wdf") == 0 {
        SERVICE.lock().retain(|s| !core::ptr::eq(*s, h));
        return Err("no thread for the device".into());
    }
    Ok(())
}
/// No resources and no interrupts: the bus does the work.
unsafe fn start_usb(h: &'static Host, pnp: &[u64; 18]) -> Result<(), String> {
    let device = h.state().device;
    let page = Run::new(4096).ok_or("not enough memory")?;
    let list = page.ptr as u64 + 8;
    core::mem::forget(page);
    let resources = || create(Kind::Resources { list, count: 0 }, core::ptr::null(), device);
    let raw = resources().map_err(|_| "not enough memory")?;
    let translated = resources().map_err(|_| "not enough memory")?;
    failed("preparing the hardware", call!(pnp[5], device, raw, translated))?;
    failed("powering up", call!(pnp[1], device, 5))?;
    failed("starting requests", call!(pnp[9], device))?;
    if wdfusb::begin() { Ok(()) } else { Err("no thread for requests".into()) }
}
unsafe fn start(h: &'static Host) -> Result<(), String> {
    let p = &h.device;
    if usb::is(p) {
        h.state().usb.engine = Some(usb::attach(p, h.domain).ok_or("device is gone")?);
    } else {
        pci::bus_master(p, true);
    }
    serve_with(h)?;
    let nothing = core::ptr::null();
    let init = create(Kind::Init { pnp: [0; 18], control: false }, nothing, 0)
        .map_err(|_| "not enough memory")?;
    if h.state().add == 0 {
        return Err("driver takes no devices".into());
    }
    failed("adding the device", call!(h.state().add, h.state().driver, init))?;
    if h.state().device == 0 {
        return Err("driver created no device".into());
    }
    let device = h.state().device;
    let Kind::Device { pnp, .. } = object(device).kind else { return Err("no device".into()) };

    if usb::is(p) {
        return start_usb(h, &pnp);
    }
    let wanted = interrupt::available(p);
    let enabled = if wanted == 0 { None } else { interrupt::enable(p, &h.domain.line, wanted) };
    if let Some((messages, map)) = enabled {
        h.state().messages = messages;
        h.state().map = map;
    } else if h.state().spb.present() {
        // Serial controllers have only a shared line. It stays off, and
        // their routine is asked while a request runs.
        let command = pci::config_access(p.bus, p.device, p.function, 4, 2, None).unwrap_or(6);
        pci::config_access(p.bus, p.device, p.function, 4, 2, Some(command | 1 << 10));
        h.state().spb.polled = true;
    } else {
        return Err("device offers no usable message interrupts".into());
    }
    let page = Run::new(4096).ok_or("not enough memory")?;
    let count = ndis::resources(page.ptr, p, &h.state().messages) as u32;
    let list = page.ptr as u64 + 8;
    core::mem::forget(page);
    h.state().resources = list;
    let resources = || create(Kind::Resources { list, count }, nothing, device);
    let raw = resources().map_err(|_| "not enough memory")?;
    let translated = resources().map_err(|_| "not enough memory")?;
    failed("preparing the hardware", call!(pnp[5], device, raw, translated))?;
    cx::prepared(h)?;
    // From the final D3 state
    failed("powering up", call!(pnp[1], device, 5))?;
    for handle in h.state().interrupts.clone() {
        if let Kind::Interrupt { config, .. } = object(handle).kind {
            let old = context::raise(DEVICE);
            call!(config[5], handle, device);
            context::lower(old);
        }
    }
    failed("starting after interrupts", call!(pnp[2], device, 5))?;
    failed("starting requests", call!(pnp[9], device))?;
    if h.state().spb.present() { super::spb::begin(h) } else { Ok(()) }
}
