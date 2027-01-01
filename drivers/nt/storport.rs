// SPDX-License-Identifier: MIT
//! Port side for Storport miniport drivers. Each adapter has one thread. It
//! starts requests, runs the interrupt and DPC routines and nothing else
//! enters the driver. Offsets are those of the 64-bit Windows structures.
use super::{
    context::{self, Context},
    interrupt::{self, Line, Message},
    memory::{self, Run},
    system,
};
use crate::{
    arch::x86::{pad_host::DeviceMapping, pit},
    drivers::{
        pci::{self, PciDevice},
        storage::{self, blockdev},
    },
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};

const SLOTS: usize = 8;
const BOUNCE: usize = 256 << 10;
const SECTOR: usize = 512;
const DISPATCH: u8 = 2;
const DEVICE: u8 = 5;
const INIT_BYTES: usize = 0xd0;
const UNSUPPORTED: u32 = 0xc100_0002;
const INVALID: u32 = 0xc100_0004;
const NO_MEMORY: u32 = 0xc100_0003;
const TIMEOUT_MS: u64 = 30_000;

type Find = unsafe extern "win64" fn(*mut u8, u64, u64, u64, *mut u8, *mut u8) -> u32;
type Simple = unsafe extern "win64" fn(*mut u8) -> u8;
type Request = unsafe extern "win64" fn(*mut u8, *mut u8) -> u8;
type OnMessage = unsafe extern "win64" fn(*mut u8, u32) -> u8;
type Later = unsafe extern "win64" fn(*mut u8, u64);
type Work = unsafe extern "win64" fn(*mut u8, u64, u64);
type Deferred = unsafe extern "win64" fn(*mut u8, *mut u8, u64, u64);

const FREE: u8 = 0;
const FILLING: u8 = 1;
const READY: u8 = 2;
const ACTIVE: u8 = 3;
const DONE: u8 = 4;

struct Slot {
    memory: Run,
    state: AtomicU8,
    status: AtomicU8,
    waiter: AtomicU32,
    tries: AtomicU32,
}
/// Parts of a slot: request block, sense data and transfer list share the
/// first page, then follow the driver's own area and the transfer buffer.
const SENSE: usize = 0x200;
const LIST: usize = 0x300;
const PRIVATE: usize = 0x1000;

/// Only the adapter thread uses this part.
struct Worker {
    config: Run,
    ranges: Run,
    extension: Run,
    uncached: Vec<Run>,
    pool: Vec<Run>,
    maps: Vec<DeviceMapping>,
    messages: Vec<Message>,
    deferred: Vec<(*mut u8, u64, u64)>,
    passive: Option<Simple>,
    /// Handle, time in units of 100 ns, routine and its argument. The one
    /// timer of the old interface has handle zero.
    timers: Vec<(u64, u64, u64, u64)>,
    /// Routine, its argument, and the handle of the work item
    works: Vec<(u64, u64, u64)>,
    /// Device object of the adapter, which some drivers hand to the kernel
    object: u64,
    /// The driver reports that disks came or went.
    rescan: bool,
}

/// Bus, target and unit number of a disk behind the adapter
type Address = [u8; 3];
#[derive(Clone, Copy)]
struct Unit {
    disk: u8,
    address: Address,
}

pub(super) struct Adapter {
    device: PciDevice,
    pub(super) context: Context,
    line: Line,
    init: [u8; INIT_BYTES],
    slots: Vec<Slot>,
    limit: AtomicU32,
    private: usize,
    units: Spinlock<Vec<Unit>>,
    dead: AtomicBool,
    worker: core::cell::UnsafeCell<Option<Worker>>,
}
// `worker` is confined to the adapter thread, the rest is atomic or fixed.
unsafe impl Sync for Adapter {}
unsafe impl Send for Adapter {}

static ADAPTERS: Spinlock<Vec<&'static Adapter>> = Spinlock::new(Vec::new());
/// Filled by StorPortInitialize on the thread that runs DriverEntry.
static OFFERED: Spinlock<Vec<(u32, [u8; INIT_BYTES])>> = Spinlock::new(Vec::new());

pub(super) unsafe fn field<T: Copy>(base: *const u8, at: usize) -> T {
    base.add(at).cast::<T>().read_unaligned()
}
pub(super) unsafe fn set<T>(base: *mut u8, at: usize, value: T) {
    base.add(at).cast::<T>().write_unaligned(value)
}
fn now_ms() -> u64 {
    pit::elapsed_100ns() / 10_000
}
fn pause(ticks: u32) {
    scheduler::sleep_until(pit::get_ticks().wrapping_add(ticks));
}

impl Adapter {
    fn worker(&self) -> &mut Worker {
        unsafe { (*self.worker.get()).as_mut().unwrap() }
    }
    fn extension(&self) -> *mut u8 {
        unsafe { self.worker().extension.ptr.add(64) }
    }
    fn routine<T: Copy>(&self, at: usize) -> Option<T> {
        assert!(core::mem::size_of::<T>() == 8);
        let p: u64 = unsafe { field(self.init.as_ptr(), at) };
        (p != 0).then(|| unsafe { core::mem::transmute_copy(&p) })
    }
    /// The driver's context pointer leads back to its adapter.
    unsafe fn of(extension: *mut u8) -> &'static Adapter {
        &*(field::<usize>(extension.sub(8), 0) as *const Adapter)
    }

    // ---- requests, on the adapter thread --------------------------------
    unsafe fn begin(&self, index: usize) {
        let slot = &self.slots[index];
        let p = slot.memory.ptr;
        let extension = self.extension();
        slot.state.store(ACTIVE, Ordering::Release);
        if let Some(build) = self.routine::<Request>(0x80) {
            let go = self.context.at(DISPATCH, || build(extension, p));
            // The driver may already have completed the request.
            if go == 0 || slot.state.load(Ordering::Acquire) != ACTIVE {
                return;
            }
        }
        if let Some(start) = self.routine::<Request>(0x10) {
            self.context.at(DISPATCH, || start(extension, p));
        }
    }
    fn complete(&self, block: *mut u8) {
        let Some(slot) = self.slots.iter().find(|s| s.memory.ptr == block) else {
            crate::serial_println!("NT driver: completed an unknown request");
            return;
        };
        let status = unsafe { field::<u8>(block, 3) } & 0x3f;
        if slot.state.load(Ordering::Acquire) != ACTIVE {
            return;
        }
        // Busy: the driver has no room now.
        if status == 5 && slot.tries.fetch_add(1, Ordering::Relaxed) < 20_000 {
            slot.state.store(READY, Ordering::Release);
            return;
        }
        slot.status.store(status, Ordering::Release);
        slot.state.store(DONE, Ordering::Release);
        let waiter = slot.waiter.load(Ordering::Acquire);
        if waiter != 0 {
            scheduler::wake_thread(waiter);
        }
    }
    /// One round. Reports whether there was anything to do.
    fn pump(&self) -> bool {
        let extension = self.extension();
        let mut busy = false;
        if self.worker().messages.is_empty() {
            // Without messages the interrupt line stays off and the routine
            // looks for finished requests.
            if let Some(check) = self.routine::<Simple>(0x18) {
                busy |= self.context.at(DEVICE, || unsafe { check(extension) }) != 0;
            }
        } else {
            let pending = self.line.pending.swap(0, Ordering::AcqRel);
            let on_message: u64 = unsafe { field(self.worker().config.ptr, 0x98) };
            for i in 0..4 {
                if pending & 1 << i != 0 && on_message != 0 {
                    let run: OnMessage = unsafe { core::mem::transmute(on_message) };
                    self.context.at(DEVICE, || unsafe { run(extension, i) });
                    busy = true;
                }
            }
        }
        while !self.worker().deferred.is_empty() {
            let (dpc, a, b) = self.worker().deferred.remove(0);
            let run: u64 = unsafe { field(dpc, 0x18) };
            let run: Deferred = unsafe { core::mem::transmute(run) };
            self.context.at(DISPATCH, || unsafe { run(dpc, extension, a, b) });
            busy = true;
        }
        let now = pit::elapsed_100ns();
        while let Some(i) = self.worker().timers.iter().position(|t| t.1 <= now) {
            let (handle, _, run, argument) = self.worker().timers.swap_remove(i);
            // The old interface has no argument.
            self.context.at(DISPATCH, || unsafe {
                if handle == 0 {
                    core::mem::transmute::<u64, Simple>(run)(extension);
                } else {
                    core::mem::transmute::<u64, Later>(run)(extension, argument);
                }
            });
            busy = true;
        }
        while !self.worker().works.is_empty() {
            let (run, argument, item) = self.worker().works.remove(0);
            unsafe { core::mem::transmute::<u64, Work>(run)(extension, argument, item) };
            busy = true;
        }
        for i in 0..self.slots.len() {
            if self.slots[i].state.load(Ordering::Acquire) == READY {
                unsafe { self.begin(i) };
                busy |= self.slots[i].state.load(Ordering::Acquire) != READY;
            }
        }
        busy
    }
    fn active(&self) -> bool {
        self.slots.iter().any(|s| s.state.load(Ordering::Acquire) == ACTIVE)
    }

    // ---- requests, on any thread ----------------------------------------
    fn acquire(&self) -> Option<&Slot> {
        let start = now_ms();
        loop {
            if self.dead.load(Ordering::Acquire) {
                return None;
            }
            let free = self.slots.iter().find(|s| {
                s.state.compare_exchange(FREE, FILLING, Ordering::AcqRel, Ordering::Relaxed).is_ok()
            });
            if free.is_some() || now_ms() - start > TIMEOUT_MS {
                return free;
            }
            pause(1);
        }
    }
    unsafe fn fill(&self, slot: &Slot, to: Address, command: &[u8], bytes: usize, out: bool) {
        let p = slot.memory.ptr;
        p.write_bytes(0, PRIVATE + self.private);
        let base = slot.memory.physical();
        let index = self.slots.iter().position(|s| core::ptr::eq(s, slot)).unwrap_or(0) as u32;
        let data = if bytes == 0 { 0 } else { p as u64 + (PRIVATE + self.private) as u64 };
        let private = if self.private == 0 { 0 } else { p as u64 + PRIVATE as u64 };
        let sense = p as u64 + SENSE as u64;
        // Tagged queueing, and the direction of the transfer.
        let flags = 2 | if bytes == 0 { 0 } else if out { 0x80 } else { 0x40u32 };
        // Drivers name the block types they take: 1 is the old, 2 the extended.
        if field::<u32>(self.init.as_ptr(), 0xbc) & 2 != 0 {
            set(p, 0x00, 0x78u16);
            set(p, 0x02, 0x28u8);
            set(p, 0x08, 0x5352_4258u32);
            set(p, 0x0c, 1u32);
            set(p, 0x10, 0xb8u32);
            set(p, 0x18, flags);
            set(p, 0x20, index);
            set(p, 0x28, 30u32);
            set(p, 0x34, 0x80u32);
            set(p, 0x38, 1u32);
            set(p, 0x3c, bytes as u32);
            set(p, 0x40, data);
            set(p, 0x68, private);
            set(p, 0x78, 0x90u32);
            set(p, 0x80, 1u16);
            set(p, 0x84, 4u32);
            set(p, 0x88, to);
            set(p, 0x90, 0x40u32);
            set(p, 0x94, 0x20u32);
            set(p, 0x99, 252u8);
            set(p, 0x9a, command.len() as u8);
            set(p, 0xa0, sense);
            p.add(0xa8).copy_from_nonoverlapping(command.as_ptr(), command.len());
        } else {
            set(p, 0x00, 0x58u16);
            set(p, 0x05, to);
            set(p, 0x08, index as u8);
            set(p, 0x09, 0x20u8);
            set(p, 0x0a, command.len() as u8);
            set(p, 0x0b, 252u8);
            set(p, 0x0c, flags);
            set(p, 0x10, bytes as u32);
            set(p, 0x14, 30u32);
            set(p, 0x18, data);
            set(p, 0x20, sense);
            set(p, 0x38, private);
            p.add(0x48).copy_from_nonoverlapping(command.as_ptr(), command.len());
        }
        set(p, LIST, u32::from(bytes != 0));
        set(p, LIST + 16, base + (PRIVATE + self.private) as u64);
        set(p, LIST + 24, bytes as u32);
        slot.tries.store(0, Ordering::Relaxed);
        slot.waiter.store(scheduler::current_tid(), Ordering::Release);
    }
    fn run(
        &self,
        to: Address,
        command: &[u8],
        out: Option<&[u8]>,
        back: Option<&mut [u8]>,
    ) -> bool {
        let bytes = out.map_or(0, |b| b.len()) + back.as_ref().map_or(0, |b| b.len());
        self.transfer(to, command, out, back) == Some(bytes)
    }
    /// Number of bytes the device moved, or `None` after an error.
    fn transfer(
        &self,
        to: Address,
        command: &[u8],
        out: Option<&[u8]>,
        back: Option<&mut [u8]>,
    ) -> Option<usize> {
        let bytes = out.map_or(0, |b| b.len()) + back.as_ref().map_or(0, |b| b.len());
        if bytes > BOUNCE {
            return None;
        }
        let slot = self.acquire()?;
        let data = unsafe { slot.memory.ptr.add(PRIVATE + self.private) };
        unsafe {
            self.fill(slot, to, command, bytes, out.is_some());
            if let Some(b) = out {
                data.copy_from_nonoverlapping(b.as_ptr(), b.len());
            }
        }
        slot.state.store(READY, Ordering::Release);
        let own = self.line.thread.load(Ordering::Acquire) == scheduler::current_tid();
        let start = now_ms();
        let mut spins = 0;
        loop {
            if slot.state.load(Ordering::Acquire) == DONE {
                break;
            }
            if own {
                self.pump();
            } else if spins == 0 || slot.state.load(Ordering::Acquire) == READY {
                // Repeated, because a wake just before the thread falls
                // asleep has no effect.
                self.line.wake();
            }
            if self.dead.load(Ordering::Acquire) || now_ms() - start > TIMEOUT_MS {
                // The driver may still write to this slot. It stays taken.
                slot.waiter.store(0, Ordering::Release);
                if !self.dead.swap(true, Ordering::AcqRel) {
                    crate::serial_println!("NT driver: request timed out, disk disabled");
                }
                return None;
            }
            spins += 1;
            if spins < 64 {
                for _ in 0..32 {
                    core::hint::spin_loop();
                }
            } else {
                pause(1);
            }
        }
        // Success, or a transfer shorter than the buffer.
        let ok = matches!(slot.status.load(Ordering::Acquire), 1 | 0x12);
        let extended = unsafe { field::<u8>(slot.memory.ptr, 2) } == 0x28;
        let length = if extended { 0x3c } else { 0x10 };
        let moved = unsafe { field::<u32>(slot.memory.ptr, length) } as usize;
        let moved = ok.then_some(moved.min(bytes));
        if let (Some(n), Some(b)) = (moved, back) {
            unsafe { b.as_mut_ptr().copy_from_nonoverlapping(data, n) };
        }
        slot.state.store(FREE, Ordering::Release);
        moved
    }
    fn block(code: u8, lba: u64, count: u32) -> [u8; 16] {
        let mut c = [0; 16];
        c[0] = code;
        c[2..10].copy_from_slice(&lba.to_be_bytes());
        c[10..14].copy_from_slice(&count.to_be_bytes());
        c
    }
}

// ---- functions the driver imports ------------------------------------------
unsafe extern "win64" fn initialize(_driver: *mut u8, _path: u64, data: *const u8, _: u64) -> u32 {
    let size: u32 = field(data, 0);
    if size as usize != INIT_BYTES || field::<u32>(data, 4) != 5 {
        crate::serial_println!("NT driver: unsupported Storport interface ({:#x} bytes)", size);
        return 0xc000_0059; // STATUS_REVISION_MISMATCH
    }
    let mut copy = [0; INIT_BYTES];
    copy.copy_from_slice(core::slice::from_raw_parts(data, INIT_BYTES));
    OFFERED.lock().push((scheduler::current_tid(), copy));
    0
}
unsafe extern "win64" fn bus_data(
    x: *mut u8,
    kind: u32,
    _bus: u32,
    _slot: u32,
    out: *mut u8,
    bytes: u32,
) -> u32 {
    let p = &Adapter::of(x).device;
    if kind != 4 {
        return 0;
    }
    for at in 0..bytes.min(256) {
        *out.add(at as usize) = pci::pci_config_read8(p.bus, p.device, p.function, at as u8);
    }
    bytes.min(256)
}
unsafe extern "win64" fn device_base(
    x: *mut u8,
    _kind: u32,
    _bus: u32,
    address: u64,
    bytes: u32,
    ports: u8,
) -> u64 {
    if ports != 0 {
        return address;
    }
    let page = address & !4095;
    let span = (address - page + u64::from(bytes)).next_multiple_of(4096) as usize;
    let Some(map) = DeviceMapping::new(page, span) else { return 0 };
    let at = map.base() + (address - page);
    Adapter::of(x).worker().maps.push(map);
    at
}
unsafe extern "win64" fn physical(x: *mut u8, _srb: u64, p: u64, length: *mut u32) -> u64 {
    let found = memory::physical(p);
    if !length.is_null() {
        // Uncached memory is one piece, and drivers check that.
        let run = Adapter::of(x).worker().uncached.iter().map(|r| (r.ptr as u64, r.ptr as u64 + r.bytes as u64))
            .find(|(start, end)| (*start..*end).contains(&p));
        *length = match run {
            _ if found.is_none() => 0,
            Some((_, end)) => (end - p) as u32,
            None => 4096 - (p & 4095) as u32,
        };
    }
    found.unwrap_or(0)
}
unsafe extern "win64" fn uncached(x: *mut u8, _config: u64, bytes: u32) -> *mut u8 {
    let Some(run) = Run::new(bytes as usize) else { return core::ptr::null_mut() };
    let p = run.ptr;
    Adapter::of(x).worker().uncached.push(run);
    p
}
unsafe extern "win64" fn transfer_list(_x: *mut u8, block: *mut u8) -> *mut u8 {
    block.add(LIST)
}
/// One thread runs the driver, so the routine is alone already.
unsafe extern "win64" fn synchronize(
    x: *mut u8,
    routine: unsafe extern "win64" fn(*mut u8, u64) -> u8,
    argument: u64,
) -> u8 {
    Adapter::of(x).context.at(DEVICE, || routine(x, argument))
}
unsafe extern "win64" fn registry_buffer(x: *mut u8, bytes: *mut u32) -> *mut u8 {
    let Some(run) = Run::new((*bytes).clamp(1, 65536) as usize) else {
        return core::ptr::null_mut();
    };
    let p = run.ptr;
    Adapter::of(x).worker().pool.push(run);
    p
}
unsafe extern "win64" fn registry_free(x: *mut u8, p: *mut u8) {
    Adapter::of(x).worker().pool.retain(|r| r.ptr != p);
}
/// Packages carry no parameters yet: every value is absent, and drivers
/// keep their defaults.
unsafe extern "win64" fn registry_read(
    _x: *mut u8,
    _name: *const u8,
    _global: u32,
    _kind: u32,
    _out: *mut u8,
    bytes: *mut u32,
) -> u8 {
    *bytes = 0;
    0
}
unsafe extern "win64" fn set_bus_data(
    x: *mut u8, kind: u32, _bus: u32, _slot: u32, from: *const u8, at: u32, bytes: u32,
) -> u32 {
    // Only configuration space exists here.
    if kind != 4 || at >= 256 {
        return 0;
    }
    super::objects::write_config(&Adapter::of(x).device, at, from, bytes)
}
extern "win64" fn nothing() {}
extern "win64" fn refuse() -> u8 {
    0
}
unsafe extern "win64" fn now(out: *mut u64) {
    system::system_time(out);
}
extern "win64" fn wide(address: u32) -> u64 {
    address.into()
}
unsafe extern "win64" fn read_register(_x: u64, register: *const u32) -> u32 {
    register.read_volatile()
}
unsafe extern "win64" fn write_register(_x: u64, register: *mut u32, value: u32) {
    register.write_volatile(value);
}
extern "win64" fn accept() -> u8 {
    1
}
unsafe extern "win64" fn notify(kind: u32, x: *mut u8, a: u64, b: u64, c: u64, d: u64) {
    // Trace setup and output. It starts in DriverEntry, without an adapter.
    if kind == 0x0e || x.is_null() {
        return;
    }
    let adapter = Adapter::of(x);
    match kind {
        0 => adapter.complete(a as *mut u8),
        6 => {
            let timers = &mut adapter.worker().timers;
            timers.retain(|t| t.0 != 0);
            // Zero microseconds cancel the timer.
            if a != 0 && b as u32 != 0 {
                let due = pit::elapsed_100ns() + u64::from(b as u32) * 10;
                timers.push((0, due, a, 0));
            }
        }
        7 => adapter.worker().rescan = true,
        0x1000 => {
            adapter.worker().passive = (a != 0).then(|| core::mem::transmute(a));
            *(b as *mut u8) = 1;
        }
        0x1001 => {
            set(a as *mut u8, 0x18, b);
            set(a as *mut u8, 0x20, x as u64);
        }
        0x1002 => {
            let dpc = a as *mut u8;
            // A queued DPC is not queued twice.
            let fresh = !adapter.worker().deferred.iter().any(|(q, _, _)| *q == dpc);
            if fresh {
                adapter.worker().deferred.push((dpc, b, c));
            }
            if d != 0 {
                *(d as *mut u8) = fresh.into();
            }
        }
        // Locks only move the interrupt level: one thread runs the driver.
        // STOR_LOCK_HANDLE keeps the previous level behind the queue entry.
        0x1003 => {
            let level = if a == 3 { DEVICE } else { DISPATCH };
            set(c as *mut u8, 0x18, adapter.context.raise(level));
        }
        0x1004 => adapter.context.lower(field(a as *const u8, 0x18)),
        other => crate::serial_verbose_println!("NT driver: notification {:#x} ignored", other),
    }
}
/// Data address and length of a request block of either kind
unsafe fn buffer_of(block: *const u8) -> (u64, u32) {
    if field::<u8>(block, 2) == 0x28 {
        (field(block, 0x40), field(block, 0x3c))
    } else {
        (field(block, 0x18), field(block, 0x10))
    }
}
#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn extended(
    code: u32, x: *mut u8, a: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64,
) -> u32 {
    if x.is_null() {
        return INVALID;
    }
    let adapter = Adapter::of(x);
    match code {
        0 => {
            let Some(run) = Run::new(a as u32 as usize) else { return 0xc100_0003 };
            *(c as *mut u64) = run.ptr as u64;
            adapter.worker().pool.push(run);
        }
        1 => adapter.worker().pool.retain(|r| r.ptr as u64 != a),
        0x0b => *(b as *mut u32) = adapter.context.raise(DEVICE).into(),
        0x0c => adapter.context.lower(b as u8),
        0x0d => {
            let Some(m) = adapter.worker().messages.get(a as u32 as usize) else {
                return INVALID;
            };
            let out = b as *mut u8;
            set(out, 0, a as u32);
            set(out, 4, u32::from(m.vector));
            set(out, 8, u64::from(m.address));
            set(out, 16, u32::from(m.vector));
            set(out, 20, u32::from(DEVICE));
            set(out, 24, 1u32);
        }
        2 => {
            let mdl = system::mdl_allocate(a, b as u32, 0, 0, 0);
            *(c as *mut u64) = mdl as u64;
            if mdl.is_null() {
                return NO_MEMORY;
            }
        }
        3 => system::mdl_free(a as *mut u8),
        4 => system::mdl_build(a as *mut u8),
        // Transfers use memory that the kernel sees anyway.
        5 => *(b as *mut u64) = buffer_of(a as *const u8).0,
        6 | 0x2a => {
            let (data, bytes) = buffer_of(a as *const u8);
            let mdl = system::mdl_allocate(data, bytes, 0, 0, 0);
            if mdl.is_null() || data == 0 {
                return INVALID;
            }
            system::mdl_build(mdl);
            *(b as *mut u64) = mdl as u64;
        }
        8 => {
            let w = adapter.worker();
            if w.object == 0 {
                let mut object = 0;
                super::objects::new_device(0, 0, 0, 4, 0, 0, &mut object);
                w.object = object;
            }
            for out in [a, b, c] {
                *(out as *mut u64) = w.object;
            }
        }
        // One processor in one group and one memory node
        0x11 => *(a as *mut u32) = 0,
        0x12 => *(a as *mut u16) = 1,
        0x13 => *(b as *mut u64) = 1,
        0x14 => *(a as *mut u32) = 1,
        0x15 => {
            set(b as *mut u8, 0, 1u64);
            set(b as *mut u8, 8, 0u64);
        }
        0x16 => *(a as *mut u32) = 0,
        0x38 => *(b as *mut u32) = 0,
        0x5c => *(a as *mut u32) = 0,
        0x5e => *(a as *mut u32) = 1,
        // Contiguous memory: size, lowest and highest address, boundary
        0x18 | 0x52 => {
            let Some(run) = Run::new(a as usize) else { return NO_MEMORY };
            let (first, last) = (run.physical(), run.physical() + a.max(1) - 1);
            let (low, high, boundary) = (b, c, d);
            if first < low || last > high || boundary != 0 && first / boundary != last / boundary {
                return NO_MEMORY;
            }
            *(g as *mut u64) = run.ptr as u64;
            if code == 0x52 {
                *(h as *mut u64) = first;
            }
            let _ = (e, f); // cache type and node
            adapter.worker().pool.push(run);
        }
        0x19 | 0x53 => adapter.worker().pool.retain(|r| r.ptr as u64 != a),
        // Work items and timers: the handle is a small block of the driver.
        0x1d | 0x20 => {
            let p = memory::allocate(16);
            if p.is_null() {
                return NO_MEMORY;
            }
            *(a as *mut u64) = p as u64;
        }
        0x1e => adapter.worker().works.push((a, c, b)),
        0x1f => {
            adapter.worker().works.retain(|w| w.2 != a);
            memory::free(a as *mut u8);
        }
        0x21 => {
            let timers = &mut adapter.worker().timers;
            timers.retain(|t| t.0 != a);
            if b != 0 && d != 0 {
                timers.push((a, pit::elapsed_100ns() + d * 10, b, c));
            }
        }
        0x22 => {
            adapter.worker().timers.retain(|t| t.0 != a);
            memory::free(a as *mut u8);
        }
        0x23 => (a as *mut u8).write_bytes(0, 16),
        0x24 => *(b as *mut u64) = super::library::list_flush(a as *mut u64),
        0x25 => *(b as *mut u64) = super::library::list_pop(a as *mut u64),
        0x26 => *(c as *mut u64) = super::library::list_push(a as *mut u64, b as *mut u64),
        0x27 => *(b as *mut u16) = super::library::list_depth(a as *const u64),
        0x29 => {} // number of the adapter, zero is in place
        0x37 => *(c as *mut u32) = 1,
        0x3d => *(a as *mut u8) = 0,
        0x43 => *(b as *mut u8) = 0,
        0x4b => *(a as *mut u64) = 0,
        0x51 => context::outside(|| pause((a as u32).div_ceil(1000).max(1))),
        0x6a => (a as *mut u8).write_bytes(0, 0x14),
        0x6d => *(a as *mut u32) = context::irql().into(),
        // Reports, hints and settings without an effect here
        0x10 | 0x1a | 0x28 | 0x2d | 0x2e | 0x36 | 0x39..=0x3c | 0x40 | 0x4f | 0x50 | 0x54
        | 0x55..=0x57 | 0x60 | 0x62 | 0x67 | 0x69 | 0x73 => {}
        // Performance counter: ticks of 100 ns
        0x2f => {
            if a != 0 {
                *(a as *mut u64) = 10_000_000;
            }
            if b != 0 {
                *(b as *mut u64) = pit::elapsed_100ns();
            }
        }
        other => {
            if !matches!(other, 0x0e | 0x0f) {
                crate::serial_verbose_println!("NT driver: Storport function {:#x} absent", other);
            }
            return UNSUPPORTED;
        }
    }
    0
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "StorPortInitialize" => initialize as *const () as usize,
        "StorPortGetBusData" => bus_data as *const () as usize,
        "StorPortGetDeviceBase" => device_base as *const () as usize,
        "StorPortGetPhysicalAddress" => physical as *const () as usize,
        "StorPortGetUncachedExtension" => uncached as *const () as usize,
        "StorPortGetScatterGatherList" => transfer_list as *const () as usize,
        // A busy answer comes back with the request and is repeated.
        // A pause is short, and the driver answers busy meanwhile.
        "StorPortBusy" | "StorPortPause" | "StorPortResume" | "StorPortSetDeviceQueueDepth"
        | "StorPortReady" | "StorPortDeviceBusy" | "StorPortDeviceReady"
        | "StorPortPauseDevice" | "StorPortResumeDevice" => {
            accept as *const () as usize
        }
        "StorPortSetBusDataByOffset" => set_bus_data as *const () as usize,
        "StorPortRegistryWrite" => refuse as *const () as usize,
        "StorPortQuerySystemTime" => now as *const () as usize,
        "StorPortConvertUlongToPhysicalAddress" => wide as *const () as usize,
        "StorPortReadRegisterUlong" => read_register as *const () as usize,
        "StorPortWriteRegisterUlong" => write_register as *const () as usize,
        "StorPortDebugPrint" | "StorPortLogError" | "StorPortFreeDeviceBase" => {
            nothing as *const () as usize
        }
        "StorPortSynchronizeAccess" => synchronize as *const () as usize,
        "StorPortAllocateRegistryBuffer" => registry_buffer as *const () as usize,
        "StorPortFreeRegistryBuffer" => registry_free as *const () as usize,
        "StorPortRegistryRead" => registry_read as *const () as usize,
        "StorPortNotification" => notify as *const () as usize,
        "StorPortExtendedFunction" => extended as *const () as usize,
        "StorPortStallExecution" => super::kernel::stall as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}

// ---- adapter life ------------------------------------------------------------
/// Runs on the adapter thread after DriverEntry. Returns only on failure.
pub(super) fn serve(device: PciDevice, context: impl FnOnce(&'static Context)) -> &'static str {
    let tid = scheduler::current_tid();
    let init = {
        let mut offers = OFFERED.lock();
        let Some(i) = offers.iter().position(|(t, _)| *t == tid) else {
            return "driver registered no Storport interface";
        };
        offers.swap_remove(i).1
    };
    let word = |at| unsafe { field::<u32>(init.as_ptr(), at) } as usize;
    let private = word(0x48).next_multiple_of(4096);
    if word(0x40) > 16 << 20 || private > 1 << 20 {
        return "driver asks for too much memory";
    }
    let mut slots = Vec::new();
    for _ in 0..SLOTS {
        let Some(memory) = Run::new(PRIVATE + private + BOUNCE) else { break };
        slots.push(Slot {
            memory,
            state: AtomicU8::new(FREE),
            status: AtomicU8::new(0),
            waiter: AtomicU32::new(0),
            tries: AtomicU32::new(0),
        });
    }
    let (Some(config), Some(ranges), Some(extension), false) =
        (Run::new(4096), Run::new(4096), Run::new(word(0x40) + 64), slots.is_empty())
    else {
        return "not enough memory";
    };
    let adapter: &'static Adapter = Box::leak(Box::new(Adapter {
        device,
        context: Context::new(),
        line: Line::default(),
        init,
        slots,
        limit: AtomicU32::new(BOUNCE as u32),
        private,
        units: Spinlock::new(Vec::new()),
        dead: AtomicBool::new(false),
        worker: core::cell::UnsafeCell::new(Some(Worker {
            config,
            ranges,
            extension,
            uncached: Vec::new(),
            pool: Vec::new(),
            maps: Vec::new(),
            messages: Vec::new(),
            deferred: Vec::new(),
            passive: None,
            timers: Vec::new(),
            works: Vec::new(),
            object: 0,
            rescan: false,
        })),
    }));
    adapter.line.thread.store(tid, Ordering::Release);
    ADAPTERS.lock().push(adapter);
    context(&adapter.context);
    if let Err(why) = start(adapter) {
        adapter.dead.store(true, Ordering::Release);
        pci::bus_master(&adapter.device, false);
        return why;
    }
    let mut idle = 0;
    loop {
        if adapter.pump() {
            idle = 0;
            continue;
        }
        idle += 1;
        if adapter.active() && idle < 400 {
            for _ in 0..16 {
                core::hint::spin_loop();
            }
        } else {
            if core::mem::take(&mut adapter.worker().rescan) {
                let _ = discover(adapter);
                continue;
            }
            let next = adapter.worker().timers.iter().map(|t| t.1).min().unwrap_or(u64::MAX);
            let ms = next.saturating_sub(pit::elapsed_100ns()) / 10_000 + 1;
            pause(if adapter.active() { 1 } else { ms.min(250) as u32 });
        }
    }
}

fn start(adapter: &'static Adapter) -> Result<(), &'static str> {
    let p = &adapter.device;
    pci::bus_master(p, true);
    let w = adapter.worker();
    match interrupt::enable(p, &adapter.line, 4) {
        Some((messages, map)) if !messages.is_empty() => {
            w.messages = messages;
            w.maps.extend(map);
        }
        _ => crate::serial_verbose_println!("NT driver: no MSI-X, polling for completions"),
    }
    unsafe {
        set(w.extension.ptr, 56, adapter as *const Adapter as usize);
        let mut count = 0;
        for i in 0..6 {
            // The length has 32 bits here.
            if let Some(bar) = pci::bar(p, i).filter(|b| b.bytes <= u32::MAX as usize) {
                let at = w.ranges.ptr.add(count * 16);
                set(at, 0, bar.base);
                set(at, 8, bar.bytes as u32);
                set(at, 12, u8::from(!bar.io));
                count += 1;
            }
        }
        let c = w.config.ptr;
        set(c, 0x00, 0x100u32);
        set(c, 0x04, u32::from(p.bus));
        set(c, 0x08, 5u32); // PCIBus
        set(c, 0x14, 1u32); // latched
        set(c, 0x18, u32::MAX);
        set(c, 0x1c, u32::MAX);
        // The driver walks the ranges it asked for. Unused ones are empty.
        set(c, 0x34, field::<u32>(adapter.init.as_ptr(), 0x4c).min(6));
        set(c, 0x38, w.ranges.ptr as u64);
        for (to, from) in [(0x59, 0x58), (0x5a, 0x59), (0x5b, 0x5a), (0x5c, 0x5b), (0x5d, 0x5c)] {
            set(c, to, adapter.init[from]);
        }
        set(c, 0x64, u32::from(p.device) | u32::from(p.function) << 5);
        for (to, from) in [(0x84, 0x40), (0x88, 0x44), (0x8c, 0x48)] {
            set(c, to, field::<u32>(adapter.init.as_ptr(), from));
        }
        set(c, 0x90, 0x80u8); // 64-bit addresses available
        let x = adapter.extension();
        let mut again = 0u8;
        let find = adapter.routine::<Find>(0x20).ok_or("driver lacks HwFindAdapter")?;
        let text = b"\0";
        match find(x, 0, 0, text.as_ptr() as u64, c, &mut again) {
            1 => {}
            code => {
                crate::serial_println!("NT driver: HwFindAdapter returned {}", code);
                return Err("driver did not accept the device");
            }
        }
        let limit = field::<u32>(c, 0x18) & !4095;
        adapter.limit.store(limit.clamp(4096, BOUNCE as u32), Ordering::Release);
        let begin = adapter.routine::<Simple>(0x08).ok_or("driver lacks HwInitialize")?;
        if adapter.context.at(DEVICE, || begin(x)) == 0 {
            return Err("driver could not initialize the device");
        }
        if let Some(passive) = adapter.worker().passive.take() {
            if passive(x) == 0 {
                return Err("driver could not finish initialization");
            }
        }
    }
    discover(adapter)
}

fn discover(adapter: &'static Adapter) -> Result<(), &'static str> {
    let c = adapter.worker().config.ptr;
    let count = |at| unsafe { field::<u8>(c, at) }.max(1);
    let (buses, targets, units) = (count(0x48).min(8), count(0x61), count(0x92).min(8));
    let mut found = 0;
    for bus in 0..buses {
        for target in 0..targets {
            for unit in 0..units {
                match publish(adapter, [bus, target, unit]) {
                    Ok(true) => found += 1,
                    // Units are numbered from zero without a gap.
                    Ok(false) => break,
                    Err(why) => crate::serial_println!("NT driver: {}", why),
                }
            }
        }
    }
    if adapter.dead.load(Ordering::Acquire) {
        return Err("device does not answer");
    }
    if found == 0 {
        crate::serial_println!("NT driver: adapter without disks");
    }
    Ok(())
}

/// `Ok(false)` where nothing answers.
fn publish(adapter: &'static Adapter, at: Address) -> Result<bool, &'static str> {
    if adapter.units.lock().iter().any(|u| u.address == at) {
        return Ok(true);
    }
    let mut inquiry = [0u8; 36];
    let n = adapter.transfer(at, &[0x12, 0, 0, 0, 36, 0], None, Some(&mut inquiry));
    if n.is_none_or(|n| n < 32) || inquiry[0] >> 5 != 0 {
        return Ok(false);
    }
    if inquiry[0] != 0 {
        return Err("device is no disk");
    }
    // A disk reports events such as power-on once before it works.
    for _ in 0..4 {
        if adapter.run(at, &[0; 6], None, None) {
            break;
        }
    }
    let mut capacity = [0u8; 32];
    let mut query = [0u8; 16];
    query[0] = 0x9e;
    query[1] = 0x10;
    query[13] = 32;
    if adapter.transfer(at, &query, None, Some(&mut capacity)).is_none_or(|n| n < 12) {
        return Err("disk does not report its size");
    }
    let last = u64::from_be_bytes(capacity[..8].try_into().unwrap());
    let sector = u32::from_be_bytes(capacity[8..12].try_into().unwrap());
    if sector as usize != SECTOR || last == 0 || last == u64::MAX {
        return Err("unsupported sector size");
    }
    let sectors = last + 1;
    let disk = (1..12u8)
        .find(|&n| {
            n != 10
                && (!blockdev::is_removable(n) || FREED.load(Ordering::Acquire) & 1 << n != 0)
                && !storage::has_io_override(n)
                && blockdev::find_device(n, None).is_none()
        })
        .ok_or("no free disk number")?;
    adapter.units.lock().push(Unit { disk, address: at });
    storage::register_device_io(disk, read, write);
    let mut label = [0; 40];
    let mut n = 0;
    for part in [&inquiry[8..16], &inquiry[16..32]] {
        for c in part.trim_ascii() {
            label[n] = *c;
            n += 1;
        }
        n += 1;
        label[n - 1] = b' ';
    }
    blockdev::register_device(blockdev::BlockDevice {
        transport: blockdev::Transport::Other,
        id: 0,
        disk_id: disk,
        partition: None,
        part_type: crate::fs::partition::PartitionType::Empty,
        start_lba: 0,
        size_sectors: sectors,
        label,
    });
    storage::set_disk_sector_count(disk, sectors);
    super::running();
    crate::serial_println!("NT driver: disk {} ready, {} MiB", disk, sectors >> 11);
    // Reading the partition table needs this thread to keep serving.
    PUBLISHED.lock().push(disk);
    if scheduler::spawn_worker(partitions, context::DRIVERS, "nt_partitions") == 0 {
        crate::serial_println!("NT driver: partitions not read");
    }
    Ok(true)
}
static PUBLISHED: Spinlock<Vec<u8>> = Spinlock::new(Vec::new());
extern "C" fn partitions() {
    let disk = PUBLISHED.lock().pop();
    if let Some(disk) = disk {
        blockdev::scan_and_register_partitions(disk);
        blockdev::auto_mount_removable(disk);
        crate::fs::vfs::refresh_devfs();
    }
    scheduler::exit_current(0);
}

/// Called on the failing adapter thread itself.
pub(super) fn quarantine() {
    detach(scheduler::current_tid());
}
static FREED: AtomicU32 = AtomicU32::new(0);
/// The device of the adapter on this thread is gone, and its disks with it.
pub(super) fn unplug(tid: u32) {
    detach(tid);
    let adapter = ADAPTERS.lock().iter().copied().find(|a| {
        a.line.thread.load(Ordering::Acquire) == tid
    });
    let units = adapter.map(|a| core::mem::take(&mut *a.units.lock())).unwrap_or_default();
    for unit in units {
        // Detaching is limited to removable disks. The number may be used
        // again by the next adapter.
        blockdev::mark_removable(unit.disk);
        FREED.fetch_or(1 << unit.disk, Ordering::Release);
        blockdev::detach(unit.disk, true);
        storage::unregister_device_io(unit.disk);
    }
    crate::fs::vfs::refresh_devfs();
}
/// Stop the adapter that this thread serves.
fn detach(tid: u32) {
    let adapter = ADAPTERS.lock().iter().copied().find(|a| {
        a.line.thread.load(Ordering::Acquire) == tid
    });
    if let Some(adapter) = adapter {
        adapter.dead.store(true, Ordering::Release);
        for slot in &adapter.slots {
            let waiter = slot.waiter.load(Ordering::Acquire);
            if waiter != 0 {
                scheduler::wake_thread(waiter);
            }
        }
    }
}

fn adapter(disk: u8) -> Option<(&'static Adapter, Address)> {
    ADAPTERS.lock().iter().find_map(|a| {
        let units = a.units.lock();
        units.iter().find(|u| u.disk == disk).map(|u| (*a, u.address))
    })
}
fn read(disk: u8, lba: u32, count: u32, out: &mut [u8]) -> bool {
    let Some((a, to)) = adapter(disk) else { return false };
    let step = a.limit.load(Ordering::Acquire) as usize;
    let Some(out) = out.get_mut(..count as usize * SECTOR) else { return false };
    let mut at = u64::from(lba);
    out.chunks_mut(step).all(|part| {
        let n = (part.len() / SECTOR) as u32;
        let ok = a.run(to, &Adapter::block(0x88, at, n), None, Some(part));
        at += u64::from(n);
        ok
    })
}
fn write(disk: u8, lba: u32, count: u32, data: &[u8]) -> bool {
    let Some((a, to)) = adapter(disk) else { return false };
    let step = a.limit.load(Ordering::Acquire) as usize;
    let Some(data) = data.get(..count as usize * SECTOR) else { return false };
    let mut at = u64::from(lba);
    data.chunks(step).all(|part| {
        let n = (part.len() / SECTOR) as u32;
        let ok = a.run(to, &Adapter::block(0x8a, at, n), Some(part), None);
        at += u64::from(n);
        ok
    })
}
pub(crate) fn flush(disk: u8) -> Option<bool> {
    let (a, to) = adapter(disk)?;
    let ok = a.run(to, &[0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0], None, None);
    Some(crate::drivers::storage::answered(ok))
}
