// SPDX-License-Identifier: MIT
//! SpbCx, the class extension for simple peripheral buses such as I2C. The
//! controller driver of the vendor moves the bytes. The protocol above it, HID
//! over I2C for touchpads, is the one of anyOS.
use super::{
    context, kernel, memory,
    ndis::describe,
    storport::{field, set},
    wdf::{self, call, create, host, Host, Kind, DISPATCH, OK},
    wdfusb::{self, Request},
    Place,
};
use crate::{arch::x86::pit, sync::spinlock::Spinlock};
use alloc::{boxed::Box, collections::VecDeque, string::String, sync::Arc, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};

const FROM_DEVICE: u32 = 1;
const TO_DEVICE: u32 = 2;
/// Longest time for one request, far above any transfer at 100 kHz
const LIMIT_MS: u64 = 1000;
const MOST: usize = 4096;

/// Part of the state of a driver
#[derive(Default)]
pub(super) struct State {
    /// SPB_CONTROLLER_CONFIG
    config: Option<[u64; 9]>,
    target_attributes: Option<[u64; 7]>,
    request_attributes: Option<[u64; 7]>,
    /// Address, speed and object of devices on the bus
    targets: Vec<(u8, u32, u64)>,
    /// A request is with the driver, so its interrupt has work.
    pub(super) active: bool,
    /// The controller has no message interrupts, its routine is asked.
    pub(super) polled: bool,
}
impl State {
    pub(super) fn present(&self) -> bool {
        self.config.is_some()
    }
}
fn state() -> &'static mut State {
    &mut host().state().spb
}

// ---- interface of the class extension ----------------------------------------------------------
unsafe extern "win64" fn prepare(_: u64, _init: u64) -> u32 {
    OK
}
unsafe extern "win64" fn initialize(_: u64, _device: u64, config: *const u8) -> u32 {
    let mut c = [0; 9];
    let bytes = (field::<u32>(config, 0) as usize).min(72);
    (c.as_mut_ptr() as *mut u8).copy_from_nonoverlapping(config, bytes);
    state().config = Some(c);
    OK
}
unsafe extern "win64" fn no_other(_: u64, _device: u64, _run: u64, _caller: u64) {}
unsafe extern "win64" fn request_attributes(_: u64, _device: u64, a: *const [u64; 7]) {
    state().request_attributes = Some(a.read_unaligned());
}
unsafe extern "win64" fn target_attributes(_: u64, _device: u64, a: *const [u64; 7]) {
    state().target_attributes = Some(a.read_unaligned());
}
/// The connection as ACPI describes it, behind its length
unsafe extern "win64" fn connection(_: u64, target: u64, out: *mut u8) {
    set(out, 8, 0u64);
    set(out, 0x10, match wdf::object(target).kind {
        Kind::SpbTarget(ref bytes) => bytes.as_ptr() as u64,
        _ => 0,
    });
}
extern "win64" fn none() -> u64 {
    0
}
unsafe extern "win64" fn target_of(_: u64, handle: u64) -> u64 {
    wdfusb::request(handle).spb.as_ref().map_or(0, |t| t.target)
}
unsafe extern "win64" fn controller_of(_: u64, _handle: u64) -> u64 {
    host().state().device
}
unsafe extern "win64" fn parameters(_: u64, handle: u64, out: *mut u8) {
    let Some(t) = &wdfusb::request(handle).spb else { return };
    let sequence = t.parts.len() > 1;
    let kind = match t.parts[0].0 {
        _ if sequence => 3u32,
        FROM_DEVICE => 1,
        _ => 2,
    };
    set(out, 4, kind);
    set(out, 8, 1u32); // a request of its own
    set(out, 0x0c, 0u32);
    set(out, 0x10, t.parts.iter().map(|p| p.2).sum::<usize>());
    set(out, 0x18, if sequence { t.parts.len() as u32 } else { 0 });
}
unsafe extern "win64" fn part(_: u64, handle: u64, index: u32, out: *mut u8, mdl: *mut u64) {
    let found = wdfusb::request(handle).spb.as_ref().and_then(|t| t.parts.get(index as usize));
    let (direction, list, len) = found.copied().unwrap_or((0, 0, 0));
    if !out.is_null() {
        set(out, 4, direction);
        set(out, 8, len);
        set(out, 0x10, 0u32);
    }
    if !mdl.is_null() {
        mdl.write(list);
    }
}
unsafe extern "win64" fn complete(_: u64, handle: u64, status: u32) {
    wdfusb::finished(handle, status);
}
extern "win64" fn no_list() -> u32 {
    0xc000_00bb // STATUS_NOT_SUPPORTED
}
pub(super) fn functions() -> Vec<usize> {
    alloc::vec![
        prepare as *const () as usize,
        initialize as *const () as usize,
        no_other as *const () as usize,
        request_attributes as *const () as usize,
        target_attributes as *const () as usize,
        connection as *const () as usize,
        none as *const () as usize, // no file object
        target_of as *const () as usize,
        controller_of as *const () as usize,
        parameters as *const () as usize,
        part as *const () as usize,
        complete as *const () as usize,
        no_list as *const () as usize,
    ]
}

// ---- requests ---------------------------------------------------------------------------------------
/// What a request of the bus consists of
pub(super) struct Transfer {
    target: u64,
    /// Direction, memory list and length
    parts: Vec<(u32, u64, usize)>,
}
/// Resource of ACPI for a device at this address: serial bus, I2C, speed
fn description(address: u8, hz: u32) -> Vec<u8> {
    let source = b"\\_SB.I2C\0";
    let mut d = alloc::vec![0x8e, 0, 0, 2, 0, 1, 2, 0, 0, 1, 6, 0];
    d.extend(hz.to_le_bytes());
    d.extend(u16::from(address).to_le_bytes());
    d.extend(source);
    let len = (d.len() - 3) as u16;
    d[1..3].copy_from_slice(&len.to_le_bytes());
    // The answer of the resource hub: a word of its own, the length, the data
    let mut all = alloc::vec![0; 4];
    all.extend((d.len() as u32).to_le_bytes());
    all.extend(d);
    all
}
unsafe fn target(address: u8, hz: u32) -> Result<u64, u32> {
    let s = state();
    if let Some(t) = s.targets.iter().find(|t| (t.0, t.1) == (address, hz)) {
        return Ok(t.2);
    }
    let attributes = s.target_attributes.as_ref().map_or(core::ptr::null(), |a| a.as_ptr().cast());
    let device = host().state().device;
    let handle = create(Kind::SpbTarget(description(address, hz)), attributes, device)?;
    let connect = s.config.map_or(0, |c| c[2]);
    if connect != 0 {
        let status = call!(connect, device, handle) as u32;
        if (status as i32) < 0 {
            wdf::delete(handle);
            return Err(status);
        }
    }
    state().targets.push((address, hz, handle));
    Ok(handle)
}
unsafe fn run(job: &Job) -> Result<Vec<u8>, u32> {
    let target = target(job.address, job.hz)?;
    // Output, input and their memory lists in one block that hardware can use
    let page = memory::allocate(0x200 + MOST * 2);
    if page.is_null() {
        return Err(0xc000_009a);
    }
    let (tx, rx) = (page.add(0x200), page.add(0x200 + MOST));
    tx.copy_from_nonoverlapping(job.tx.as_ptr(), job.tx.len());
    let mut parts = Vec::new();
    for (i, (direction, data, len)) in
        [(TO_DEVICE, tx, job.tx.len()), (FROM_DEVICE, rx, job.rx)].into_iter().enumerate()
    {
        if len != 0 {
            let mdl = page.add(i * 0x100);
            mdl.write_bytes(0, 0x100);
            describe(mdl, data as u64, len as u32);
            parts.push((direction, mdl as u64, len));
        }
    }
    let wanted: usize = parts.iter().map(|p| p.2).sum();
    let count = parts.len();
    let first = parts[0].0;
    let s = state();
    let config = s.config.unwrap_or_default();
    let attributes = s.request_attributes.as_ref().map_or(core::ptr::null(), |a| a.as_ptr().cast());
    let device = host().state().device;
    let mut request = Request::default();
    request.spb = Some(Transfer { target, parts });
    let handle = match create(Kind::Request(Box::new(request)), attributes, device) {
        Ok(handle) => handle,
        Err(status) => {
            memory::free(page);
            return Err(status);
        }
    };
    s.active = true;
    match (count, first) {
        (2.., _) => call!(config[8], device, target, handle, count as u32),
        (_, FROM_DEVICE) => call!(config[6], device, target, handle, wanted),
        _ => call!(config[7], device, target, handle, wanted),
    };
    let mut end = None;
    let mut done = || {
        end = wdfusb::request(handle).end;
        end.is_some()
    };
    let mut ended = context::wait(Some(LIMIT_MS), &mut done);
    if !ended {
        // The driver stops the hardware and completes the request.
        let cancel = core::mem::take(&mut wdfusb::request(handle).cancel);
        if cancel != 0 {
            let old = context::raise(DISPATCH);
            call!(cancel, handle);
            context::lower(old);
            ended = context::wait(Some(LIMIT_MS), &mut done);
        }
    }
    state().active = false;
    if !ended {
        // The hardware may still write to the memory, so it stays.
        return Err(STUCK);
    }
    let info = wdfusb::request(handle).info as usize;
    let result = match end {
        Some(OK) if info == wanted => Ok(core::slice::from_raw_parts(rx, job.rx).to_vec()),
        Some(OK) => Err(0xc000_009c), // too short
        Some(status) => Err(status),
        None => Err(STUCK),
    };
    wdf::delete(handle);
    memory::free(page);
    result
}
/// So many transfers in a row without an end: the controller stands still.
const SLOW: u32 = 3;
const STUCK: u32 = 0xc000_00b5; // STATUS_IO_TIMEOUT

// ---- the bus for anyOS ---------------------------------------------------------------------------------
type Answer = Arc<Spinlock<Option<Result<Vec<u8>, u32>>>>;
struct Job {
    address: u8,
    hz: u32,
    tx: Vec<u8>,
    rx: usize,
    answer: Answer,
}
struct Bus {
    place: Place,
    host: &'static Host,
    jobs: Spinlock<VecDeque<Job>>,
    stuck: AtomicBool,
}
static BUSES: Spinlock<Vec<&'static Bus>> = Spinlock::new(Vec::new());

unsafe extern "win64" fn present(bus: u64, _: u64) {
    let bus = &*(bus as *const Bus);
    let mut row = 0;
    while !bus.stuck.load(Ordering::Acquire) {
        while let Some(job) = { let job = bus.jobs.lock().pop_front(); job } {
            let since = pit::real_ms_since_boot();
            let result = run(&job);
            let late = result.is_err() && pit::real_ms_since_boot() - since >= LIMIT_MS / 2;
            row = if late { row + 1 } else { 0 };
            if let Err(status) = result {
                crate::serial_verbose_println!("NT driver: I2C request ended with {:#x}", status);
                // Never taken back: the built-in driver may have the controller by then.
                if status == STUCK || row >= SLOW {
                    bus.stuck.store(true, Ordering::Release);
                }
            }
            *job.answer.lock() = Some(result);
            if bus.stuck.load(Ordering::Acquire) {
                return;
            }
        }
        context::outside(|| context::pause(1));
    }
}
/// The controller driver runs: offer its bus.
pub(super) fn begin(h: &'static Host) -> Result<(), String> {
    let bus: &'static Bus = Box::leak(Box::new(Bus {
        place: super::place(&h.device),
        host: h,
        jobs: Spinlock::new(VecDeque::new()),
        stuck: AtomicBool::new(false),
    }));
    if !kernel::spawn(present as *const () as u64, bus as *const Bus as u64, 0) {
        return Err("no thread for requests".into());
    }
    BUSES.lock().push(bus);
    crate::drivers::input::i2c_hid::bus_ready();
    Ok(())
}
fn find(place: Place) -> Option<&'static Bus> {
    let alive = |b: &&Bus| b.place == place && !b.host.domain.dead() && !b.stuck.load(Ordering::Acquire);
    BUSES.lock().iter().copied().find(alive)
}
pub(crate) fn ready(place: Place) -> bool {
    find(place).is_some()
}
/// The driver runs, but no longer ends what it is asked for.
pub(crate) fn broken(place: Place) -> bool {
    BUSES.lock().iter().any(|b| b.place == place && !b.host.domain.dead() && b.stuck.load(Ordering::Acquire))
}
/// Write `tx`, then read into `rx` after a repeated start.
pub(crate) fn transfer(place: Place, address: u8, hz: u32, tx: &[u8], rx: &mut [u8]) -> bool {
    let Some(bus) = find(place) else { return false };
    if tx.len() > MOST || rx.len() > MOST || tx.len() + rx.len() == 0 {
        return false;
    }
    let answer: Answer = Arc::new(Spinlock::new(None));
    bus.jobs.lock().push_back(Job { address, hz, tx: tx.to_vec(), rx: rx.len(), answer: answer.clone() });
    let since = pit::real_ms_since_boot();
    loop {
        let result = answer.lock().take();
        match result {
            Some(Ok(data)) => {
                rx.copy_from_slice(&data);
                return true;
            }
            Some(Err(_)) => return false,
            None if bus.host.domain.dead() || bus.stuck.load(Ordering::Acquire) => return false,
            // Its thread does not come back from the driver.
            None if pit::real_ms_since_boot() - since > 10 * LIMIT_MS => {
                bus.stuck.store(true, Ordering::Release);
                return false;
            }
            None => context::pause(1),
        }
    }
}
