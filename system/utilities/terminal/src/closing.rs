//! Programs whose tab, pane or window closes. Windows programs get an event
//! for it and may still save their work. Their output goes on being read
//! meanwhile, or a full pipe would stop them.
use anyos_std::{ipc, process, sys, Vec};

use crate::foreground::{ForegroundProcess, READ};
use crate::session::Session;

/// As on Windows.
const PATIENCE_MS: u32 = 5000;

struct Closing {
    program: ForegroundProcess,
    since: u32,
}

static mut CLOSING: Vec<Closing> = Vec::new();

/// Everything here runs in the only thread of the terminal.
fn list() -> &'static mut Vec<Closing> {
    unsafe { &mut *core::ptr::addr_of_mut!(CLOSING) }
}

/// The session goes. A Linux or native program in it is left as it is.
pub fn begin(session: &mut Session) {
    let Some(program) = session.fg_proc.take() else { return };
    if ipc::pty_hang_up(program.stdin_pipe, true) == 0 {
        session.fg_proc = Some(program);
        return;
    }
    list().push(Closing { program, since: sys::uptime_ms() });
}

impl Closing {
    /// False once the program is gone.
    fn poll(&mut self) -> bool {
        let program = &mut self.program;
        if let Some(output) = &mut program.output {
            output.save(false);
        }
        let mut bytes = [0u8; READ];
        for _ in 0..16 {
            if program.pipe_id == 0 || matches!(ipc::pipe_read(program.pipe_id, &mut bytes), 0 | u32::MAX) {
                break;
            }
        }
        let left = ipc::pty_hang_up(program.stdin_pipe, false) != 0;
        if left && sys::uptime_ms().wrapping_sub(self.since) < PATIENCE_MS {
            return true;
        }
        process::kill(program.tid);
        process::try_waitpid(program.tid);
        if let Some(output) = program.output.take() {
            let _ = output.finish();
        }
        for pipe in [program.pipe_id, program.stdin_pipe].iter().chain(&program.extra_pipes) {
            if *pipe != 0 {
                ipc::pipe_close(*pipe);
            }
        }
        false
    }
}

pub fn poll() {
    list().retain_mut(Closing::poll);
}

/// The window is closed. All programs have the same few seconds.
pub fn finish() {
    while !list().is_empty() {
        poll();
        process::sleep(20);
    }
}
