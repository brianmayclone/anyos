//! Ctrl+C, Ctrl+Break and the end of the terminal for console programs.
//!
//! A program with handlers has a thread that waits here. It runs them in a new
//! thread and tells when they have returned. A program without handlers ends.
//! The keys come from the PTY, see `ipc::pty`.
use alloc::vec::Vec;

use super::{current_process_pd, waits::News, WxeProcessState, WXE_PROCESSES};
use crate::ipc::pty;
use crate::syscall::handlers::sys_uptime_ms;
use crate::task::scheduler;

pub(crate) const INTERRUPT: u32 = 0;
const BREAK: u32 = 1;
const CLOSE: u32 = 2;
const STATUS_CONTROL_C_EXIT: u32 = 0xC000_013A;
/// A handler that is still busy after this time no longer protects the program
/// from another Ctrl+C.
const PATIENCE_MS: u32 = 5000;

const ACCESS_DENIED: u32 = 5;
const INVALID_HANDLE: u32 = 6;
const INVALID_PARAMETER: u32 = 87;

/// What a process has to do with these events.
#[derive(Default)]
pub(super) struct State {
    /// Id of the process that began the group.
    pub(super) group: u32,
    /// SetConsoleCtrlHandler(NULL, TRUE). Children take it over.
    pub(super) ignores: bool,
    /// The thread that waits, 0 without handlers.
    listener: u32,
    /// One bit for each event. More of a kind count as one.
    waiting: u8,
    /// Counts Ctrl+C and Ctrl+Break, for reads that they end.
    interrupts: u32,
    /// Since when a handler runs for the event, by its number.
    busy: [Option<u32>; 3],
}

impl State {
    /// The waiting thread is no thread of the program.
    pub(super) fn is_listener(&self, tid: u32) -> bool {
        self.listener == tid && tid != 0
    }

    pub(super) fn hidden_threads(&self) -> u32 {
        u32::from(self.listener != 0)
    }

    /// Whether the event waits for the handlers now. Otherwise the program
    /// has to end.
    fn accept(&mut self, event: u32, now: u32) -> bool {
        let index = event as usize;
        let hangs = self.busy[index].is_some_and(|since| now.wrapping_sub(since) >= PATIENCE_MS);
        if self.listener == 0 || (hangs && event != CLOSE) {
            return false;
        }
        self.waiting |= 1 << event;
        if event != CLOSE {
            self.interrupts = self.interrupts.wrapping_add(1);
        }
        true
    }

    /// The end of the terminal comes before everything else.
    fn take(&mut self, now: u32) -> Option<u32> {
        let event = [CLOSE, INTERRUPT, BREAK].into_iter().find(|event| self.waiting & 1 << event != 0)?;
        self.waiting &= !(1 << event);
        self.busy[event as usize].get_or_insert(now);
        Some(event)
    }
}

fn own<T>(change: impl FnOnce(&mut WxeProcessState, u32) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd)?;
    let pid = process.identity?.0;
    Some(change(process, pid))
}

/// Sends an event to the programs among `members` that `wanted` accepts.
/// How many there were. Not for callers that hold a lock.
fn deliver(members: &[u32], event: u32, wanted: impl Fn(&WxeProcessState, u16) -> bool) -> u32 {
    let now = sys_uptime_ms();
    let (mut told, mut ended) = (Vec::new(), Vec::new());
    for process in WXE_PROCESSES.lock().iter_mut() {
        let Some((pid, uid)) = process.identity.filter(|(pid, _)| members.contains(pid)) else { continue };
        if !wanted(process, uid) {
            continue;
        }
        if event == INTERRUPT && process.events.ignores {
            told.push((pid, false));
        } else if process.events.accept(event, now) {
            told.push((pid, true));
        } else {
            ended.push((pid, process.pd));
        }
    }
    // Waking and ending take the lock of the scheduler.
    for &(pid, _) in told.iter().filter(|(_, wake)| *wake) {
        News::of_process(pid).tell();
    }
    for &(pid, pd) in &ended {
        scheduler::terminate_windows_process(pid, pd, STATUS_CONTROL_C_EXIT);
    }
    (told.len() + ended.len()) as u32
}

/// Ctrl+C was typed in the terminal of these programs.
pub(crate) fn typed(members: &[u32]) {
    deliver(members, INTERRUPT, |_, _| true);
}

/// The terminal of these programs closes.
pub(crate) fn closes(members: &[u32]) {
    deliver(members, CLOSE, |_, _| true);
}

/// GenerateConsoleCtrlEvent. Returns 0 or the error for GetLastError.
pub(super) fn generate(event: u32, group: u32) -> u64 {
    if event > BREAK {
        return INVALID_PARAMETER as u64;
    }
    let Some((own_pid, own_uid, own_group)) = own(|p, pid| (pid, p.identity.map(|(_, uid)| uid), p.events.group))
        else { return INVALID_HANDLE as u64 };
    let same_user = |uid: u16| Some(uid) == own_uid;
    let id = scheduler::thread_pty_id(own_pid);
    let members = if id != 0 {
        pty::windows_programs(id)
    } else {
        // Without a terminal there is no list of the programs on it. Then an
        // event only goes to the caller's group and to its own children.
        let others: Vec<u32> = WXE_PROCESSES.lock().iter().filter_map(|p| p.identity).map(|(pid, _)| pid).collect();
        others.into_iter().filter(|&pid| pid == own_pid
            || scheduler::thread_pty_id(pid) == 0 && scheduler::get_thread_parent_tid(pid) == own_pid).collect()
    };
    // A program with limits does not reach those with other ones, for example
    // the programs that started it.
    let limits = |pid| scheduler::thread_limits(pid).map(|limits| limits.process);
    let own_limits = limits(own_pid);
    let free = own_limits.is_some_and(|limits| limits.is_none());
    let (members, refused): (Vec<u32>, Vec<u32>) = members.into_iter()
        .partition(|&pid| free || own_limits.is_some() && limits(pid) == own_limits);
    let wanted = |process: &WxeProcessState, uid: u16| {
        same_user(uid) && match group {
            0 => id != 0 || process.events.group == own_group,
            group => process.events.group == group,
        }
    };
    if deliver(&members, event, wanted) != 0 {
        return 0;
    }
    let there = WXE_PROCESSES.lock().iter().any(|p| p.identity.is_some_and(|(pid, uid)| refused.contains(&pid) && wanted(p, uid)));
    if there { ACCESS_DENIED as u64 } else { INVALID_PARAMETER as u64 }
}

/// The services of `win32/console_events.c`. 0: the next event for the calling
/// thread, waits for it. 1: the handlers for event `a` have returned. 2:
/// whether Ctrl+C is ignored becomes `a`. 3: `generate`. 4: thread `a` takes the events, even before it
/// asks for the first one.
pub(super) fn dispatch(op: u32, a: u32, b: u32) -> u64 {
    match op {
        0 => next().map_or(u32::MAX as u64, u64::from),
        1 => own(|p, _| {
            if let Some(busy) = p.events.busy.get_mut(a as usize) {
                *busy = None;
            }
        }).is_some() as u64,
        2 => own(|p, _| p.events.ignores = a != 0).is_some() as u64,
        3 => generate(a, b),
        4 => listen(a) as u64,
        _ => 0,
    }
}

/// Thread `tid` of the caller takes the events from now on.
fn listen(tid: u32) -> bool {
    own(|p, _| {
        if p.events.listener == 0 && p.workers.worker_ids().any(|id| id == tid) {
            p.events.listener = tid;
        }
        p.events.is_listener(tid)
    }).unwrap_or(false)
}

/// None if the process ends or another thread takes the events.
fn next() -> Option<u32> {
    let tid = scheduler::current_tid();
    if !listen(tid) {
        return None;
    }
    let news = own(|_, pid| News::of_process(pid))?;
    loop {
        let seen = news.count();
        if let Some(event) = own(|p, _| p.events.take(sys_uptime_ms()))? {
            return Some(event);
        }
        // The program ends with the last of its own threads.
        if scheduler::user_retirement_requested() || !scheduler::has_live_pd_siblings() {
            return None;
        }
        news.wait(seen, u32::MAX);
    }
}

/// A new program before its first instruction: its group, and what it takes
/// over from the one that starts it, which is the calling process.
/// CREATE_NEW_PROCESS_GROUP turns Ctrl+C off in the new group.
pub(crate) fn begin(pd: u64, console: bool, new_group: bool) {
    let creator = own(|p, _| (p.events.group, p.events.ignores));
    let pid = {
        let mut table = WXE_PROCESSES.lock();
        let Some(process) = table.iter_mut().find(|p| p.pd == pd) else { return };
        let Some((pid, _)) = process.identity else { return };
        let (group, ignores) = creator.unwrap_or((pid, false));
        process.events.group = if new_group { pid } else { group };
        process.events.ignores = ignores || new_group;
        pid
    };
    // A program with windows is not on the console of its creator.
    if console {
        pty::windows_joins(scheduler::thread_pty_id(pid), pid);
    }
}

pub(super) fn cleanup(pd: u64) {
    let pid = WXE_PROCESSES.lock().iter().find(|p| p.pd == pd).and_then(|p| p.identity).map(|(pid, _)| pid);
    if let Some(pid) = pid {
        pty::windows_leaves(pid);
        #[cfg(target_arch = "x86_64")]
        super::pseudo_console::settle();
    }
}

/// Whether Ctrl+C is an event for this program. Without
/// ENABLE_PROCESSED_INPUT it is a key.
pub(super) fn processed(mode: u32) -> bool {
    mode & 1 != 0
}

fn interrupts() -> u32 {
    own(|p, _| p.events.interrupts).unwrap_or(0)
}

/// A read from the console. It ends without data when Ctrl+C comes, with
/// ERROR_OPERATION_ABORTED for GetLastError.
pub(super) struct Read(u32);

impl Read {
    pub(super) fn begin() -> Self {
        Read(interrupts())
    }

    pub(super) fn aborted(&self) -> bool {
        let aborted = interrupts() != self.0;
        if aborted {
            super::write_user_u32(super::last_error_address(), 995);
        }
        aborted
    }

    /// Waits until the terminal has input. False after Ctrl+C.
    pub(super) fn wait(&self, id: u32) -> bool {
        while !pty::readable(id) {
            if self.aborted() {
                return false;
            }
            if scheduler::user_retirement_requested() {
                break;
            }
            crate::syscall::handlers::sys_sleep(5);
        }
        true
    }
}

#[cfg(feature = "kunit")]
pub(crate) mod checks {
    use super::*;

    /// Several of a kind are one, closing comes first, and only a handler
    /// that hangs lets the next Ctrl+C end the program.
    pub(crate) fn order() -> bool {
        let mut state = State::default();
        if state.accept(INTERRUPT, 0) {
            return false;
        }
        state.listener = 7;
        let queued = state.accept(INTERRUPT, 0) && state.accept(INTERRUPT, 1) && state.accept(CLOSE, 2);
        let taken = state.take(10) == Some(CLOSE) && state.take(10) == Some(INTERRUPT) && state.take(10).is_none();
        let again = state.accept(INTERRUPT, 10 + PATIENCE_MS - 1) && state.take(5000) == Some(INTERRUPT);
        let hangs = !state.accept(INTERRUPT, 10 + PATIENCE_MS) && state.accept(CLOSE, 10 + PATIENCE_MS);
        queued && taken && again && hangs && state.is_listener(7) && !state.is_listener(0)
    }
}
