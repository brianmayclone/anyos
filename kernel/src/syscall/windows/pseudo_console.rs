//! Pseudo consoles, `CreatePseudoConsole`: a program shows the console of
//! another one itself, like the terminal in an editor.
//!
//! The console is a PTY. Two threads of the creator (`win32/pseudo_console.c`)
//! carry its bytes from and to the pipes that the creator has chosen.
use alloc::{format, string::String, vec, vec::Vec};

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
    /// The thread whose next child belongs here.
    armed: u32,
    /// A program has started here.
    used: bool,
    /// Ends with its last program, see `ReleasePseudoConsole`.
    released: bool,
}

static PSEUDOS: Spinlock<Vec<Pseudo>> = Spinlock::new(Vec::new());

fn with<T>(id: u32, work: impl FnOnce(&mut Pseudo) -> T) -> Option<T> {
    let pd = current_process_pd()?;
    PSEUDOS.lock().iter_mut().find(|p| p.pd == pd && p.id == id && id != 0).map(work)
}

/// The services of `win32/pseudo_console.c`. 0: a console of `a` columns and
/// `b` rows, returns its name or 0. The others name it in `a` and return 0 for
/// a wrong one. 1: output into `b`, waits for it, 0 at the end. 2: input from
/// `b`, u32::MAX for a console that has ended. 3: the size `b`, columns below rows. 4: ends it. 5: the next child of
/// this thread runs there. 6: it ends with its last program.
pub(super) fn dispatch(op: u32, a: u32, b: u64, length: u32) -> u64 {
    let done = match op {
        0 => return create(a, b as u32) as u64,
        1 => return read(a, b, length as usize) as u64,
        2 => return write(a, b, length as usize) as u64,
        3 => with(a, |p| p.id).is_some_and(|id| pty::set_winsize(id, (b >> 16) as u16, b as u16)),
        4 => close(a),
        5 => {
            let tid = scheduler::current_tid();
            with(a, |p| p.armed = tid).is_some()
        }
        6 => {
            let found = with(a, |p| p.released = true).is_some();
            settle();
            found
        }
        _ => false,
    };
    done as u64
}

fn create(columns: u32, rows: u32) -> u32 {
    let Some(pd) = current_process_pd() else { return 0 };
    let (Ok(columns), Ok(rows)) = (u16::try_from(columns), u16::try_from(rows)) else { return 0 };
    if columns == 0 || rows == 0 || PSEUDOS.lock().iter().filter(|p| p.pd == pd).count() >= PER_PROCESS {
        return 0;
    }
    let owner = scheduler::current_tid();
    let input = pipe::create(&format!("wxe:pseudo:{owner}:in"));
    let output = pipe::create(&format!("wxe:pseudo:{owner}:out"));
    let id = pty::create(input, output);
    if id == 0 {
        pipe::close(input);
        pipe::close(output);
        return 0;
    }
    pty::set_winsize(id, rows, columns);
    PSEUDOS.lock().push(Pseudo { pd, id, input, output, armed: 0, used: false, released: false });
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
    let Some(input) = with(id, |p| p.input) else { return u32::MAX };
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
    let candidates: Vec<(u32, u32)> =
        PSEUDOS.lock().iter().filter(|p| p.used && p.released).map(|p| (p.id, p.output)).collect();
    for (id, output) in candidates {
        if pty::windows_programs(id).is_empty() {
            pipe::set_eof(output);
        }
    }
}

/// The console for the child that this thread starts now, 0 for none.
pub(super) fn take_armed() -> u32 {
    let tid = scheduler::current_tid();
    let Some(pd) = current_process_pd() else { return 0 };
    PSEUDOS.lock().iter_mut().find(|p| p.pd == pd && p.armed == tid && tid != 0).map_or(0, |p| {
        p.armed = 0;
        p.id
    })
}

/// Runs in the first thread of the child, before the program. The creator can
/// have closed the console by now. Then the child gets none.
pub(super) fn enter(id: u32, leader: u32) -> bool {
    if !PSEUDOS.lock().iter_mut().find(|p| p.id == id && id != 0).map(|p| p.used = true).is_some() {
        return false;
    }
    scheduler::attach_thread_pty(leader, id);
    pty::windows_leaves(leader);
    pty::windows_joins(id, leader);
    true
}

/// Programs bring a conpty.dll that talks to the console driver of Windows.
/// The one of WXE has the same functions.
pub(super) fn library(dll: &str, path: String) -> String {
    if dll == "conpty.dll" { format!("{}/Windows/System32/conpty.dll", super::WXE_DRIVE_C_ROOT) } else { path }
}
