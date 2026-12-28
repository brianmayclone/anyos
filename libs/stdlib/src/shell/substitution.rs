//! `$(command)`.

use crate::{ipc, process, String, Vec};
use super::{create_job_pipe, join, InputFeed};

/// Shows the errors of commands in `$(command)`, see `on_substitution_errors`.
static mut SHOW: fn(&[u8]) = |errors| {
    crate::fs::write(2, errors);
};

/// For shells whose screen is not descriptor 2. To call before the first
/// command: a shell expands words in one thread.
pub fn on_substitution_errors(show: fn(&[u8])) {
    unsafe { SHOW = show };
}

/// Run `cmd` in a shell of its own and return its output without the line
/// ends at the end. Its errors are shown and are no part of the output.
pub fn capture_command_output(cmd: &str) -> String {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return String::new();
    }
    let pipe_id = create_job_pipe();
    let args = join(&[String::from("sh"), String::from("-c"), String::from(cmd)]);
    // Plain streams: no terminal, so programs print neither colors nor columns.
    let input = InputFeed::new(Vec::new());
    let errors = create_job_pipe();
    let tid = process::spawn_stage("/System/bin/sh", &args, pipe_id, input.pipe, errors);
    if tid == 0 || tid >= process::STOPPED {
        ipc::pipe_close(errors);
        ipc::pipe_close(pipe_id);
        ipc::pipe_close(input.pipe);
        return String::new();
    }
    let mut output = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        // Look at the program first: what it wrote before its end is then in
        // the pipe. An empty pipe alone does not mean that it has finished.
        let code = process::try_waitpid(tid);
        let ended = code != process::STILL_RUNNING && code != process::STOPPED;
        loop {
            let n = ipc::pipe_read(pipe_id, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            output.extend_from_slice(&buf[..n as usize]);
        }
        loop {
            let n = ipc::pipe_read(errors, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            let show = unsafe { SHOW };
            show(&buf[..n as usize]);
        }
        if ended {
            break;
        }
        process::sleep(2);
    }
    ipc::pipe_close(pipe_id);
    ipc::pipe_close(errors);
    ipc::pipe_close(input.pipe);
    let mut output = String::from_utf8_lossy(&output).into_owned();
    while output.ends_with('\n') {
        output.pop();
    }
    while output.ends_with('\r') {
        output.pop();
    }
    output
}
