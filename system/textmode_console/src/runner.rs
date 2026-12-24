//! External process execution: single commands and pipelines.
//!
//! Both [`run_external`] and [`run_pipeline`] follow the same pump loop:
//!
//! 1. Spawn the child process with a named IPC pipe for stdout.
//! 2. Pump bytes from the pipe to the console (or a redirect target).
//! 3. Check for Ctrl+C — kill the child and drain remaining output.
//! 4. Check whether the child has exited; if so, drain and break.
//! 5. Sleep briefly before the next iteration.
//!
//! After every external command the terminal mode is reset via
//! `sys::con_set_mode(0)` so that a crashed application cannot leave the
//! console in a broken state (e.g. cursor hidden, auto-scroll off).

use anyos_std::format;
use anyos_std::shell::{self, Redirect};
use anyos_std::String;
use anyos_std::{ipc, process, sys};

use crate::io::println;

// ─── Single command ───────────────────────────────────────────────────────────

/// Spawn `path` with `full_args`, pump its stdout to the console (or
/// `redirect`), and wait for it to exit.
///
/// - `redirect`: when `Some`, stdout bytes go to the redirect target instead
///   of the console.
/// - `stdin_data`: when `Some`, these bytes are written to the child's stdin
///   pipe (implements `<` input redirection).
/// - `pipe_counter`: monotonically-increasing counter used to generate unique
///   pipe names; updated in place.
pub fn run_external(
    path: &str,
    full_args: &str,
    redirect: Option<Redirect>,
    stdin_data: Option<String>,
    pipe_counter: &mut u32,
) -> u32 {
    let pipe_name = format!("tc:{}", *pipe_counter);
    *pipe_counter = pipe_counter.wrapping_add(1);
    let stdout_pipe = ipc::pipe_create(&pipe_name);
    if stdout_pipe == 0 || stdout_pipe == u32::MAX {
        let msg = format!("{}: failed to create output pipe", path);
        println(&msg);
        return 1;
    }

    let stdin_name = format!("tc:in:{}", *pipe_counter);
    *pipe_counter = pipe_counter.wrapping_add(1);
    let stdin_pipe = ipc::pipe_create(&stdin_name);

    let tid = process::spawn_piped_full(path, full_args, stdout_pipe, stdin_pipe);
    if tid == u32::MAX {
        ipc::pipe_close(stdout_pipe);
        ipc::pipe_close(stdin_pipe);
        let cmd = path.rsplit('/').next().unwrap_or(path);
        let msg = format!("{}: command not found", cmd);
        println(&msg);
        return 127;
    }

    let (cols, rows) = sys::con_get_size();
    ipc::pty_set_winsize(stdin_pipe, cols as u16, rows as u16);
    // Keys go to the program unless its input is a file.
    let keys = if stdin_data.is_some() { 0 } else { stdin_pipe };

    // Feed stdin data for input redirection (`< file`).
    if let Some(data) = stdin_data {
        ipc::pipe_write(stdin_pipe, data.as_bytes());
    }

    let status = pump_pipe(stdout_pipe, keys, tid, redirect);

    ipc::pipe_close(stdout_pipe);
    ipc::pipe_close(stdin_pipe);
    sys::con_set_mode(0);
    status
}

// ─── Pipeline ────────────────────────────────────────────────────────────────

/// Run a shell pipeline (`cmd1 | cmd2 | …`) and pump the final stage's output
/// to the console (or `redirect`).
pub fn run_pipeline(
    line: &str,
    cwd: &str,
    redirect: Option<Redirect>,
    pipe_counter: &mut u32,
) -> u32 {
    let result = match shell::run_pipeline(line, cwd, pipe_counter) {
        Some(r) => r,
        None => {
            println("pipeline: command not found");
            return 127;
        }
    };

    let status = pump_pipe(result.display_pipe, 0, result.last_tid, redirect);

    ipc::pipe_close(result.display_pipe);
    for p in result.extra_pipes {
        ipc::pipe_close(p);
    }
    sys::con_set_mode(0);
    status
}

// ─── Terminal size sync ───────────────────────────────────────────────────────

/// Re-read the console dimensions from the kernel and update `$COLUMNS` /
/// `$LINES`.  Should be called after every external command because the user
/// may have run the `mode` built-in to resize the terminal.
pub fn sync_term_size() {
    use anyos_std::env;
    use anyos_std::format;
    let (cols, rows) = sys::con_get_size();
    if cols > 0 && rows > 0 {
        env::set("COLUMNS", &format!("{}", cols));
        env::set("LINES", &format!("{}", rows));
    }
}

// ─── Internal pump helper ────────────────────────────────────────────────────

/// Read all output from `pipe` and write it to the console (or `redirect`),
/// handling Ctrl+C and process exit.
fn pump_pipe(pipe: u32, keys: u32, tid: u32, redirect: Option<Redirect>) -> u32 {
    let mut redirect = redirect;
    let mut buf = [0u8; 4096];
    // Bytes of a character whose rest is still missing.
    let mut kept = 0;

    loop {
        // Drain all currently available bytes.
        loop {
            let n = ipc::pipe_read(pipe, &mut buf[kept..]);
            if n == 0 || n == u32::MAX {
                break;
            }
            kept = write_output(&mut buf, kept + n as usize, &mut redirect);
        }

        // Ctrl+C: kill child, drain remaining output, stop.
        let key = sys::con_poll_key();
        if key == 0x03 && !ipc::pty_takes_interrupt(keys) {
            process::kill(tid);
            sys::con_write("\n^C\n");
            drain_pipe(pipe, &mut redirect, &mut buf, kept);
            return 130;
        }

        if keys != 0 && key != 0 {
            ipc::pipe_write(keys, anyos_std::keys::encode(key, &mut [0; 8]));
        }

        // Child has exited: drain remaining output and stop.
        let child_status = process::try_waitpid(tid);
        if child_status != process::STILL_RUNNING {
            drain_pipe(pipe, &mut redirect, &mut buf, kept);
            return child_status;
        }

        process::sleep(10);
    }
}

/// Write `buf[..len]` to the console or the redirect target. A character that
/// is not complete yet moves to the start of `buf`; returns its length.
fn write_output(buf: &mut [u8], len: usize, redirect: &mut Option<Redirect>) -> usize {
    let mut at = 0;
    while at < len {
        let (valid, skip) = match core::str::from_utf8(&buf[at..len]) {
            Ok(text) => (text.len(), 0),
            Err(error) => (error.valid_up_to(), error.error_len().unwrap_or(0)),
        };
        if let Ok(text) = core::str::from_utf8(&buf[at..at + valid]) {
            match redirect {
                Some(ref mut r) => shell::write_redirect(r, text),
                None => {
                    sys::con_write(text);
                }
            }
        }
        at += valid + skip;
        if skip == 0 {
            break;
        }
    }
    buf.copy_within(at..len, 0);
    len - at
}

/// Read and forward all remaining bytes from `pipe`.
fn drain_pipe(pipe: u32, redirect: &mut Option<Redirect>, buf: &mut [u8], mut kept: usize) {
    loop {
        let n = ipc::pipe_read(pipe, &mut buf[kept..]);
        if n == 0 || n == u32::MAX {
            break;
        }
        kept = write_output(buf, kept + n as usize, redirect);
    }
}
