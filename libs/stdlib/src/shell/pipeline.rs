//! Starting programs with pipes.

use crate::shell_line::{split_pipe_segments, Redirect};
use crate::{format, ipc, process, String, Vec};
use super::redirect::{open_redirect, parse_stage, write_redirect};
use super::{expand_command, join, program, resolve_cmd_path, FileOutput};

/// Background commands cannot depend on the shell pumping stdin while
/// another command is running. Keep their source open until spawn. Pipelines
/// still run in the foreground and use their usual input feed.
pub fn open_job_files(
    background: bool, line: &str, input: &mut Option<super::InputRedirect>, redirect: &mut Option<Redirect>,
) -> Result<Option<crate::fs::File>, String> {
    let source = if background && !has_pipe(line) {
        input.take().map(|from| crate::fs::File::open(&from.source).map_err(|_| from.source)).transpose()?
    } else {
        None
    };
    open_redirect(redirect)?;
    Ok(source)
}

/// Give the child its own references before the shell releases the files.
pub fn spawn_background(
    path: &str, args: &str, mut redirect: Option<Redirect>, input: Option<crate::fs::File>,
) -> u32 {
    if input.is_none() && redirect.is_none() {
        return process::spawn(path, args);
    }
    let slot = match input.as_ref() {
        Some(file) if file.fd() < 0xffff => file.fd() + 1,
        Some(_) => return u32::MAX,
        None => 0,
    };
    let [output, errors] = redirect.as_mut().map_or([None; 2], Redirect::descriptors);
    process::spawn_files(path, args, u32::MAX, slot, output, errors, false)
}

/// Result of spawning a pipeline.
pub struct PipelineResult {
    /// TID of the last process in the pipeline.
    pub last_tid: u32,
    /// The processes before it. Ctrl+C ends them too.
    pub others: Vec<u32>,
    /// Display pipe ID: the output of the last process and the errors of all.
    pub display_pipe: u32,
    /// The errors of all programs if they are kept apart, otherwise 0.
    pub errors_pipe: u32,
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
    let Some(mut redirect) = redirect else {
        // A PTY would show the text of a file and change it.
        let start = if file_input { process::spawn_streams } else { process::spawn_piped_full };
        return (start(path, args, stdout, stdin), None);
    };
    if file_input || redirect.other.is_some() {
        return (spawn_into_files(path, args, stdout, stdin, file_input, &mut redirect, 0), None);
    }
    let pipe = create_job_pipe();
    let fd = match (redirect.errors, redirect.both) {
        (_, true) => 3,
        (true, _) => 2,
        _ => 1,
    };
    let output = FileOutput { redirect, pipe };
    (process::spawn_redirected(path, args, stdout, stdin, fd, pipe), Some(output))
}

/// Starts a program that keeps the input and output of this one, except for the
/// files of `redirect`.
pub fn spawn_here(path: &str, args: &str, redirect: Option<&mut Redirect>) -> u32 {
    match redirect {
        Some(redirect) => {
            let [output, errors] = redirect.descriptors();
            process::spawn_files(path, args, u32::MAX, 0, output, errors, false)
        }
        None => process::spawn_here(path, args),
    }
}

/// The program writes into the files of `redirect` itself. What has no file
/// goes to `stdout`, or errors to `shown` unless it is 0.
fn spawn_into_files(
    path: &str, args: &str, stdout: u32, stdin: u32, streams: bool, redirect: &mut Redirect, shown: u32,
) -> u32 {
    let [output, errors] = redirect.descriptors();
    process::spawn_files_shown(path, args, stdout, stdin, output, errors, streams, shown)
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
/// `input` comes from `< file` and goes to the first command. Each command
/// has its own `>` and `2>`.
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

/// Why a pipeline did not start
pub enum PipelineError {
    /// There is no such command.
    Command(String),
    /// This file of a `>` or `2>` cannot be written.
    File(String),
}

/// Like [`run_pipeline`] but says what failed.
pub fn run_pipeline_err(
    line: &str,
    cwd: &str,
    pipe_counter: &mut u32,
    input: Option<Vec<u8>>,
) -> Result<PipelineResult, PipelineError> {
    start(line, cwd, pipe_counter, input, false)
}

/// Like [`run_pipeline`] for a shell whose own output and errors can go to
/// different places. The caller reads and closes `errors_pipe` too.
pub fn run_pipeline_apart(
    line: &str,
    cwd: &str,
    pipe_counter: &mut u32,
    input: Option<Vec<u8>>,
) -> Option<PipelineResult> {
    start(line, cwd, pipe_counter, input, true).ok()
}

fn start(
    line: &str,
    cwd: &str,
    pipe_counter: &mut u32,
    input: Option<Vec<u8>>,
    apart: bool,
) -> Result<PipelineResult, PipelineError> {
    let segments: Vec<&str> = split_pipe_segments(line);
    if segments.len() < 2 {
        return Err(PipelineError::Command(String::from("pipeline")));
    }
    // All files are there before the first command runs.
    let mut stages = Vec::new();
    for segment in segments {
        let (command, mut redirect, outputs) = parse_stage(segment, cwd);
        open_redirect(&mut redirect).map_err(PipelineError::File)?;
        stages.push((command, redirect, outputs));
    }

    let n = stages.len();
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
    let errors_pipe = if apart { create_job_pipe() } else { 0 };
    let shown = if apart { errors_pipe } else { display_pipe };
    let mut last_tid = 0u32;
    let mut others = Vec::new();

    for (i, (segment, mut redirect, outputs)) in stages.into_iter().enumerate() {
        let segment = segment.trim();
        if segment.is_empty() {
            continue;
        }
        let (cmd, mut arg_tokens) = expand_command(segment, cwd);
        let cmd = cmd.as_str();
        if cmd.is_empty() {
            continue;
        }

        // Shell builtins that only produce output (echo, pwd) can feed a
        // pipeline: write their output into this stage's pipe and mark it
        // finished. (The last stage is spawned normally.)
        if i + 1 < n {
            if let Some(text) = builtin_pipe_output(cmd, &arg_tokens, cwd) {
                match redirect.as_mut().filter(|redirect| !redirect.errors) {
                    Some(redirect) => write_redirect(redirect, text),
                    None => {
                        let target = if outputs.output_shown { shown } else { pipes[i] };
                        ipc::pipe_write(target, text.as_bytes());
                    }
                }
                ipc::pipe_set_eof(pipes[i]);
                continue;
            }
        }

        // Inject cwd for bare `ls`
        if cmd == "ls" && arg_tokens.iter().all(|t| t.starts_with('-')) {
            arg_tokens.push(String::from(cwd));
        }

        let path = resolve_cmd_path(cmd, cwd);
        let quoted_args = join(&arg_tokens);
        let name = join(&[String::from(cmd)]);
        let full_args = if quoted_args.is_empty() {
            name
        } else {
            format!("{} {}", name, quoted_args)
        };
        let (path, full_args) = program(path, full_args);

        let stdin_pipe = if i > 0 { pipes[i - 1] } else { first_stdin };
        let stdout_pipe = if outputs.output_shown { shown } else { pipes[i] };

        // Plain byte streams (no PTY): a PTY would echo the upstream data
        // back into this stage's output and translate "\n" to "\r\n".
        // The next command reads the output only, errors are for the user.
        let errors = if (apart || i + 1 < n) && !outputs.errors_on { shown } else { 0 };
        let tid = match &mut redirect {
            Some(redirect) => spawn_into_files(&path, &full_args, stdout_pipe, stdin_pipe, true, redirect, errors),
            None if errors != 0 => process::spawn_stage(&path, &full_args, stdout_pipe, stdin_pipe, errors),
            None => process::spawn_streams(&path, &full_args, stdout_pipe, stdin_pipe),
        };
        if tid == u32::MAX {
            if last_tid != 0 {
                others.push(last_tid);
            }
            others.iter().for_each(|&tid| drop(process::kill(tid)));
            for &p in &pipes {
                ipc::pipe_close(p);
            }
            ipc::pipe_close(first_stdin);
            ipc::pipe_close(errors_pipe);
            return Err(PipelineError::Command(String::from(cmd)));
        }
        if stdout_pipe != pipes[i] {
            ipc::pipe_set_eof(pipes[i]);
        }
        if last_tid != 0 {
            others.push(last_tid);
        }
        last_tid = tid;
    }

    if last_tid == 0 {
        // Nothing was spawned (e.g. only builtins / empty segments).
        for &p in &pipes {
            ipc::pipe_close(p);
        }
        ipc::pipe_close(first_stdin);
        ipc::pipe_close(errors_pipe);
        return Err(PipelineError::Command(String::from("pipeline")));
    }

    let mut extra_pipes: Vec<u32> = pipes[..n - 1].to_vec();
    extra_pipes.push(first_stdin);
    Ok(PipelineResult {
        last_tid,
        others,
        display_pipe,
        errors_pipe,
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
