//! Hard user CPU masks. A kernel continuation can only change CPUs at
//! an explicit handoff on the way back to user mode.
use super::*;

static HANDOFF: [AtomicBool; MAX_CPUS] = [const { AtomicBool::new(false) }; MAX_CPUS];

pub(crate) fn online() -> u64 {
    u64::MAX >> (64 - crate::arch::hal::cpu_count().clamp(1, MAX_CPUS))
}

pub(super) fn publish(cpu: usize, thread: Option<&Thread>) {
    let leave = thread.is_some_and(|t| t.cpu_mask & (1 << cpu) == 0 || frost::suspended(t));
    HANDOFF[cpu].store(leave, Ordering::Release);
}

/// Request a load check at the next completed syscall or userspace IRQ.
/// The scheduler revalidates the running thread, mask and queues there.
pub(super) fn request_balance(cpu: usize) {
    HANDOFF[cpu].store(true, Ordering::Release);
}

#[inline]
pub(crate) fn user_boundary() {
    while HANDOFF[get_cpu_id()].load(Ordering::Acquire) || frost::active() {
        schedule_inner(ScheduleSource::Affinity);
    }
}

/// Keep the calling worker away from the processor that serves keyboard and
/// timer. A read from a device that hangs stops a processor for up to 50 ms,
/// and nothing can interrupt it.
pub(crate) fn avoid_first_cpu() {
    let others = online() & !1;
    if others == 0 {
        return;
    }
    if let Some(s) = SCHEDULER.lock().as_mut() {
        if let Some(i) = s.current_idx(get_cpu_id()) {
            s.threads[i].cpu_mask = others;
        }
    }
    // The next wait moves the thread.
    sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
}

/// Move the calling worker to the first processor, or back to the mask that
/// was returned before. The firmware wakes the computer on that processor.
pub(crate) fn move_worker(mask: u64) -> u64 {
    let previous = {
        let mut guard = SCHEDULER.lock();
        let Some(s) = guard.as_mut() else { return u64::MAX };
        let Some(i) = s.current_idx(get_cpu_id()) else { return u64::MAX };
        core::mem::replace(&mut s.threads[i].cpu_mask, mask)
    };
    for _ in 0..20 {
        if mask & 1 << get_cpu_id() != 0 {
            break;
        }
        sleep_until(crate::arch::hal::timer_current_ticks().wrapping_add(1));
    }
    previous
}

#[derive(Debug)]
pub(crate) enum Error {
    Missing,
    Denied,
    Invalid,
}

pub(crate) enum Target {
    Linux(u32),
    Windows(u32),
    Thread,
    Process,
}

/// Return the previous effective mask. A process operation covers all
/// current users of the address space, including sleeping workers.
pub(crate) fn access(target: Target, set: Option<u64>) -> Result<u64, Error> {
    use Error::*;
    let mut guard = SCHEDULER.lock();
    let s = guard.as_mut().ok_or(Missing)?;
    let me = s.current_idx(get_cpu_id()).ok_or(Missing)?;
    let idx = match target {
        Target::Windows(tid) => {
            // The caller has checked the handle rights. Recheck that the
            // target is still live in this address space under the run lock.
            let i = s.find_idx(tid).ok_or(Missing)?;
            let t = &s.threads[i];
            if t.state == ThreadState::Terminated || t.page_directory != s.threads[me].page_directory {
                return Err(Missing);
            }
            i
        }
        Target::Linux(tid) => {
            let i = s.find_idx(tid).ok_or(Missing)?;
            let t = &s.threads[i];
            if !t.abi.is_linux() || t.state == ThreadState::Terminated {
                return Err(Missing);
            }
            let uid = s.threads[me].uid;
            if set.is_some() && uid != 0 && uid != t.uid && uid != t.linux_real_uid {
                return Err(Denied);
            }
            i
        }
        _ => me,
    };
    let process = matches!(target, Target::Process);
    let t = &s.threads[idx];
    let pd = t.page_directory.ok_or(Missing)?;
    if !t.is_user || t.is_idle {
        return Err(Denied);
    }
    let active = online();
    let previous = active & if process { t.process_mask } else { t.cpu_mask };
    let Some(mask) = set else { return Ok(previous) };
    let limit = if process {
        active
    } else {
        active & t.process_mask
    };
    if mask == 0 || mask & !limit != 0 {
        return Err(Invalid);
    }
    let range = if process {
        0..s.threads.len()
    } else {
        idx..idx + 1
    };
    for i in range {
        let t = &mut s.threads[i];
        if !t.is_user || t.page_directory != Some(pd) || t.state == ThreadState::Terminated {
            continue;
        }
        if process {
            t.process_mask = mask;
        }
        t.cpu_mask = mask;
        let tid = t.tid;
        let pri = t.priority;
        if t.state == ThreadState::Ready && !s.migration_pinned(i) {
            s.remove_from_all_queues(tid);
            let dest = s.ready_cpu_for_thread(i);
            s.threads[i].affinity_cpu = dest;
            s.per_cpu[dest].run_queue.enqueue(tid, pri);
        }
    }
    for cpu in 0..s.num_cpus() {
        if let Some(i) = s.current_idx(cpu) {
            publish(cpu, Some(&s.threads[i]));
        }
    }
    drop(guard);
    user_boundary();
    Ok(previous)
}
