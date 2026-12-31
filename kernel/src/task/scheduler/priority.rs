//! Priority, wake, critical-thread, capability, and identity management.

use crate::task::{jobs, restriction::{Limits, Restriction}, thread::ThreadState};
use super::{clamp_priority, get_cpu_id, Scheduler, SCHEDULER};

pub(crate) enum LinuxSchedule {
    Query,
    SetParameters,
    SetBatch(bool),
}

pub(crate) enum LinuxScheduleError {
    Missing,
    Denied,
}

/// Check the owner and change the wake policy under the same scheduler
/// lock. Policy changes never alter a thread's native priority.
pub(crate) fn linux_schedule(tid: u32, op: LinuxSchedule) -> Result<(bool, u8), LinuxScheduleError> {
    use LinuxScheduleError::{Denied, Missing};
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut().ok_or(Missing)?;
    let me = sched.current_idx(get_cpu_id()).ok_or(Missing)?;
    let uid = sched.threads[me].uid;
    let idx = sched.find_idx(tid).ok_or(Missing)?;
    let target = &mut sched.threads[idx];
    if !target.abi.is_linux() || target.state == crate::task::thread::ThreadState::Terminated {
        return Err(Missing);
    }
    if !matches!(op, LinuxSchedule::Query)
        && uid != 0 && uid != target.uid && uid != target.linux_real_uid
    {
        return Err(Denied);
    }
    if let LinuxSchedule::SetBatch(value) = op {
        target.batch = value;
    }
    Ok((target.batch, target.priority))
}

/// Apply EcoQoS through the same low-preemption and efficient-core selection
/// used for batch work. Leave the thread's numeric priority and affinity intact.
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_power_policy(tid: u32, update: Option<Option<bool>>) -> Option<Option<bool>> {
    use crate::task::{abi::AbiPersonality, thread::ThreadState};
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let me = sched.current_idx(get_cpu_id())?;
    let pd = sched.threads[me].page_directory?;
    let idx = sched.find_idx(tid)?;
    let target = &mut sched.threads[idx];
    if target.page_directory != Some(pd) || target.state == ThreadState::Terminated
        || !matches!(target.abi, AbiPersonality::WindowsI386 | AbiPersonality::WindowsX86_64)
    {
        return None;
    }
    if let Some(policy) = update {
        target.windows_eco = policy;
        target.batch = policy.or(target.windows_process_eco) == Some(true);
    }
    Some(target.windows_eco)
}

/// The execution speed preference of a whole process
#[cfg(target_arch = "x86_64")]
pub(crate) fn windows_process_power(space: u64, policy: Option<bool>) {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    for thread in sched.threads.iter_mut().filter(|t| t.page_directory.is_some_and(|p| p.as_u64() == space)) {
        thread.windows_process_eco = policy;
        thread.batch = thread.windows_eco.or(policy) == Some(true);
    }
}

pub(crate) fn thread_priority(tid: u32) -> Option<u8> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.find_idx(tid)?];
    (thread.state != crate::task::thread::ThreadState::Terminated).then_some(thread.priority)
}

/// Set the priority of a thread by TID (clamped to 0–127).
pub fn set_thread_priority(tid: u32, priority: u8) {
    let mut priority = clamp_priority(priority, "set_thread_priority");
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_SET_THREAD_PRIORITY);
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.find_idx(tid) {
            if sched.threads[idx].abi.is_linux()
                && priority > crate::task::abi::LINUX_MAX_USER_PRIORITY
            {
                priority = crate::task::abi::LINUX_MAX_USER_PRIORITY;
            }
            sched.threads[idx].priority = priority;
            if sched.threads[idx].state == crate::task::thread::ThreadState::Ready {
                sched.remove_from_all_queues(tid);
                let cpu = sched.ready_cpu_for_thread(idx);
                sched.adopt_affinity_if_movable(idx, cpu);
                sched.per_cpu[cpu].run_queue.enqueue(tid, priority);
            }
        }
    }
}

/// Wake a blocked thread by TID.
pub fn wake_thread(tid: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_WAKE_THREAD);
    let kick_cpu = {
        let mut guard = SCHEDULER.lock();
        if let Some(sched) = guard.as_mut() {
            let kick = sched.wake_thread_inner(tid);
            kick
        } else {
            None
        }
    };
    if let Some(cpu) = kick_cpu {
        #[cfg(target_arch = "x86_64")]
        crate::arch::x86::smp::resched_cpu(cpu);
        #[cfg(target_arch = "aarch64")]
        crate::arch::hal::send_ipi(cpu, 1);
    }
}

/// Try to wake a blocked thread by TID (non-blocking).
///
/// Uses `try_lock()` to avoid spinning on the SCHEDULER lock. Returns `true`
/// if the thread was woken, `false` if the lock was contended (caller should
/// retry later or use the deferred-wake mechanism).
///
/// Safe to call from IRQ context — never blocks.
pub fn try_wake_thread(tid: u32) -> bool {
    if let Some(mut guard) = SCHEDULER.try_lock() {
        let kick_cpu = if let Some(sched) = guard.as_mut() {
            sched.wake_thread_inner(tid)
        } else {
            None
        };
        drop(guard);
        if let Some(cpu) = kick_cpu {
            #[cfg(target_arch = "x86_64")]
            crate::arch::x86::smp::resched_cpu(cpu);
            #[cfg(target_arch = "aarch64")]
            crate::arch::hal::send_ipi(cpu, 1);
        }
        true
    } else {
        false
    }
}

/// Mark a thread as critical (will not be killed by RSP recovery).
pub fn set_thread_critical(tid: u32) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.critical = true;
        crate::serial_verbose_println!(
            "  Thread '{}' (TID={}) marked as critical",
            thread.name_str(),
            tid
        );
    }
}

/// Get the capability bitmask for the currently running thread.
pub fn current_thread_capabilities() -> crate::task::capabilities::CapSet {
    current_thread_rights().0
}

/// The capabilities, and whether the thread only draws, with one lock.
pub fn current_thread_rights() -> (crate::task::capabilities::CapSet, bool) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return (0, false) };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return (0, false) };
    let thread = &sched.threads[idx];
    (crate::task::capabilities::within(thread.capabilities, thread.limits.current), thread.limits.draw_only)
}

/// Set the capability bitmask for a thread (called by loader after spawn).
pub fn set_thread_capabilities(tid: u32, caps: crate::task::capabilities::CapSet) {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.capabilities = caps;
    }
}

/// Set immutable executable identity immediately after the loader creates a process.
pub fn set_thread_app_id(tid: u32, app_id: &str) {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.app_id = [0; 64];
        let bytes = app_id.as_bytes();
        let len = bytes.len().min(63);
        thread.app_id[..len].copy_from_slice(&bytes[..len]);
    }
}

/// The file that a process runs, noted by its loader.
pub fn set_thread_origin(tid: u32, origin: alloc::sync::Arc<str>) {
    let old = {
        let mut guard = SCHEDULER.lock();
        let Some(thread) = guard.as_mut().and_then(|s| s.thread_by_tid_mut(tid)) else { return };
        thread.origin.replace(origin)
    };
    drop(old);
}

/// The file that this thread runs, and for which system it was made.
pub(crate) fn thread_origin(tid: u32) -> Option<(alloc::sync::Arc<str>, crate::task::abi::AbiPersonality)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = &sched.threads[sched.find_idx(tid)?];
    Some((thread.origin.clone()?, thread.abi))
}

/// System identity comes only from the native loader. Worker threads copy it.
pub fn set_system_image(tid: u32, image: u32) {
    let mut guard = SCHEDULER.lock();
    if let Some(thread) = guard.as_mut().and_then(|s| s.thread_by_tid_mut(tid)) {
        thread.system_image = image;
    }
}

/// Only a same-UID direct child of the system MCP binary may serve its private pipes.
pub fn has_system_mcp_parent() -> bool {
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else { return false; };
    let Some(i) = s.current_idx(get_cpu_id()) else { return false; };
    let child = &s.threads[i];
    s.threads.iter().any(|t| t.tid == child.parent_tid && t.uid == child.uid && t.system_image == 6
        && t.state != crate::task::thread::ThreadState::Terminated)
}

pub fn current_system_image() -> u32 {
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else { return 0; };
    s.current_idx(get_cpu_id()).map(|i| s.threads[i].system_image).unwrap_or(0)
}

/// The sign-in at this computer that the running program comes from, or 0
pub(crate) fn current_sign_in() -> u32 {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| s.threads[i].sign_in)).unwrap_or(0)
}

/// Return kernel-owned application identity and UID for a live thread.
pub fn thread_app_identity(tid: u32) -> Option<([u8; 64], u16, crate::task::capabilities::CapSet, u32)> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let thread = sched.thread_by_tid(tid)?;
    Some((thread.app_id, thread.uid, thread.capabilities, thread.system_image))
}

/// Get the user ID of the currently running thread.
pub fn current_thread_uid() -> u16 {
    crate::sched_diag::set(get_cpu_id(), crate::sched_diag::PHASE_GET_THREAD_INFO);
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = match guard.as_ref() {
        Some(s) => s,
        None => return 0,
    };
    if let Some(idx) = sched.current_idx(cpu_id) {
        return sched.threads[idx].acts().0;
    }
    0
}

/// User, group and limits in force of the running thread, read at one moment.
pub(crate) fn current_thread_credentials() -> (u16, u16, Restriction) {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| &s.threads[i]))
        .map_or((0, 0, Restriction::NONE), |t| (t.acts().0, t.acts().1, t.limits.current))
}

/// Is the running thread uid 0 with all its rights?
pub fn current_thread_is_root() -> bool {
    let (uid, _, limits) = current_thread_credentials();
    uid == 0 && limits.is_none()
}

/// Who asked for the approved installation that is running, or 0. A sandbox
/// of it and a thread that acts for somebody have nobody.
pub(crate) fn current_asker() -> u16 {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| &s.threads[i])).map_or(0, |t| {
        let whole = t.limits.process.is_none() && t.limits.current.is_none() && t.limits.home.is_none();
        if whole && t.uid == crate::task::users::windows_setup::UID { t.limits.asker as u16 } else { 0 }
    })
}

pub(crate) fn thread_limits(tid: u32) -> Option<Limits> {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.find_idx(tid).map(|i| s.threads[i].limits))
}

/// Limits in force for a thread. They start at those of the process of the
/// caller, so nobody can give away more than they have. `None` returns the
/// thread to its own process.
pub(crate) fn set_thread_limits(tid: u32, more: Option<Restriction>, acting: u8) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(caller) = sched.current_idx(get_cpu_id()).map(|i| sched.threads[i].limits.process) else { return false };
    let Some(i) = sched.find_idx(tid) else { return false };
    if more.is_none() {
        sched.threads[i].go_home();
    }
    let limits = &mut sched.threads[i].limits;
    // While it runs as another user, the rights of that user are the most.
    let most = if limits.home.is_some() { limits.current } else { caller };
    limits.current = more.map_or(limits.process, |more| most.with(more));
    limits.lent &= !more.is_some_and(|more| more.denies(crate::task::restriction::ADMINISTRATORS));
    let acting = if limits.home.is_some() { acting.min(limits.acting) } else { acting };
    limits.acting = if more.is_some() { acting } else { 0 };
    true
}

/// Run the current thread as another user, with the limits of that user's
/// program. This is for services of the system account that act for a caller.
/// `set_thread_limits` with `None` ends it.
///
/// The caller vouches for `loan`: the user made this call. The
/// account of approved installations gets nothing without one, and no
/// administrator by number. Every installation can bring a service, so it must
/// not choose whom it acts for. For a call of root its thread keeps its number
/// and gets no right. Windows code then knows the caller, but cannot act as it.
pub(crate) fn run_thread_as(uid: u16, gid: u16, limits: Restriction, acting: u8, loan: u64) -> bool {
    use crate::task::users::windows_setup;
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(i) = sched.current_idx(get_cpu_id()) else { return false };
    let thread = &mut sched.threads[i];
    let home = thread.home_identity();
    let system = home.0 == 0 && thread.limits.process.is_none();
    let service = windows_setup::unlimited(home.0, thread.limits.process);
    let named = !system && service && windows_setup::may_name(uid, gid, loan);
    if !system && !named && !(service && windows_setup::may_act_for(uid, gid, loan)) {
        return false;
    }
    thread.limits.home = Some(home);
    thread.limits.loan = loan;
    thread.limits.lent = !system && !named && !limits.denies(crate::task::restriction::ADMINISTRATORS);
    // A service of an installation never gets the rights of an administrator.
    thread.limits.current = if system {
        limits
    } else if named {
        windows_setup::beside_administrator(uid, limits)
    } else {
        windows_setup::lent(limits)
    };
    thread.limits.acting = acting;
    let (uid, gid) = if named { home } else { (uid, gid) };
    thread.set_identity(uid, gid);
    true
}

/// The call `loan` is over. The thread that answered it returns to
/// its process. Another one that still runs as the user keeps no right at all
/// until it returns itself: with the rights of the service it would finish what it
/// began for the user, and the user could choose the moment.
/// Services of the system account end this themselves.
pub(crate) fn end_loan(loan: u64, answered: bool) {
    use crate::task::users::windows_setup;
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    let current = sched.current_idx(get_cpu_id());
    for (i, thread) in sched.threads.iter_mut().enumerate() {
        if thread.limits.loan != loan || loan == 0 || thread.home_identity().0 != windows_setup::UID {
            continue;
        }
        if answered && current == Some(i) {
            thread.go_home();
            thread.limits.current = thread.limits.process;
            thread.limits.acting = 0;
        } else {
            thread.lose_rights();
        }
    }
}

/// User and group of the current process, whoever this thread runs as
pub(crate) fn current_process_identity() -> (u16, u16) {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| s.threads[i].home_identity())).unwrap_or((0, 0))
}

/// For a new process that has not started yet
pub(crate) fn install_limits(tid: u32, limits: Limits) {
    if let Some(thread) = SCHEDULER.lock().as_mut().and_then(|s| s.thread_by_tid_mut(tid)) {
        thread.limits.replace(limits);
    }
}

/// From now on this process and what it starts listen only for connections
/// of the same user on this computer. There is no way back.
pub(crate) fn listen_only_locally() {
    give_up(|limits| limits.local_only = true);
}

/// From now on this process and what it starts make only the calls in
/// `task::draw_only`. There is no way back.
pub(crate) fn draw_only() {
    give_up(|limits| limits.draw_only = true);
}

/// Change the limits of all threads of the current process.
fn give_up(change: impl Fn(&mut Limits)) {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    let Some(current) = sched.current_idx(get_cpu_id()) else { return };
    let space = sched.threads[current].page_directory;
    change(&mut sched.threads[current].limits);
    if space.is_some() {
        for thread in sched.threads.iter_mut().filter(|t| t.page_directory == space) {
            change(&mut thread.limits);
        }
    }
}

pub(crate) fn listens_only_locally() -> bool {
    current_limits().is_some_and(|limits| limits.local_only)
}

pub(crate) fn draws_only() -> bool {
    current_limits().is_some_and(|limits| limits.draw_only)
}

fn current_limits() -> Option<Limits> {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| s.threads[i].limits))
}

/// Tighten the limits of all threads in an address space.
pub(crate) fn restrict_process(space: u64, more: Restriction) {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return };
    for thread in sched.threads.iter_mut().filter(|t| t.page_directory.is_some_and(|p| p.as_u64() == space)) {
        thread.limits.process = thread.limits.process.with(more);
        thread.limits.current = thread.limits.current.with(more);
    }
}

/// Run `act` under the scheduler lock with the innermost job of each live
/// Windows process that has one. `except` names a process to leave out.
fn with_job_members<T>(except: u32, act: impl FnOnce(&mut Scheduler, &[u32]) -> T) -> Option<T> {
    let mut members = alloc::vec::Vec::new();
    loop {
        let mut guard = SCHEDULER.lock();
        let sched = guard.as_mut()?;
        let found = || sched.threads.iter().filter(|t| t.limits.member != 0 && t.tid != except
            && t.windows_generation != 0 && !t.pd_shared && t.page_directory.is_some()
            && t.state != ThreadState::Terminated && !t.retirement_requested()).map(|t| t.limits.member);
        let count = found().count();
        // No allocation under this lock
        if count <= members.capacity() {
            members.extend(found());
            return Some(act(sched, &members));
        }
        drop(guard);
        members.try_reserve(count + 16).ok()?;
    }
}

pub(crate) fn create_job(owner: u64) -> Option<u32> {
    with_job_members(0, |_, members| jobs::create(owner, members))?
}

pub(crate) fn active_in_job(owner: u64, id: u32) -> Option<u32> {
    with_job_members(0, |_, members| jobs::active(owner, id, members))?
}

/// Put the process of its first thread `tid` into a job.
pub(crate) fn join_job(owner: u64, id: u32, tid: u32) -> Result<(), u32> {
    with_job_members(tid, |sched, members| {
        let first = sched.find_idx(tid).ok_or(6u32)?;
        let space = sched.threads[first].page_directory.ok_or(6u32)?;
        jobs::join(owner, id, sched.threads[first].limits.member, members)?;
        for thread in sched.threads.iter_mut().filter(|t| t.page_directory == Some(space)) {
            thread.limits.member = id;
        }
        Ok(())
    }).unwrap_or(Err(8))
}

/// Take a new process out of jobs that let it go. Do the others have room for it?
pub(crate) fn job_admits(tid: u32) -> bool {
    if let Some(sched) = SCHEDULER.lock().as_mut() {
        if let Some(i) = sched.find_idx(tid) {
            let limits = &mut sched.threads[i].limits;
            limits.member = jobs::for_child(limits.member);
        }
    }
    with_job_members(0, |sched, members| {
        sched.find_idx(tid).is_some_and(|i| match sched.threads[i].limits.member {
            0 => true,
            member => jobs::admits(member, members),
        })
    }).unwrap_or(false)
}

/// Add limits of a job to the process of a thread. Returns its address space.
pub(crate) fn restrict_job(tid: u32, more: u32) -> Option<crate::memory::address::PhysAddr> {
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let space = sched.threads[sched.find_idx(tid)?].page_directory?;
    for thread in sched.threads.iter_mut().filter(|t| t.page_directory == Some(space)) {
        thread.limits.job |= more;
    }
    Some(space)
}

/// Get the group ID of the currently running thread.
pub fn current_thread_gid() -> u16 {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = match guard.as_ref() {
        Some(s) => s,
        None => return 0,
    };
    if let Some(idx) = sched.current_idx(cpu_id) {
        return sched.threads[idx].acts().1;
    }
    0
}

/// Get the Linux real/effective/saved/fs UID or GID of the current thread.
pub fn current_thread_linux_ids(uid: bool) -> (u16, u16, u16, u16) {
    let guard = SCHEDULER.lock();
    let cpu_id = get_cpu_id();
    let sched = match guard.as_ref() {
        Some(s) => s,
        None => return (0, 0, 0, 0),
    };
    let Some(idx) = sched.current_idx(cpu_id) else {
        return (0, 0, 0, 0);
    };
    let thread = &sched.threads[idx];
    let (r, e, s, f) = if uid {
        (
            thread.linux_real_uid,
            thread.uid,
            thread.linux_saved_uid,
            thread.linux_fs_uid,
        )
    } else {
        (
            thread.linux_real_gid,
            thread.gid,
            thread.linux_saved_gid,
            thread.linux_fs_gid,
        )
    };
    let translate = |v| thread.linux_identity.display(uid, v);
    (translate(r), translate(e), translate(s), translate(f))
}

/// Set the user and group IDs for a specific thread.
pub fn set_thread_identity(tid: u32, uid: u16, gid: u16) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    if let Some(thread) = sched.thread_by_tid_mut(tid) {
        thread.set_identity(uid, gid);
    }
}

/// The running thread of a user writes a file of the system, after the kernel
/// has checked what the user wants. Only for paths and data of the kernel. The
/// thread does not get back to its program before this ends, and all others
/// still see its user. `None` for a thread with limits or one that acts for
/// somebody else.
pub(crate) struct AsSystem(u32);

impl AsSystem {
    pub(crate) fn begin() -> Option<Self> {
        let mut guard = SCHEDULER.lock();
        let sched = guard.as_mut()?;
        let index = sched.current_idx(get_cpu_id())?;
        let thread = &mut sched.threads[index];
        let limits = &thread.limits;
        if !limits.process.is_none() || !limits.current.is_none() || limits.home.is_some() || limits.acting != 0 {
            return None;
        }
        thread.as_system = true;
        Some(Self(thread.tid))
    }
}

impl Drop for AsSystem {
    fn drop(&mut self) {
        if let Some(thread) = SCHEDULER.lock().as_mut().and_then(|s| s.thread_by_tid_mut(self.0)) {
            thread.as_system = false;
        }
    }
}

/// Set the Linux real/effective/saved/fs UID or GID for all threads sharing
/// the target process page directory.
pub fn set_process_linux_ids(
    tid: u32,
    uid: bool,
    real: Option<u16>,
    effective: Option<u16>,
    saved: Option<u16>,
    fs: Option<u16>,
) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    let pd = {
        let thread = match sched.thread_by_tid(tid) {
            Some(t) => t,
            None => return,
        };
        thread.page_directory
    };
    for thread in sched.threads.iter_mut() {
        if thread.page_directory != pd {
            continue;
        }
        // Linux clears PR_SET_PDEATHSIG on a change of effective or fs
        // credentials. A no-op setresuid/setresgid must leave it armed.
        let (old_effective, old_fs) = if uid {
            (thread.uid, thread.linux_fs_uid)
        } else {
            (thread.gid, thread.linux_fs_gid)
        };
        if effective.is_some_and(|id| id != old_effective) || fs.is_some_and(|id| id != old_fs) {
            thread.linux_pdeathsig = 0;
        }
        if uid {
            let old = [thread.linux_real_uid, thread.uid, thread.linux_saved_uid];
            thread.linux_identity.uid_transition(old, [
                real.unwrap_or(old[0]), effective.unwrap_or(old[1]), saved.unwrap_or(old[2])
            ]);
            if let Some(value) = real {
                thread.linux_real_uid = value;
            }
            if let Some(value) = effective {
                thread.uid = value;
            }
            if let Some(value) = saved {
                thread.linux_saved_uid = value;
            }
            if let Some(value) = fs {
                thread.linux_fs_uid = value;
            }
        } else {
            if let Some(value) = real {
                thread.linux_real_gid = value;
            }
            if let Some(value) = effective {
                thread.gid = value;
            }
            if let Some(value) = saved {
                thread.linux_saved_gid = value;
            }
            if let Some(value) = fs {
                thread.linux_fs_gid = value;
            }
        }
    }
}

/// Set uid/gid on ALL threads that share the same page_directory as the given thread.
/// Used by SYS_AUTHENTICATE to propagate identity to all threads in a process.
pub fn set_process_identity(tid: u32, uid: u16, gid: u16) {
    let mut guard = SCHEDULER.lock();
    let sched = match guard.as_mut() {
        Some(s) => s,
        None => return,
    };
    // Find the page directory of the target thread
    let pd = {
        let thread = match sched.thread_by_tid(tid) {
            Some(t) => t,
            None => return,
        };
        thread.page_directory
    };
    // Update all threads sharing the same PD (same process)
    for thread in sched.threads.iter_mut() {
        if thread.page_directory == pd {
            thread.set_identity(uid, gid);
        }
    }
}

/// Effective LXE credentials only. A capability in a nested user
/// namespace cannot authorize a native operation in the initial scope.
pub(crate) fn linux_capable(bit: u64) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false; };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return false; };
    let t = &sched.threads[idx];
    let id = &t.linux_identity;
    if !t.abi.is_linux() || id.scope.is_some() {
        return false;
    }
    let mask = if t.uid == 0 { id.root_effective } else { id.effective };
    mask & bit != 0
}

/// A Linux signal must match real/effective sender against real/saved
/// target UID or carry CAP_KILL. Signal zero uses the same permission gate.
pub(crate) fn linux_signal_allowed(tid: u32) -> Option<bool> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let task = &sched.threads[sched.current_idx(get_cpu_id())?];
    let peer = &sched.threads[sched.find_idx(tid)?];
    if !peer.abi.is_linux() { return Some(false); }
    // Its parent has collected it. Only the memory goes a little later.
    if peer.state == ThreadState::Terminated && peer.exit_code.is_none() { return None; }
    let uid_match = [peer.linux_real_uid, peer.linux_saved_uid]
        .iter().any(|uid| *uid == task.uid || *uid == task.linux_real_uid);
    let id = &task.linux_identity;
    let mask = if task.uid == 0 { id.root_effective } else { id.effective };
    Some(uid_match || (id.scope.is_none() && mask & crate::task::linux_identity::CAP_KILL != 0))
}

impl Scheduler {
    /// May this thread end another one, send it signals or change its priority?
    pub(super) fn may_control(&self, caller: usize, target: usize) -> bool {
        let (task, peer) = (&self.threads[caller], &self.threads[target]);
        if task.page_directory.is_some() && task.page_directory == peer.page_directory {
            return true;
        }
        // A user controls no service that acts for it at the moment, so what
        // counts for the other side is always its process.
        let uid = task.controlling_uid();
        let limits = task.limits.current;
        if task.uid == 0 && limits.is_none() {
            return true;
        }
        if !peer.is_user {
            return false;
        }
        // Whoever starts a program may stop it, also if it got more rights.
        let mut parent = peer.parent_tid;
        for _ in 0..64 {
            let Some(idx) = self.find_idx(parent) else { break };
            let above = &self.threads[idx];
            if above.page_directory.is_some() && above.page_directory == task.page_directory {
                return true;
            }
            parent = above.parent_tid;
        }
        // From a sandbox only programs with the same limits or tighter ones
        if !limits.is_none() && limits.with(peer.limits.process) != peer.limits.process {
            return false;
        }
        if peer.abi.is_linux() {
            [peer.linux_real_uid, peer.linux_saved_uid].contains(&uid)
        } else {
            peer.home_identity().0 == uid
        }
    }
}

/// See `Scheduler::may_control`. `None` if there is no such thread.
pub(crate) fn may_control(tid: u32) -> Option<bool> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let target = sched.find_idx(tid)?;
    Some(sched.may_control(sched.current_idx(get_cpu_id())?, target))
}

/// An explicit setgroups replaces native account membership. Keep the
/// shared scheduler path allocation-free and compare underlying IDs.
pub(crate) fn linux_group_member(gid: u32) -> Option<bool> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let task = &sched.threads[sched.current_idx(get_cpu_id())?];
    if !task.abi.is_linux() {
        return None;
    }
    let groups = task.linux_identity.groups.as_deref()?;
    Some(u16::try_from(gid).is_ok_and(|g| groups.binary_search(&g).is_ok()))
}

pub(crate) fn current_linux_identity() -> crate::task::linux_identity::LinuxIdentity {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref().expect("LXE syscall outside scheduler");
    let idx = sched.current_idx(get_cpu_id()).expect("LXE syscall outside process");
    sched.threads[idx].linux_identity.clone()
}

/// Who started the calling program, see `commands`.
pub(crate) fn current_starter() -> Option<alloc::sync::Arc<crate::task::commands::Starter>> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.current_idx(get_cpu_id())?].linux_identity.starter().cloned()
}

/// Whether the process `tid` that `starter` was made for still runs.
pub(crate) fn runs_from(tid: u32, starter: &alloc::sync::Arc<crate::task::commands::Starter>) -> bool {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.find_idx(tid).map(|i| &s.threads[i])).is_some_and(|thread| {
        thread.state != crate::task::thread::ThreadState::Terminated
            && thread.linux_identity.starter().is_some_and(|own| alloc::sync::Arc::ptr_eq(own, starter))
    })
}

/// Only for loaders, before the program runs.
pub(crate) fn set_starter(tid: u32, starter: alloc::sync::Arc<crate::task::commands::Starter>) {
    let mut guard = SCHEDULER.lock();
    if let Some(thread) = guard.as_mut().and_then(|s| s.thread_by_tid_mut(tid)) {
        thread.linux_identity.set_starter(Some(starter));
    }
}

/// Whether this thread is a command of a foreign program.
pub(crate) fn current_is_command() -> bool {
    let guard = SCHEDULER.lock();
    guard.as_ref().and_then(|s| s.current_idx(get_cpu_id()).map(|i| s.threads[i].limits.command)).unwrap_or(false)
}

/// The old flags of personality(2) of the calling thread.
pub(crate) fn current_linux_personality(new: Option<u32>) -> u32 {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return 0 };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return 0 };
    let value = &mut sched.threads[idx].linux_identity.personality;
    core::mem::replace(value, new.unwrap_or(*value))
}

/// See `LinuxIdentity::for_administrator`.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_for_administrator(tid: u32) {
    if let Some(thread) = SCHEDULER.lock().as_mut().and_then(|sched| sched.thread_by_tid_mut(tid)) {
        thread.linux_identity.set_for_administrator();
    }
}

/// See `LinuxIdentity::desktop_session`.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_desktop_session(tid: u32, session: u32) {
    let mut guard = SCHEDULER.lock();
    if let Some(thread) = guard.as_mut().and_then(|s| s.thread_by_tid_mut(tid)) {
        thread.linux_identity.set_desktop_session(session);
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn current_desktop_session() -> u32 {
    let guard = SCHEDULER.lock();
    let Some(s) = guard.as_ref() else { return 0 };
    s.current_idx(get_cpu_id()).map_or(0, |i| s.threads[i].linux_identity.desktop_session())
}

type NetworkRef = alloc::sync::Arc<crate::net::namespace::NetworkNamespace>;

/// Snapshot the binding before taking any transport or socket lock.
pub(crate) fn current_network_namespace() -> Option<NetworkRef> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let idx = sched.current_idx(get_cpu_id())?;
    sched.threads[idx].linux_identity.network.clone()
}

/// Exchange the current task's network context. Network workers can
/// temporarily borrow an endpoint's stack and restore their old binding.
pub(crate) fn set_current_network_namespace(next: Option<NetworkRef>) -> Option<NetworkRef> {
    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut()?;
    let idx = sched.current_idx(get_cpu_id())?;
    core::mem::replace(&mut sched.threads[idx].linux_identity.network, next)
}

/// Validate and publish under the same lock as clone. A concurrent TSYNC
/// can advance the caller's chain while it copies the user program.
pub(crate) fn install_linux_filters(
    expected: Option<&alloc::sync::Arc<crate::syscall::linux::seccomp::Filters>>,
    next: alloc::sync::Arc<crate::syscall::linux::seccomp::Filters>,
    sync: bool,
) -> Result<(), u32> {
    use alloc::sync::Arc;
    use crate::task::thread::ThreadState;

    let mut guard = SCHEDULER.lock();
    let sched = guard.as_mut().ok_or(0u32)?;
    let me = sched.current_idx(get_cpu_id()).ok_or(0u32)?;
    let caller = &sched.threads[me];
    let id = &caller.linux_identity;
    if id.filters.as_ref().map(Arc::as_ptr) != expected.map(Arc::as_ptr) {
        return Err(0);
    }
    let pd = caller.page_directory.ok_or(0u32)?;
    let tid = caller.tid;
    let no_new_privs = id.no_new_privs;
    let member = |t: &crate::task::thread::Thread| {
        t.tid == tid || (sync && t.abi.is_linux() && t.page_directory == Some(pd)
            && t.state != ThreadState::Terminated)
    };
    if sync {
        for t in sched.threads.iter().filter(|t| member(t)) {
            if let Some(chain) = &t.linux_identity.filters {
                if !expected.is_some_and(|parent| parent.extends(chain)) {
                    let init = id.pids.as_ref().is_some_and(|ns| ns.init_tid() == t.tid);
                    return Err(if init { 1 } else { t.tid });
                }
            }
        }
    }
    for t in sched.threads.iter_mut().filter(|t| member(t)) {
        t.linux_identity.filters = Some(next.clone());
        t.linux_identity.no_new_privs |= no_new_privs;
    }
    Ok(())
}

pub(crate) fn current_confinement() -> Option<alloc::sync::Arc<crate::task::confinement::Confinement>> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    sched.threads[sched.current_idx(get_cpu_id())?].linux_identity.confined.clone()
}

pub(crate) fn current_launch() -> crate::task::launch::Launch {
    use crate::task::launch::Launch;
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return Launch::NONE };
    let Some(idx) = sched.current_idx(get_cpu_id()) else { return Launch::NONE };
    let thread = &sched.threads[idx];
    Launch::new(thread.linux_identity.launch(), thread.uid)
}

/// Confines all threads of the calling process at once. False if it already
/// is confined: rules are never replaced.
pub(crate) fn confine_process(next: alloc::sync::Arc<crate::task::confinement::Confinement>) -> bool {
    let mut guard = SCHEDULER.lock();
    let Some(sched) = guard.as_mut() else { return false };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return false };
    let Some(pd) = sched.threads[me].page_directory else { return false };
    let member = |t: &crate::task::thread::Thread| t.page_directory == Some(pd);
    if sched.threads.iter().any(|t| member(t) && t.linux_identity.confined.is_some()) {
        return false;
    }
    for t in sched.threads.iter_mut().filter(|t| member(t)) {
        t.linux_identity.confined = Some(next.clone());
        t.linux_identity.no_new_privs = true;
    }
    true
}

pub(crate) fn set_linux_identity(tid: u32, mut state: crate::task::linux_identity::LinuxIdentity) {
    let mut guard = SCHEDULER.lock();
    if let Some(sched) = guard.as_mut() {
        if let Some(idx) = sched.find_idx(tid) {
            if let Some(ns) = &state.pids {
                let _ = ns.init.compare_exchange(0, tid, core::sync::atomic::Ordering::Release,
                    core::sync::atomic::Ordering::Relaxed);
            }
            // TSYNC may have updated this thread since the snapshot.
            let live = &sched.threads[idx].linux_identity;
            if live.filters.is_some() {
                state.filters = live.filters.clone();
            }
            if live.confined.is_some() {
                state.confined = live.confined.clone();
            }
            state.no_new_privs |= live.no_new_privs;
            // Credential and namespace changes must not restore a stale
            // membership when a supervisor concurrently moves this task.
            let old = &sched.threads[idx].linux_identity.devices;
            if old.as_ref().zip(state.devices.as_ref()).is_some_and(|(a,b)| a.same_tree(b)) {
                state.devices = old.clone();
            }
            let previous = core::mem::replace(&mut sched.threads[idx].linux_identity, state);
            drop(guard);
            drop(previous);
        }
    }
}

/// A pending reap or a temporary identity snapshot can retain a namespace
/// reference without having a working directory that needs rebasing.
pub(crate) fn linux_mount_exclusive(id: u32) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return false };
    sched.threads[me].linux_identity.mounts.as_ref().is_some_and(|ns| ns.id == id)
        && !sched.threads.iter().enumerate().any(|(idx, thread)| {
            idx != me && thread.state != crate::task::thread::ThreadState::Terminated
                && thread.linux_identity.mounts.as_ref().is_some_and(|ns| ns.id == id)
        })
}

/// Commit a disk root switch for a single Linux process. The caller
/// holds its binding table, so never wait for the scheduler in this order.
/// Validate every working directory before modifying any of them.
pub(crate) fn linux_stack_cwds(id: u32, root: &str, commit: impl FnOnce()) -> bool {
    let Some(mut guard) = SCHEDULER.try_lock() else { return false; };
    let Some(sched) = guard.as_mut() else { return false; };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return false; };
    let pd = sched.threads[me].page_directory;
    let member = |t: &crate::task::thread::Thread| {
        t.state != crate::task::thread::ThreadState::Terminated
            && t.linux_identity.mounts.as_ref().is_some_and(|ns| ns.id == id)
    };
    if pd.is_none() || !member(&sched.threads[me]) { return false; }
    for t in sched.threads.iter().filter(|t| member(t)) {
        if t.page_directory != pd { return false; }
        let len = t.cwd.iter().position(|&b| b == 0).unwrap_or(t.cwd.len());
        let cwd = &t.cwd[..len];
        if cwd != b"/" && cwd != root.as_bytes()
            && !(cwd.starts_with(root.as_bytes()) && cwd.get(root.len()) == Some(&b'/'))
        {
            return false;
        }
    }
    for t in sched.threads.iter_mut().filter(|t| member(t)) {
        if t.cwd.starts_with(root.as_bytes()) && t.cwd[root.len()] == b'/' {
            t.cwd.copy_within(root.len().., 0);
        } else {
            t.cwd[..2].copy_from_slice(b"/\0");
        }
    }
    commit();
    true
}

pub(crate) fn linux_task_ids(tid: u32) -> alloc::vec::Vec<u32> {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return alloc::vec::Vec::new() };
    let Some(index) = sched.find_idx(tid) else { return alloc::vec::Vec::new() };
    let Some(pd) = sched.threads[index].page_directory else { return alloc::vec::Vec::new() };
    sched.threads.iter().filter(|t| {
        t.page_directory == Some(pd) && t.state != crate::task::thread::ThreadState::Terminated
    }).map(|t| t.tid).collect()
}

/// Map between a scheduler TID and the current Linux PID namespace. Never
/// accept the native ID of namespace init as a second local name for PID 1.
pub(crate) fn linux_pid_translate(pid: u32, to_native: bool) -> Option<u32> {
    let guard = SCHEDULER.lock();
    translate_pid(guard.as_ref()?, pid, to_native)
}

pub(super) fn translate_pid(sched: &Scheduler, pid: u32, to_native: bool) -> Option<u32> {
    let me = &sched.threads[sched.current_idx(get_cpu_id())?];
    let Some(ns) = &me.linux_identity.pids else { return Some(pid) };
    let init = ns.init_tid();
    if to_native {
        if pid == 1 { return Some(init); }
        if pid == init { return None; }
    } else if pid == init {
        return Some(1);
    }
    let target = &sched.threads[sched.find_idx(pid)?];
    ns.contains(target.linux_identity.pids.as_deref()).then_some(pid)
}

pub(crate) fn linux_pid_visible(pid: u32) -> u32 {
    linux_pid_translate(pid, false).unwrap_or(0)
}

pub(crate) fn linux_pid_native(pid: u32) -> Option<u32> {
    linux_pid_translate(pid, true)
}

/// Native ID of a process group. Unlike a process, a group can outlive the
/// task it is named after, so callers have to check its members.
pub(crate) fn linux_group_native(pgid: u32) -> Option<u32> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let me = &sched.threads[sched.current_idx(get_cpu_id())?];
    let Some(ns) = &me.linux_identity.pids else { return Some(pgid) };
    match pgid {
        1 => Some(ns.init_tid()),
        _ => (pgid != ns.init_tid()).then_some(pgid),
    }
}

/// Restrict procfs FD access to the caller's own thread group. LXE has
/// no ptrace access checks for delegating descriptor access across groups.
pub(crate) fn linux_owns_fds(tid: u32) -> bool {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return false };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return false };
    let Some(target) = sched.find_idx(tid) else { return false };
    let pd = sched.threads[me].page_directory;
    pd.is_some() && pd == sched.threads[target].page_directory
}

/// CPU ticks and their user part of the children the calling process waited for.
pub(crate) fn linux_children_cpu_ticks() -> (u64, u64) {
    let guard = SCHEDULER.lock();
    let Some(sched) = guard.as_ref() else { return (0, 0) };
    let Some(me) = sched.current_idx(get_cpu_id()) else { return (0, 0) };
    let pd = sched.threads[me].page_directory;
    sched.threads.iter()
        .find(|t| pd.is_some() && t.page_directory == pd && !t.pd_shared)
        .map_or((0, 0), |t| t.linux_children_ticks)
}

/// CLOCK_THREAD_CPUTIME_ID and CLOCK_PROCESS_CPUTIME_ID use scheduler
/// accounting. Sleeping or waiting for I/O must not advance these clocks.
/// `user` leaves out the time in the kernel.
pub(crate) fn linux_task_cpu_ticks(tid: u32, thread_only: bool, user: bool) -> Option<u64> {
    let guard = SCHEDULER.lock();
    let sched = guard.as_ref()?;
    let own = |t: &crate::task::thread::Thread| if user { t.user_ticks() } else { t.cpu_ticks as u64 };
    let thread = &sched.threads[sched.find_idx(tid)?];
    if thread_only || thread.page_directory.is_none() {
        return Some(own(thread));
    }
    Some(sched.threads.iter()
        .filter(|t| t.page_directory == thread.page_directory)
        .map(|t| own(t) + if user { t.linux_retired_user } else { t.linux_retired_ticks })
        .sum())
}
