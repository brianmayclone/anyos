//! Starting programs with pipes.

use crate::shell_line::{split_pipe_segments, Redirect};
use crate::{format, ipc, process, String, Vec};
use super::{expand_args, join, resolve_cmd_path, FileOutput};

/// Result of spawning a pipeline.
pub struct PipelineResult {
    /// TID of the last process in the pipeline.
    pub last_tid: u32,
    /// Display pipe ID — drain this to get the combined stdout output.
    pub display_pipe: u32,
    /// Intermediate pipe IDs (must be closed when the pipeline exits).
    pub extra_pipes: Vec<u32>,
    /// Input of the first command. Call `pump` while the pipeline runs.
    pub input: InputFeed,
}

/// Starts a program for a shell. `file_input` says that `stdin` is an
/// `InputFeed`. Bytes for a file arrive unchanged, while questions and errors
/// of the program stay visible. args includes argv[0].
pub fn spawn_job(
    path: &str,
    args: &str,
    stdout: u32,
    stdin: u32,
    file_input: bool,
    redirect: Option<Redirect>,
) -> (u32, Option<FileOutput>) {
    if file_input {
        // A PTY would show the text and change it.
        return (process::spawn_streams(path, args, stdout, stdin), FileOutput::all(redirect, stdout));
    }
    if stdin == 0 {
        return (process::spawn_piped_full(path, args, stdout, stdin), FileOutput::all(redirect, stdout));
    }
    let Some(redirect) = redirect else {
        return (process::spawn_piped_full(path, args, stdout, stdin), None);
    };
    let pipe = create_job_pipe();
    let fd = if redirect.errors { 2 } else { 1 };
    let output = FileOutput { redirect, pipe, own_pipe: true };
    (process::spawn_redirected(path, args, stdout, stdin, fd, pipe), Some(output))
}

/// Allocate a pipe for one command, unique across shell instances and panes.
/// Creating a named pipe replaces any existing pipe with the same name.
pub fn create_job_pipe() -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    ipc::pipe_create(&format!("sh:job:{}:{}", process::getpid(), seq))
}

/// Execute `cmd1 | cmd2 | ... | cmdN`.
///
/// Creates N named pipes, spawns all processes with stdin/stdout wired up,
/// and returns a [`PipelineResult`] with the display pipe and extra pipes to
/// clean up.  Returns `None` if any command fails to spawn (pipes are closed).
///
/// `input` comes from `< file` and goes to the first command.
///
/// `pipe_counter` still tracks allocated pipes for callers. Names are process-wide.
pub fn run_pipeline(
    line: &str,
    cwd: &str,
    pipe_counter: &mut u32,
    input: Option<Vec<u8>>,
) -> Option<PipelineResult> {
    run_pipeline_err(line, cwd, pipe_counter, input).ok()
}

/// Like [`run_pipeline`] but returns the name of the failed command on error.
pub fn run_pipeline_err(
    line: &str,
    cwd: &str,
    pipe_counter: &mut u32,
    input: Option<Vec<u8>>,
) -> Result<PipelineResult, String> {
    let segments: Vec<&str> = split_pipe_segments(line);
    if segments.len() < 2 {
        return Err(String::from("pipeline"));
    }

    let n = segments.len();
    let mut pipes: Vec<u32> = Vec::new();
    for _ in 0..n {
        *pipe_counter = pipe_counter.wrapping_add(1);
        pipes.push(create_job_pipe());
    }
    // Stage 0 has no upstream. Without a file its input is empty and already
    // finished, so readers see EOF instead of blocking forever.
    *pipe_counter = pipe_counter.wrapping_add(1);
    let input = InputFeed::new(input.unwrap_or_default());
    let first_stdin = input.pipe;

    let display_pipe = pipes[n - 1];
    let mut last_tid = 0u32;

    for (i, segment) in segments.iter().enumerate() {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let mut parts = segment.splitn(2, ' ');
        let cmd = parts.next().unwrap_or("").trim();
        let raw_args = parts.next().unwrap_or("").trim();
        if cmd.is_empty() {
            continue;
        }

        let mut arg_tokens = expand_args(raw_args, cwd);

        // Shell builtins that only produce output (echo, pwd) can feed a
        // pipeline: write their output into this stage's pipe and mark it
        // finished. (The last stage is spawned normally.)
        if i + 1 < n {
            if let Some(text) = builtin_pipe_output(cmd, &arg_tokens, cwd) {
                ipc::pipe_write(pipes[i], text.as_bytes());
                ipc::pipe_set_eof(pipes[i]);
                continue;
            }
        }

        // Inject cwd for bare `ls`
        if cmd == "ls" {
            if arg_tokens.is_empty() {
                arg_tokens.push(String::from("--color"));
                arg_tokens.push(String::from(cwd));
            } else if arg_tokens.iter().all(|t| t.starts_with('-')) {
                arg_tokens.insert(0, String::from("--color"));
                arg_tokens.push(String::from(cwd));
            } else {
                arg_tokens.insert(0, String::from("--color"));
            }
        }

        let path = resolve_cmd_path(cmd, cwd);
        let quoted_args = join(&arg_tokens);
        let full_args = if quoted_args.is_empty() {
            String::from(cmd)
        } else {
            format!("{} {}", cmd, quoted_args)
        };

        let stdin_pipe = if i > 0 { pipes[i - 1] } else { first_stdin };
        let stdout_pipe = pipes[i];

        // Plain byte streams (no PTY): a PTY would echo the upstream data
        // back into this stage's output and translate "\n" to "\r\n".
        let tid = process::spawn_streams(&path, &full_args, stdout_pipe, stdin_pipe);
        if tid == u32::MAX {
            for &p in &pipes {
                ipc::pipe_close(p);
            }
            ipc::pipe_close(first_stdin);
            return Err(String::from(cmd));
        }
        last_tid = tid;
    }

    if last_tid == 0 {
        // Nothing was spawned (e.g. only builtins / empty segments).
        for &p in &pipes {
            ipc::pipe_close(p);
        }
        ipc::pipe_close(first_stdin);
        return Err(String::from("pipeline"));
    }

    let mut extra_pipes: Vec<u32> = pipes[..n - 1].to_vec();
    extra_pipes.push(first_stdin);
    Ok(PipelineResult {
        last_tid,
        display_pipe,
        extra_pipes,
        input,
    })
}

/// Output of an output-only shell builtin used as a non-final pipeline stage.
/// Returns `None` for anything that is not such a builtin.
fn builtin_pipe_output(cmd: &str, args: &[String], cwd: &str) -> Option<String> {
    match cmd {
        "echo" => {
            let (no_newline, rest) = match args.first() {
                Some(a) if a == "-n" => (true, &args[1..]),
                _ => (false, args),
            };
            let mut out = String::new();
            for (i, a) in rest.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(a);
            }
            if !no_newline {
                out.push('\n');
            }
            Some(out)
        }
        "pwd" => {
            let mut out = String::from(cwd);
            out.push('\n');
            Some(out)
        }
        _ => None,
    }
}

/// Input for a program that comes from a file (`< file`) or from the command
/// line (`<< END`). It takes more than fits into a pipe and ends properly. The
/// program needs plain streams (`process::spawn_streams`): a PTY would show
/// the text and change it.
pub struct InputFeed {
    pub pipe: u32,
    data: Vec<u8>,
    sent: usize,
}

impl InputFeed {
    /// Creates the pipe. The caller closes it when the program has ended.
    pub fn new(data: Vec<u8>) -> InputFeed {
        let mut feed = InputFeed { pipe: create_job_pipe(), data, sent: 0 };
        feed.pump();
        feed
    }

    /// Passes on what fits. Call it again while the program runs.
    pub fn pump(&mut self) {
        // The kernel takes a part of this size whole or not at all.
        const PART: usize = 32 * 1024;
        while self.sent < self.data.len() {
            let end = self.data.len().min(self.sent + PART);
            let n = ipc::pipe_write(self.pipe, &self.data[self.sent..end]);
            if n == 0 || n == u32::MAX {
                return;
            }
            self.sent += n as usize;
        }
        if self.sent != usize::MAX {
            ipc::pipe_set_eof(self.pipe);
            self.data = Vec::new();
            self.sent = usize::MAX;
        }
    }
}

/// Returns true if `line` contains an unquoted `|` character.
pub fn has_pipe(line: &str) -> bool {
    split_pipe_segments(line).len() > 1
}
