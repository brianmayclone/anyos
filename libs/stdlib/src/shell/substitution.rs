//! `$(command)`.

use crate::{ipc, process, String, Vec};
use super::{create_job_pipe, join, InputFeed};

/// Run `cmd` in a shell of its own and return its output without the line
/// ends at the end.
pub fn capture_command_output(cmd: &str) -> String {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return String::new();
    }
    let pipe_id = create_job_pipe();
    let args = join(&[String::from("sh"), String::from("-c"), String::from(cmd)]);
    // Plain streams: no terminal, so programs print neither colors nor columns.
    let input = InputFeed::new(Vec::new());
    let tid = process::spawn_streams("/System/bin/sh", &args, pipe_id, input.pipe);
    if tid == 0 || tid >= process::STOPPED {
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
        if ended {
            break;
        }
        process::sleep(2);
    }
    ipc::pipe_close(pipe_id);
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
