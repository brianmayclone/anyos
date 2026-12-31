//! A Terminal window for a program that has none: AllocConsole, and
//! CREATE_NEW_CONSOLE of the program that starts another one.
//!
//! Terminal gets the two pipes of a new PTY. The other side becomes the
//! standard input and output of the program. The window ends with it.
use alloc::{format, vec::Vec};

use super::current_process_pd;
use crate::ipc::{pipe, pty};
use crate::sync::spinlock::Spinlock;
use crate::task::scheduler;

const TERMINAL: &str = "/Applications/Terminal.app/Terminal";
/// Terminal reports its size once it shows the window.
const PATIENCE_MS: u32 = 10_000;

const ACCESS_DENIED: u32 = 5;
const NOT_ENOUGH_MEMORY: u32 = 8;
const GEN_FAILURE: u32 = 31;

struct Console {
    pd: u64,
    input: u32,
    output: u32,
    /// Set once the window is there.
    pty: u32,
}

impl Console {
    /// Terminal sees the end of its pipe and closes the window.
    fn close(self) {
        pipe::close(self.output);
        pipe::close(self.input);
    }
}

static CONSOLES: Spinlock<Vec<Console>> = Spinlock::new(Vec::new());

fn take(pd: u64) -> Option<Console> {
    let mut consoles = CONSOLES.lock();
    consoles.iter().position(|c| c.pd == pd).map(|i| consoles.swap_remove(i))
}

fn leader() -> u32 {
    let tid = scheduler::current_tid();
    scheduler::process_of(tid).map_or(tid, |process| process.leader)
}

/// What a new console does with the standard streams of the program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Streams {
    Replace,
    /// The creator passed handles. Files and pipes among them stay.
    KeepRedirected,
    /// No window, the creator shows this one itself.
    #[cfg(target_arch = "x86_64")]
    Pseudo(u32),
}

/// Decode both the console selection and the address of the standard streams.
/// For a pseudo console the extended option block always carries both fields.
#[cfg(target_arch = "x86_64")]
pub(super) fn spawn_options(mode: u32, options: u64) -> Option<(Option<Streams>, u64)> {
    let console = match mode >> 14 & 3 {
        0 => None,
        1 => Some(Streams::Replace),
        2 => {
            let id = u32::try_from(super::read_user_u64(options.checked_add(56)?)?).ok()?;
            if !super::pseudo_console::owned(id) {
                return None;
            }
            Some(Streams::Pseudo(id))
        }
        _ => Some(Streams::KeepRedirected),
    };
    let extended = matches!(console, Some(Streams::Pseudo(_))) || mode & (22 | 256 | 0x80000) != 0;
    let streams = if extended { super::read_user_u64(options)? } else { options };
    Some((console, streams))
}

/// Join a pseudo console before the child can run, even for CREATE_SUSPENDED.
/// Window creation runs in the child instead, see `at_start`.
#[cfg(target_arch = "x86_64")]
pub(crate) fn set_new_console(pd: u64, tid: u32, streams: Streams) -> bool {
    if let Streams::Pseudo(id) = streams {
        return super::pseudo_console::enter(id, tid);
    }
    if let Some(process) = super::WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd) {
        process.new_console = Some(streams);
    }
    true
}

/// Opens the window that the creator of this process asked for. Runs in the
/// first thread, before the program. Whether there was such a request.
pub(crate) fn at_start() -> bool {
    let Some(pd) = current_process_pd() else { return false };
    let request = super::WXE_PROCESSES.lock().iter_mut().find(|p| p.pd == pd).and_then(|p| p.new_console.take());
    let Some(streams) = request else { return false };
    let error = open_with(streams);
    if error != 0 {
        crate::serial_println!("wxe console: no window for the new process, error {}", error);
    }
    true
}

/// The new terminal becomes the standard streams of a thread.
fn attach(tid: u32, id: u32, streams: Streams) {
    use crate::fs::fd_table::FdKind;
    if streams == Streams::Replace {
        return scheduler::attach_thread_pty(tid, id);
    }
    // Only for the first thread of a process, which is the current one.
    for (fd, kind) in (0u32..).zip(pty::stdio(id)) {
        let now = scheduler::current_fd_get(fd).map(|entry| entry.kind);
        if matches!(now, None | Some(FdKind::None | FdKind::Tty | FdKind::PtySlave { .. })) {
            scheduler::current_fd_alloc_at(fd, kind);
        }
    }
    scheduler::set_thread_pty_id(tid, id);
}

/// Returns 0 or the error for GetLastError.
pub(super) fn open() -> u64 {
    open_with(Streams::Replace)
}

fn open_with(streams: Streams) -> u64 {
    let Some(pd) = current_process_pd() else { return GEN_FAILURE as u64 };
    let owner = leader();
    {
        let mut consoles = CONSOLES.lock();
        if consoles.iter().any(|c| c.pd == pd) {
            return ACCESS_DENIED as u64;
        }
        // Reserves the place, so that a second thread does not open another.
        consoles.push(Console { pd, input: 0, output: 0, pty: 0 });
    }
    let input = pipe::create(&format!("wxe:console:{owner}:in"));
    let output = pipe::create(&format!("wxe:console:{owner}:out"));
    let id = pty::create(input, output);
    if id == 0 {
        cleanup(pd);
        pipe::close(input);
        pipe::close(output);
        return NOT_ENOUGH_MEMORY as u64;
    }
    if let Some(console) = CONSOLES.lock().iter_mut().find(|c| c.pd == pd) {
        (console.input, console.output) = (input, output);
    }
    pty::clear_winsize(id);
    let args = format!("Terminal --console {output} {input} {owner}");
    let Ok(window) = crate::task::loader::load_and_run_with_args(TERMINAL, "Terminal", &args) else {
        cleanup(pd);
        pty::destroy(id);
        return GEN_FAILURE as u64;
    };
    let mut waited = 0;
    while pty::get_winsize(id).is_some_and(|(rows, _)| rows == 0) {
        if waited >= PATIENCE_MS || !scheduler::thread_exists(window) {
            cleanup(pd);
            pty::destroy(id);
            return GEN_FAILURE as u64;
        }
        crate::syscall::handlers::sys_sleep(10);
        waited += 10;
    }
    // The window outlives the thread that asked for it.
    scheduler::detach_child(scheduler::current_tid(), window);
    let current = scheduler::current_tid();
    attach(owner, id, streams);
    if current != owner {
        scheduler::attach_thread_pty(current, id);
    }
    pty::windows_leaves(owner);
    pty::windows_joins(id, owner);
    pty::set_master(id, window);
    if let Some(console) = CONSOLES.lock().iter_mut().find(|c| c.pd == pd) {
        console.pty = id;
    }
    0
}

/// The terminal of the console that the program opened. Threads that ran
/// before AllocConsole still have the previous one.
pub(super) fn own_pty(pd: u64) -> Option<u32> {
    CONSOLES.lock().iter().find(|c| c.pd == pd).map(|c| c.pty).filter(|&id| id != 0)
}

/// FreeConsole. Whether the program had a console of its own.
pub(super) fn close() -> u64 {
    let Some(pd) = current_process_pd() else { return 0 };
    {
        let mut consoles = CONSOLES.lock();
        let Some(console) = consoles.iter_mut().find(|c| c.pd == pd && c.pty != 0) else {
            return 0;
        };
        // Keep the slot until we leave the old PTY. Otherwise a concurrent
        // AllocConsole could join a new one and lose that membership too.
        console.pty = 0;
    }
    // Closing the pipes makes Terminal send CLOSE to the remaining members.
    pty::windows_leaves(leader());
    cleanup(pd) as u64
}

pub(super) fn cleanup(pd: u64) -> bool {
    take(pd).map(Console::close).is_some()
}

/// GetConsoleProcessList: the process ids on the console of the caller, its
/// own first. Returns how many there are. Only a list with room for all of
/// them is written.
pub(super) fn processes(out: u64, room: u32) -> u64 {
    let own = leader();
    let pty = scheduler::thread_pty_id(own);
    let mut ids = alloc::vec![own];
    if pty != 0 {
        // Asking the scheduler takes its lock, so not under WXE_PROCESSES.
        let others: Vec<u32> =
            super::WXE_PROCESSES.lock().iter().filter_map(|p| p.identity).map(|(pid, _)| pid).collect();
        ids.extend(others.into_iter().filter(|&pid| pid != own && scheduler::thread_pty_id(pid) == pty));
    }
    if ids.len() <= room as usize {
        for (i, &id) in ids.iter().enumerate() {
            if !super::write_user_u32(out.wrapping_add(i as u64 * 4), id) {
                return 0;
            }
        }
    }
    ids.len() as u64
}

/// Input events arrive for single keys and without echo.
pub(super) fn keys(on: bool) -> u64 {
    use crate::fs::fd_table::FdKind;
    match scheduler::current_fd_get(0).map(|entry| entry.kind) {
        Some(FdKind::PtySlave { pty_id }) => pty::set_keys(pty_id, leader(), on) as u64,
        _ => 0,
    }
}
