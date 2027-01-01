//! Pseudo consoles, `CreatePseudoConsole`: a program shows the console of
//! another one itself, like the terminal in an editor.
//!
//! The console is a PTY. Two threads of the creator (`win32/pseudo_console.c`)
//! carry its bytes from and to the pipes that the creator has chosen.
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};

use super::{console_events, current_process_pd};
use crate::ipc::{pipe, pty};
use crate::sync::spinlock::Spinlock;
use crate::syscall::handlers::helpers;
use crate::task::scheduler;

const CHUNK: usize = 4096;
/// More than any program opens, and little enough for the kernel.
const PER_PROCESS: usize = 64;

struct Pseudo {
    pd: u64,
    /// The PTY, which is also its name for the creator.
    id: u32,
    input: u32,
    output: u32,
    /// A program has started here.
    used: bool,
    /// Ends with its last program, see `ReleasePseudoConsole`.
    released: bool,
    ended: bool,
}

static PSEUDOS: Spinlock<Vec<Pseudo>> = Spinlock::new(Vec::new());

fn with<T>(id: u32, work: impl FnOnce(&mut Pseudo) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    PSEUDOS.lock().iter_mut().find(|p| p.pd == pd && p.id == id && id != 0).map(work)
}

/// The services of `win32/pseudo_console.c`. 0: a console of `a` columns and
/// `b` rows, returns its name or 0. The others name it in `a` and return 0 for
/// a wrong one. 1: output into `b`, waits for it, 0 at the end. 2: input from
/// `b`, u32::MAX for a console that has ended. 3: the size `b`, columns below rows. 4: ends it.
/// 6: it ends with its last program.
/// 7 and 8: one nonblocking transfer on a pump's external pipe (upper half
/// of the argument is the console ID, lower half the duplicated handle).
pub(super) fn dispatch(op: u32, arg: u64, b: u64, length: u32) -> u64 {
    let a = arg as u32;
    if matches!(op, 7 | 8) {
        let id = (arg >> 32) as u32;
        // Release still allows buffered output to drain. Close stops both pumps.
        if !with(id, |p| op == 7 || !p.ended).unwrap_or(false) {
            return u32::MAX as u64;
        }
        return pump(a as u64, b, length, op == 7).unwrap_or(u32::MAX) as u64;
    }
    let done = match op {
        0 => return create(a, b as u32) as u64,
        1 => return read(a, b, length as usize) as u64,
        2 => return write(a, b, length as usize) as u64,
        3 => with(a, |p| p.id).is_some_and(|id| pty::set_winsize(id, (b >> 16) as u16, b as u16)),
        4 => close(a),
        6 => {
            let found = with(a, |p| p.released = true).is_some();
            settle();
            found
        }
        _ => false,
    };
    done as u64
}

/// No sleeping on an external pipe. The caller retries a zero result so that
/// closing the console also works with a full writer or an idle reader.
fn pump(handle: u64, buffer: u64, len: u32, write: bool) -> Option<u32> {
    use super::{map_fd_handle, named_pipe, sharing};
    use crate::{fs::fd_table::FdKind, ipc::anon_pipe};

    if len == 0 || len as usize > CHUNK {
        return None;
    }
    if let Some(end) = named_pipe::lookup(handle) {
        return match end.transfer(buffer, len, write) {
            Ok((n, _)) => Some(n),
            // No data/space yet, or the client connects after console creation.
            Err(232 | 233 | 536) => Some(0),
            Err(_) => None,
        };
    }
    let fd = map_fd_handle(handle)?;
    if sharing::withheld(fd, if write { 6 } else { 1 })
        || sharing::io(fd).is_some_and(|s| if write { !s.can_write } else { !s.can_read })
    {
        return None;
    }
    match scheduler::current_fd_get(fd)?.kind {
        FdKind::PipeWrite { pipe_id } if write => {
            let data = helpers::copy_user_bytes(buffer, len as usize, CHUNK)?;
            let n = anon_pipe::write_with_mode(pipe_id, &data, true, false);
            (n <= len).then_some(n)
        }
        FdKind::PipeRead { pipe_id } if !write => {
            if !helpers::is_user_range_writable(buffer, len as u64) {
                return None;
            }
            let mut data = vec![0; len as usize];
            match anon_pipe::read_with_mode(pipe_id, &mut data, true, false) {
                u32::MAX => Some(0),
                0 => None,
                n if n <= len => helpers::copy_to_user_bytes(buffer, &data[..n as usize], n as usize).then_some(n),
                _ => None,
            }
        }
        _ => None,
    }
}

fn create(columns: u32, rows: u32) -> u32 {
    let Some(pd) = current_process_pd() else { return 0 };
    let (Ok(columns), Ok(rows)) = (u16::try_from(columns), u16::try_from(rows)) else { return 0 };
    if columns == 0 || rows == 0 || PSEUDOS.lock().iter().filter(|p| p.pd == pd).count() >= PER_PROCESS {
        return 0;
    }
    // A named pipe replaces any earlier pipe of the same name. The same
    // thread may own several terminals at once.
    static NEXT_PAIR: AtomicU64 = AtomicU64::new(1);
    let pair = NEXT_PAIR.fetch_add(1, Ordering::Relaxed);
    let input = pipe::create(&format!("wxe:pseudo:{pair}:in"));
    let output = pipe::create(&format!("wxe:pseudo:{pair}:out"));
    let id = pty::create(input, output);
    if id == 0 {
        pipe::close(input);
        pipe::close(output);
        return 0;
    }
    pty::set_winsize(id, rows, columns);
    // A concurrent creator may have taken the last slot during allocation.
    let mut all = PSEUDOS.lock();
    if all.iter().filter(|p| p.pd == pd).count() >= PER_PROCESS {
        drop(all);
        pipe::close(input);
        pipe::close(output);
        return 0;
    }
    all.push(Pseudo { pd, id, input, output, used: false, released: false, ended: false });
    id
}

fn read(id: u32, out: u64, length: usize) -> u32 {
    let Some(output) = with(id, |p| p.output) else { return 0 };
    let mut data = vec![0u8; length.min(CHUNK)];
    // Another thread of the program could take the bytes in between.
    while !data.is_empty() && pipe::wait_readable(output) == 1 {
        match pipe::read(output, &mut data) {
            0 => {}
            u32::MAX => break,
            n => return if helpers::copy_to_user_bytes(out, &data[..n as usize], n as usize) { n } else { 0 },
        }
    }
    0
}

fn write(id: u32, from: u64, length: usize) -> u32 {
    let Some(input) = with(id, |p| (!p.ended).then_some(p.input)).flatten() else { return u32::MAX };
    if length == 0 {
        return 0; // only asks whether the console is still there
    }
    let length = length.min(CHUNK);
    let Some(data) = helpers::copy_user_bytes(from, length, CHUNK) else { return 0 };
    if pipe::write_all(input, &data, true) && with(id, |_| ()).is_some() { length as u32 } else { 0 }
}

fn close(id: u32) -> bool {
    let Some(pd) = current_process_pd() else { return false };
    let taken = {
        let mut all = PSEUDOS.lock();
        all.iter().position(|p| p.pd == pd && p.id == id).map(|i| all.swap_remove(i))
    };
    let Some(pseudo) = taken else { return false };
    console_events::closes(&pty::windows_programs(id));
    pipe::close(pseudo.output);
    pipe::close(pseudo.input);
    true
}

/// The creator is gone. Its programs find no input any more.
pub(super) fn cleanup(pd: u64) {
    let mut gone = Vec::new();
    PSEUDOS.lock().retain(|p| {
        if p.pd == pd {
            gone.push((p.output, p.input));
        }
        p.pd != pd
    });
    for (output, input) in gone {
        pipe::close(output);
        pipe::close(input);
    }
}

/// A program has left its console. The creator of a released one without
/// programs reads the rest and then the end.
pub(super) fn settle() {
    // Serialize the last-member check with joining a new program.
    let mut outputs = Vec::new();
    {
        let mut all = PSEUDOS.lock();
        for p in all.iter_mut().filter(|p| p.used && p.released && !p.ended) {
            if pty::windows_programs(p.id).is_empty() {
                p.ended = true;
                outputs.push(p.output);
            }
        }
    }
    // Waking readers takes the scheduler lock.
    for output in outputs {
        pipe::set_eof(output);
    }
}

/// The caller must own the console named in this particular spawn request.
pub(super) fn owned(id: u32) -> bool {
    with(id, |p| !p.ended).unwrap_or(false)
}

/// Runs in the parent during launch. Publish membership before allowing
/// ReleasePseudoConsole to observe the console as used.
pub(super) fn enter(id: u32, leader: u32) -> bool {
    let Some(pd) = current_process_pd() else { return false };
    {
        let mut all = PSEUDOS.lock();
        let Some(p) = all.iter_mut().find(|p| p.pd == pd && p.id == id && !p.ended) else { return false };
        pty::windows_leaves(leader);
        pty::windows_joins(id, leader);
        p.used = true;
    }
    scheduler::attach_thread_pty(leader, id);
    true
}

/// Programs bring a conpty.dll that talks to the console driver of Windows.
/// The one of WXE has the same functions.
pub(super) fn library(dll: &str, path: String) -> String {
    if dll == "conpty.dll" { format!("{}/Windows/System32/conpty.dll", super::WXE_DRIVE_C_ROOT) } else { path }
}
