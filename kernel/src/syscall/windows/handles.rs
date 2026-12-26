//! Process-local handles used during Win32 runtime initialization.
use super::*;
use super::event::Event;
use super::security::{Kind, Policy, EVENT_MODIFY_STATE, SEMAPHORE_MODIFY_STATE, SYNCHRONIZE};
use alloc::sync::{Arc, Weak};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

pub(super) const CREATE_EVENT: u32 = 0x0270;
pub(super) const CREATE_EVENT_W: u32 = 0x02bc;
pub(super) const CREATE_EVENT_EX: u32 = 0x02bd;
pub(super) const CREATE_EVENT_EX_W: u32 = 0x02be;
pub(super) const OPEN_EVENT: u32 = 0x02bf;
pub(super) const OPEN_EVENT_W: u32 = 0x02c0;
pub(super) const SET_EVENT: u32 = 0x0271;
pub(super) const RESET_EVENT: u32 = 0x0272;
pub(super) const DUPLICATE: u32 = 0x0273;
pub(super) const WAIT: u32 = 0x0274;
pub(super) const WAIT_ALL: u32 = 0x02e3;
pub(super) const TLS_ALLOC: u32 = 0x0275;
pub(super) const TLS_FREE: u32 = 0x0276;
pub(super) const TLS_GET: u32 = 0x0277;
pub(super) const TLS_SET: u32 = 0x0278;

// Windows permits kernel handles to round-trip through a signed 32-bit
// field, even in a 64-bit process. Keep separate positive tags for the two
// ABIs, outside the descriptor and pseudo-handle ranges.
pub(super) const BASE32: u64 = 0x5200_0000;
const MAX_SLOTS: usize = 4096;
// Handles are multiples of four as in Windows. Programs and our own libraries
// use the low bits, for example in OVERLAPPED.hEvent to bypass a port.
const STEP: u64 = 4;
const BASE64: u64 = BASE32 + MAX_SLOTS as u64 * STEP;

pub(super) fn is_object_handle(handle: u64) -> bool {
    (BASE32..BASE64 + MAX_SLOTS as u64 * STEP).contains(&handle)
}

/// Place of a handle in a table. The two low bits are ignored, as in Windows.
fn slot_index(tag: u64, handle: u64) -> Option<usize> {
    let index = (handle.checked_sub(tag)? / STEP) as usize;
    (index < MAX_SLOTS).then_some(index)
}

fn slot_handle(tag: u64, index: usize) -> u64 {
    tag + index as u64 * STEP
}

fn base() -> u64 {
    if crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386
    {
        BASE32
    } else {
        BASE64
    }
}
const TIMEOUT: u64 = 258;
const FAILED: u64 = u32::MAX as u64;

#[derive(Clone)]
pub(super) enum Object {
    Pipe(Arc<super::named_pipe::End>),
    /// `\\.\pipe\` opened as a directory, with the entries still to be read
    PipeDirectory(Arc<super::pipe_files::Listing>),
    #[cfg(target_arch = "x86_64")]
    Section(Arc<super::sections::Section>, u32),
    #[cfg(target_arch = "x86_64")]
    ProcessSnapshot(Arc<super::toolhelp::Snapshot>),
    #[cfg(target_arch = "x86_64")]
    Power(Arc<crate::drivers::awake::Request>),
    /// The backing resource remains owned by this process's Venus context.
    #[cfg(target_arch = "x86_64")]
    VenusMemory { resource: u32, bytes: u64, address: u64 },
    Thread {
        tid: u32,
        access: u32,
        #[cfg(target_arch = "x86_64")]
        worker: Option<Arc<threads::Worker>>,
    },
    Process { access: u32, pid: u32, status: Arc<Life> },
    Mutex {
        state: Arc<AtomicU64>,
        access: u32,
    },
    Semaphore {
        count: Arc<AtomicU32>,
        max: u32,
        access: u32,
    },
    Event {
        signal: Arc<Spinlock<Event>>,
        access: u32,
    },
}

#[cfg(target_arch = "x86_64")]
impl Object {
    /// Process, Thread, Section, Mutant, Semaphore, Event or File from 1 on.
    fn kind(&self) -> Option<u32> {
        Some(match self {
            Self::Process { .. } => 1,
            Self::Thread { .. } => 2,
            Self::Section(..) => 3,
            Self::Mutex { .. } => 4,
            Self::Semaphore { .. } => 5,
            Self::Event { .. } => 6,
            Self::Pipe(_) | Self::PipeDirectory(_) => 7,
            _ => return None,
        })
    }

    fn access(&self) -> Option<u32> {
        match self {
            Self::Process { access, .. } | Self::Thread { access, .. } | Self::Section(_, access)
            | Self::Mutex { access, .. } | Self::Semaphore { access, .. } | Self::Event { access, .. } => Some(*access),
            Self::Pipe(end) => Some(end.access()),
            _ => None,
        }
    }

    /// Whether both handles refer to one kernel object.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pipe(a), Self::Pipe(b)) => Arc::ptr_eq(a, b),
            (Self::Section(a, _), Self::Section(b, _)) => Arc::ptr_eq(a, b),
            (Self::Thread { tid: a, .. }, Self::Thread { tid: b, .. }) => a == b,
            (Self::Process { status: a, .. }, Self::Process { status: b, .. }) => Arc::ptr_eq(a, b),
            (Self::Mutex { state: a, .. }, Self::Mutex { state: b, .. }) => Arc::ptr_eq(a, b),
            (Self::Semaphore { count: a, .. }, Self::Semaphore { count: b, .. }) => Arc::ptr_eq(a, b),
            (Self::Event { signal: a, .. }, Self::Event { signal: b, .. }) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Clone)]
struct Slot {
    object: Object,
    // None means inheritance is unavailable for this kind of handle.
    inherit: Option<bool>,
}

#[derive(Default)]
pub(super) struct Handles {
    slots: Vec<Option<Slot>>,
    // The port belongs to the calling runtime. Duplicates share its
    // association, but children inheriting the pipe have their own ports.
    pipe_ports: Vec<(Weak<named_pipe::End>, [u64; 2])>,
    pub(super) status: Arc<Life>,
    waiters: Vec<Waiter>,
    // Win32 TlsAlloc indices are independent of the loader's static PE TLS.
    tls: Vec<Option<Vec<(u32, u64)>>>,
    fls: Vec<Option<FiberSlot>>,
    /// SetThreadExecutionState of the threads that asked for something.
    #[cfg(target_arch = "x86_64")]
    awake: Vec<(u32, u32, crate::drivers::awake::Request)>,
}

/// Returns the previous state of the calling thread. Flags without
/// ES_CONTINUOUS leave the state alone.
#[cfg(target_arch = "x86_64")]
pub(super) fn thread_state(flags: u32, kinds: u32) -> Option<u32> {
    const CONTINUOUS: u32 = 0x8000_0000;
    let tid = crate::task::scheduler::current_tid();
    with_handles(|h| {
        let at = h.awake.iter().position(|t| t.0 == tid);
        let previous = at.map_or(CONTINUOUS, |i| h.awake[i].1);
        if flags & CONTINUOUS != 0 {
            if let Some(i) = at {
                h.awake.swap_remove(i);
            }
            if kinds != 0 {
                h.awake.try_reserve(1).ok()?;
                let request = crate::drivers::awake::Request::default();
                request.set(kinds);
                h.awake.push((tid, flags, request));
            }
        }
        Some(previous)
    })
}

fn insert<T>(slots: &mut Vec<Option<T>>, value: T, limit: usize) -> Option<usize> {
    if let Some(i) = slots.iter().position(Option::is_none) {
        slots[i] = Some(value);
        Some(i)
    } else if slots.len() < limit {
        slots.push(Some(value));
        Some(slots.len() - 1)
    } else {
        None
    }
}

fn with_handles<T>(f: impl FnOnce(&mut Handles) -> Option<T>) -> Option<T> {
    let pd = current_process_pd()?;
    let mut processes = WXE_PROCESSES.lock();
    f(&mut processes.iter_mut().find(|p| p.pd == pd)?.handles)
}

pub(super) fn pipe_completion(end: &Arc<named_pipe::End>, bind: Option<[u64; 2]>) -> Result<[u64; 2], u32> {
    with_handles(|h| {
        let ports = &mut h.pipe_ports;
        if let Some((_, pair)) = ports.iter().find(|(p, _)| p.as_ptr() == Arc::as_ptr(end)) {
            return Some(if bind.is_some() { Err(87) } else { Ok(*pair) });
        }
        let pair = bind?;
        ports.retain(|(e, _)| e.strong_count() > 0);
        if ports.len() >= MAX_SLOTS || ports.try_reserve(1).is_err() {
            return Some(Err(8));
        }
        ports.push((Arc::downgrade(end), pair));
        Some(Ok(pair))
    }).unwrap_or(Err(1168))
}

pub(super) fn open(obj: Object) -> u64 {
    open_slot(obj, (base() == BASE64).then_some(false))
}

pub(super) fn open_slot(object: Object, inherit: Option<bool>) -> u64 {
    let tag = base();
    let slot = Slot { object, inherit };
    with_handles(|h| insert(&mut h.slots, slot, MAX_SLOTS)).map_or(0, |i| slot_handle(tag, i))
}

// Get/SetHandleInformation use the descriptor service. This service
// reports close-on-exec, the inverse of the Windows HANDLE_FLAG_INHERIT.
#[cfg(target_arch = "x86_64")]
pub(super) fn inheritance_flags(handle: u64, op: u64, flags: u64) -> Option<u64> {
    let index = slot_index(base(), handle)?;
    with_handles(|h| {
        let inherit = h.slots.get_mut(index)?.as_mut()?.inherit.as_mut()?;
        if op == 1 {
            Some(!*inherit as u64)
        } else {
            *inherit = flags & 1 == 0;
            Some(0)
        }
    })
}

// A fresh process has an empty object table. Preserve handle values
// (including gaps), sharing synchronization state and frames but no views.
#[cfg(target_arch = "x86_64")]
pub(crate) fn inherit_handles(child: u64, child_i386: bool, selected: Option<&[u64]>) -> Result<(), &'static str> {
    // The two ABIs encode object handles differently. A cross-ABI
    // spawn still inherits native descriptors through InheritedFiles.
    let tag = base();
    if (tag == BASE32) != child_i386 {
        if selected.is_some_and(|list| !list.is_empty()) {
            return Err("wxe: incompatible handle list");
        }
        return Ok(());
    }
    let parent = current_process_pd().ok_or("wxe: no parent address space")?;
    let uid = crate::task::scheduler::current_thread_uid();
    let mut processes = WXE_PROCESSES.lock();
    let source = processes.iter().find(|p| p.pd == parent)
        .filter(|p| p.identity.is_some_and(|(_, user)| user == uid))
        .ok_or("wxe: no parent handle table")?;
    let eligible = |slot: &Option<Slot>| slot.as_ref().is_some_and(|s| s.inherit == Some(true));
    // Validate and clone under the same lock. Explicitly selected slots
    // must exist and still have HANDLE_FLAG_INHERIT at the point of copy.
    if let Some(list) = selected {
        for handle in list {
            let idx = slot_index(tag, *handle).ok_or("wxe: invalid handle")?;
            if !source.handles.slots.get(idx).is_some_and(eligible) {
                return Err("wxe: non-inheritable handle");
            }
        }
    }
    let include = |(i, slot): (usize, &Option<Slot>)| {
        eligible(slot) && selected.is_none_or(|list| list.iter().any(|h| slot_index(tag, *h) == Some(i)))
    };
    let Some(last) = source.handles.slots.iter().enumerate().rposition(include) else {
        return Ok(());
    };
    let mut slots = Vec::new();
    slots.try_reserve_exact(last + 1).map_err(|_| "wxe: handle allocation")?;
    for (i, slot) in source.handles.slots[..=last].iter().enumerate() {
        slots.push(if include((i, slot)) { slot.clone() } else { None });
    }
    let target = processes.iter_mut().find(|p| p.pd == child)
        .filter(|p| p.identity.is_none() && p.handles.slots.is_empty())
        .ok_or("wxe: invalid child handle table")?;
    target.handles.slots = slots;
    Ok(())
}

pub(super) fn lookup(handle: u64) -> Option<Object> {
    let idx = slot_index(base(), handle)?;
    with_handles(|h| Some(h.slots.get(idx)?.as_ref()?.object.clone()))
}

/// Kind and state of an object of the current process, for diagnostics.
pub(super) fn describe(handle: u64) -> String {
    let Some(object) = lookup(handle) else { return String::from("no object") };
    match &object {
        Object::Thread { tid, .. } => alloc::format!("thread T{}", tid),
        Object::Process { pid, .. } => alloc::format!("process {}", pid),
        Object::Mutex { state, .. } => {
            alloc::format!("mutex of T{}", state.load(Ordering::Acquire) >> 32)
        }
        Object::Semaphore { count, max, .. } => {
            alloc::format!("semaphore {} of {}", count.load(Ordering::Acquire), max)
        }
        Object::Event { signal, .. } => {
            String::from(if signal.lock().is_signaled() { "event, set" } else { "event, not set" })
        }
        Object::Pipe(_) => String::from("pipe"),
        _ => String::from("other object"),
    }
}

/// The thread behind a handle
pub(super) fn thread_id(handle: u64) -> Option<u32> {
    match &lookup(handle)? {
        Object::Thread { tid, .. } => Some((*tid).into()),
        _ => None,
    }
}

pub(super) fn close(handle: u64) -> bool {
    let tag = base();
    with_handles(|h| h.slots.get_mut(slot_index(tag, handle)?)?.take()).is_some()
}

pub(super) const OPEN_PROCESS: u32 = 0x02dc;
pub(super) const GET_PROCESS_ID: u32 = 0x02dd;
const QUERY: u32 = 0x400;
const LIMITED_QUERY: u32 = 0x1000;
const PROCESS_DUP_HANDLE: u32 = 0x40;
const PROCESS_ALL: u32 = 0x1f_ffff;

// A process handle retains the original identity and completion state,
// not the current caller's PID. Never resolve a reused numeric PID.
const EXIT_KNOWN: u64 = 1 << 32;
const EXITED: u64 = 1 << 33;

/// State word of a process and what its handles can still tell after the end.
#[derive(Default)]
pub(super) struct Life {
    state: AtomicU64,
    pub(super) wow64: AtomicBool,
    pub(super) uid: AtomicU32,
    /// Creation, kernel and user ticks, then the end as a file time.
    times: [AtomicU64; 4],
    /// Priority of the process at its end, relative to the normal class.
    boost: core::sync::atomic::AtomicI8,
}

impl core::ops::Deref for Life {
    type Target = AtomicU64;
    fn deref(&self) -> &AtomicU64 {
        &self.state
    }
}

/// Keep the times of a process that is about to leave the table.
#[cfg(target_arch = "x86_64")]
pub(super) fn record_times(pd: u64) {
    let found = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)
        .and_then(|p| Some((p.identity?.0, p.handles.status.clone(), p.boost)));
    let Some((pid, life, boost)) = found else { return };
    life.boost.store(boost, Ordering::Relaxed);
    if life.load(Ordering::Acquire) & EXIT_KNOWN == 0 {
        if let Some(code) = crate::task::scheduler::windows_exit_request(pid) {
            life.store(EXIT_KNOWN | u64::from(code), Ordering::Release);
        }
    }
    let (created, kernel, user) = crate::task::scheduler::windows_times_of(pid, pd).unwrap_or_default();
    for (slot, value) in life.times.iter().zip([created, kernel, user, super::filetime_now()]) {
        slot.store(value, Ordering::Relaxed);
    }
}

/// Creation, kernel and user ticks and the end of any process, 0 while it runs.
#[cfg(target_arch = "x86_64")]
pub(super) fn process_times(handle: u64) -> Result<[u64; 4], u32> {
    let Some(Object::Process { access, pid, status }) = lookup(handle) else { return Err(6) };
    if access & LIMITED_QUERY == 0 {
        return Err(5);
    }
    if status.load(Ordering::Acquire) & EXITED == 0 {
        let pd = WXE_PROCESSES.lock().iter()
            .find(|p| Arc::ptr_eq(&p.handles.status, &status)).map(|p| p.pd);
        if let Some((created, kernel, user)) =
            pd.and_then(|pd| crate::task::scheduler::windows_times_of(pid, pd))
        {
            return Ok([created, kernel, user, 0]);
        }
    }
    // It ended before or just now.
    Ok([0, 1, 2, 3].map(|i| status.times[i].load(Ordering::Relaxed)))
}

/// The priority a process had at its end, for a handle that may query it.
#[cfg(target_arch = "x86_64")]
pub(super) fn last_boost(handle: u64) -> Option<i8> {
    match lookup(handle) {
        Some(Object::Process { access, status, .. }) if access & (QUERY | LIMITED_QUERY) != 0
            && status.load(Ordering::Acquire) & EXITED != 0 => Some(status.boost.load(Ordering::Relaxed)),
        _ => None,
    }
}

/// Whether the process behind a handle waits for input: 0 for a handle that
/// does not say, 1 after its end, 2 while it is busy, 3 once it is idle.
#[cfg(target_arch = "x86_64")]
pub(super) fn input_idle(handle: u64) -> u64 {
    let Some(Object::Process { access, status, .. }) = lookup(handle) else { return 0 };
    if access & (QUERY | LIMITED_QUERY) == 0 {
        return 0;
    }
    if status.load(Ordering::Acquire) & EXITED != 0 {
        return 1;
    }
    let table = WXE_PROCESSES.lock();
    let idle = table.iter().any(|p| Arc::ptr_eq(&p.handles.status, &status) && p.ui.input_idle);
    if idle { 3 } else { 2 }
}

#[cfg(target_arch = "x86_64")]
pub(super) fn is_current_process(handle: u64) -> bool {
    matches!(lookup(handle), Some(Object::Process { access, status, .. })
        if access & 1 != 0 && current_identity().is_some_and(|(_, me)| Arc::ptr_eq(&me, &status)))
}

/// Exit status of a process, if it has announced one.
#[cfg(target_arch = "x86_64")]
pub(super) fn exit_code_of(status: &Life) -> Option<u32> {
    let state = status.load(Ordering::Acquire);
    (state & EXIT_KNOWN != 0).then_some(state as u32)
}

/// End the process behind a handle with PROCESS_TERMINATE. Returns an NTSTATUS.
#[cfg(target_arch = "x86_64")]
pub(super) fn terminate_process(handle: u64, code: u32) -> u32 {
    let Some(Object::Process { access, pid, status }) = lookup(handle) else { return super::STATUS_INVALID_HANDLE };
    if access & 1 == 0 || !super::super::syscall_capability_allowed(super::super::SYS_KILL) {
        return 0xc000_0022; // STATUS_ACCESS_DENIED
    }
    let pd = WXE_PROCESSES.lock().iter()
        .find(|p| Arc::ptr_eq(&p.handles.status, &status)).map(|p| p.pd);
    if pd.is_some_and(|pd| crate::task::scheduler::terminate_windows_process(pid, pd, code)) {
        0
    } else {
        0xc000_010a // STATUS_PROCESS_IS_TERMINATING
    }
}

/// Id, exit status, PEB and priority boost of the process behind a handle.
pub(super) fn process_basics(handle: u64) -> Result<(u32, u32, u64, i8), u32> {
    let Some(Object::Process { access, pid, status }) = lookup(handle) else { return Err(super::STATUS_INVALID_HANDLE) };
    if access & LIMITED_QUERY == 0 {
        return Err(0xc000_0022); // STATUS_ACCESS_DENIED
    }
    let state = status.load(Ordering::Acquire);
    let code = if state & (EXITED | EXIT_KNOWN) == 0 { 259 } else { state as u32 };
    let table = WXE_PROCESSES.lock();
    let live = table.iter().find(|p| Arc::ptr_eq(&p.handles.status, &status));
    Ok((pid, code, live.map_or(0, |p| p.peb_base), live.map_or(0, |p| p.boost)))
}

impl Drop for Handles {
    fn drop(&mut self) {
        self.status.fetch_or(EXITED, Ordering::Release);
    }
}

pub(super) fn record_exit(code: u32) {
    with_handles(|h| {
        h.status.store(EXIT_KNOWN | u64::from(code), Ordering::Release);
        Some(())
    });
}

pub(super) fn current_identity() -> Option<(u32, Arc<Life>)> {
    let pd = current_process_pd()?;
    let table = WXE_PROCESSES.lock();
    let process = table.iter().find(|p| p.pd == pd)?;
    Some((process.identity?.0, process.handles.status.clone()))
}

fn process_access(request: u32) -> Option<u32> {
    // Each operation checks its own bit, as in Windows.
    let mut mask = request & 0x0fff_ffff;
    if request & 0x1000_0000 != 0 { mask |= PROCESS_ALL; }
    if request & 0x8000_0000 != 0 { mask |= 0x2_0410; } // QUERY_INFORMATION | VM_READ
    if request & 0x4000_0000 != 0 { mask |= 0x2_0bea; }
    if request & 0x2000_0000 != 0 { mask |= 0x12_1001; }
    if mask & QUERY != 0 { mask |= LIMITED_QUERY; }
    (mask & !PROCESS_ALL == 0).then_some(mask)
}

/// The process with this id, if the caller may open it.
pub(super) fn may_open(pid: u32) -> Result<Arc<Life>, u32> {
    let caller = current_process_pd().ok_or(6u32)?;
    // Whoever controls a process has its rights. From a sandbox only those
    // with the same limits or tighter ones can be opened.
    let limits = crate::task::scheduler::current_thread_credentials().2;
    if !limits.is_none() && !crate::task::scheduler::thread_limits(pid)
        .is_some_and(|target| limits.with(target.process) == target.process) {
        return Err(5);
    }
    let target = {
        let table = WXE_PROCESSES.lock();
        let Some((_, uid)) = table.iter().find(|p| p.pd == caller).and_then(|p| p.identity) else {
            return Err(6);
        };
        // Like the default security of a Windows process: its own user and
        // the administrator may open it.
        table.iter().find_map(|p| {
            let (id, owner) = p.identity?;
            (id == pid).then(|| (uid == 0 || owner == uid).then(|| p.handles.status.clone()))
        })
        // An ended process can be opened as long as somebody has a handle.
        .or_else(|| table.iter().flat_map(|p| p.handles.slots.iter().flatten()).find_map(|slot| {
            let Object::Process { pid: id, status, .. } = &slot.object else { return None };
            let owner = status.uid.load(Ordering::Relaxed);
            (*id == pid).then(|| (uid == 0 || owner == u32::from(uid)).then(|| status.clone()))
        }))
    };
    match target {
        None => Err(87), // no such process
        Some(None) => Err(5),
        Some(Some(status)) => Ok(status),
    }
}

pub(super) fn open_process(rights: u32, inherit: bool, pid: u32) -> u64 {
    if pid == 0 {
        return fail(87);
    }
    let status = match may_open(pid) {
        Ok(status) => status,
        Err(code) => return fail(code),
    };
    let Some(access) = process_access(rights) else { return fail(5) };
    let handle = open_slot(Object::Process { access, pid, status }, Some(inherit));
    if handle == 0 { fail(4) } else { handle }
}

impl Handles {
    /// Leaves only these rights in the handles to process `target` and its first thread.
    #[cfg(target_arch = "x86_64")]
    pub(super) fn narrow(&mut self, target: u32, process: u32, thread: u32) {
        for slot in self.slots.iter_mut().flatten() {
            match &mut slot.object {
                Object::Process { access, pid, .. } if *pid == target => *access &= process,
                Object::Thread { access, tid, .. } if *tid == target => *access &= thread,
                _ => {}
            }
        }
    }
}

/// Handle with all rights to the process in address space `pd`, 0 for none.
#[cfg(target_arch = "x86_64")]
pub(super) fn open_child(pd: u64) -> u64 {
    if base() != BASE64 {
        return 0;
    }
    let found = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd)
        .and_then(|p| Some((p.identity?.0, p.handles.status.clone())));
    let Some((pid, status)) = found else { return 0 };
    open_slot(Object::Process { access: PROCESS_ALL, pid, status }, Some(false))
}

/// Address space of a live process if the handle grants `required`.
pub(super) fn process_space(handle: u64, required: u32) -> Result<u64, u32> {
    if handle == NT_CURRENT_PROCESS {
        return Ok(super::current_process_pd().ok_or(6u32)?);
    }
    let Some(Object::Process { access, status, .. }) = lookup(handle) else { return Err(6) };
    if access & required != required {
        return Err(5);
    }
    // The table entry of an ended process stays until its cleanup.
    if status.load(Ordering::Acquire) & (EXITED | EXIT_KNOWN) != 0 {
        return Err(5);
    }
    // The status object identifies the process, even if its number is reused.
    let table = WXE_PROCESSES.lock();
    table.iter().find(|p| Arc::ptr_eq(&p.handles.status, &status)).map(|p| p.pd).ok_or(5)
}

/// Its number is the one of the process.
#[cfg(target_arch = "x86_64")]
pub(super) fn first_thread(handle: u64, required: u32) -> Result<u32, u32> {
    let Some(Object::Process { access, pid, status }) = lookup(handle) else { return Err(6) };
    if access & required != required || status.load(Ordering::Acquire) & (EXITED | EXIT_KNOWN) != 0 {
        return Err(5);
    }
    Ok(pid)
}

pub(super) fn process_query(handle: u64, mode: u64, out: u64) -> u64 {
    if handle == NT_CURRENT_PROCESS && mode == 0 {
        return current_identity().map_or_else(|| fail(6), |(pid, _)| u64::from(pid));
    }
    let Some(Object::Process { access, pid, status }) = lookup(handle) else { return fail(6) };
    if access & LIMITED_QUERY == 0 {
        return fail(5);
    }
    match mode {
        0 => u64::from(pid),
        // Memory and CPU times are limited to the caller.
        1 => {
            if current_identity().is_some_and(|(_, me)| Arc::ptr_eq(&status, &me)) {
                1
            } else {
                fail(5)
            }
        }
        2 => {
            let state = status.load(Ordering::Acquire);
            let code = if state & EXITED == 0 {
                259 // STILL_ACTIVE
            } else if state & EXIT_KNOWN != 0 {
                state as u32
            } else {
                return fail(50); // No status available for an abnormal host exit.
            };
            if write_user_u32(out, code) { 1 } else { fail(998) }
        }
        // For its token: uid and primary gid of the process, then its session.
        3 => {
            let owner = WXE_PROCESSES.lock().iter()
                .find(|p| Arc::ptr_eq(&p.handles.status, &status))
                .and_then(|p| Some((p.identity?.1, p.session)));
            let Some((uid, session)) = owner else { return fail(5) };
            let gid = if u32::from(uid) == super::super::handlers::sys_getuid() {
                super::super::handlers::sys_getgid()
            } else {
                u32::from(crate::task::users::lookup_gid_for_uid(uid))
            };
            let value = u64::from(session) << 32 | u64::from(u32::from(uid) | gid << 16);
            if write_user_u64(out, value) { 1 } else { fail(998) }
        }
        // Program path with the capacity in the bits above, 5 in UTF-16.
        #[cfg(target_arch = "x86_64")]
        n if matches!(n & 0xff, 5 | 6) => {
            let pd = WXE_PROCESSES.lock().iter()
                .find(|p| Arc::ptr_eq(&p.handles.status, &status)).map(|p| p.pd);
            let Some(pd) = pd else { return fail(31) }; // ERROR_GEN_FAILURE
            super::crt::module_filename_of(pd, 0, out, (n >> 8) as u32 as usize, n & 0xff == 5)
        }
        // The same for the library whose base the buffer starts with, 7 in UTF-16.
        #[cfg(target_arch = "x86_64")]
        n if matches!(n & 0xff, 7 | 8) => {
            let Some(base) = super::super::handlers::helpers::copy_user_bytes(out, 8, 8)
                .and_then(|b| Some(u64::from_le_bytes(b.try_into().ok()?))) else { return fail(998) };
            let pd = WXE_PROCESSES.lock().iter()
                .find(|p| Arc::ptr_eq(&p.handles.status, &status)).map(|p| p.pd);
            let Some(pd) = pd else { return fail(31) };
            match super::crt::module_filename_of(pd, base, out, (n >> 8) as u32 as usize, n & 0xff == 7) {
                0 => fail(6),
                len => len,
            }
        }
        // 1 for a native process, 2 for one in the 32-bit subsystem.
        4 => 1 + u64::from(status.wow64.load(Ordering::Relaxed)),
        _ => fail(87),
    }
}

/// Identity queries on thread and process handles: 0 the thread, 1 its
/// process, 2 the number of open handles of a process, 3 + 256 * n the base
/// of its module n. For any object 4 is its type, in the order
/// of `Object::kind`, 5 the granted access and 6 the number of handles to it.
#[cfg(target_arch = "x86_64")]
pub(super) fn object_info(handle: u64, op: u64) -> u64 {
    const THREAD_QUERY: u32 = 0x0040 | 0x0800;
    let own = || current_identity().map(|(pid, _)| pid);
    if op & 0xff == 3 {
        let life = match (handle, lookup(handle)) {
            (NT_CURRENT_PROCESS, _) => current_identity().map(|(_, own)| own),
            (_, Some(Object::Process { access, status, .. })) if access & QUERY != 0 => Some(status),
            (_, Some(Object::Process { .. })) => None,
            _ => return fail(6),
        };
        let base = WXE_PROCESSES.lock().iter()
            .find(|p| life.as_ref().is_some_and(|life| Arc::ptr_eq(&p.handles.status, life)))
            .map(|p| p.modules.iter().filter(|m| m.base != 0).nth((op >> 8) as usize).map(|m| m.base));
        return match base {
            Some(base) => base.unwrap_or_else(|| fail(259)), // ERROR_NO_MORE_ITEMS
            None => fail(5),
        };
    }
    let result = match (op, handle, lookup(handle)) {
        (4, NT_CURRENT_PROCESS, _) => Ok(1),
        (4, NT_CURRENT_THREAD, _) => Ok(2),
        (5, NT_CURRENT_PROCESS | NT_CURRENT_THREAD, _) => Ok(PROCESS_ALL),
        (4, _, Some(object)) => object.kind().ok_or(50),
        (5, _, Some(object)) => object.access().ok_or(50),
        (6, _, Some(object)) => Ok(WXE_PROCESSES.lock().iter()
            .flat_map(|p| p.handles.slots.iter().flatten())
            .filter(|slot| slot.object.same(&object)).count() as u32),
        (0, NT_CURRENT_THREAD, _) => Ok(crate::task::scheduler::current_tid()),
        (1, NT_CURRENT_THREAD, _) => own().ok_or(6),
        // Thread handles only refer to threads of the calling process.
        (0 | 1, _, Some(Object::Thread { tid, access, .. })) if access & THREAD_QUERY != 0 =>
            if op == 0 { Ok(tid) } else { own().ok_or(6) },
        (0 | 1, _, Some(Object::Thread { .. })) => Err(5),
        // The thread that a user APC can be queued to.
        (7, NT_CURRENT_THREAD, _) => Ok(crate::task::scheduler::current_tid()),
        (7, _, Some(Object::Thread { access, .. })) if access & 0x10 == 0 => Err(5), // THREAD_SET_CONTEXT
        (7, _, Some(Object::Thread { tid, .. })) => if crate::task::scheduler::thread_exists(tid) { Ok(tid) } else { Err(31) },
        (2, NT_CURRENT_PROCESS, _) => count_handles(None),
        (2, _, Some(Object::Process { access, status, .. })) if access & (QUERY | LIMITED_QUERY) != 0 =>
            count_handles(Some(&status)),
        (2, _, Some(Object::Process { .. })) => Err(5),
        (4..=6, _, None) => map_fd_handle(handle).ok_or(6)
            .and_then(|fd| sharing::object_info(fd, op == 6))
            .map(|value| if op == 4 { 7 } else { value }),
        _ => Err(6),
    };
    result.map_or_else(fail, u64::from)
}

/// The open handles of the calling process, as many as `count_handles` finds.
#[cfg(target_arch = "x86_64")]
pub(super) fn own_handles() -> Vec<u32> {
    let (pd, tag) = (current_process_pd(), base());
    let table = WXE_PROCESSES.lock();
    let Some(process) = table.iter().find(|p| Some(p.pd) == pd) else { return Vec::new() };
    let objects = process.handles.slots.iter().enumerate()
        .filter(|(_, slot)| slot.is_some()).map(|(i, _)| slot_handle(tag, i) as u32);
    objects.chain(process.open_files.iter().flatten().flat_map(sharing::Open::descriptors)).collect()
}

#[cfg(target_arch = "x86_64")]
fn count_handles(status: Option<&Arc<Life>>) -> Result<u32, u32> {
    let pd = current_process_pd();
    WXE_PROCESSES.lock().iter()
        .find(|p| status.map_or(Some(p.pd) == pd, |s| Arc::ptr_eq(&p.handles.status, s)))
        .map(|p| (p.handles.slots.iter().flatten().count() + p.open_files.iter().flatten().count()) as u32)
        .ok_or(5)
}

/// The process behind a handle that may duplicate handles, by its own state.
#[cfg(target_arch = "x86_64")]
fn duplicating(handle: u64) -> Result<(u32, Arc<Life>), u32> {
    if handle == NT_CURRENT_PROCESS {
        return current_identity().ok_or(6);
    }
    match lookup(handle) {
        Some(Object::Process { access, pid, status }) if access & PROCESS_DUP_HANDLE != 0 => Ok((pid, status)),
        Some(Object::Process { .. }) => Err(5),
        _ => Err(6),
    }
}

/// Reduce a copied handle to the requested rights. A copy never gains any.
fn restrict(object: &mut Object, desired: u32) -> Result<(), u32> {
    let (access, wanted) = match object {
        Object::Process { access, .. } => (access, process_access(desired & (PROCESS_ALL | 0xf000_0000)).ok_or(87u32)?),
        #[cfg(target_arch = "x86_64")]
        Object::Section(_, access) => (access, Kind::Section.copied(desired)),
        Object::Thread { access, .. } => (access, Kind::Thread.copied(desired)),
        Object::Mutex { access, .. } => (access, Kind::Mutex.copied(desired)),
        Object::Event { access, .. } => (access, Kind::Event.copied(desired)),
        Object::Semaphore { access, .. } => (access, Kind::Semaphore.copied(desired)),
        _ => return Err(50),
    };
    if wanted & !*access != 0 {
        return Err(5);
    }
    *access = wanted;
    Ok(())
}

/// Tag of the handles in the table of a process, see `base`.
#[cfg(target_arch = "x86_64")]
fn tag_of(process: &WxeProcessState) -> u64 {
    if process.pe32_imports.is_some() { BASE32 } else { BASE64 }
}

/// DuplicateHandle with another process as the source or target. Each of the
/// two can be a PE32 or a PE32+ process.
#[cfg(target_arch = "x86_64")]
fn duplicate_between(
    src: u64, handle: u64, dst: u64, out: u64, desired: u32, inherit: bool, flags: u32,
) -> Result<(), u32> {
    if flags & !3 != 0 {
        return Err(87);
    }
    let from = duplicating(src)?;
    // Without a target, DUPLICATE_CLOSE_SOURCE only closes the handle.
    let to = if dst == 0 && flags & 1 != 0 { None } else { Some(duplicating(dst)?) };
    let find = |table: &[WxeProcessState], status: &Arc<Life>| {
        table.iter().position(|p| Arc::ptr_eq(&p.handles.status, status))
    };
    let resources = |(pid, status): &(u32, Arc<Life>)| {
        let pd = {
            let table = WXE_PROCESSES.lock();
            find(&table, status).map(|i| table[i].pd)
        }.ok_or(5u32)?;
        let (files, caps) = crate::task::scheduler::windows_resources(*pid, pd).ok_or(5u32)?;
        Ok::<_, u32>((pd, files, caps))
    };
    let descriptor = u32::try_from(handle).ok()
        .filter(|&n| (3..crate::fs::fd_table::MAX_WINDOWS_FDS as u32).contains(&n));
    if let Some(fd) = descriptor {
        // Files and pipes travel from the caller to the target.
        let to = to.as_ref().filter(|_| src == NT_CURRENT_PROCESS).ok_or(50u32)?;
        if let Some(granted) = pipe_handles::grants(fd, desired) {
            let send = || {
                if !granted && flags & 2 == 0 {
                    return Err(5);
                }
                let (pd, files, caps) = resources(to)?;
                if caps & crate::task::capabilities::CAP_PIPE == 0 {
                    return Err(5);
                }
                pipe_handles::send(fd, inherit, pd, &to.1, &files)
            };
            let result = send();
            // The source closes even if the copy fails, as documented.
            if flags & 1 != 0 {
                sharing::close(fd);
            }
            let copy = result?;
            return if out == 0 || write_user_u64(out, u64::from(copy)) { Ok(()) } else { Err(998) };
        }
        if inherit {
            return Err(50);
        }
        let (pd, files, caps) = resources(to)?;
        if caps & crate::task::capabilities::CAP_FILESYSTEM == 0 {
            return Err(5);
        }
        let desired = (flags & 2 == 0).then_some(desired);
        let copy = sharing::send_file(fd, flags & 1 != 0, desired, pd, &to.1, &files)?;
        return if out == 0 || write_user_u64(out, u64::from(copy)) { Ok(()) } else { Err(998) };
    }
    let mut object = match handle {
        NT_CURRENT_PROCESS => Some(Object::Process { access: PROCESS_ALL, pid: from.0, status: from.1.clone() }),
        NT_CURRENT_THREAD => return Err(50),
        _ => None,
    };
    let tag = {
        let table = WXE_PROCESSES.lock();
        find(&table, &from.1).map(|i| tag_of(&table[i])).ok_or(5u32)?
    };
    let index = slot_index(tag, handle);
    if object.is_none() && index.is_none() {
        return Err(6);
    }
    let caps = match &to {
        Some(to) => resources(to)?.2,
        None => 0,
    };
    // Never copy to user space or drop a last reference under WXE_PROCESSES.
    let mut transfer = || -> Result<(u64, Option<Slot>), u32> {
        let mut table = WXE_PROCESSES.lock();
        let source = find(&table, &from.1).ok_or(5u32)?;
        if let Some(index) = index {
            let slot = table[source].handles.slots.get(index).and_then(Option::as_ref).ok_or(6u32)?;
            if let Object::Pipe(end) = &slot.object {
                // A completion port belongs to the runtime of its process.
                if to.is_some() && table[source].handles.pipe_ports.iter()
                    .any(|(pipe, _)| pipe.as_ptr() == Arc::as_ptr(end))
                {
                    return Err(50);
                }
            }
            object = Some(slot.object.clone());
        }
        let mut copy = object.take().ok_or(6u32)?;
        let mut id = 0;
        let mut result = Ok(());
        if let Some(to) = &to {
            use crate::task::capabilities::{CAP_PIPE, CAP_SHM};
            let target = find(&table, &to.1).ok_or(5u32)?;
            let needed = match &copy {
                Object::Pipe(_) => CAP_PIPE,
                Object::Section(..) => CAP_SHM,
                // These refer to state of the source process alone.
                Object::VenusMemory { .. } => return Err(50),
                _ => 0,
            };
            result = if caps & needed != needed { Err(5) }
                else if flags & 2 == 0 { restrict(&mut copy, desired) } else { Ok(()) };
            if result.is_ok() {
                match insert(&mut table[target].handles.slots, Slot { object: copy, inherit: Some(inherit) }, MAX_SLOTS) {
                    Some(i) => id = slot_handle(tag_of(&table[target]), i),
                    None => result = Err(4),
                }
            }
        }
        // The source closes even if the copy fails, as documented.
        let removed = index.filter(|_| flags & 1 != 0)
            .and_then(|i| table[source].handles.slots[i].take());
        drop(table);
        if let Err(error) = result {
            drop(removed);
            return Err(error);
        }
        Ok((id, removed))
    };
    let (id, _removed) = transfer()?;
    if to.is_none() || out == 0 || write_user_u64(out, id) { Ok(()) } else { Err(998) }
}

pub(super) fn duplicate(regs: &SyscallRegs, src: u64, obj: u64, dst: u64, out: u64) -> u64 {
    // The PE32 gate zero-extends its 32-bit pseudo-handles.
    let pseudo = |h: u64| match h {
        0xffff_ffff | 0xffff_fffe if base() == BASE32 => h as i32 as i64 as u64,
        _ => h,
    };
    // OpenProcess on the caller itself is as good as its pseudo handle.
    let own = |h: u64| match lookup(h) {
        Some(Object::Process { access, status, .. }) if h != NT_CURRENT_PROCESS && access & PROCESS_DUP_HANDLE != 0
            && current_identity().is_some_and(|(_, me)| Arc::ptr_eq(&me, &status)) => NT_CURRENT_PROCESS,
        _ => h,
    };
    let (src, obj, dst) = (own(pseudo(src)), pseudo(obj), own(pseudo(dst)));
    let Some(flags) = stack_arg(regs, 7).map(|v| v as u32) else {
        return 0;
    };
    if src != NT_CURRENT_PROCESS || dst != NT_CURRENT_PROCESS {
        #[cfg(target_arch = "x86_64")]
        {
            let (Some(desired), Some(inherit)) = (stack_arg(regs, 5), stack_arg(regs, 6)) else { return fail(87) };
            return match duplicate_between(src, obj, dst, out, desired as u32, inherit as u32 != 0, flags) {
                Ok(()) => 1,
                Err(error) => fail(error),
            };
        }
        #[cfg(not(target_arch = "x86_64"))]
        return fail(duplicating(src).and_then(|_| duplicating(dst)).err().unwrap_or(50));
    }
    if let Some(fd) = map_fd_handle(obj).filter(|fd| sharing::duplicable(*fd)) {
        // Files and anonymous pipes keep their rights. DUPLICATE_CLOSE_SOURCE
        // closes the source even if the copy fails.
        let Some(inherit) = stack_arg(regs, 6).map(|v| v as u32 != 0) else { return fail(87) };
        let result = if flags & !3 != 0 { Err(87) }
            else if flags & 2 != 0 { sharing::duplicate_file(fd, inherit, None) }
            else {
                stack_arg(regs, 5).ok_or(87u32)
                    .and_then(|desired| sharing::duplicate_file(fd, inherit, Some(desired as u32)))
            };
        if flags & 1 != 0 && fd > 2 {
            sharing::close(fd);
        }
        let copy = match result {
            Ok(copy) => copy,
            Err(error) => return fail(error),
        };
        if !write_user_u64(out, copy as u64) {
            sharing::close(copy);
            return fail(998);
        }
        return 1;
    }
    let mut copy = match obj {
        NT_CURRENT_THREAD => Object::Thread {
            tid: crate::task::scheduler::current_tid(),
            access: Kind::Thread.all(),
            #[cfg(target_arch = "x86_64")]
            worker: threads::current(),
        },
        NT_CURRENT_PROCESS => {
            let Some((pid, status)) = current_identity() else { return fail(6) };
            let access = PROCESS_ALL;
            Object::Process { access, pid, status }
        }
        _ => match lookup(obj) {
            Some(object) => object,
            None => return fail(6),
        },
    };
    if flags & 1 != 0 {
        close(obj);
    }
    let mut inheritance = None;
    if let Object::Process { access, .. } = &mut copy {
        let Some(inherit) = stack_arg(regs, 6).map(|v| v as u32) else { return fail(87) };
        if flags & !3 != 0 {
            return fail(50);
        }
        inheritance = Some(inherit != 0);
        if flags & 2 == 0 {
            let Some(desired) = stack_arg(regs, 5).and_then(|n| process_access(n as u32)) else {
                return fail(5);
            };
            if desired & !*access != 0 {
                return fail(5);
            }
            *access = desired;
        }
    }
    #[cfg(target_arch = "x86_64")]
    if matches!(copy, Object::VenusMemory { .. })
        && (flags & !1 != 2 || stack_arg(regs, 6).map(|v| v as u32) != Some(0))
    {
        return fail(50);
    }
    let restricted = match &mut copy {
        #[cfg(target_arch = "x86_64")]
        Object::Section(_, access) => Some((access, Kind::Section)),
        Object::Thread { access, .. } => Some((access, Kind::Thread)),
        Object::Mutex { access, .. } => Some((access, Kind::Mutex)),
        Object::Event { access, .. } => Some((access, Kind::Event)),
        Object::Semaphore { access, .. } => Some((access, Kind::Semaphore)),
        _ => None,
    };
    if let Some((access, kind)) = restricted {
        if flags & !3 != 0 {
            return fail(87);
        }
        let Some(inherit) = stack_arg(regs, 6) else { return fail(87) };
        if base() == BASE64 || matches!(kind, Kind::Thread | Kind::Section) {
            // Same-ABI children retain the object and the reduced access mask.
            inheritance = Some(inherit as u32 != 0);
        } else if inherit as u32 != 0 {
            return fail(50);
        }
        if flags & 2 == 0 { // DUPLICATE_SAME_ACCESS
            let Some(desired) = stack_arg(regs, 5).map(|n| kind.copied(n as u32)) else {
                return fail(87);
            };
            if desired & !*access != 0 {
                return fail(5); // Never upgrade the source handle.
            }
            *access = desired;
        }
    }
    if inheritance.is_none() && base() == BASE64 {
        inheritance = Some(stack_arg(regs, 6).is_some_and(|v| v as u32 != 0));
    }
    let handle = open_slot(copy, inheritance);
    if handle == 0 || !write_user_u64(out, handle) {
        close(handle);
        return 0;
    }
    1
}

/// Importing a Win32 binary semaphore takes an independent reference with
/// permission to wait and signal. Reject unrelated and reduced-rights handles.
pub(super) fn duplicate_binary_semaphore(handle: u64) -> u64 {
    let Some(Object::Semaphore { count, max: 1, access }) = lookup(handle) else {
        return 0;
    };
    let required = SYNCHRONIZE | SEMAPHORE_MODIFY_STATE;
    if access & required != required {
        return 0;
    }
    open(Object::Semaphore { count, max: 1, access: required })
}

pub(super) fn completion_event(handle: u64) -> Result<Arc<Spinlock<Event>>, u32> {
    let Some(Object::Event { signal, access, .. }) = lookup(handle) else {
        return Err(6);
    };
    if access & EVENT_MODIFY_STATE == 0 {
        return Err(5);
    }
    Ok(signal)
}

pub(super) fn set_event(handle: u64, state: bool) -> u64 {
    let signal = match completion_event(handle) {
        Ok(signal) => signal,
        Err(error) => return fail(error),
    };
    signal.lock().set(state);
    1
}

// A mutex holds its owner TID in the high word and recursion depth
// in the low word. Duplicated handles refer to the same atomic state.
pub(super) const CREATE_MUTEX: u32 = 0x0289;
pub(super) const CREATE_MUTEX_W: u32 = 0x029c;
pub(super) const CREATE_MUTEX_EX: u32 = 0x02b5;
pub(super) const CREATE_MUTEX_EX_W: u32 = 0x02b6;
pub(super) const OPEN_MUTEX: u32 = 0x02b7;
pub(super) const OPEN_MUTEX_W: u32 = 0x02b8;
pub(super) const RELEASE_MUTEX: u32 = 0x028a;
pub(super) const CREATE_SEMAPHORE: u32 = 0x028b;
pub(super) const RELEASE_SEMAPHORE: u32 = 0x028c;
pub(super) const CREATE_SEMAPHORE_W: u32 = 0x02cb;
pub(super) const CREATE_SEMAPHORE_EX: u32 = 0x02cc;
pub(super) const CREATE_SEMAPHORE_EX_W: u32 = 0x02cd;
pub(super) const OPEN_SEMAPHORE: u32 = 0x02ce;
pub(super) const OPEN_SEMAPHORE_W: u32 = 0x02cf;

// Sections, mutexes, semaphores and events share a namespace. Neither the name
// nor the retained descriptor keeps an object alive after the last close.
pub(super) enum WeakObject {
    #[cfg(target_arch = "x86_64")]
    Section(Weak<super::sections::Section>),
    Mutex(Weak<AtomicU64>),
    Event(Weak<Spinlock<Event>>),
    Semaphore(u32, Weak<AtomicU32>),
}

impl WeakObject {
    fn live(&self) -> bool {
        match self {
            #[cfg(target_arch = "x86_64")]
            Self::Section(section) => section.strong_count() != 0,
            Self::Mutex(state) => state.strong_count() != 0,
            Self::Event(signal) => signal.strong_count() != 0,
            Self::Semaphore(_, count) => count.strong_count() != 0,
        }
    }

    fn is(&self, object: &Object) -> bool {
        match (self, object) {
            #[cfg(target_arch = "x86_64")]
            (Self::Section(a), Object::Section(b, _)) => a.as_ptr() == Arc::as_ptr(b),
            (Self::Mutex(a), Object::Mutex { state, .. }) => a.as_ptr() == Arc::as_ptr(state),
            (Self::Event(a), Object::Event { signal, .. }) => a.as_ptr() == Arc::as_ptr(signal),
            (Self::Semaphore(_, a), Object::Semaphore { count, .. }) => a.as_ptr() == Arc::as_ptr(count),
            _ => false,
        }
    }

    fn upgrade(&self, access: u32) -> Option<(Kind, Object)> {
        Some(match self {
            #[cfg(target_arch = "x86_64")]
            Self::Section(section) => (Kind::Section, Object::Section(section.upgrade()?, access)),
            Self::Mutex(state) => (Kind::Mutex, Object::Mutex { state: state.upgrade()?, access }),
            Self::Event(signal) => (Kind::Event, Object::Event {
                signal: signal.upgrade()?, access,
            }),
            Self::Semaphore(max, count) => (Kind::Semaphore, Object::Semaphore {
                max: *max, count: count.upgrade()?, access,
            }),
        })
    }
}

struct NamedObject {
    uid: u16,
    name: String,
    state: WeakObject,
    policy: Policy,
}
static NAMES: Spinlock<Vec<NamedObject>> = Spinlock::new(Vec::new());

fn fail(error: u32) -> u64 {
    write_user_u32(last_error_address(), error);
    0
}

// The PE32 gate carries four arguments. The wrapper packs the last three
// CreateSemaphoreEx fields into one user array. PE32+ uses its normal stack.
fn semaphore_options(regs: &SyscallRegs, arg: u64) -> Option<(u64, u32, u32)> {
    if crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386
    {
        let name = read_user_u32(arg)?;
        let flags = read_user_u32(arg.checked_add(4)?)?;
        let access = read_user_u32(arg.checked_add(8)?)?;
        Some((u64::from(name), flags, access))
    } else {
        Some((arg, stack_arg(regs, 5)? as u32, stack_arg(regs, 6)? as u32))
    }
}

// Both ABIs share the object namespace and rights checks. The initial
// owner, count, maximum or reset mode never changes on a reopen.
pub(super) fn sync_object(regs: &SyscallRegs, nr: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let result = sync_handle(regs, nr, a1, a2, a3, a4);
    if result == 0 && nr == CREATE_EVENT_EX_W {
        // Report only a bounded error code, never the object's name or ACL.
        if let Some(error) = read_user_u32(last_error_address()) {
            crate::serial_verbose_println!(
                "wxe event: CreateEventExW failed code={} attributes={} named={} flags={:#x} access={:#x}",
                error, a1 != 0, a2 != 0, a3 as u32, a4 as u32
            );
        }
    }
    result
}

fn sync_handle(regs: &SyscallRegs, nr: u32, a1: u64, a2: u64, a3: u64, a4: u64) -> u64 {
    let kind = match nr {
        CREATE_EVENT | CREATE_EVENT_W..=OPEN_EVENT_W => Kind::Event,
        CREATE_SEMAPHORE | CREATE_SEMAPHORE_W..=OPEN_SEMAPHORE_W => Kind::Semaphore,
        _ => Kind::Mutex,
    };
    let wide = matches!(nr, CREATE_MUTEX_W | CREATE_MUTEX_EX_W | OPEN_MUTEX_W |
        CREATE_EVENT_W | CREATE_EVENT_EX_W | OPEN_EVENT_W |
        CREATE_SEMAPHORE_W | CREATE_SEMAPHORE_EX_W | OPEN_SEMAPHORE_W);
    let opening = matches!(nr, OPEN_MUTEX | OPEN_MUTEX_W | OPEN_EVENT | OPEN_EVENT_W |
        OPEN_SEMAPHORE | OPEN_SEMAPHORE_W);
    let mut descriptor = 0;
    let mut inherit = false;
    let (ptr, flags, desired) = if opening {
        inherit = a2 as u32 != 0;
        if a3 == 0 {
            return fail(87);
        }
        (a3, 0, a1 as u32)
    } else {
        (descriptor, inherit) = match security::attributes(a1) {
            Ok(attrs) => attrs,
            Err(error) => return fail(error),
        };
        match nr {
            CREATE_MUTEX | CREATE_MUTEX_W => (a3, (a2 as u32 != 0) as u32, kind.all()),
            CREATE_SEMAPHORE | CREATE_SEMAPHORE_W => (a4, 0, kind.all()),
            CREATE_SEMAPHORE_EX | CREATE_SEMAPHORE_EX_W => match semaphore_options(regs, a4) {
                Some(options) => options,
                None => return fail(87),
            },
            CREATE_EVENT | CREATE_EVENT_W => {
                let flags = (a2 as u32 != 0) as u32 | (((a3 as u32 != 0) as u32) << 1);
                (a4, flags, kind.all())
            }
            _ => (a2, a3 as u32, a4 as u32),
        }
    };
    let transferable = base() == BASE64 || ptr == 0 && matches!(kind, Kind::Mutex | Kind::Event);
    if inherit && !transferable {
        return fail(50);
    }
    // The creator of an object holds every right. Otherwise its access list
    // decides, see named_object.
    let maximum = desired & security::MAXIMUM_ALLOWED;
    let Some(requested) = kind.access(desired & !security::MAXIMUM_ALLOWED) else {
        return fail(87);
    };
    let access = if maximum != 0 { kind.all() } else { requested };
    if kind == Kind::Semaphore && !opening {
        let (initial, maximum) = (a2 as i32, a3 as i32);
        if flags != 0 || initial < 0 || maximum <= 0 || initial > maximum {
            return fail(87);
        }
    } else if flags > (if kind == Kind::Mutex { 1 } else { 3 }) {
        return fail(87);
    }
    let initial_owner = if kind == Kind::Mutex && flags == 1 {
        (u64::from(crate::task::scheduler::current_tid()) << 32) | 1
    } else {
        0
    };
    let create = || match kind {
        Kind::Port | Kind::Service | Kind::Thread | Kind::Section | Kind::Pipe => unreachable!("not a synchronization object"),
        Kind::Semaphore => {
            let count = Arc::new(AtomicU32::new(a2 as u32));
            let max = a3 as u32;
            let weak = WeakObject::Semaphore(max, Arc::downgrade(&count));
            (Object::Semaphore { count, max, access }, weak)
        }
        Kind::Mutex => {
            let state = Arc::new(AtomicU64::new(initial_owner));
            let weak = WeakObject::Mutex(Arc::downgrade(&state));
            (Object::Mutex { state, access }, weak)
        }
        Kind::Event => {
            let manual = flags & 1 != 0;
            let signal = Arc::new(Spinlock::new(Event::new(manual, flags & 2 != 0)));
            let weak = WeakObject::Event(Arc::downgrade(&signal));
            (Object::Event { signal, access }, weak)
        }
    };
    // Capture user memory outside the name table lock. A descriptor error
    // only matters for a new object, never for a reopened one.
    let policy = Policy::capture(descriptor, kind);
    if ptr == 0 {
        if let Err(error) = policy {
            return fail(error);
        }
        let handle = open_slot(create().0, transferable.then_some(inherit));
        return if handle == 0 { fail(8) } else { handle };
    }
    let name = match object_name(ptr, wide) {
        Ok(name) => name,
        Err(error) => return fail(error),
    };
    let (object, existed) = match named_object(name, kind, requested | maximum, || {
        if opening {
            return Err(2);
        }
        let policy = policy?;
        let (obj, weak) = create();
        Ok((obj, weak, policy))
    }) {
        Ok(result) => result,
        Err(error) => return fail(error),
    };
    let error = if existed && !opening { 183 } else { 0 };
    let handle = open_slot(object, (base() == BASE64).then_some(inherit));
    write_user_u32(
        last_error_address(),
        if handle == 0 { 8 } else { error },
    );
    handle
}

pub(super) fn object_name(ptr: u64, wide: bool) -> Result<String, u32> {
    let mut name = if wide || base() == BASE32 {
        read_wxe_string(ptr, wide).ok_or(87u32)?
    } else {
        let mut bytes = files::terminated(ptr, MAX_WXE_STRING, false).ok_or(87u32)?;
        bytes.pop();
        codepage::decode(0, &bytes, true).ok_or(87u32)?
    };
    // One session per principal. A Local prefix selects the same namespace
    // as an unqualified name. Global names remain distinct and uid-scoped.
    let local = name.starts_with("Local\\");
    let body = if local {
        &name[6..]
    } else {
        name.strip_prefix("Global\\").unwrap_or(&name)
    };
    if body.is_empty() || body.contains('\\') || name.encode_utf16().count() > 260 {
        return Err(123);
    }
    if local {
        name.drain(..6);
    }
    Ok(name)
}

/// Runs `action` with the access policy and the owner of a named object. An
/// object without a name has none, as nobody can open it.
pub(super) fn with_policy<T>(object: &Object, action: impl FnOnce(&mut Policy, u16, u16) -> T) -> Option<T> {
    let gid = crate::task::scheduler::current_thread_gid();
    let mut names = NAMES.lock();
    let entry = names.iter_mut().find(|entry| entry.state.is(object))?;
    Some(action(&mut entry.policy, entry.uid, gid))
}

/// Does an object with a kernel handle have the name?
pub(super) fn name_taken(uid: u16, name: &str) -> bool {
    NAMES.lock().iter().any(|n| n.uid == uid && n.name == name && n.state.live())
}

// Lookup and publication are atomic with respect to every named object
// type. The creation closure must not touch userspace, VFS or page tables.
pub(super) fn named_object(
    name: String,
    kind: Kind,
    access: u32,
    create: impl FnOnce() -> Result<(Object, WeakObject, Policy), u32>,
) -> Result<(Object, bool), u32> {
    let (uid, gid, limits) = crate::task::scheduler::current_thread_credentials();
    let logged_in = security::authenticated(uid);
    if super::job_names::taken(uid, &name) {
        return Err(6);
    }
    let mut names = NAMES.lock();
    names.retain(|entry| entry.state.live());
    let existing = names
        .iter()
        .find(|m| m.uid == uid && m.name == name)
        .and_then(|m| {
            let mut granted = access & !security::MAXIMUM_ALLOWED;
            if granted != access {
                for right in (0..21).map(|bit| 1 << bit).filter(|right| kind.all() & right != 0) {
                    if m.policy.permits_sync(uid, gid, limits, logged_in, right) {
                        granted |= right;
                    }
                }
            }
            Some((m.state.upgrade(granted)?, &m.policy, granted))
        });
    if let Some(((actual, object), policy, granted)) = existing {
        // Explicitly requested rights must be granted in any case, and a
        // handle without a single right is a refusal.
        let allowed = granted != 0 && policy.permits_sync(uid, gid, limits, logged_in, granted);
        // A section may own the final reference to a file.
        drop(names);
        if kind != actual {
            return Err(6);
        }
        if !allowed {
            return Err(5);
        }
        return Ok((object, true));
    }
    let (object, state, policy) = create()?;
    if names.len() >= 4096 || names.try_reserve(1).is_err() {
        drop(names);
        return Err(8);
    }
    names.push(NamedObject { uid, name, state, policy });
    Ok((object, false))
}

pub(super) fn release_mutex(handle: u64) -> u64 {
    let Some(Object::Mutex { state, .. }) = lookup(handle) else {
        return fail(6);
    };
    // MUTEX_MODIFY_STATE is reserved. Only the owning thread can release.
    let tid = crate::task::scheduler::current_tid();
    let released = state
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
            if v == 0 || (v >> 32) as u32 != tid {
                None
            } else {
                Some(if v as u32 == 1 { 0 } else { v - 1 })
            }
        })
        .is_ok();
    if released { 1 } else { fail(288) }
}

pub(super) fn release_semaphore(handle: u64, amount: i32, previous: u64) -> u64 {
    if amount <= 0 {
        return fail(87);
    }
    let Some(Object::Semaphore { count, max, access }) = lookup(handle) else {
        return fail(6);
    };
    if access & SEMAPHORE_MODIFY_STATE == 0 {
        return fail(5);
    }
    if previous != 0 && !crate::syscall::handlers::helpers::is_user_range_writable(previous, 4) {
        return fail(998);
    }
    let posted = {
        let _guard = ACQUIRE.lock();
        count.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            n.checked_add(amount as u32).filter(|&v| v <= max)
        })
    };
    let Ok(old) = posted else {
        return fail(298); // ERROR_TOO_MANY_POSTS
    };
    if previous != 0 && !write_user_u32(previous, old) {
        return fail(998);
    }
    1
}

// Serialize consumption, not the wait. No user access, allocator or
// scheduler operation may run while this guard or an event guard is held.
static ACQUIRE: Spinlock<()> = Spinlock::new(());

fn wait_error(code: u32) -> u64 {
    write_user_u32(last_error_address(), code);
    FAILED
}

pub(super) fn wait_all(count: u32, ptr: u64, ms: u32) -> u64 {
    use crate::syscall::handlers::{sys_sleep, sys_uptime_ms};
    use crate::task::scheduler::{current_tid, thread_exists, user_retirement_requested};

    if !(1..=64).contains(&count) || ptr == 0 {
        return wait_error(87);
    }
    let compat = base() == BASE32;
    let width = if compat { 4 } else { 8 };
    let bytes = count as usize * width;
    let Some(raw) = crate::syscall::handlers::helpers::copy_user_bytes(ptr, bytes, 64 * 8) else {
        return wait_error(998);
    };
    let mut objects = Vec::with_capacity(count as usize);
    let mut identities = Vec::with_capacity(count as usize);
    for chunk in raw.chunks_exact(width) {
        let handle = if compat {
            u32::from_le_bytes(chunk.try_into().unwrap()) as u64
        } else {
            u64::from_le_bytes(chunk.try_into().unwrap())
        };
        let Some(object) = lookup(handle) else {
            return wait_error(6);
        };
        let (access, key) = match &object {
            Object::Thread { tid, access, .. } => (*access, (0, *tid as usize)),
            Object::Process { status, access, .. } => (*access, (1, Arc::as_ptr(status) as usize)),
            Object::Event { signal, access } => (*access, (2, Arc::as_ptr(signal) as usize)),
            Object::Mutex { state, access } => (*access, (3, Arc::as_ptr(state) as usize)),
            Object::Semaphore { count, access, .. } => (*access, (4, Arc::as_ptr(count) as usize)),
            #[cfg(target_arch = "x86_64")]
            Object::Pipe(end) => (SYNCHRONIZE, (5, Arc::as_ptr(end) as usize)),
            #[cfg(target_arch = "x86_64")]
            _ => return wait_error(6),
        };
        if access & SYNCHRONIZE == 0 {
            return wait_error(5);
        }
        // Reject aliases as well as duplicate handles. Acquiring one lock
        // twice would deadlock and double-consume an auto-reset event.
        if identities.contains(&key) {
            return wait_error(87);
        }
        identities.push(key);
        objects.push(object);
    }

    let start = sys_uptime_ms();
    let tid = current_tid();
    let mut mutexes = Vec::with_capacity(objects.len());
    let mut events = Vec::with_capacity(objects.len());
    loop {
        // Process/thread completion is monotonic. Check thread liveness
        // before taking any wait locks, then revalidate mutex snapshots.
        let mut result = 0;
        mutexes.clear();
        let ready = objects.iter().all(|obj| match obj {
            Object::Thread { tid, .. } => !thread_exists(*tid),
            Object::Process { status, .. } => status.load(Ordering::Acquire) & EXITED != 0,
            #[cfg(target_arch = "x86_64")]
            Object::Pipe(end) => end.is_signaled(),
            Object::Mutex { state, .. } => {
                let old = state.load(Ordering::Acquire);
                let owner = (old >> 32) as u32;
                let next = if old != 0 && owner == tid {
                    if old as u32 == u32::MAX {
                        return false;
                    }
                    old + 1
                } else {
                    if old != 0 {
                        if thread_exists(owner) {
                            return false;
                        }
                        result = 0x80; // WAIT_ABANDONED_0 for wait-all
                    }
                    (u64::from(tid) << 32) | 1
                };
                mutexes.push((state, old, next));
                true
            }
            _ => true,
        });
        if ready {
            let _guard = ACQUIRE.lock();
            let available = mutexes.iter().all(|(m, old, _)| m.load(Ordering::Acquire) == *old)
                && objects.iter().all(|obj| match obj {
                    Object::Event { signal, .. } => {
                        let event = signal.lock();
                        let signaled = event.is_signaled();
                        events.push(event);
                        signaled
                    }
                    Object::Semaphore { count, .. } => count.load(Ordering::Acquire) > 0,
                    _ => true,
                });
            if available {
                for (m, _, next) in &mutexes {
                    m.store(*next, Ordering::Release);
                }
                for obj in &objects {
                    if let Object::Semaphore { count, .. } = obj {
                        count.fetch_sub(1, Ordering::AcqRel);
                    }
                }
                for event in &mut events {
                    event.acquire(None);
                }
            }
            // Drop all event guards before restoring the IRQ state.
            events.clear();
            if available {
                return result;
            }
        }
        if ms != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= ms {
            return TIMEOUT;
        }
        if user_retirement_requested() {
            return FAILED;
        }
        sys_sleep(1);
    }
}

pub(super) fn wait(handle: u64, ms: u32) -> u64 {
    use crate::syscall::handlers::{sys_sleep, sys_uptime_ms};
    let Some(object) = lookup(handle) else {
        write_user_u32(last_error_address(), 6);
        return FAILED;
    };
    #[cfg(target_arch = "x86_64")]
    if matches!(object, Object::Section(..) | Object::ProcessSnapshot(_) | Object::Power(_) | Object::VenusMemory { .. }) {
        write_user_u32(last_error_address(), 6);
        return FAILED;
    }
    if matches!(&object, Object::Process { access, .. } | Object::Thread { access, .. } | Object::Mutex { access, .. }
        | Object::Semaphore { access, .. } | Object::Event { access, .. }
        if access & SYNCHRONIZE == 0) {
        write_user_u32(last_error_address(), 5);
        return FAILED;
    }
    let start = sys_uptime_ms();
    if let Object::Event { signal, .. } = &object {
        if ms == 0 {
            return if signal.lock().acquire(None) { 0 } else { TIMEOUT };
        }
        let ticket = Arc::new(AtomicBool::new(false));
        if signal.lock().acquire(Some(&ticket)) {
            return 0;
        }
        while !ticket.load(Ordering::Acquire) {
            let expired = ms != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= ms;
            if expired || crate::task::scheduler::user_retirement_requested() {
                if signal.lock().cancel(&ticket) {
                    return 0;
                }
                return if expired { TIMEOUT } else { FAILED };
            }
            sys_sleep(1);
        }
        return 0;
    }
    loop {
        #[cfg(target_arch = "x86_64")]
        if matches!(&object, Object::Pipe(end) if end.is_signaled()) {
            return 0;
        }
        if let Object::Process { status, .. } = &object {
            if status.load(Ordering::Acquire) & EXITED != 0 {
                return 0;
            }
        }
        if let Object::Thread { tid, .. } = &object {
            if !crate::task::scheduler::thread_exists(*tid) {
                return 0;
            }
        }
        if let Object::Mutex { state, .. } = &object {
            let tid = crate::task::scheduler::current_tid();
            let held = (u64::from(tid) << 32) | 1;
            let old = state.load(Ordering::Acquire);
            let owner = (old >> 32) as u32;
            let abandoned =
                old != 0 && owner != tid && !crate::task::scheduler::thread_exists(owner);
            let next = if old == 0 || abandoned {
                Some(held)
            } else if owner == tid && old as u32 != u32::MAX {
                Some(old + 1)
            } else {
                None
            };
            if let Some(next) = next {
                let _guard = ACQUIRE.lock();
                if state
                    .compare_exchange(old, next, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    return if abandoned { 0x80 } else { 0 };
                }
            }
        }
        if let Object::Semaphore { count, .. } = &object {
            let _guard = ACQUIRE.lock();
            if count
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_sub(1))
                .is_ok()
            {
                return 0;
            }
        }
        if ms != u32::MAX && sys_uptime_ms().wrapping_sub(start) >= ms {
            return TIMEOUT;
        }
        if crate::task::scheduler::user_retirement_requested() {
            return FAILED;
        }
        sys_sleep(1);
    }
}

pub(super) fn tls(op: u32, index: u32, value: u64) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    // Native Win64 runtimes can read NT_TIB.Self->TlsSlots directly.
    // Keep the low 64 entries coherent with the process table, including
    // when another thread frees an index. Resolve only kernel-owned TEBs
    // while thread registration and slot reuse are serialized.
    #[cfg(target_arch = "x86_64")]
    let mirror = index < 64 && matches!(op, TLS_SET | TLS_FREE)
        && crate::task::scheduler::current_thread_abi()
            != crate::task::abi::AbiPersonality::WindowsI386;
    #[cfg(target_arch = "x86_64")]
    let leader = if mirror { crate::task::scheduler::process_leader_tid() } else { 0 };
    let result = (|| {
        let pd = current_process_pd()?;
        let mut processes = WXE_PROCESSES.lock();
        let process = processes.iter_mut().find(|p| p.pd == pd)?;
        #[cfg(target_arch = "x86_64")]
        let set_teb = |owner: u32, data: u64| {
            if !mirror { return true; }
            let teb = if owner == leader {
                process.teb_base
            } else if let Some(teb) = process.workers.teb(owner) {
                teb
            } else {
                // A worker can already be unregistered during TLS cleanup.
                return data == 0;
            };
            write_user_u64(teb + 0x1480 + 8 * index as u64, data)
        };
        let h = &mut process.handles;
        if op == TLS_ALLOC {
            return insert(&mut h.tls, Vec::new(), 1088).map(|i| i as u64);
        }
        let slot = h.tls.get_mut(index as usize)?;
        match op {
            TLS_GET => Some(
                slot.as_ref()?
                    .iter()
                    .find(|p| p.0 == tid)
                    .map_or(0, |p| p.1),
            ),
            TLS_FREE => {
                #[cfg(target_arch = "x86_64")]
                for &(owner, _) in slot.as_ref()? {
                    if !set_teb(owner, 0) { return None; }
                }
                slot.take().map(|_| 1)
            }
            TLS_SET => {
                let values = slot.as_mut()?;
                #[cfg(target_arch = "x86_64")]
                if !set_teb(tid, value) { return None; }
                values.retain(|p| p.0 != tid);
                if value != 0 {
                    values.push((tid, value));
                }
                Some(1)
            }
            _ => None,
        }
    })();
    if op == TLS_GET || result.is_none() {
        write_user_u32(
            last_error_address(),
            if result.is_some() { 0 } else { 87 },
        );
    }
    result.unwrap_or(if op == TLS_ALLOC { FAILED } else { 0 })
}

// Each WXE thread currently has one default fiber. FLS uses a separate
// index space and runs destructors in the PE process, never under a lock.
pub(super) const FLS_ALLOC: u32 = 0x0284;
pub(super) const FLS_GET: u32 = 0x0285;
pub(super) const FLS_SET: u32 = 0x0286;
pub(super) const FLS_FREE: u32 = 0x0287;
pub(super) const FLS_EXIT: u32 = 0x0288;

struct FiberSlot {
    destructor: u64,
    values: Vec<(u32, u64)>,
    releasing: Option<u32>,
}

pub(super) fn fls(op: u32, arg: u64, value: u64) -> u64 {
    let tid = crate::task::scheduler::current_tid();
    let mut callback = None;
    let index = arg as u32 as usize;
    let result = with_handles(|h| {
        if op == FLS_ALLOC {
            let slot = FiberSlot {
                destructor: arg,
                values: Vec::new(),
                releasing: None,
            };
            return insert(&mut h.fls, slot, 4080).map(|i| i as u64);
        }
        if op == FLS_EXIT {
            for (i, slot) in h.fls.iter_mut().enumerate().skip(index) {
                let Some(slot) = slot else { continue };
                if slot.releasing.is_some() {
                    continue;
                }
                if let Some(pos) = slot.values.iter().position(|v| v.0 == tid) {
                    let (_, data) = slot.values.swap_remove(pos);
                    if slot.destructor != 0 {
                        callback = Some((slot.destructor, data));
                        return Some(i as u64 + 1);
                    }
                }
            }
            return Some(0);
        }
        let entry = h.fls.get_mut(index)?;
        let slot = entry.as_mut()?;
        if op == FLS_FREE {
            if slot.releasing.is_some_and(|owner| owner != tid) {
                return None;
            }
            if slot.destructor != 0 {
                if let Some((_, data)) = slot.values.pop() {
                    slot.releasing = Some(tid);
                    callback = Some((slot.destructor, data));
                    return Some(2);
                }
            }
            *entry = None;
            return Some(1);
        }
        if slot.releasing.is_some() {
            return None;
        }
        match op {
            FLS_GET => Some(slot.values.iter().find(|p| p.0 == tid).map_or(0, |p| p.1)),
            FLS_SET => {
                slot.values.retain(|p| p.0 != tid);
                if value != 0 {
                    slot.values.push((tid, value));
                }
                Some(1)
            }
            _ => None,
        }
    });
    if let Some((function, data)) = callback {
        let Some(next) = value.checked_add(8) else {
            return 0;
        };
        if !write_user_u64(value, function) || !write_user_u64(next, data) {
            return 0;
        }
    }
    if op == FLS_GET || result.is_none() {
        write_user_u32(
            last_error_address(),
            if result.is_some() { 0 } else { 87 },
        );
    }
    result.unwrap_or(if op == FLS_ALLOC { FAILED } else { 0 })
}

#[cfg(target_arch = "x86_64")]
pub(super) fn remove_tls(tid: u32) {
    with_handles(|h| {
        for slot in &mut h.fls {
            if let Some(s) = slot {
                s.values.retain(|p| p.0 != tid);
                if s.releasing == Some(tid) {
                    *slot = None;
                }
            }
        }
        for values in h.tls.iter_mut().flatten() {
            values.retain(|p| p.0 != tid);
        }
        h.awake.retain(|t| t.0 != tid);
        Some(())
    });
}

// Register under the associated user lock. A wake between unlocking and
// entering WAIT_CONDITION is retained by this individual waiter.
pub(super) const QUEUE_CONDITION: u32 = 0x0280;
pub(super) const WAIT_CONDITION: u32 = 0x0281;
pub(super) const WAKE_CONDITION: u32 = 0x0282;
pub(super) const WAKE_ALL: u32 = 0x0283;

struct Waiter {
    condition: u64,
    tid: u32,
    ready: Arc<AtomicBool>,
}

pub(super) fn condition(op: u32, address: u64, timeout: u32) -> u64 {
    use crate::syscall::handlers::{sys_sleep, sys_uptime_ms};
    let tid = crate::task::scheduler::current_tid();
    let compat = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    if op == QUEUE_CONDITION {
        let size = if compat { 4 } else { 8 };
        if !crate::syscall::handlers::helpers::is_user_range_writable(address, size) {
            return 0;
        }
        let ready = Arc::new(AtomicBool::new(false));
        return with_handles(|h| {
            if h.waiters.len() >= 4096 || h.waiters.iter().any(|w| w.tid == tid) {
                return None;
            }
            h.waiters.push(Waiter {
                condition: address,
                tid,
                ready,
            });
            Some(1)
        })
        .unwrap_or(0);
    }
    if op != WAIT_CONDITION {
        with_handles(|h| {
            for w in &h.waiters {
                if w.condition == address
                    && !w.ready.swap(true, Ordering::AcqRel)
                    && op == WAKE_CONDITION
                {
                    break;
                }
            }
            Some(())
        });
        return 0;
    }
    let Some(ready) = with_handles(|h| {
        h.waiters
            .iter()
            .find(|w| w.condition == address && w.tid == tid)
            .map(|w| w.ready.clone())
    }) else {
        return 0;
    };
    let start = sys_uptime_ms();
    while !ready.load(Ordering::Acquire)
        && !crate::task::scheduler::user_retirement_requested()
        && (timeout == u32::MAX || sys_uptime_ms().wrapping_sub(start) < timeout)
    {
        sys_sleep(1);
    }
    with_handles(|h| {
        h.waiters.retain(|w| w.tid != tid);
        Some(())
    });
    if ready.load(Ordering::Acquire) {
        1
    } else {
        write_user_u32(current_process_teb_base() + if compat { 0x34 } else { 0x68 }, 1460);
        0
    }
}
