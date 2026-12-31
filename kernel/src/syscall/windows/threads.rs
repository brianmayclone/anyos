//! Win32 and Win64 worker threads run in the calling process's page directory.
//! The generated CreateThread code invokes the callbacks in user mode.
use super::*;
use super::faults::{self, StackGuard};
use crate::syscall::handlers::{self, helpers};
use crate::sync::mutex::Mutex;
use crate::task::scheduler;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub(super) const DISABLE_THREAD_CALLS: u32 = 0x028d;

// Suppress future attach/detach notifications for this DLL. Modules with
// static TLS still need their per-thread template and are ineligible.
pub(super) fn disable_thread_calls(base: u64) -> u64 {
    let Some(pd) = current_process_pd() else { return 0 };
    let mut processes = WXE_PROCESSES.lock();
    let Some(process) = processes.iter_mut().find(|p| p.pd == pd) else { return 0 };
    if base == process.main_image_base || !process.modules.iter().any(|m| m.base == base)
        || process.workers.modules.iter().any(|m| m.base == base && m.size != 0)
    {
        return 0;
    }
    process.workers.modules.retain(|m| m.base != base);
    1
}

pub(super) const OPEN: u32 = 0x02c5;
const SUSPEND_RESUME: u32 = 0x2;
const QUERY_LIMITED: u32 = 0x800;
const SET_LIMITED: u32 = 0x400;
pub(super) const CREATE: u32 = 0x027a;
pub(super) const RESUME: u32 = 0x027b;
pub(super) const EXIT_CODE: u32 = 0x027c;
pub(super) const GET_PRIORITY: u32 = 0x027d;
pub(super) const SET_PRIORITY: u32 = 0x027e;
pub(crate) const NORMAL_PRIORITY: u8 = crate::task::abi::NORMAL_USER_PRIORITY;
const CREATE_SUSPENDED: u32 = 4;
const STACK_SIZE_PARAM_IS_A_RESERVATION: u32 = 0x10000;
const STILL_ACTIVE: u32 = 259;

#[derive(Default)]
pub(crate) struct ThreadModule {
    pub base: u64,
    pub slot: u32,
    pub size: u64,
    pub initial: Vec<u8>,
    pub calls: Vec<u64>,
    /// A library that the program loads itself has not run its own
    /// DLL_PROCESS_ATTACH yet. New threads must not call it before that.
    pub starting: AtomicBool,
}

impl ThreadModule {
    pub fn new(base: u64) -> Self {
        Self {
            base,
            ..Self::default()
        }
    }
}

pub(super) const NEXT_DETACH: u32 = 0x0339;

/// The library that the calling thread tells next about its end: writes the
/// base and the function. As on Windows, the libraries loaded now are asked,
/// the last one first, also those that were loaded after the thread began.
/// Each is asked once, even if a function ends the thread again.
pub(super) fn next_detach(out: u64) -> u64 {
    let (Some(worker), Some(pd)) = (current(), current_process_pd()) else { return 0 };
    let call = {
        let processes = WXE_PROCESSES.lock();
        let Some(process) = processes.iter().find(|p| p.pd == pd) else { return 0 };
        let modules = &process.workers.modules;
        let mut detach = worker.detach.lock();
        let left = detach.get_or_insert_with(|| {
            let ready = modules.iter().filter(|m| !m.starting.load(Ordering::Acquire));
            // The calls of one library stay in order. They are taken from the end.
            ready.flat_map(|m| m.calls.iter().rev().map(|&call| (m.base, call))).collect()
        });
        loop {
            match left.pop() {
                Some((base, _)) if !modules.iter().any(|m| m.base == base) => {}
                call => break call,
            }
        }
    };
    let Some((base, call)) = call else { return 0 };
    u64::from(write_user_u64(out, base) && write_user_u64(out + 8, call))
}

/// DllMain of a loaded library returned TRUE.
pub(super) fn library_ready(base: u64) {
    let Some(pd) = current_process_pd() else { return };
    let processes = WXE_PROCESSES.lock();
    let Some(process) = processes.iter().find(|p| p.pd == pd) else { return };
    for module in process.workers.modules.iter().filter(|m| m.base == base) {
        module.starting.store(false, Ordering::Release);
    }
}

pub(crate) fn register_module(pd: u64, module: ThreadModule) {
    if module.size == 0 && module.calls.is_empty() {
        return;
    }
    let mut processes = WXE_PROCESSES.lock();
    if let Some(p) = processes.iter_mut().find(|p| p.pd == pd) {
        p.workers.modules.push(Arc::new(module));
    }
}

pub(super) struct Workers {
    pub modules: Vec<Arc<ThreadModule>>,
    running: Vec<Arc<Worker>>,
    loader: Arc<Mutex<()>>,
}

impl Workers {
    pub(super) fn teb(&self, tid: u32) -> Option<u64> {
        self.running.iter().find(|worker| worker.tid == tid).map(|worker| worker.storage.start)
    }

    pub(super) fn guard(&self, tid: u32) -> Option<Arc<StackGuard>> {
        self.running.iter().find(|w| w.tid == tid).map(|w| w.guard.clone())
    }

    /// Bounds of the stack that contains `page`, and its guard page.
    pub(super) fn stack_bounds(&self, page: u64) -> Option<((u64, u64), u64)> {
        self.running.iter().find_map(|worker| {
            let top = worker.storage.start + worker.storage.size;
            let bottom = top - worker.stack_size;
            (bottom..top).contains(&page).then(|| ((bottom, top), worker.guard.page()))
        })
    }

    pub(super) fn worker_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.running.iter().map(|worker| worker.tid)
    }

    /// Id and TEB of every thread but the first
    pub(super) fn threads(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        self.running.iter().map(|worker| (worker.tid, worker.storage.start))
    }

    pub(super) fn count(&self) -> u32 {
        1 + self.running.len() as u32 // Include the initial thread.
    }
}

impl Default for Workers {
    fn default() -> Self {
        Self { modules: Vec::new(), running: Vec::new(), loader: Arc::new(Mutex::new(())) }
    }
}

// Serialize plugin publication with worker creation and storage teardown.
// Never hold WXE_PROCESSES across a mapping, filesystem operation or wait.
pub(super) fn loader(pd: u64) -> Option<Arc<Mutex<()>>> {
    let table = WXE_PROCESSES.lock();
    Some(table.iter().find(|p| p.pd == pd)?.workers.loader.clone())
}

pub(super) struct Worker {
    pub tid: u32,
    status: AtomicU32,
    storage: Storage,
    stack_size: u64,
    guard: Arc<StackGuard>,
    late_tls: Spinlock<Vec<Storage>>,
    /// Libraries that still have to learn about the end of this thread.
    detach: Spinlock<Option<Vec<(u64, u64)>>>,
}

pub(super) fn current() -> Option<Arc<Worker>> {
    let pd = current_process_pd()?;
    let tid = scheduler::current_tid();
    let processes = WXE_PROCESSES.lock();
    let p = processes.iter().find(|p| p.pd == pd)?;
    p.workers.running.iter().find(|w| w.tid == tid).cloned()
}

// A single VMA holds a TEB, a vector of 512 TLS pointers, the original
// templates with zero fill, a callback list, a guard page and the user stack.
// Only release it on a normal worker exit or before the first instruction.
// Process teardown owns all VMAs still outstanding after forced termination.
struct Storage {
    start: u64,
    size: u64,
    compat: bool,
}

/// LoadLibrary already installed the main thread's template. Every other
/// live thread, including a worker calling LoadLibrary, needs an independent
/// copy before DLL_PROCESS_ATTACH. Threads that already run do not call it
/// with DLL_THREAD_ATTACH, but with DLL_THREAD_DETACH at their end.
pub(crate) fn register_plugin(pd: u64, module: ThreadModule) -> Result<(), &'static str> {
    publish_plugin(pd, module, None)
}

/// The PE32 primary thread uses a low, fixed vector in its process block.
pub(crate) fn register_plugin32(
    pd: u64,
    module: ThreadModule,
    vector: u64,
) -> Result<(), &'static str> {
    publish_plugin(pd, module, Some(vector))
}

fn publish_plugin(pd: u64, module: ThreadModule, main32: Option<u64>) -> Result<(), &'static str> {
    if module.size == 0 {
        register_module(pd, module);
        return Ok(());
    }
    let workers = {
        let processes = WXE_PROCESSES.lock();
        let process = processes.iter().find(|p| p.pd == pd).ok_or("wxe: no process")?;
        process.workers.running.clone()
    };
    let size = align_up(module.size, PAGE_SIZE);
    let compat = main32.is_some();
    let width = if compat { 4 } else { 8 };
    let read = |slot| {
        if compat { read_user_u32(slot).map(u64::from) } else { read_user_u64(slot) }
    };
    let write = |slot, value| {
        if compat {
            u32::try_from(value).is_ok_and(|v| write_user_u32(slot, v))
        } else {
            write_user_u64(slot, value)
        }
    };
    let mut pending = Vec::with_capacity(workers.len() + 1);
    let mut prepare = || -> Result<(), &'static str> {
        // Use the kernel-owned vector location, never a pointer read
        // back from the guest's TEB. The module slot is loader-checked.
        for vector in workers.iter().map(|worker| {
            worker.storage.start + if compat { PAGE_SIZE } else { 2 * PAGE_SIZE }
        }).chain(main32) {
            let slot = vector + width * module.slot as u64;
            if read(slot) != Some(0) {
                return Err("wxe: unavailable worker TLS slot");
            }
            let start = handlers::map_data(size, !compat);
            if start == 0 || start == u64::MAX {
                return Err("wxe: worker TLS allocation failed");
            }
            pending.push((slot, Storage { start, size, compat }));
            // Anonymous pages provide the zero-filled tail.
            if !module.initial.is_empty() &&
                !helpers::copy_to_user_bytes(start, &module.initial, module.initial.len())
            {
                return Err("wxe: worker TLS initialization failed");
            }
        }
        for (slot, storage) in &pending {
            if !write(*slot, storage.start) {
                return Err("wxe: worker TLS publication failed");
            }
        }
        Ok(())
    };
    if let Err(err) = prepare() {
        for (slot, storage) in pending {
            if read(slot) == Some(storage.start) {
                write(slot, 0);
            }
            storage.release();
        }
        return Err(err);
    }
    // The optional final mapping belongs to the primary thread and lives
    // until process teardown. Workers release theirs when they exit.
    for (worker, (_, storage)) in workers.iter().zip(pending) {
        worker.late_tls.lock().push(storage);
    }
    register_module(pd, module);
    Ok(())
}

/// Neither the page below a stack nor its guard page may be touched. An
/// unmapped page would not do: demand paging fills it again.
fn protect_stack(lower: u64, guard: u64) -> bool {
    [lower - PAGE_SIZE, guard].iter().all(|&page| faults::close_new_page(page))
}

impl Storage {
    fn release(&self) {
        if self.compat {
            handlers::sys_munmap(self.start as u32, self.size as u32);
        } else {
            handlers::sys_munmap_u64(self.start, self.size);
        }
    }

    // Only the TEB, TLS vector, template copies and stack are per-thread.
    // The PE32 runtime reads module callbacks and process arguments via
    // the original process block. It executes callbacks entirely in ring 3.
    fn initialize32(
        &self,
        modules: &[Arc<ThreadModule>],
        stack: u64,
        entry: u64,
        arg: u64,
    ) -> Option<u64> {
        let teb = self.start;
        let top = teb.checked_add(self.size)?;
        let lower = top - stack;
        let guard = faults::initial_guard(lower);
        let peb = current_process_peb_base();
        let pid = read_user_u32(current_process_teb_base() + 0x20)?;
        let vector = teb + PAGE_SIZE;
        let mut next = vector + PAGE_SIZE;
        for m in modules {
            if m.size == 0 {
                continue;
            }
            if m.slot >= 1024 || next.checked_add(m.size)? > lower - PAGE_SIZE
                || !write_user_u32(vector + 4 * m.slot as u64, u32::try_from(next).ok()?)
                || (!m.initial.is_empty()
                    && !helpers::copy_to_user_bytes(next, &m.initial, m.initial.len()))
            {
                return None;
            }
            next += align_up(m.size, 16);
        }
        let created = (crate::time::wall_clock_unix_ms() + 11_644_473_600_000) * 10_000;
        for (off, value) in [
            (0, u32::MAX as u64),
            (4, top),
            (8, guard + PAGE_SIZE),
            (0xe0c, lower), // DeallocationStack
            (0x18, teb),
            (0x20, pid as u64),
            (0x2c, vector),
            (0x30, peb),
            (0x800, entry),
            (0x804, arg),
            (crt::TEMP_SCOPE, if crt::machine_temp() { crt::MACHINE_TEMP as u64 } else { 0 }),
        ] {
            if !write_user_u32(teb + off, u32::try_from(value).ok()?) {
                return None;
            }
        }
        if !write_user_u64(teb + 0x808, created) {
            return None;
        }
        if !protect_stack(lower, guard) {
            return None;
        }
        Some(top - 4)
    }

    fn initialize(
        &self,
        modules: &[Arc<ThreadModule>],
        stack: u64,
        entry: u64,
        arg: u64,
    ) -> Option<u64> {
        let teb = self.start;
        let top = teb + self.size;
        let lower = top - stack;
        let guard = faults::initial_guard(lower);
        let pid = read_user_u64(WXE_TEB_BASE + 0x40)?;
        let vector = teb + 2 * PAGE_SIZE;
        let mut next = vector + PAGE_SIZE;
        let mut words = Vec::new();
        for m in modules {
            if m.size != 0 {
                if !write_user_u64(vector + 8 * m.slot as u64, next)
                    || (!m.initial.is_empty()
                        && !helpers::copy_to_user_bytes(next, &m.initial, m.initial.len()))
                {
                    return None;
                }
                next += align_up(m.size, 16);
            }
            if m.starting.load(Ordering::Acquire) {
                continue;
            }
            for &call in &m.calls {
                words.push(m.base);
                words.push(call);
            }
        }
        let count = words.len() as u64 / 2;
        let calls = next;
        for value in words {
            if !write_user_u64(next, value) {
                return None;
            }
            next += 8;
        }
        let rsp = top - 32;
        for (addr, value) in [
            (teb + 8, top),
            (teb + 16, guard + PAGE_SIZE),
            (teb + 0x1478, lower), // DeallocationStack
            (teb + 0x30, teb),
            (teb + 0x40, pid),
            (teb + 0x58, vector),
            (teb + 0x60, WXE_PEB_BASE),
            (teb + 0x1480, 0), // Materialize the dynamic TlsSlots page before publication.
            (rsp, entry),
            (rsp + 8, arg),
            (rsp + 16, calls),
            (rsp + 24, count),
        ] {
            if !write_user_u64(addr, value) {
                return None;
            }
        }
        if !protect_stack(lower, guard) {
            return None;
        }
        Some(rsp)
    }
}

pub(super) fn create(regs: &SyscallRegs) -> u64 {
    // All remaining failures after argument validation are allocation or
    // worker initialization failures. Write LastError after dropping locks.
    try_create(regs).unwrap_or_else(|| fail(8, 0))
}

fn try_create(regs: &SyscallRegs) -> Option<u64> {
    let pd = current_process_pd()?;
    let flags = stack_arg(regs, 5)? as u32;
    let id_out = stack_arg(regs, 6)?;
    if flags & !(CREATE_SUSPENDED | STACK_SIZE_PARAM_IS_A_RESERVATION) != 0
        || !helpers::is_user_range_accessible(regs.r10, 1)
        || !helpers::is_user_range_accessible(regs.r8, 1)
        || (id_out != 0 && !helpers::is_user_range_writable(id_out, 4))
    {
        return Some(fail(87, 0));
    }
    if regs.rdx > 32 * 1024 * 1024 {
        return None;
    }
    let loader = loader(pd)?;
    let _guard = loader.lock();
    let modules = {
        let processes = WXE_PROCESSES.lock();
        processes
            .iter()
            .find(|p| p.pd == pd)?
            .workers
            .modules
            .clone()
    };
    // A nonzero reservation replaces the default stack size and rounds
    // to the Windows allocation granularity. Pages appear on first use.
    let stack = if flags & STACK_SIZE_PARAM_IS_A_RESERVATION != 0 && regs.rdx != 0 {
        align_up(regs.rdx, 64 * 1024)
    } else {
        align_up(regs.rdx.max(1024 * 1024), PAGE_SIZE)
    };
    let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    // TEB (one page for PE32, two for Win64), TLS vector and stack guard.
    let mut data = if compat { 3 } else { 4 } * PAGE_SIZE;
    for m in &modules {
        data += align_up(m.size, 16) + m.calls.len() as u64 * 16;
    }
    let size = align_up(data, PAGE_SIZE) + stack;
    let start = handlers::map_thread_stack(size, !compat);
    if start == u64::MAX || start == 0 {
        return None;
    }
    let storage = Storage { start, size, compat };
    let rsp = if compat {
        storage.initialize32(&modules, stack, regs.r8, regs.r9)
    } else {
        storage.initialize(&modules, stack, regs.r8, regs.r9)
    };
    let Some(rsp) = rsp else {
        storage.release();
        return None;
    };
    let tid = scheduler::prepare_thread_in_current_process(
        regs.r10,
        rsp,
        0,
        "Win32 worker",
        NORMAL_PRIORITY.saturating_add_signed(super::priority_boost(Some(pd))),
        flags & CREATE_SUSPENDED != 0,
    );
    if tid == 0 {
        storage.release();
        return None;
    }
    // Windows threads belong to the process. A worker can start another
    // worker and exit immediately, leaving it running until process exit.
    // Establish ownership while the new thread is still blocked.
    scheduler::set_thread_parent_tid(tid, scheduler::process_leader_tid());
    let wrote_tid = if compat {
        scheduler::set_thread_linux_fs_base(tid, start);
        write_user_u32(start + 0x24, tid)
    } else {
        scheduler::set_thread_windows_gs_base(tid, start);
        write_user_u64(start + 0x48, tid as u64)
    };
    let worker = Arc::new(Worker {
        tid,
        status: AtomicU32::new(STILL_ACTIVE),
        storage,
        stack_size: stack,
        guard: StackGuard::new(start, (start + size - stack, start + size), compat),
        late_tls: Spinlock::new(Vec::new()),
        detach: Spinlock::new(None),
    });
    let handle = handles::open(handles::Object::Thread {
        tid,
        access: security::Kind::Thread.all(),
        worker: Some(worker.clone()),
    });
    if handle == 0
        || !wrote_tid
        || (id_out != 0 && !write_user_u32(id_out, tid))
    {
        handles::close(handle);
        scheduler::abort_worker(tid);
        worker.storage.release();
        return None;
    }
    {
        let mut processes = WXE_PROCESSES.lock();
        let Some(process) = processes.iter_mut().find(|p| p.pd == pd) else {
            drop(processes);
            handles::close(handle);
            scheduler::abort_worker(tid);
            worker.storage.release();
            return None;
        };
        process.workers.running.push(worker);
    }
    super::debugger::thread_started(tid, start, regs.r8);
    scheduler::publish_worker(tid);
    Some(handle)
}

fn fail(code: u32, result: u64) -> u64 {
    write_user_u32(last_error_address(), code);
    result
}

// Workers are pinned independently of the original CreateThread handle,
// including during normal termination. Threads of other processes follow the
// rules for opening their process.
pub(super) fn open(access: u32, inherit: bool, tid: u32) -> u64 {
    let native = scheduler::current_thread_abi() != crate::task::abi::AbiPersonality::WindowsI386;
    if inherit && !native {
        return fail(50, 0);
    }
    let Some(access) = security::Kind::Thread.access(access) else {
        return fail(87, 0);
    };
    // 32-bit programs cannot read the context of a thread. Do not grant the
    // right and then refuse the request. THREAD_SET_CONTEXT is what
    // QueueUserAPC asks for.
    if access & GET_CONTEXT != 0 && !native {
        return fail(50, 0);
    }
    let Some(pd) = current_process_pd() else { return fail(6, 0) };
    let worker = {
        let processes = WXE_PROCESSES.lock();
        processes.iter().find(|p| p.pd == pd).and_then(|p| {
            p.workers.running.iter().find(|worker| worker.tid == tid).cloned()
        })
    };
    if tid == 0 {
        return fail(87, 0);
    }
    let worker = if worker.is_some() || tid == scheduler::process_leader_tid() {
        worker
    } else {
        match foreign(tid, access) {
            Ok(worker) if native => worker,
            Ok(_) => return fail(87, 0),
            Err(code) => return fail(code, 0),
        }
    };
    let handle = handles::open_slot(handles::Object::Thread { tid, access, worker }, native.then_some(inherit));
    if handle == 0 { fail(8, 0) } else { handle }
}

/// The record of a thread of another process, None for its first thread.
fn foreign(tid: u32, access: u32) -> Result<Option<Arc<Worker>>, u32> {
    let (pid, worker) = {
        let processes = WXE_PROCESSES.lock();
        processes.iter().find_map(|p| {
            let (pid, _) = p.identity?;
            if pid == tid {
                return Some((pid, None));
            }
            let worker = p.workers.running.iter().find(|worker| worker.tid == tid)?;
            Some((pid, Some(worker.clone())))
        }).ok_or(87u32)?
    };
    if super::protection::forbids_thread(pid, access) {
        return Err(5);
    }
    handles::may_open(pid, false).map(|_| worker)
}

fn resolve(handle: u64, required: u32) -> Result<(u32, Option<Arc<Worker>>), u32> {
    if handle == NT_CURRENT_THREAD || (handle == 0xffff_fffe
        && scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386)
    {
        return Ok((scheduler::current_tid(), current()));
    }
    let Some(handles::Object::Thread { tid, access, worker }) = handles::lookup(handle) else {
        return Err(6);
    };
    if access & required == 0 {
        return Err(5);
    }
    Ok((tid, worker))
}

pub(super) fn set_affinity(handle: u64, mask: u64) -> u64 {
    use scheduler::affinity::{access, Error, Target};
    const SET_INFORMATION_RIGHT: u32 = 0x20;
    let tid = match resolve(handle, SET_LIMITED | SET_INFORMATION_RIGHT) {
        Ok((tid, _)) => tid,
        Err(code) => return fail(code, 0),
    };
    match access(Target::Windows(tid), Some(mask)) {
        Ok(previous) => previous,
        Err(Error::Missing) => fail(6, 0),
        Err(Error::Denied) => fail(5, 0),
        Err(Error::Invalid) => fail(87, 0),
    }
}

pub(super) fn resume(handle: u64) -> u64 {
    match resolve(handle, SUSPEND_RESUME) {
        Ok((tid, _)) => count(tid, false),
        Err(code) => fail(code, u32::MAX as u64),
    }
}

pub(super) const SUSPEND: u32 = 0x0318;

/// Previous suspend count, or -1 for a thread that has ended.
fn count(tid: u32, on: bool) -> u64 {
    match scheduler::frost::suspend(scheduler::frost::Scope::Thread(tid), on) {
        // What a debugger's stop adds is not part of the count.
        Some(previous) => {
            let held = scheduler::thread_page_directory(tid).map_or(0, |pd| super::debugger::holds(pd.as_u64()));
            u64::from(previous.saturating_sub(held))
        }
        None if on => fail(156, u32::MAX as u64), // ERROR_SIGNAL_REFUSED
        None => 0,
    }
}

const GET_CONTEXT: u32 = 0x0008;
const SET_CONTEXT: u32 = 0x0010;
const USER_CODE_32: u64 = 0x1b;
/// The registers, a word that tells whether the thread is inside a system call
/// or which registers to replace (1 control, 2 general), and optionally the
/// x87 and SSE state in FXSAVE layout.
const CONTEXT_REGS: usize = core::mem::size_of::<crate::task::debug::Regs>();
const CONTEXT_BYTES: usize = CONTEXT_REGS + 8 + 512;

fn context(handle: u64, set: bool, buffer: u64) -> u64 {
    use crate::task::{debug::Regs, scheduler::Halt};
    let compat = scheduler::current_thread_abi() == crate::task::abi::AbiPersonality::WindowsI386;
    let tid = match resolve(handle, if set { SET_CONTEXT } else { GET_CONTEXT }) {
        Ok((tid, _)) => tid,
        Err(code) => return fail(code, 0),
    };
    let Some(mut bytes) = helpers::copy_user_bytes(buffer, CONTEXT_BYTES, CONTEXT_BYTES) else { return fail(998, 0) };
    // SAFETY: Regs consists of integers only.
    let new = set.then(|| unsafe { (bytes.as_ptr() as *const Regs).read_unaligned() });
    let parts = bytes[CONTEXT_REGS];
    let with_fpu = bytes[CONTEXT_REGS + 4] != 0;
    // A thread that reports an exception stands at the exception. Its record
    // has no 32-bit form.
    if compat && super::debugger::reports(tid) {
        return fail(50, 0);
    }
    if let Some(new) = &new {
        let state: &[u8; 512] = bytes[CONTEXT_REGS + 8..].try_into().unwrap();
        let state = with_fpu.then_some(state);
        if let Some(done) = super::debugger::set_registers(tid, new, parts & 1 != 0, parts & 2 != 0, state) {
            return if done { 1 } else { fail(998, 0) };
        }
    } else {
        let state: &mut [u8; 512] = (&mut bytes[CONTEXT_REGS + 8..]).try_into().unwrap();
        if let Some(regs) = super::debugger::registers(tid, state) {
            let Some(regs) = regs else { return fail(998, 0) };
            // SAFETY: Regs consists of integers only and the buffer has room for it.
            unsafe { (bytes.as_mut_ptr() as *mut Regs).write_unaligned(regs) };
            bytes[CONTEXT_REGS] = 0;
            return if helpers::copy_to_user_bytes(buffer, &bytes, CONTEXT_BYTES) { 1 } else { fail(998, 0) };
        }
    }
    // SuspendThread does not wait. A thread inside a call that does not
    // block may need a moment until it stands still.
    let start = crate::arch::hal::timer_current_ticks();
    // 32-bit programs enter the system through a short piece of 64-bit code.
    // There the thread could not go on at another place.
    if compat && set {
        match scheduler::halted_registers(tid, None) {
            Halt::At(regs, false) if regs.cs & 0xffff == USER_CODE_32 => {}
            Halt::Moving => return fail(31, 0), // read them first, that waits
            _ => return fail(50, 0),
        }
    }
    let (regs, call) = loop {
        let change = new.as_ref().map(|new| (new, parts & 1 != 0, parts & 2 != 0));
        if let Some(regs) = crate::task::debug::unstarted(tid, change) {
            break (regs, false);
        }
        match scheduler::halted_registers(tid, change) {
            Halt::At(regs, call) => break (regs, call),
            Halt::Moving if crate::arch::hal::timer_current_ticks().wrapping_sub(start) < 2000 => {
                scheduler::sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
                scheduler::stop_retired_user_thread();
            }
            _ => return fail(31, 0), // ERROR_GEN_FAILURE
        }
    };
    let own = tid == scheduler::current_tid();
    let state: &mut [u8; 512] = (&mut bytes[CONTEXT_REGS + 8..]).try_into().unwrap();
    if set {
        return if !with_fpu || !own && scheduler::set_saved_fpu(tid, state) { 1 } else { fail(50, 0) };
    }
    if with_fpu && (own || !scheduler::saved_fpu(tid, state)) {
        return fail(50, 0);
    }
    if compat && (regs.rip | regs.rsp) >> 32 != 0 {
        return fail(50, 0); // a 64-bit thread
    }
    // SAFETY: as above, and the buffer has room for it.
    unsafe { (bytes.as_mut_ptr() as *mut Regs).write_unaligned(regs) };
    bytes[CONTEXT_REGS] = u8::from(call);
    if helpers::copy_to_user_bytes(buffer, &bytes, CONTEXT_BYTES) { 1 } else { fail(998, 0) }
}

/// Mode 0 suspends a thread, 1 a process and 2 resumes a process. 3 and 4
/// suspend and resume the first thread of a process. 5 and 6 read and
/// replace the registers of a thread.
pub(super) fn suspend(handle: u64, mode: u64, buffer: u64) -> u64 {
    if matches!(mode, 5 | 6) {
        return context(handle, mode == 6, buffer);
    }
    if mode == 0 {
        return match resolve(handle, SUSPEND_RESUME) {
            Ok((tid, _)) => count(tid, true),
            Err(code) => fail(code, u32::MAX as u64),
        };
    }
    if mode > 2 {
        return match handles::first_thread(handle, 0x0800) {
            Ok(tid) => count(tid, mode == 3),
            Err(code) => fail(code, u32::MAX as u64),
        };
    }
    match handles::process_space(handle, 0x0800) {
        Ok(pd) => {
            let scope = scheduler::frost::Scope::Process(crate::memory::address::PhysAddr::new(pd));
            scheduler::frost::suspend(scope, mode == 1).is_some() as u64
        }
        Err(code) => fail(code, 0),
    }
}

pub(super) fn exit_code(handle: u64, out: u64) -> u64 {
    let code = match resolve(handle, QUERY_LIMITED) {
        Ok((_, Some(worker))) => worker.status.load(Ordering::Acquire),
        Ok((_, None)) => STILL_ACTIVE,
        Err(error) => return fail(error, 0),
    };
    if write_user_u32(out, code) { 1 } else { fail(87, 0) }
}

pub(super) const GET_INFORMATION: u32 = 0x0307;
pub(super) const SET_INFORMATION: u32 = 0x0308;

pub(super) fn power_information(op: u32, handle: u64, class: u32, data: u64, len: u32) -> u64 {
    const THREAD_POWER_THROTTLING: u32 = 3;
    const SET_INFORMATION_RIGHT: u32 = 0x20;
    const QUERY_INFORMATION_RIGHT: u32 = 0x40;
    if class != THREAD_POWER_THROTTLING {
        return fail(50, 0);
    }
    if len != 12 || data == 0 {
        return fail(87, 0);
    }
    let set = op == SET_INFORMATION;
    let right = if set { SET_INFORMATION_RIGHT } else { QUERY_INFORMATION_RIGHT };
    let (tid, worker) = match resolve(handle, right) {
        Ok(target) => target,
        Err(code) => return fail(code, 0),
    };
    if worker.is_some_and(|w| w.status.load(Ordering::Acquire) != STILL_ACTIVE) {
        return fail(6, 0);
    }
    let update = if set {
        // Version 1 supports only EXECUTION_SPEED. State must be a subset of ControlMask.
        let Some(bytes) = helpers::copy_user_bytes(data, 12, 12) else { return fail(87, 0) };
        let word = |at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        match (word(0), word(4), word(8)) {
            (1, 0, 0) => Some(None),
            (1, 1, bit @ 0..=1) => Some(Some(bit != 0)),
            _ => return fail(87, 0),
        }
    } else {
        None
    };
    let Some(policy) = scheduler::windows_power_policy(tid, update) else {
        return fail(6, 0);
    };
    if !set {
        let mut bytes = [0u8; 12];
        bytes[0] = 1;
        bytes[4] = policy.is_some() as u8;
        bytes[8] = policy.unwrap_or(false) as u8;
        if !helpers::copy_to_user_bytes(data, &bytes, 12) {
            return fail(87, 0);
        }
    }
    1
}

pub(super) fn priority(op: u32, handle: u64, value: i32) -> u64 {
    let (right, error) = if op == GET_PRIORITY {
        (QUERY_LIMITED, i32::MAX as u64)
    } else {
        (SET_LIMITED, 0)
    };
    let tid = match resolve(handle, right) {
        Ok((tid, _)) => tid,
        Err(code) => return fail(code, error),
    };
    let Some(priority) = scheduler::thread_priority(tid) else {
        return error;
    };
    // Win32 reports the priority relative to the process priority class.
    let pd = scheduler::thread_page_directory(tid).map(|p| p.as_u64());
    let base = NORMAL_PRIORITY.saturating_add_signed(super::priority_boost(pd));
    // TIME_CRITICAL and IDLE select the same endpoints for both classes.
    if op == GET_PRIORITY {
        return match priority as i32 - NORMAL_PRIORITY as i32 {
            -15 | 15 => (priority as i32 - NORMAL_PRIORITY as i32) as u32 as u64,
            _ => (priority as i32 - base as i32) as u32 as u64,
        };
    }
    if !matches!(value, -15 | -2..=2 | 15) {
        return error;
    }
    let base = if matches!(value, -15 | 15) { NORMAL_PRIORITY } else { base };
    scheduler::set_thread_priority(tid, (base as i32 + value) as u8);
    1
}

pub(super) fn finish(status: u32) {
    let Some(pd) = current_process_pd() else {
        return;
    };
    let tid = scheduler::current_tid();
    super::debugger::thread_ends(status);
    let Some(loader) = loader(pd) else { return };
    let _guard = loader.lock();
    let worker = {
        let mut processes = WXE_PROCESSES.lock();
        let Some(p) = processes.iter_mut().find(|p| p.pd == pd) else {
            return;
        };
        let running = &mut p.workers.running;
        let Some(index) = running.iter().position(|w| w.tid == tid) else {
            return;
        };
        running.swap_remove(index)
    };
    worker.status.store(status, Ordering::Release);
    handles::remove_tls(tid);
    let late = core::mem::take(&mut *worker.late_tls.lock());
    for storage in late {
        storage.release();
    }
    worker.storage.release();
}
