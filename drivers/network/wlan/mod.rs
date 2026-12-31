// SPDX-License-Identifier: MIT
//! Wireless adapters whose permissively licensed vendor driver runs on
//! `drivers/compat`. One worker thread owns the driver and its DMA area.
//! Management and network callbacks only enqueue bounded requests, and all
//! driver callbacks arrive on the worker.
#[path = "../iwl_wifi/softmac.rs"]
mod softmac;
mod binding;
mod cache;
mod events;
mod recovery;
use events::LOST;
mod scan;
mod slot;
mod startup;
mod transition;
mod tx;
use tx::send;
use transition::Step;
use startup::{policy, Startup};

use super::dma_domain::Remappers;
use crate::drivers::hal;
use crate::{
    arch::x86::{acpi::AcpiInfo, pad_host::DeviceMapping, pit},
    drivers::{firmware::File, network, pci},
    memory::{address::PhysAddr, physical, physmap, FRAME_SIZE},
    net::wifi::{self, open_station::Event},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, collections::VecDeque, vec::Vec};
use core::{
    ffi::{c_char, c_void, CStr},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use libwifi::{wpa_core::EntropyError, Beacon, WifiSecurity, SCAN_LIMIT};
use zeroize::Zeroizing;

const DMA_BYTES: usize = 8 << 20;
const QUEUE: usize = 256;

/// There is a built-in driver for this adapter, even if it waits for a choice.
pub fn recognized(p: &pci::PciDevice) -> bool {
    policy(p.vendor_id, p.device_id) != Startup::Disabled
}

/// Frames handed to the radio and not yet reported back.
const IN_FLIGHT: u32 = 64;
/// Consecutive unacknowledged frames, each already retried by the radio.
const UNANSWERED: u32 = 48;
const NAME: &str = "Wireless LAN";

#[repr(C)]
#[derive(Clone, Copy)]
struct Device {
    vendor: u16,
    device: u16,
    subsystem_vendor: u16,
    subsystem_device: u16,
    revision: u8,
}
#[repr(C)]
struct Bss {
    bssid: [u8; 6],
    mhz: u16,
    interval: u16,
    dtim: u8,
    ssid: [u8; 32],
    ssid_length: u8,
    basic: u32,
    rates: u32,
}
extern "C" {
    fn wlan_supported(d: *const Device) -> *const c_char;
    fn wlan_memory(area: *mut u8, bus: u64, bytes: usize);
    fn wlan_open(d: *const Device, own: *const u8, mac: *mut u8) -> i32;
    fn wlan_close();
    fn wlan_poll();
    fn wlan_scan() -> i32;
    fn wlan_scan_cancel();
    fn wlan_join(b: *const Bss) -> i32;
    fn wlan_associated(aid: u16) -> i32;
    fn wlan_authorized() -> i32;
    fn wlan_leave();
    fn wlan_send(p: *const u8, n: u32, cookie: u32) -> i32;
}

/// Static text only: no network names, addresses or credentials.
static STATUS: Spinlock<(&'static str, &'static str)> = Spinlock::new(("", ""));
fn status(text: &'static str) {
    STATUS.lock().1 = text;
}
pub(crate) fn diagnostic() -> Option<alloc::string::String> {
    let (name, text) = *STATUS.lock();
    (!name.is_empty()).then(|| alloc::format!("{}: {}", name, text))
}

// ---- requests from the system -------------------------------------------
struct Join {
    id: u64,
    bss: wifi::BssInfo,
    credential: Zeroizing<Vec<u8>>,
}
struct Control {
    scan: Option<u64>,
    scan_cancelled: bool,
    join: Option<Join>,
    /// Generation that owns the station until it is cancelled or ends.
    active: Option<u64>,
    enabled: bool,
    online: bool,
    rx: VecDeque<Vec<u8>>,
    tx: VecDeque<Vec<u8>>,
}
struct Adapter(Spinlock<Control>);
static RADIO: Adapter = Adapter(Spinlock::new(Control {
    scan: None,
    join: None,
    active: None,
    enabled: true,
    scan_cancelled: false,
    online: false,
    rx: VecDeque::new(),
    tx: VecDeque::new(),
}));

impl wifi::Radio for Adapter {
    fn scan(&self, id: u64) -> bool {
        let mut q = self.0.lock();
        if !q.enabled || q.scan.is_some() || q.active.is_some() || !events::accepting() {
            return false;
        }
        q.queue_scan(id);
        true
    }
    fn supports(&self, security: WifiSecurity) -> bool {
        matches!(
            security,
            WifiSecurity::Open
                | WifiSecurity::Wpa2Personal
                | WifiSecurity::Transition
                | WifiSecurity::Wpa3Personal
        )
    }
    fn join(&self, id: u64, bss: &wifi::BssInfo, credential: &[u8]) -> bool {
        if !bss.security.accepts(credential)
            || !self.supports(bss.security)
            || !libwifi::client_channel(bss.channel)
        {
            return false;
        }
        let mut q = self.0.lock();
        if !q.enabled || q.scan.is_some() || q.active.is_some() || !events::accepting() {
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
        if q.scan == Some(id) {
            q.scan = None;
        }
        if q.active == Some(id) {
            q.active = None;
            q.online = false;
            q.join = None;
        }
    }
}

struct Card([u8; 6]);
impl network::NetworkDriver for Card {
    fn name(&self) -> &str {
        NAME
    }
    fn driver_name(&self) -> &str {
        "wlan"
    }
    fn get_mac(&self) -> [u8; 6] {
        self.0
    }
    fn link_up(&self) -> bool {
        RADIO.0.lock().online
    }
    fn transmit(&mut self, packet: &[u8]) -> bool {
        if !(14..=1514).contains(&packet.len())
            || packet[6..12] != self.0
            || packet[12..14] == [0x88, 0x8e]
            || u16::from_be_bytes([packet[12], packet[13]]) < 0x0600
        {
            return false;
        }
        let mut q = RADIO.0.lock();
        if !q.online || q.tx.len() >= QUEUE {
            return false;
        }
        q.tx.push_back(packet.to_vec());
        true
    }
    fn poll_rx_into(&mut self, out: &mut Vec<Vec<u8>>) {
        let mut q = RADIO.0.lock();
        if q.online {
            out.extend(q.rx.drain(..))
        }
    }
    fn is_enabled(&self) -> bool {
        RADIO.0.lock().enabled
    }
    fn set_enabled(&mut self, on: bool) {
        let mut q = RADIO.0.lock();
        q.set_scan_enabled(on);
        if !on {
            q.online = false;
            q.active = None;
        }
    }
}

// ---- services for the driver ---------------------------------------------
struct Frame {
    mpdu: Vec<u8>,
    mhz: u16,
    dbm: i8,
}
/// Filled and drained on the worker only. The lock keeps it safe to share.
static FRAMES: Spinlock<VecDeque<Frame>> = Spinlock::new(VecDeque::new());
static SCANNED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU32 = AtomicU32::new(0);
static FAILED: AtomicU32 = AtomicU32::new(0);
static LOCATION: Spinlock<Option<pci::PciDevice>> = Spinlock::new(None);
static REGISTERS: Spinlock<Option<DeviceMapping>> = Spinlock::new(None);

fn microseconds() -> u64 {
    pit::elapsed_100ns() / 10
}
fn pause(ticks: u32) {
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}
/// The size precedes each block, rounded to keep 16-byte alignment.
fn layout(bytes: usize) -> Option<core::alloc::Layout> {
    core::alloc::Layout::from_size_align(bytes.checked_add(16)?, 16).ok()
}
#[no_mangle]
extern "C" fn host_alloc(bytes: usize) -> *mut c_void {
    let Some(block) = layout(bytes) else {
        return core::ptr::null_mut();
    };
    unsafe {
        let p = alloc::alloc::alloc_zeroed(block);
        if p.is_null() {
            return p.cast();
        }
        p.cast::<usize>().write(bytes);
        p.add(16).cast()
    }
}
#[no_mangle]
unsafe extern "C" fn host_free(p: *mut c_void) {
    if p.is_null() {
        return;
    }
    let base = p.cast::<u8>().sub(16);
    let bytes = base.cast::<usize>().read();
    // Received credentials never reach the driver, but data frames do.
    if let Some(block) = layout(bytes) {
        alloc::alloc::dealloc(base, block);
    }
}
#[no_mangle]
extern "C" fn host_us() -> u64 {
    microseconds()
}
#[no_mangle]
extern "C" fn host_pause(us: u64) {
    if us >= 500 {
        pause((us.div_ceil(1000)).clamp(1, 1000) as u32);
    } else {
        // A device that does not answer makes the driver poll for seconds.
        // Give the processor away after a millisecond of that.
        static SPENT: AtomicU32 = AtomicU32::new(0);
        if SPENT.fetch_add(us as u32, Ordering::Relaxed) >= 1000 {
            SPENT.store(0, Ordering::Relaxed);
            return pause(1);
        }
        let start = microseconds();
        while microseconds().wrapping_sub(start) < us {
            core::hint::spin_loop();
        }
    }
}
#[no_mangle]
unsafe extern "C" fn host_log(level: i32, text: *const c_char) {
    // The runtime terminates every line and leaves addresses out.
    let text = CStr::from_ptr(text).to_str().unwrap_or("?").trim_end();
    if level <= 1 {
        crate::serial_println!("WLAN: {}", text);
    } else {
        crate::serial_verbose_println!("WLAN: {}", text);
    }
}
#[no_mangle]
extern "C" fn host_random() -> u32 {
    let mut out = [0; 4];
    crate::crypto::random::fill_from_rng(&mut out);
    u32::from_le_bytes(out)
}
fn config(offset: i32, size: i32, write: Option<u32>) -> Option<u32> {
    let at = u8::try_from(offset).ok()?;
    let p = LOCATION.lock();
    let p = p.as_ref()?;
    pci::config_access(p.bus, p.device, p.function, at, size as u8, write)
}
#[no_mangle]
unsafe extern "C" fn host_config_read(offset: i32, size: i32, value: *mut u32) -> i32 {
    match config(offset, size, None) {
        Some(v) => {
            *value = v;
            0
        }
        None => -5,
    }
}
#[no_mangle]
extern "C" fn host_config_write(offset: i32, size: i32, value: u32) -> i32 {
    config(offset, size, Some(value)).map_or(-5, |_| 0)
}
#[no_mangle]
extern "C" fn host_bar(index: i32) -> *mut c_void {
    if let Some(m) = REGISTERS.lock().as_ref() {
        return m.base() as *mut c_void;
    }
    let Some(p) = LOCATION.lock().clone() else {
        return core::ptr::null_mut();
    };
    let Some((base, bytes)) = usize::try_from(index).ok().and_then(|i| aperture(&p, i)) else {
        return core::ptr::null_mut();
    };
    let mut slot = REGISTERS.lock();
    if slot.is_none() {
        *slot = DeviceMapping::new(base, bytes);
    }
    slot.as_ref().map_or(core::ptr::null_mut(), |m| m.base() as *mut c_void)
}
#[no_mangle]
unsafe extern "C" fn host_firmware(name: *const c_char, size: *mut usize) -> *const u8 {
    let Some(file) = CStr::from_ptr(name).to_str().ok().and_then(|n| n.rsplit('/').next()) else {
        return core::ptr::null();
    };
    let path = alloc::format!("/System/Drivers/wifi/{}", file);
    let Some(bytes) = File::open(&path).and_then(|f| f.contents(8 << 20)) else {
        return core::ptr::null();
    };
    let copy = host_alloc(bytes.len()).cast::<u8>();
    if !copy.is_null() {
        copy.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        *size = bytes.len();
    }
    copy
}
#[no_mangle]
unsafe extern "C" fn host_frame(p: *const u8, n: u32, mhz: u16, dbm: i8, _decrypted: bool) {
    let mpdu = core::slice::from_raw_parts(p, n as usize).to_vec();
    let mut q = FRAMES.lock();
    if q.len() < 2 * QUEUE {
        q.push_back(Frame { mpdu, mhz, dbm });
    }
}
#[no_mangle]
extern "C" fn host_scan_done(_aborted: bool) {
    SCANNED.store(true, Ordering::Release);
}
// ---- adapter setup -------------------------------------------------------
fn describe(p: &pci::PciDevice) -> Device {
    let [vendor, device] = p.subsystem.unwrap_or([0; 2]);
    Device {
        vendor: p.vendor_id,
        device: p.device_id,
        subsystem_vendor: vendor,
        subsystem_device: device,
        revision: p.revision_id,
    }
}

/// Address and size of a memory BAR. Decoding is off while the size is read.
fn aperture(p: &pci::PciDevice, index: usize) -> Option<(u64, usize)> {
    let low = *p.bars.get(index)?;
    let wide = match low & 7 {
        0 => false,
        4 => true,
        _ => return None,
    };
    let base = u64::from(low & !15) | if wide { u64::from(*p.bars.get(index + 1)?) << 32 } else { 0 };
    let at = 0x10 + index as u8 * 4;
    let access = |o, w, v| pci::config_access(p.bus, p.device, p.function, o, w, v);
    let command = access(4, 2, None)?;
    if base == 0 || access(at, 4, None)? != low {
        return None;
    }
    access(4, 2, Some(command & !7))?;
    access(at, 4, Some(u32::MAX))?;
    let mask = access(at, 4, None)?;
    access(at, 4, Some(low))?;
    access(4, 2, Some(command))?;
    let bytes = (!(mask & !15)).wrapping_add(1) as usize;
    (bytes.is_power_of_two() && (4096..=16 << 20).contains(&bytes) && base % bytes as u64 == 0)
        .then_some((base, bytes))
}

fn command(p: &pci::PciDevice, on: bool) -> bool {
    let access = |v| pci::config_access(p.bus, p.device, p.function, 4, 2, v);
    let Some(now) = access(None) else { return false };
    // Memory decoding stays on. Legacy interrupts stay off, because the
    // worker reads the interrupt status itself.
    let next = if on { now | 0x406 } else { (now | 0x402) & !4 };
    access(Some(next));
    access(None).is_some_and(|v| v != 0xffff && v & 0x406 == next & 0x406)
}

/// Leave D3hot, as after a warm start from another system.
fn power_on(p: &pci::PciDevice) -> bool {
    let access = |o, w, v| pci::config_access(p.bus, p.device, p.function, o, w, v);
    let mut at = access(0x34, 1, None).unwrap_or(0) & 0xfc;
    for _ in 0..48 {
        if at < 0x40 {
            return true;
        }
        let Some(head) = access(at as u8, 2, None) else { return false };
        if head & 0xff == 1 {
            let Some(state) = access(at as u8 + 4, 2, None) else { return false };
            if state & 3 != 0 {
                access(at as u8 + 4, 2, Some(state & !0x8003));
                pause(20);
                return access(at as u8 + 4, 2, None).is_some_and(|v| v & 3 == 0);
            }
            return true;
        }
        at = head >> 8 & 0xfc;
    }
    true
}

struct Area {
    base: PhysAddr,
    ptr: *mut u8,
}
impl Area {
    fn allocate() -> Option<Self> {
        let pages = DMA_BYTES / FRAME_SIZE;
        // The adapters form 32-bit addresses. With much memory the first
        // choice may lie above that, and the low zone has to help out.
        for policy in [physical::FrameAllocPolicy::Any, physical::FrameAllocPolicy::LowIdentity] {
            let Some(base) = physical::alloc_contiguous_with(pages, policy) else { continue };
            let last = PhysAddr::new(base.as_u64() + DMA_BYTES as u64 - 1);
            let ptr = physmap::phys_to_virt(last).and_then(|_| physmap::phys_to_virt(base));
            // Dropping an unsuitable area gives its memory back.
            let area = Self { base, ptr: ptr.unwrap_or(core::ptr::null_mut()) };
            if area.ptr.is_null() || last.as_u64() > u64::from(u32::MAX) {
                continue;
            }
            unsafe { area.ptr.write_bytes(0, DMA_BYTES) };
            return Some(area);
        }
        None
    }
}
impl Drop for Area {
    fn drop(&mut self) {
        for page in 0..DMA_BYTES / FRAME_SIZE {
            physical::free_frame(PhysAddr::new(self.base.as_u64() + (page * FRAME_SIZE) as u64));
        }
    }
}

static UNITS: Spinlock<Option<Remappers<'static>>> = Spinlock::new(None);

/// Only offer a registered station driver, never the receive-only diagnostic.
pub(crate) fn can_try(p: &pci::PciDevice) -> bool {
    policy(p.vendor_id, p.device_id) == Startup::Trial
        && !unsafe { wlan_supported(&describe(p)) }.is_null()
}

// Apply the same restrictions at boot, after sleep and after Windows exits.
fn allowed(p: &pci::PciDevice) -> bool {
    match policy(p.vendor_id, p.device_id) {
        Startup::Disabled => false,
        Startup::Trial => super::selection::selected(p),
        Startup::Automatic => super::selection::permitted(p, true),
    }
}

/// Run once after the root filesystem is mounted.
pub(crate) fn inspect_installed(acpi: Option<&AcpiInfo>) {
    let found = pci::devices().iter().find_map(|p| {
        if p.class_code != 2 || !allowed(p) {
            return None;
        }
        let name = unsafe { wlan_supported(&describe(p)) };
        (!name.is_null()).then(|| (p.clone(), unsafe { CStr::from_ptr(name) }))
    });
    let Some((device, name)) = found else { return };
    // A Windows driver package the user chose for this device
    if !super::selection::selected(&device) && crate::drivers::nt::claims(&device) {
        return;
    }
    let units = Remappers::new(acpi).map(Remappers::into_owned);
    binding::start(device, name, units);
}
/// The built-in driver was started for this device.
pub(crate) fn uses(p: &pci::PciDevice) -> bool {
    LOCATION.lock().as_ref().is_some_and(|l| same_device(l, p))
}

fn same_device(l: &pci::PciDevice, p: &pci::PciDevice) -> bool {
    (l.bus, l.device, l.function) == (p.bus, p.device, p.function)
}
/// It has the radio under control, connected or not.
pub(crate) fn runs(p: &pci::PciDevice) -> bool {
    uses(p) && RUNS.load(Ordering::Acquire)
}
static RUNS: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
pub(crate) use binding::stop;
type SleepState = (pci::PciDevice, Remappers<'static>);
static RESTING: Spinlock<Option<SleepState>> = Spinlock::new(None);
pub(crate) use binding::{rest, wake};
pub(crate) fn serves(at: (u8, u8, u8)) -> bool {
    LOCATION.lock().as_ref().is_some_and(|p| (p.bus, p.device, p.function) == at)
}
pub(crate) fn rested() -> bool {
    LOCATION.lock().is_none()
}
/// Serve the device after a Windows driver gave it up.
pub(crate) fn resume(device: &pci::PciDevice, units: Option<Remappers<'static>>) -> bool {
    if !allowed(device) { return false; }
    let name = unsafe { wlan_supported(&describe(device)) };
    if name.is_null() {
        return false;
    }
    binding::start(device.clone(), unsafe { CStr::from_ptr(name) }, units)
}

/// Shows which driver serves the device.
struct Bound(&'static str);
impl hal::Driver for Bound {
    fn name(&self) -> &str {
        self.0
    }
    fn driver_type(&self) -> hal::DriverType {
        hal::DriverType::Network
    }
    fn init(&mut self) -> Result<(), hal::DriverError> {
        Ok(())
    }
    fn read(&self, _: usize, _: &mut [u8]) -> Result<usize, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
    fn write(&self, _: usize, _: &[u8]) -> Result<usize, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
    fn ioctl(&mut self, _: u32, _: u32) -> Result<u32, hal::DriverError> {
        Err(hal::DriverError::NotSupported)
    }
}

extern "C" fn worker() {
    let Some(units) = UNITS.lock().clone() else {
        scheduler::exit_current(0);
        return;
    };
    scheduler::affinity::avoid_first_cpu();
    recovery::run(&units);
    slot::handover();
    // The registers belong to the next driver.
    *REGISTERS.lock() = None;
    binding::release();
    scheduler::exit_current(0);
}
const FINAL: &str = "device cannot be stopped, DMA memory kept";

/// One driver life from a cold start to a clean stop.
fn session() -> &'static str {
    let Some(p) = LOCATION.lock().clone() else { return "device missing" };
    if !power_on(&p) || !command(&p, false) {
        return "device does not leave its sleep state";
    }
    let Some(area) = Area::allocate() else { return "no contiguous DMA memory" };
    if !command(&p, true) {
        return "bus mastering unavailable";
    }
    let mut mac = [0; 6];
    unsafe { wlan_memory(area.ptr, area.base.as_u64(), DMA_BYTES) };
    events::reset();
    let result = unsafe { wlan_open(&describe(&p), core::ptr::null(), mac.as_mut_ptr()) };
    let why = match result {
        0 => {
            let why = serve(mac);
            unsafe { wlan_close() };
            why
        }
        -2 => "firmware missing",
        code => {
            crate::serial_println!("WLAN: start failed with {}", code);
            "adapter did not start"
        }
    };
    FRAMES.lock().clear();
    if !command(&p, false) {
        core::mem::forget(area);
        return FINAL;
    }
    // Posted writes from the adapter have to arrive before pages are reused.
    pause(20);
    why
}

fn serve(mac: [u8; 6]) -> &'static str {
    if !wifi::attach(&RADIO) {
        return "another radio is in use";
    }
    RUNS.store(true, Ordering::Release);
    status("ready");
    crate::serial_println!("WLAN: ready");
    // Latest beacon of each network from the last scan.
    let mut heard: Vec<Frame> = Vec::new();
    let why = loop {
        if let Err(why) = events::poll() {
            break why;
        }
        if STOP.load(Ordering::Acquire) {
            break "stopped";
        }
        FRAMES.lock().clear();
        let (scan, join, enabled) = {
            let mut q = RADIO.0.lock();
            (q.scan, q.join.take(), q.enabled)
        };
        if let Some(join) = join {
            let id = join.id;
            status("connecting");
            let end = connect(join, mac, &heard);
            finish(id);
            status(end.unwrap_or_else(|why| why));
            if let Err(why) = end {
                break why;
            }
        } else if let Some(id) = scan {
            let done = scan::sweep(id, &mut heard);
            {
                let mut q = RADIO.0.lock();
                if q.scan == Some(id) {
                    q.scan = None;
                }
            }
            wifi::complete_scan(id);
            if !done {
                break "scan failed";
            }
        } else {
            // Network settings take the interface lock before RADIO.
            if !enabled {
                slot::restore_disabled(mac);
            }
            pause(10);
        }
    };
    RUNS.store(false, Ordering::Release);
    wifi::detach(&RADIO);
    let mut q = RADIO.0.lock();
    q.scan = None;
    q.join = None;
    q.active = None;
    q.online = false;
    why
}

fn collect(id: u64, heard: &mut Vec<Frame>) {
    loop {
        let Some(f) = FRAMES.lock().pop_front() else { return };
        if f.mpdu.len() < 36 || !matches!(f.mpdu[0], 0x80 | 0x50) {
            continue;
        }
        let Some(channel) = cache::channel(f.mhz) else { continue };
        cache::remember(id, heard, f, channel);
    }
}

// ---- station -------------------------------------------------------------
fn nonce(out: &mut [u8; 32]) -> Result<(), EntropyError> {
    if crate::crypto::random::fill_from_rng(out) == out.len() {
        Ok(())
    } else {
        Err(EntropyError)
    }
}
/// Basic rates, all rates, DTIM period. Bits: 1, 2, 5.5, 11, 6, 9 … 54.
fn rates(mut ies: &[u8]) -> (u32, u32, u8) {
    const ALL: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];
    let (mut basic, mut all, mut dtim) = (0, 0, 1);
    while let [id, n, rest @ ..] = ies {
        let Some(item) = rest.get(..usize::from(*n)) else { break };
        match id {
            1 | 50 => {
                for r in item {
                    if let Some(i) = ALL.iter().position(|a| *a == r & 127) {
                        all |= 1 << i;
                        basic |= u32::from(r >> 7) << i;
                    }
                }
            }
            5 if item.len() > 1 => dtim = item[1].max(1),
            _ => {}
        }
        ies = &rest[item.len()..];
    }
    (basic, all, dtim)
}

/// `Ok` leaves the adapter ready for the next request.
fn connect(join: Join, mac: [u8; 6], heard: &[Frame]) -> Result<&'static str, &'static str> {
    let Join { id, bss, credential } = join;
    let name = &bss.ssid[..bss.ssid_len];
    let Some(beacon) = heard.iter().find(|h| {
        h.mpdu[16..22] == bss.bssid && cache::channel(h.mhz) == Some(bss.channel)
    }) else {
        return Ok("selected network is no longer known");
    };
    let ies = &beacon.mpdu[36..];
    let word = |at| u16::from_le_bytes([beacon.mpdu[at], beacon.mpdu[at + 1]]);
    let Some(advert) = Beacon::parse(word(34), ies) else {
        return Ok("selected network is no longer known");
    };
    let (basic, all, dtim) = rates(ies);
    let mut target = Bss {
        bssid: bss.bssid,
        mhz: beacon.mhz,
        interval: word(32),
        dtim,
        ssid: [0; 32],
        ssid_length: name.len() as u8,
        basic,
        rates: all,
    };
    target.ssid[..name.len()].copy_from_slice(name);
    // Retry removal if the last disconnect ran out of time under RX load.
    slot::release();
    if !network::try_register_wifi(Box::new(Card(mac))) {
        return Ok("data slot occupied");
    }
    tx::begin();
    match transition::join(id, &target) {
        Step::Accepted => {}
        Step::Refused => return Ok("channel or network not permitted"),
        Step::Cancelled => return Ok("disconnected"),
    }
    let now = || microseconds() / 1000;
    let Some(mut station) =
        softmac::Session::start(id, mac, &bss, &advert, &credential, nonce, now())
    else {
        return Ok("network profile rejected");
    };
    drop(credential);
    let start = now();
    let mut online = false;
    let end = loop {
        let lost = match events::poll() {
            Ok(lost) => lost,
            Err(why) => break Err(why),
        };
        if RADIO.0.lock().active != Some(id) {
            break Ok("disconnected");
        }
        if lost || STOP.load(Ordering::Acquire) {
            break Ok("access point is gone");
        }
        if !online && now() - start > 15_000 {
            break Ok("access point did not complete the connection");
        }
        if FAILED.load(Ordering::Acquire) >= UNANSWERED {
            break Ok("access point no longer answers");
        }
        let mut lost = false;
        let mut busy = false;
        let mut delivered = false;
        loop {
            let Some(f) = FRAMES.lock().pop_front() else { break };
            if f.mpdu.len() < 24 || matches!(f.mpdu[0], 0x80 | 0x40 | 0x50) {
                continue;
            }
            busy = true;
            match station.receive(&f.mpdu, now()) {
                Err(()) => {
                    lost = true;
                    break;
                }
                Ok(Some(ethernet)) if online => {
                    let mut q = RADIO.0.lock();
                    if q.active == Some(id) && q.rx.len() < QUEUE {
                        q.rx.push_back(ethernet);
                        delivered = true;
                    }
                }
                _ => {}
            }
        }
        if lost || !station.tick(now()) {
            break Ok("access point ended the connection");
        }
        if delivered {
            // Like a receive interrupt of a wired card. No lock is held.
            crate::net::poll_rx();
        }
        let mut step = Step::Accepted;
        while let Some(event) = station.next() {
            busy = true;
            step = match event {
                Event::Associate(frame) => transition::request(id, &frame),
                Event::Associated(aid) => transition::associate(id, bss.bssid, aid),
                _ => Step::Accepted,
            };
            if step != Step::Accepted {
                break;
            }
        }
        let ready = step == Step::Accepted && !online && station.ready();
        if ready {
            step = transition::authorize(id);
        }
        match step {
            Step::Cancelled => break Ok("disconnected"),
            Step::Refused => break Err("driver refused a station step"),
            Step::Accepted => {}
        }
        if ready {
            match transition::select(id) {
                Step::Accepted => {}
                Step::Cancelled => break Ok("disconnected"),
                Step::Refused => break Ok("network interface busy"),
            }
            wifi::port_authorized(id, bss.bssid, bss.security);
            if !wifi::is_connected() {
                break Ok("connection superseded");
            }
            status("connected");
            online = true;
        }
        if online {
            while let Some(packet) = tx::next(id) {
                busy = true;
                if let Some(frame) = station.transmit(&packet) {
                    send(&frame);
                }
            }
        }
        if !busy {
            pause(1);
        }
    };
    station.leave();
    while let Some(Event::Associate(frame)) = station.next() {
        send(&frame);
    }
    end
}
/// Return the interface to the system after any end of a connection.
fn finish(id: u64) {
    unsafe { wlan_leave() };
    {
        let mut q = RADIO.0.lock();
        q.online = false;
        if q.active == Some(id) {
            q.active = None;
        }
    }
    wifi::link_down(id);
    slot::release();
    let mut q = RADIO.0.lock();
    q.rx.clear();
    q.tx.clear();
}
