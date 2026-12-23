use super::*;
use alloc::sync::Arc;
use crate::task::linux_identity::PidNamespace;
#[cfg(target_arch = "x86_64")]
use crate::ipc::shared_memory::sysv;
use crate::{
    memory::address::PhysAddr, sync::spinlock::Spinlock, task::scheduler,
};

#[cfg(target_arch = "x86_64")]
pub(super) fn linux_shmget(key: u64, size: u64, flags: u64) -> u64 {
    sysv::get(
        objects::current(objects::IPC),
        current_linux_id(true),
        key as u32,
        size as usize,
        flags as u32,
    )
    .map_or_else(linux_err, u64::from)
}

#[cfg(target_arch = "x86_64")]
pub(super) fn linux_shmat(shmid: u64, addr: u64, flags: u64) -> u64 {
    const SHM_RDONLY: u64 = 0o10000;
    if addr != 0 || flags & !SHM_RDONLY != 0 {
        return linux_err(EINVAL);
    }
    sysv::attach(
        objects::current(objects::IPC),
        current_linux_id(true),
        shmid as u32,
        flags & SHM_RDONLY != 0,
    )
    .unwrap_or_else(linux_err)
}

#[cfg(target_arch = "x86_64")]
pub(super) fn linux_shmctl(shmid: u64, cmd: u64, buf: u64) -> u64 {
    if cmd == 2 {
        return match sysv::status(objects::current(objects::IPC), current_linux_id(true), shmid as u32) {
            Ok(status) => write_shmid_ds(&status, buf),
            Err(errno) => linux_err(errno),
        };
    }
    if cmd != 0 {
        return linux_err(EINVAL);
    }
    sysv::remove(objects::current(objects::IPC), current_linux_id(true), shmid as u32).map_or_else(linux_err, |_| 0)
}

/// struct shmid_ds of x86-64. Compat programs have another layout.
#[cfg(target_arch = "x86_64")]
fn write_shmid_ds(status: &sysv::Status, buf: u64) -> u64 {
    let mut out = [0u8; 112];
    // A segment has one owner, no group and no other creator.
    let fields = [status.key, status.uid, status.uid, status.uid, status.uid, status.mode];
    for (at, value) in fields.into_iter().enumerate() {
        out[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
    let pids = u64::from(status.creator) | u64::from(status.last) << 32;
    let [attached, detached, changed] = status.times;
    let words = [status.bytes as u64, attached, detached, changed, pids, status.mappings as u64];
    for (at, value) in words.into_iter().enumerate() {
        out[48 + at * 8..56 + at * 8].copy_from_slice(&value.to_le_bytes());
    }
    if handlers::helpers::copy_to_user_bytes(buf, &out, out.len()) { 0 } else { linux_err(EFAULT) }
}

#[cfg(target_arch = "x86_64")]
pub(super) fn linux_shmdt(addr: u64) -> u64 {
    if sysv::detach(addr) {
        0
    } else {
        linux_err(EINVAL)
    }
}

const IPC_CREAT: u32 = 0o1000;
const IPC_EXCL: u32 = 0o2000;
const IPC_NOWAIT: u16 = 0o4000;
const SEM_UNDO: u16 = 0x1000;
const SEM_MAX: usize = 32;

// A semop vector waits on its first unsatisfied operation. When a value
// changes, retry the whole vector before deciding which count to join.
struct SemWaiter {
    tid: u32,
    index: usize,
    zero: bool,
}

// GETPID survives waitpid. Keep only the original PID namespace, never
// the process, its address space or its file descriptors.
#[derive(Clone, Default)]
struct SemPid {
    native: u32,
    namespace: Option<Arc<PidNamespace>>,
}

impl SemPid {
    fn current() -> Self {
        Self {
            native: scheduler::linux_process_id(),
            namespace: scheduler::current_linux_identity().pids,
        }
    }

    fn visible_to(&self, caller: &Self) -> u64 {
        if let Some(ns) = &caller.namespace {
            if !ns.contains(self.namespace.as_deref()) {
                return 0;
            }
            if ns.init_tid() == self.native {
                return 1;
            }
        }
        self.native as u64
    }
}

struct SemUndo {
    pd: PhysAddr,
    owner: SemPid,
    delta: [i32; SEM_MAX],
}

struct SemSet {
    ns: u32,
    id: u32,
    key: u32,
    uid: u16,
    mode: u32,
    count: usize,
    values: [i32; SEM_MAX],
    last: [SemPid; SEM_MAX],
    undo: Vec<SemUndo>,
    waiters: Vec<SemWaiter>,
}

impl SemSet {
    fn unqueue(&mut self, tid: u32) {
        if let Some(i) = self.waiters.iter().position(|w| w.tid == tid) {
            self.waiters.swap_remove(i);
        }
    }

    fn notify(&self) {
        for waiter in &self.waiters {
            // The scheduler may already be locked during deferred SEM_UNDO.
            // A bounded retry deadline covers contention here.
            scheduler::try_wake_thread(waiter.tid);
        }
    }
}

static SETS: Spinlock<Vec<SemSet>> = Spinlock::new(Vec::new());
static NEXT_SEM: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(1);

pub(super) fn release_namespace(ns: u32) {
    SETS.lock().retain(|set| set.ns != ns);
}

pub(super) fn linux_semget(key: u64, nsems: u64, flags: u64) -> u64 {
    // Namespace display IDs can collapse distinct unmapped users to 65534.
    let ns = objects::current(objects::IPC);
    let (key, flags, uid) = (key as u32, flags as u32, scheduler::current_thread_uid());
    let mut sets = SETS.lock();
    if let Some(set) = sets
        .iter()
        .find(|s| s.ns == ns && key != 0 && s.key == key && s.uid == uid)
    {
        if flags & IPC_CREAT != 0 && flags & IPC_EXCL != 0 {
            return linux_err(EEXIST);
        }
        if nsems > set.count as u64 {
            return linux_err(EINVAL);
        }
        if flags & 0o600 & !set.mode != 0 {
            return linux_err(EACCES);
        }
        return set.id as u64;
    }
    if key != 0 && flags & IPC_CREAT == 0 {
        return linux_err(ENOENT);
    }
    if nsems == 0 || nsems > SEM_MAX as u64 {
        return linux_err(EINVAL);
    }
    if sets.len() >= 256 {
        return linux_err(28);
    }
    let id = NEXT_SEM.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    sets.push(SemSet {
        ns,
        id,
        uid,
        key,
        mode: flags & 0o777,
        count: nsems as usize,
        values: [0; SEM_MAX],
        last: core::array::from_fn(|_| SemPid::default()),
        undo: Vec::new(),
        waiters: Vec::new(),
    });
    id as u64
}

// Apply the vector atomically, publishing both values and exit adjustments
// only if every operation can succeed. None means wait and retry.
fn try_ops(set: &mut SemSet, pd: PhysAddr, tid: u32, pid: &SemPid, ops: &[u8]) -> Option<u64> {
    let mut values = set.values;
    let mut adjust = set
        .undo
        .iter()
        .find(|u| u.pd == pd)
        .map_or([0; SEM_MAX], |u| u.delta);
    for op in ops.chunks_exact(6) {
        let n = u16::from_le_bytes([op[0], op[1]]) as usize;
        let delta = i16::from_le_bytes([op[2], op[3]]) as i32;
        let flags = u16::from_le_bytes([op[4], op[5]]);
        if n >= set.count {
            return Some(linux_err(EFBIG));
        }
        let access = if delta == 0 { 0o400 } else { 0o200 };
        if set.mode & access == 0 {
            return Some(linux_err(EACCES));
        }
        if values[n] + delta < 0 || (delta == 0 && values[n] != 0) {
            if flags & IPC_NOWAIT != 0 {
                return Some(linux_err(EAGAIN));
            }
            if set.waiters.try_reserve(1).is_err() {
                return Some(linux_err(ENOMEM));
            }
            set.waiters.push(SemWaiter { tid, index: n, zero: delta == 0 });
            return None;
        }
        values[n] += delta;
        if flags & SEM_UNDO != 0 {
            adjust[n] -= delta;
        }
        if values[n] > 32767 || adjust[n].abs() > 32767 {
            return Some(linux_err(34));
        }
    }
    if let Some(index) = set.undo.iter().position(|u| u.pd == pd) {
        if adjust == [0; SEM_MAX] {
            set.undo.swap_remove(index);
        } else {
            set.undo[index].delta = adjust;
        }
    } else if adjust != [0; SEM_MAX] {
        if set.undo.len() >= 256 {
            return Some(linux_err(ENOMEM));
        }
        set.undo.push(SemUndo { pd, owner: pid.clone(), delta: adjust });
    }
    // Publish only after the entire vector commits, including successful
    // wait-for-zero operations that did not change a value.
    for op in ops.chunks_exact(6) {
        let n = u16::from_le_bytes([op[0], op[1]]) as usize;
        set.last[n] = pid.clone();
    }
    if set.values != values {
        set.values = values;
        set.notify();
    }
    Some(0)
}

pub(super) fn linux_semop(id: u64, ptr: u64, count: u64, timeout: u64) -> u64 {
    if count == 0 {
        return linux_err(EINVAL);
    }
    if count > 128 {
        return linux_err(E2BIG);
    }
    let Some(ops) = handlers::helpers::copy_user_bytes(ptr, count as usize * 6, 768) else {
        return linux_err(EFAULT);
    };
    let Some(pd) = scheduler::current_thread_page_directory() else {
        return linux_err(EINVAL);
    };
    let uid = scheduler::current_thread_uid();
    let ns = objects::current(objects::IPC);
    let pid = SemPid::current();
    let tid = scheduler::current_tid();
    let mut missing = EINVAL;
    let limit = match super::io::select_timespec_ticks(timeout) {
        Ok(v) => v,
        Err(e) => return linux_err(e),
    };
    let start = crate::arch::hal::timer_current_ticks();
    let retry = (crate::arch::hal::timer_frequency_hz() / 10).max(1) as u32;
    loop {
        let interrupted = scheduler::current_signal_interrupts_io();
        {
            let mut sets = SETS.lock();
            let Some(set) = sets.iter_mut().find(|s| s.ns == ns && s.id == id as u32 && s.uid == uid) else {
                return linux_err(missing);
            };
            set.unqueue(tid);
            if let Some(result) = try_ops(set, pd, tid, &pid, &ops) {
                return result;
            }
            let now = crate::arch::hal::timer_current_ticks();
            let delay = limit.map_or(retry, |ticks| {
                ticks.saturating_sub(now.wrapping_sub(start)).min(retry)
            });
            if delay == 0 || interrupted {
                set.unqueue(tid);
                return linux_err(if delay == 0 { EAGAIN } else { EINTR });
            }
            // Publish the blocked state under SETS so neither a successful
            // vector nor SETVAL/IPC_RMID can race past registration.
            scheduler::prepare_to_block_until(now.wrapping_add(delay));
        }
        missing = 43; // EIDRM if removed while sleeping
        scheduler::schedule();
    }
}

// Forced termination can skip the ordinary return from semop.
pub(crate) fn cancel_semaphore_wait(tid: u32) {
    for set in SETS.lock().iter_mut() {
        set.unqueue(tid);
    }
}

pub(super) fn linux_semctl(id: u64, num: u64, cmd: u64, arg: u64) -> u64 {
    let uid = scheduler::current_thread_uid();
    let ns = objects::current(objects::IPC);
    let pid = SemPid::current();
    let mut sets = SETS.lock();
    let Some(index) = sets.iter().position(|s| s.ns == ns && s.id == id as u32 && s.uid == uid) else {
        return linux_err(EINVAL);
    };
    if cmd == 0 {
        sets.swap_remove(index).notify();
        return 0;
    }
    let set = &mut sets[index];
    let n = num as usize;
    if n >= set.count {
        return linux_err(EINVAL);
    }
    match cmd {
        11 if set.mode & 0o400 != 0 => set.last[n].visible_to(&pid),
        12 if set.mode & 0o400 != 0 => set.values[n] as u64,
        14 | 15 if set.mode & 0o400 != 0 => set.waiters.iter()
            .filter(|w| w.index == n && w.zero == (cmd == 15))
            .count() as u64,
        16 if set.mode & 0o200 != 0 => {
            if arg as u32 > 32767 {
                return linux_err(34);
            }
            set.values[n] = arg as i32;
            set.last[n] = pid;
            for undo in &mut set.undo {
                undo.delta[n] = 0;
            }
            set.notify();
            0
        }
        11 | 12 | 14 | 15 | 16 => linux_err(EACCES),
        _ => linux_err(EINVAL),
    }
}

// Unlike shmat mappings, SEM_UNDO adjustments survive execve.
pub(crate) fn exec_semaphores(old_pd: PhysAddr, new_pd: PhysAddr) {
    for set in SETS.lock().iter_mut() {
        for undo in set.undo.iter_mut() {
            if undo.pd == old_pd {
                undo.pd = new_pd;
            }
        }
    }
}

pub(crate) fn undo_semaphores(pd: PhysAddr) {
    for set in SETS.lock().iter_mut() {
        if let Some(i) = set.undo.iter().position(|u| u.pd == pd) {
            let undo = set.undo.swap_remove(i);
            for (n, delta) in undo.delta.into_iter().enumerate() {
                if delta != 0 {
                    set.values[n] = (set.values[n] + delta).clamp(0, 32767);
                    set.last[n] = undo.owner.clone();
                }
            }
            set.notify();
        }
    }
}

pub(super) fn linux_msgget(_key: u64, _flags: u64) -> u64 {
    linux_err(ENOSYS)
}

pub(super) fn linux_msgsnd(_msqid: u64, msgp: u64, msgsz: u64, _flags: u64) -> u64 {
    if msgp == 0 || !handlers::helpers::is_user_range_accessible(msgp, msgsz.saturating_add(8)) {
        return linux_err(EFAULT);
    }
    linux_err(EINVAL)
}

pub(super) fn linux_msgrcv(_msqid: u64, msgp: u64, msgsz: u64, _msgtyp: u64, _flags: u64) -> u64 {
    if msgp == 0 || !handlers::helpers::is_user_range_accessible(msgp, msgsz.saturating_add(8)) {
        return linux_err(EFAULT);
    }
    linux_err(ENOMSG)
}

pub(super) fn linux_msgctl(_msqid: u64, _cmd: u64, _buf: u64) -> u64 {
    linux_err(EINVAL)
}
