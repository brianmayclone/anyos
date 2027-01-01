//! Pipe-based anyOS command shell. Reuse the native shell interpreter without
//! creating a graphical terminal or persisting batch commands in user history.
#![no_std]
#![no_main]

/// Like those of the standard library, for a view behind a pipe as well.
macro_rules! println {
    ($($arg:tt)*) => { terminal::show(1, format!("{}\n", format_args!($($arg)*)).as_bytes()) };
}
macro_rules! eprintln {
    ($($arg:tt)*) => { terminal::show(2, format!("{}\n", format_args!($($arg)*)).as_bytes()) };
}

mod terminal;

use anyos_std::{args, format, fs, ipc, process, shell, String, Vec};
use libshellcommon::{
    interpreter::{self, ShellAction, ShellOutput, ShellState},
    LogicalOp, ScriptControl, ScriptError, ScriptExecResult, ScriptExecutor, ShellStmt,
};

anyos_std::entry!(main);

fn cwd() -> String {
    let mut buf = [0; 512];
    let len = fs::getcwd(&mut buf) as usize;
    buf.get(..len)
        .and_then(|b| core::str::from_utf8(b).ok())
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .into()
}

// The graphical shell prefixes each submission with a line break. A stream
// already has line boundaries, so omit just that initial separator.
struct Output(bool);
impl ShellOutput for Output {
    fn write_str(&mut self, s: &str) {
        self.0 = false;
        terminal::show(1, s.as_bytes());
    }
    fn write_char(&mut self, ch: char) {
        if self.0 && ch == '\n' {
            self.0 = false;
            return;
        }
        self.write_str(ch.encode_utf8(&mut [0; 4]));
    }
}

fn relay(
    tid: u32,
    pipe: u32,
    errors: u32,
    stdin: u32,
    mut input: Option<shell::InputFeed>,
    mut output: Option<shell::FileOutput>,
) -> u32 {
    // Only pipes, no terminal that completes the line ends
    let plain = input.is_some();
    let mut buf = [0u8; 4096];
    let mut exit = None;
    // After the end of the program, others can still write into its pipe.
    let mut left = shell::PIPE_ROOM;
    loop {
        if exit.is_none() {
            terminal::forward(tid, stdin);
            if let Some(input) = &mut input {
                input.pump();
            }
        }
        if exit.is_none() {
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING && code != process::STOPPED {
                exit = Some(code);
            }
        }
        if let Some(output) = &mut output {
            output.save(exit.is_some());
        }
        if errors != 0 {
            relay_errors(errors);
        }
        let count = if left == 0 { 0 } else { ipc::pipe_read(pipe, &mut buf) };
        if exit.is_some() {
            left = left.saturating_sub(count as usize);
        }
        if count == 0 || count == u32::MAX {
            if let Some(code) = exit {
                let saved = output.take().map_or(Ok(()), shell::FileOutput::finish);
                ipc::pipe_close(pipe);
                if errors != 0 {
                    ipc::pipe_close(errors);
                }
                return match saved {
                    Ok(()) => code,
                    Err(message) => {
                        eprintln!("sh: {}", message);
                        code.max(1)
                    }
                };
            }
            process::sleep(5);
            continue;
        }
        if plain {
            terminal::show(1, &buf[..count as usize]);
        } else {
            terminal::pass_on(&buf[..count as usize]);
        }
    }
}

/// Passes on what is there now, so that others who still write do not hold up
/// the shell.
fn relay_errors(pipe: u32) {
    let mut buf = [0u8; 4096];
    let mut left = shell::PIPE_ROOM;
    while left != 0 {
        let count = ipc::pipe_read(pipe, &mut buf);
        if count == 0 || count == u32::MAX {
            return;
        }
        terminal::show(2, &buf[..count as usize]);
        left = left.saturating_sub(count as usize);
    }
}

fn foreground(
    path: &str,
    args: &str,
    mut redirect: Option<shell::Redirect>,
    input: Option<Vec<u8>>,
) -> u32 {
    if args.len() >= process::ARGS_MAX {
        eprintln!("sh: command line too long");
        return 126;
    }
    if input.is_none() && !terminal::active() {
        // The program talks to our terminal or pipes itself, so it can also
        // ask for a password.
        let tid = shell::spawn_here(path, args, redirect.as_mut());
        if tid == 0 || tid >= process::STOPPED {
            eprintln!("sh: cannot start {}", path);
            return 127;
        }
        loop {
            let code = process::try_waitpid(tid);
            if code != process::STILL_RUNNING && code != process::STOPPED {
                return match redirect.as_mut().map_or(Ok(()), shell::finish_redirect) {
                    Ok(()) => code,
                    Err(message) => {
                        eprintln!("sh: {}", message);
                        code.max(1)
                    }
                };
            }
            process::sleep(5);
        }
    }
    let pipe = ipc::pipe_create(&format!("sh:out:{}", process::getpid()));
    if pipe == 0 || pipe == u32::MAX {
        return 1;
    }
    let mut stdin = 0;
    let input = input.map(shell::InputFeed::new);
    if let Some(input) = &input {
        stdin = input.pipe;
    } else if terminal::active() {
        stdin = ipc::pipe_create(&format!("sh:in:{}", process::getpid()));
    }
    let keys = if input.is_some() || !terminal::active() { 0 } else { stdin };
    let (tid, output) = shell::spawn_job(path, args, pipe, stdin, input.is_some(), redirect);
    let status = if tid == 0 || tid >= process::STOPPED {
        ipc::pipe_close(pipe);
        println!("sh: cannot start {}", path);
        127
    } else {
        terminal::fit(stdin);
        relay(tid, pipe, 0, keys, input, output)
    };
    if stdin != 0 {
        ipc::pipe_close(stdin);
    }
    status
}

fn command(state: &mut ShellState, raw_line: &str) -> u32 {
    // Builtins run here. The interpreter needs the original job marker for external commands.
    let (line, _) = shell::split_background(raw_line);
    if line.is_empty() || line.starts_with('#') {
        return 0;
    }
    if let Some(status) = libshellcommon::test_command::run(line, &state.cwd, &mut |message| eprintln!("{}", message)) {
        return status;
    }
    if let Some((name, value)) = shell::assignment(line) {
        anyos_std::env::set(&name, &value);
        return 0;
    }
    if let Some(value) = line.strip_prefix("exit ") {
        process::exit(value.trim().parse().unwrap_or(2));
    }
    if let Some(args) = line.strip_prefix("exec ") {
        let tokens = shell::tokenize(args);
        let Some(cmd) = tokens.first() else { return 2 };
        let path = shell::resolve_cmd_path(cmd, &state.cwd);
        let (path, args) = shell::program(path, shell::join(&tokens));
        process::exit(foreground(&path, &args, None, None));
    }
    if line == "cd" || line.starts_with("cd ") {
        let args = shell::expand_args(&line[2..], &state.cwd);
        let dir = args.first().cloned().unwrap_or_else(shell::home_folder);
        if args.len() > 1 || fs::chdir(&dir) != 0 {
            println!("sh: cannot change directory to {}", dir);
            return 1;
        }
        state.cwd = cwd();
        anyos_std::env::set("PWD", &state.cwd);
        return 0;
    }
    state
        .pending_chain
        .push((interpreter::LogicalOp::None, String::from(raw_line)));
    let actions = state.resume_pending_chain(&mut Output(true), &mut terminal::Screen);
    let mut status = 0;
    for action in actions {
        status = match action {
            ShellAction::Done => !state.chain_last_success as u32,
            ShellAction::Exit => process::exit(0),
            ShellAction::RunForeground {
                path,
                args,
                redirect,
                input_data,
                ..
            } => foreground(&path, &args, redirect, input_data),
            ShellAction::RunPipeline { line, input_data } => {
                let Some(p) = shell::run_pipeline_apart(&line, &state.cwd, &mut state.pipe_counter, input_data)
                else {
                    return 1;
                };
                let code = relay(p.last_tid, p.display_pipe, p.errors_pipe, 0, Some(p.input), None);
                for pipe in p.extra_pipes {
                    ipc::pipe_close(pipe);
                }
                code
            }
            ShellAction::RunBackground {
                path,
                args,
                command,
                redirect,
                input,
            } => {
                let tid = anyos_std::shell::spawn_background(&path, &args, redirect, input);
                if tid == 0 || tid >= process::STOPPED {
                    127
                } else {
                    state.add_bg_job(tid, &command);
                    0
                }
            }
            ShellAction::PromptPassword { username } => {
                // su asks itself, over the prompt that is already there.
                terminal::pass_on(b"\r");
                foreground("/System/bin/su", &format!("su {}", username), None, None)
            }
            ShellAction::Reboot | ShellAction::Shutdown => {
                process::request_power_off(matches!(action, ShellAction::Reboot));
                eprintln!("sh: not permitted");
                1
            }
        };
    }
    status
}

/// Runs one command. The next one finds the result in `$?`.
fn step(state: &mut ShellState, line: &str) -> u32 {
    let status = command(state, line);
    anyos_std::env::set("?", &format!("{}", status));
    status
}

fn run(state: &mut ShellState, line: &str) -> u32 {
    let Some(chain) = libshellcommon::split_logical_operators(line) else {
        return step(state, line.trim());
    };
    let mut status = 0;
    for (op, cmd) in chain {
        if (op == LogicalOp::And && status != 0) || (op == LogicalOp::Or && status == 0) {
            continue;
        }
        status = step(state, cmd.trim());
    }
    status
}

struct Script<'a>(&'a mut ShellState);

impl ScriptExecutor for Script<'_> {
    fn run_command(&mut self, line: &str) -> ScriptExecResult {
        let line = line.trim();
        libshellcommon::control_command(line, &self.0.cwd, &mut |message| eprintln!("{}", message))
            .unwrap_or_else(|| ScriptExecResult { status: run(self.0, line), control: ScriptControl::None })
    }
    fn set_var(&mut self, name: &str, value: &str) {
        anyos_std::env::set(name, value);
    }
    fn expand_words(&mut self, words: &str) -> Vec<String> {
        shell::expand_args(words, &self.0.cwd)
    }
    fn error(&mut self, message: &str) {
        eprintln!("{}", message);
    }
}

fn run_file(state: &mut ShellState, path: &str, args: &[String]) -> u32 {
    let program = libshellcommon::load_shell_script(path, &state.cwd).and_then(|script| {
        libshellcommon::set_script_args(&script.path, args);
        libshellcommon::parse_shell_program(&script.commands)
    });
    run_program(state, program, 127)
}

/// `-c` takes the same as a file: several lines, loops and conditions.
fn run_text(state: &mut ShellState, text: &str) -> u32 {
    let commands = libshellcommon::parse_shell_script(text);
    run_program(state, libshellcommon::parse_shell_program(&commands), 2)
}

fn run_program(state: &mut ShellState, program: Result<Vec<ShellStmt>, ScriptError>, wrong: u32) -> u32 {
    match program {
        Ok(program) => libshellcommon::run_shell_program(&program, &mut Script(state)).status,
        Err(error) => {
            eprintln!("{}", error.message());
            wrong
        }
    }
}

// Decode the outer double-quoted command passed by spawn("sh -lc …").
// Keep inner quoting intact for the shell's regular tokenizer.
fn script(raw: &str) -> String {
    let Some(body) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return raw
            .strip_prefix('\'')
            .and_then(|s| s.strip_suffix('\''))
            .unwrap_or(raw)
            .into();
    };
    let mut chars = body.chars().peekable();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('\\' | '"' | '$' | '`')) {
            result.push(chars.next().unwrap());
        } else {
            result.push(c);
        }
    }
    result
}

fn main() -> u32 {
    let mut args = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args).trim();
    let mut state = ShellState::new();
    state.cwd = cwd();
    state.pipe_counter = process::getpid().wrapping_mul(65536);
    if let Some(line) = raw.strip_prefix("-c ").or_else(|| raw.strip_prefix("-lc ")) {
        return run_text(&mut state, &script(line.trim()));
    }
    if let Some(size) = raw.strip_prefix("-t") {
        return terminal::run(&mut state, size);
    }
    // Without a view around it, such as in a terminal of Linux
    if raw.is_empty() && anyos_std::fs::isatty(0) != 0 && ipc::has_terminal() {
        return terminal::run_here(&mut state);
    }
    if !raw.is_empty() && !raw.starts_with('-') {
        let words = args::tokenize(raw);
        return run_file(&mut state, &words[0], &words[1..]);
    }
    if !matches!(raw, "" | "-i") {
        println!("Usage: sh [FILE [arguments] | -i | -t columns rows | -c command | -lc command]");
        return 2;
    }
    // A foreground child can read the following bytes from the same stdin.
    // Rewind unread file data before running a command. Pipes cannot rewind.
    let mut stat = [0; 4];
    let seekable = fs::fstat(0, &mut stat) == 0 && stat[0] == 0
        && fs::lseek64(0, 0, fs::SEEK_CUR).is_some();
    let mut input = [0u8; 512];
    let capacity = if seekable { input.len() } else { 1 };
    let mut line = Vec::new();
    let mut status = 0;
    loop {
        let n = fs::read(0, &mut input[..capacity]);
        if n == u32::MAX {
            break;
        }
        if n == 0 {
            if raw != "-i" || ipc::has_terminal() {
                break;
            }
            process::sleep(16);
            continue;
        }
        for (index, &c) in input[..n as usize].iter().enumerate() {
            match c {
                b'\r' | b'\n' => {
                    if !line.is_empty() {
                        // Consume both bytes of CRLF in a seekable script.
                        let mut unread = n as usize - index - 1;
                        if seekable && c == b'\r' {
                            if unread == 0 {
                                let mut next = [0];
                                if fs::read(0, &mut next) == 1 && next[0] != b'\n' {
                                    unread = 1;
                                }
                            } else if input[index + 1] == b'\n' {
                                unread -= 1;
                            }
                        }
                        if unread != 0 && fs::lseek64(0, -(unread as i64), fs::SEEK_CUR).is_none() {
                            eprintln!("sh: cannot restore standard input position");
                            return 1;
                        }
                        status = run(&mut state, &String::from_utf8_lossy(&line));
                        line.clear();
                        break;
                    }
                }
                4 => return status,
                8 | 127 => {
                    line.pop();
                }
                _ if line.len() < 16384 => line.push(c),
                _ => {
                    println!("sh: input line too long");
                    return 2;
                }
            }
        }
    }
    if line.is_empty() {
        status
    } else {
        run(&mut state, &String::from_utf8_lossy(&line))
    }
}
