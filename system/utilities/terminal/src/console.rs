//! `Terminal --console OUTPUT INPUT OWNER`: the window of a program that has
//! opened a console for itself. No command line runs in it. The two pipes
//! belong to the PTY of the program, and the window ends with them.
use anyos_std::{ipc, process, String, Vec};

use super::{fit, read_child, ForegroundProcess, Session};

pub struct Request {
    output: u32,
    input: u32,
    owner: u32,
}

impl Request {
    pub fn from_args() -> Option<Self> {
        let mut buf = [0u8; process::ARGS_MAX];
        let (_, rest) = process::args(&mut buf).split_once("--console ")?;
        let mut numbers = rest.split_whitespace().map(|word| word.parse::<u32>().ok().filter(|&n| n != 0));
        Some(Request { output: numbers.next()??, input: numbers.next()??, owner: numbers.next()?? })
    }

    pub fn attach(&self, session: &mut Session) {
        session.fg_proc = Some(ForegroundProcess {
            filter_progress: false,
            tid: self.owner,
            pipe_id: self.output,
            stdin_pipe: self.input,
            extra_pipes: Vec::new(),
            input: None,
            output: None,
            command: String::new(),
        });
        // The program waits for the size.
        fit(self.input, &session.buf);
    }

    /// Shows what the program wrote. False once it has closed its console.
    pub fn poll(&self, session: &mut Session) -> bool {
        // Ctrl+C has ended the program.
        let Some(program) = &mut session.fg_proc else { return false };
        session.dirty |= read_child(program, &mut session.buf, 64);
        let mut bytes = [0u8; 256];
        match ipc::pipe_read(self.output, &mut bytes) {
            u32::MAX => false,
            0 => true,
            n => {
                session.buf.child_bytes(&bytes[..n as usize], false);
                session.dirty = true;
                true
            }
        }
    }

    /// Closing the window ends the program, as on Windows.
    pub fn end(&self) {
        process::kill(self.owner);
    }
}
