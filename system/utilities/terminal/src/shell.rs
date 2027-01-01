//! The shell of the terminal: input line, chains of commands, pipelines,
//! scripts and jobs. Built-in commands are in `builtins`.

use alloc::string::ToString;
use anyos_std::{String, Vec, format, fs, ipc, process};
use anyos_std::shell::{
    FileOutput, InputFeed, InputRedirect, LogicalOp, Redirect, split_logical_operators,
};
use libshellcommon;
use libterminal::*;

use crate::{app, substitution};
use crate::appearance::{cmd_opacity, cmd_profile, cmd_theme};
use crate::foreground::{ForegroundProcess, LAST_READS, fit, read_child};
use crate::startup::resolve_cmd;
use crate::style::{COLOR_DIM, MAX_SCRIPT_DEPTH};

/// Parse input redirect — delegates to anyos_std::shell.
fn parse_input_redirect(line: &str, cwd: &str) -> (String, Option<InputRedirect>) {
    anyos_std::shell::parse_input_redirect(line, cwd)
}

/// Parse output redirect operators — delegates to anyos_std::shell.
fn parse_redirects(line: &str, cwd: &str) -> (String, Option<Redirect>) {
    anyos_std::shell::parse_redirects(line, cwd)
}

/// Write captured output to redirect target — delegates to anyos_std::shell.
fn write_redirect(redirect: &mut Redirect, data: impl AsRef<[u8]>) {
    anyos_std::shell::write_redirect(redirect, data)
}

/// Tokenize + expand (vars, tildes, globs) — delegates to anyos_std::shell.
fn expand_args(raw: &str, cwd: &str) -> Vec<String> {
    anyos_std::shell::expand_args(raw, cwd)
}

/// Re-join tokens with shell quoting — delegates to anyos_std::shell.
fn shell_join(tokens: &[String]) -> String {
    anyos_std::shell::join(tokens)
}

/// The colours of the active profile for the emulator.
pub(crate) fn palette() -> Palette {
    let profile = &app().active_profile;
    (profile.ansi_colors(), profile.ansi_bright())
}

pub(crate) struct BackgroundJob {
    pub(crate) job_id: u32,
    pub(crate) tid: u32,
    pub(crate) command: String,
    pub(crate) finished: bool,
    pub(crate) exit_code: u32,
    pub(crate) stopped: bool,
    /// Stdout pipe (needed to resume as foreground)
    pub(crate) pipe_id: u32,
    /// Stdin pipe (needed to resume as foreground)
    pub(crate) stdin_pipe: u32,
    /// Extra pipes from pipeline
    pub(crate) extra_pipes: Vec<u32>,
    /// The other programs of a pipeline.
    pub(crate) others: Vec<u32>,
    pub(crate) output: Option<FileOutput>,
}

impl BackgroundJob {
    /// The program has ended: save the rest of its output, close its pipes.
    pub(crate) fn finish(&mut self, status: u32) {
        self.finished = true;
        self.exit_code = status;
        if let Some(output) = self.output.take() {
            if output.finish().is_err() {
                self.exit_code = status.max(1);
            }
        }
        for pipe in [self.pipe_id, self.stdin_pipe].into_iter().chain(self.extra_pipes.drain(..)) {
            if pipe != 0 {
                ipc::pipe_close(pipe);
            }
        }
        self.pipe_id = 0;
        self.stdin_pipe = 0;
    }
}

pub(crate) struct Shell {
    pub(crate) line: libshellcommon::InputLine,
    pub(crate) history: libshellcommon::History,
    pub(crate) cwd: String,
    pub(crate) aliases: Vec<(String, String)>,
    pub(crate) bg_jobs: Vec<BackgroundJob>,
    pub(crate) next_job_id: u32,
    /// Monotone counter for unique pipe names (shared with anyos_std::shell::run_pipeline).
    pipe_counter: u32,
    /// When true, submit() skips history push (used by chain execution).
    suppress_history: bool,
    /// Remaining commands from a `&&`/`||`/`;` chain waiting for the current
    /// foreground process to finish before continuing.
    pub(crate) pending_chain: Vec<(LogicalOp, String)>,
    /// What the last command ended with, for `$?`, `&&` and `||`.
    pub(crate) status: u32,
    script_depth: u32,
}

/// The home folder of the account, which cannot create files in `/`.
pub(crate) fn start_folder() -> String {
    let mut buf = [0u8; 256];
    let len = anyos_std::env::get("HOME", &mut buf) as usize;
    let home = buf.get(..len).and_then(|home| core::str::from_utf8(home).ok()).unwrap_or("/");
    String::from(if home.starts_with('/') && fs::read_dir(home).is_ok() { home } else { "/" })
}

impl Shell {
    pub(crate) fn new() -> Self {
        let mut history = libshellcommon::History::new();
        history.load();
        Shell {
            line: libshellcommon::InputLine::new(),
            history,
            cwd: start_folder(),
            aliases: Vec::new(),
            bg_jobs: Vec::new(),
            next_job_id: 1,
            pipe_counter: 0,
            suppress_history: false,
            pending_chain: Vec::new(),
            status: 0,
            script_depth: 0,
        }
    }

    pub(crate) fn prompt(&self) -> String {
        libshellcommon::make_prompt(&self.cwd)
    }

    pub(crate) fn cursor_byte_pos(&self) -> usize {
        self.line.cursor_byte_pos()
    }

    pub(crate) fn char_count(&self) -> usize {
        self.line.char_count()
    }

    pub(crate) fn insert_char(&mut self, c: char) {
        self.line.insert_char(c);
        self.history.reset_index();
    }

    pub(crate) fn backspace(&mut self) {
        self.line.backspace();
    }

    pub(crate) fn history_up(&mut self) {
        if let Some(entry) = self.history.up() {
            let s = String::from(entry);
            self.line.set_text(&s);
        }
    }

    pub(crate) fn history_down(&mut self) {
        match self.history.down() {
            Some(entry) => {
                let s = String::from(entry);
                self.line.set_text(&s);
            }
            None => {
                self.line.clear();
            }
        }
    }

    pub(crate) fn cursor_left(&mut self) {
        self.line.cursor_left();
    }

    pub(crate) fn cursor_right(&mut self) {
        self.line.cursor_right();
    }

    pub(crate) fn cursor_home(&mut self) {
        self.line.cursor_home();
    }

    pub(crate) fn cursor_end(&mut self) {
        self.line.cursor_end();
    }

    pub(crate) fn delete_at_cursor(&mut self) {
        self.line.delete();
    }

    /// Execute command. Returns (should_continue, optional foreground process, optional pending su username).
    pub(crate) fn submit(
        &mut self,
        buf: &mut TerminalBuffer,
        heredoc: Option<Vec<u8>>,
    ) -> (bool, Option<ForegroundProcess>, Option<String>) {
        self.submit_with_newline(buf, heredoc.is_none(), heredoc)
    }

    fn submit_with_newline(
        &mut self,
        buf: &mut TerminalBuffer,
        echo_newline: bool,
        heredoc: Option<Vec<u8>>,
    ) -> (bool, Option<ForegroundProcess>, Option<String>) {
        let raw_line = self.line.text.trim_matches(|c: char| c == ' ').to_string();
        if echo_newline {
            buf.write_char('\n');
        }

        if heredoc.is_none() && !raw_line.is_empty() && !self.suppress_history {
            self.history.push(&raw_line);
            self.history.save();
        }

        self.line.clear();
        self.history.reset_index();

        if raw_line.is_empty() {
            return (true, None, None);
        }

        if !self.enter_folder(&raw_line, buf) {
            return (true, None, None);
        }

        // Check for logical operators (&&, ||, ;)
        // Split and execute sequentially. If an external command is encountered,
        // save the remaining chain in pending_chain and return — poll_fg_processes
        // will resume the chain when the foreground process exits.
        if let Some(chain) = split_logical_operators(&raw_line) {
            self.pending_chain.clear();
            // Feed the full chain into pending_chain and fall through to
            // resume_pending_chain() which will execute the first command.
            self.pending_chain = libshellcommon::keep_blocks_whole(chain);
            return self.resume_pending_chain(buf);
        }

        let before = core::mem::replace(&mut self.status, 0);
        anyos_std::env::set("?", &before.to_string());

        // Expand aliases: replace first word if it matches an alias
        let expanded_line = {
            let first_word = raw_line.split_whitespace().next().unwrap_or("");
            if let Some((_, val)) = self.aliases.iter().find(|(n, _)| n == first_word) {
                let rest = raw_line[first_word.len()..].to_string();
                format!("{}{}", val, rest)
            } else {
                raw_line.clone()
            }
        };

        // Parse input redirect (< file) first, then output redirects
        let (expanded_line, background) = anyos_std::shell::split_background(&expanded_line);
        let (expanded_line, mut input_redir) = parse_input_redirect(expanded_line, &self.cwd);

        // Parse output redirects
        let (line, mut redirect) = parse_redirects(&expanded_line, &self.cwd);
        substitution::show_errors(buf);
        let background_input = match anyos_std::shell::open_job_files(background, &line, &mut input_redir, &mut redirect) {
            Ok(file) => file,
            Err(path) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&anyos_std::i18n::tf("Cannot open {}\n", &[&path]));
                self.status = 1;
                return (true, None, None);
            }
        };

        // If there's an output redirect, enable capture mode for builtins
        if redirect.as_ref().is_some_and(|r| !r.errors) {
            buf.capture = Some(String::new());
        }

        if let Some((key, val)) = anyos_std::shell::assignment(line.trim()) {
            anyos_std::env::set(&key, &val);
            substitution::show_errors(buf);
            if let Some(captured) = buf.capture.take() {
                if let Some(ref mut redir) = redirect {
                    write_redirect(redir, &captured);
                }
            }
            return (true, None, None);
        }

        // If there's an input redirect, read the file and make it available as stdin
        let input_data = match input_redir.map(|ir| (fs::read_to_vec(&ir.source), ir.source)) {
            Some((Ok(data), _)) => Some(data),
            Some((Err(_), path)) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&anyos_std::i18n::tf("Cannot open {}\n", &[&path]));
                self.status = 1;
                return (true, None, None);
            }
            None => heredoc,
        };

        let mut parts = line.splitn(2, ' ');
        let cmd = parts.next().unwrap_or("");
        let cmd_line = line.as_str();

        // POSIX-style expansions: tilde (~) and glob (*, ?, [...]). Once for
        // the whole line, as `$(command)` runs here.
        let mut tokens = anyos_std::shell::expand_line(cmd_line, &self.cwd);
        let command = if tokens.is_empty() { String::new() } else { tokens.remove(0) };
        substitution::show_errors(buf);
        let expanded_args_buf = tokens.join(" ");
        let args = expanded_args_buf.as_str();

        match cmd {
            "help" => self.cmd_help(buf),
            "echo" if !anyos_std::shell::has_pipe(&line) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(args);
                buf.write_char('\n');
            }
            "clear" => buf.clear(),
            "true" => {}
            "false" => {
                self.status = 1;
                return (true, None, None);
            }
            "uname" => {
                buf.current_fg = COLOR_FG;
                buf.write_str(".anyOS v");
                buf.write_str(env!("ANYOS_VERSION"));
                buf.write_str(" x86_64\n");
            }
            "cd" => self.cmd_cd(args, buf),
            "pwd" if !anyos_std::shell::has_pipe(&line) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&self.cwd);
                buf.write_char('\n');
            }
            "set" => self.cmd_set(args, buf),
            "export" => self.cmd_export(args, buf),
            "unset" => self.cmd_unset(args, buf),
            "shift" => {
                let count = tokens
                    .first()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(1);
                if libshellcommon::shift_positional_args(count) != 0 {
                    buf.current_fg = COLOR_FG;
                    buf.write_str(anyos_std::i18n::t("shift: can't shift that many\n"));
                }
            }
            "alias" => self.cmd_alias(args, buf),
            "unalias" => self.cmd_unalias(args, buf),
            "eval" => {
                // Concatenate all args and execute as a command
                let eval_line = args.trim().to_string();
                if !eval_line.is_empty() {
                    // Disable capture temporarily — eval will set up its own
                    buf.capture = None;
                    let saved_input = core::mem::replace(&mut self.line.text, eval_line);
                    let saved_cursor = self.line.cursor;
                    self.line.cursor_end();
                    self.status = before;
                    let (cont, fg, su) = self.submit(buf, None);
                    self.line.text = saved_input;
                    self.line.cursor = saved_cursor;
                    if !cont {
                        return (false, None, None);
                    }
                    if fg.is_some() || su.is_some() {
                        return (cont, fg, su);
                    }
                }
                return (true, None, None);
            }
            // These run in this shell. `sh FILE` is a program of its own, so
            // it can ask for input and be interrupted.
            "source" | "." => {
                if tokens.is_empty() {
                    buf.current_fg = COLOR_FG;
                    buf.write_str(anyos_std::i18n::t("sh: missing script path\n"));
                    self.status = 2;
                    return (true, None, None);
                }
                let script_path = tokens[0].clone();
                let script_args: Vec<String> = tokens[1..].to_vec();
                return self.execute_shell_script(&script_path, &script_args, buf);
            }
            "su" => {
                // Disable capture for su (interactive)
                if let Some(captured) = buf.capture.take() {
                    if let Some(ref mut redir) = redirect {
                        write_redirect(redir, &captured);
                    }
                }
                let pending = self.cmd_su(args, buf);
                if pending.is_some() {
                    return (true, None, pending);
                }
            }
            "jobs" => self.cmd_jobs(buf),
            "fg" => {
                // Bring last background/stopped job to foreground
                if let Some(job) = self.bg_jobs.iter_mut().rev().find(|j| !j.finished) {
                    let tid = job.tid;
                    let cmd = job.command.clone();
                    let was_stopped = job.stopped;
                    let pipe_id = job.pipe_id;
                    let stdin_pipe = job.stdin_pipe;
                    let extra_pipes = job.extra_pipes.clone();
                    let others = job.others.clone();
                    let output = job.output.take();

                    buf.current_fg = COLOR_FG;
                    if !cmd.is_empty() {
                        buf.write_str(&cmd);
                    } else {
                        let fallback = format!("TID {}", tid);
                        buf.write_str(&fallback);
                    }
                    buf.write_char('\n');

                    if was_stopped {
                        // Resume the stopped process with SIGCONT
                        process::send_signal(tid, process::SIGCONT);
                    }
                    // Mark job as done in bg_jobs and re-attach as foreground
                    for job in &mut self.bg_jobs {
                        if job.tid == tid {
                            job.finished = true;
                        }
                    }
                    fit(stdin_pipe, buf);
                    // Always return as ForegroundProcess so the event loop
                    // can handle Ctrl+C / Ctrl+Z while waiting for exit.
                    return (
                        true,
                        Some(ForegroundProcess {
                            filter_progress: false,
                            tid,
                            pipe_id,
                            stdin_pipe,
                            extra_pipes,
                            others,
                            input: None,
                            output,
                            command: cmd,
                        }),
                        None,
                    );
                } else {
                    buf.current_fg = COLOR_FG;
                    buf.write_str(anyos_std::i18n::t("fg: no current job\n"));
                    self.status = 1;
                }
            }
            "bg" => {
                // Resume last stopped job in background
                if let Some(job) = self
                    .bg_jobs
                    .iter_mut()
                    .rev()
                    .find(|j| j.stopped && !j.finished)
                {
                    let tid = job.tid;
                    let job_id = job.job_id;
                    job.stopped = false;
                    process::send_signal(tid, process::SIGCONT);
                    buf.current_fg = COLOR_DIM;
                    let msg = format!("[{}]  {} &\n", job_id, tid);
                    buf.write_str(&msg);
                } else {
                    buf.current_fg = COLOR_FG;
                    buf.write_str(anyos_std::i18n::t("bg: no stopped job\n"));
                    self.status = 1;
                }
            }
            "profile" => cmd_profile(args, buf),
            "theme" => cmd_theme(args, buf),
            "opacity" => cmd_opacity(args, buf),
            "exit" => return (false, None, None),
            "reboot" | "shutdown" | "poweroff" if args.contains("--help") => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&format!("Usage: {}\n", cmd));
            }
            "reboot" => {
                buf.current_fg = COLOR_FG;
                buf.write_str("Rebooting...\n");
                process::reboot();
            }
            "shutdown" | "poweroff" => {
                buf.current_fg = COLOR_FG;
                buf.write_str(anyos_std::i18n::t("Shutting down...\n"));
                process::shutdown();
            }
            _ => {
                // Disable capture for external commands — they use pipe redirect instead
                buf.capture = None;

                // Check for pipeline: "cmd1 | cmd2 | cmd3"
                if anyos_std::shell::has_pipe(&line) {
                    if let Some(fp) = self.execute_pipeline(&line, input_data, buf) {
                        return (true, Some(fp), None);
                    }
                    self.status = 127;
                    return (true, None, None);
                }

                let mut bg_tokens = tokens;
                let mut bg_cmd = command.as_str();
                if bg_cmd.is_empty() {
                    // Only a variable without a value
                    return (true, None, None);
                }

                if libshellcommon::is_shell_script_name(bg_cmd) {
                    bg_tokens.insert(0, String::from(bg_cmd));
                    bg_cmd = "sh";
                }

                // Default args for specific commands (e.g. ls defaults to cwd)
                if bg_tokens.is_empty() {
                    if bg_cmd == "ls" {
                        bg_tokens.push(String::from(self.cwd.as_str()));
                    }
                } else if bg_cmd == "ls" && bg_tokens.iter().all(|t| t.starts_with('-')) {
                    // ls with only flags, no path — append cwd
                    bg_tokens.push(String::from(self.cwd.as_str()));
                }

                // Resolve command path:
                // - Absolute paths (/foo/bar) used as-is
                // - Relative paths (./foo, ../foo) resolved against cwd
                // - Bare names resolved via PATH
                let path = if bg_cmd.starts_with('/') {
                    String::from(bg_cmd)
                } else if bg_cmd.starts_with("./") || bg_cmd.starts_with("../") {
                    let rel = bg_cmd.strip_prefix("./").unwrap_or(bg_cmd);
                    if self.cwd == "/" {
                        format!("/{}", rel)
                    } else {
                        format!("{}/{}", self.cwd, rel)
                    }
                } else {
                    resolve_cmd(bg_cmd, &self.cwd.clone())
                };

                // Build full args string with program name as argv[0],
                // quoting tokens that contain spaces (POSIX-compliant).
                let full_args_buf;
                let name = shell_join(&[String::from(bg_cmd)]);
                let bg_args_quoted = shell_join(&bg_tokens);
                let full_args = if bg_args_quoted.is_empty() {
                    name.as_str()
                } else {
                    full_args_buf = format!("{} {}", name, bg_args_quoted);
                    &full_args_buf
                };
                let (path, full_args) = anyos_std::shell::program(path, String::from(full_args));
                let full_args = full_args.as_str();

                if full_args.len() >= process::ARGS_MAX {
                    buf.current_fg = COLOR_FG;
                    buf.write_str(anyos_std::i18n::t("Command line too long\n"));
                    self.status = 126;
                    return (true, None, None);
                }

                if background {
                    // Only output for a file needs pipes, `poll_session` empties them.
                    let (mut pipe_id, mut stdin_pipe, mut output) = (0, 0, None);
                    let tid = if anyos_std::shell::is_app(&path) {
                        process::launch_app_in(&self.cwd, &path, full_args)
                    } else if background_input.is_some() {
                        anyos_std::shell::spawn_background(&path, full_args, redirect.take(), background_input)
                    } else if redirect.is_some() {
                        pipe_id = anyos_std::shell::create_job_pipe();
                        stdin_pipe = anyos_std::shell::create_job_pipe();
                        let (tid, file) = anyos_std::shell::spawn_job(
                            &path, full_args, pipe_id, stdin_pipe, false, redirect.take(),
                        );
                        output = file;
                        if tid == u32::MAX {
                            ipc::pipe_close(pipe_id);
                            ipc::pipe_close(stdin_pipe);
                        }
                        tid
                    } else {
                        process::spawn(&path, full_args)
                    };
                    if tid == u32::MAX {
                        buf.current_fg = COLOR_FG;
                        buf.write_str(anyos_std::i18n::t("Unknown command: "));
                        self.status = 127;
                        buf.write_str(bg_cmd);
                        buf.write_str("\n");
                    } else if tid != process::LAUNCH_ASKING {
                        let job_id = self.next_job_id;
                        self.next_job_id += 1;
                        self.bg_jobs.push(BackgroundJob {
                            job_id,
                            tid,
                            command: String::from(cmd_line),
                            finished: false,
                            exit_code: 0,
                            stopped: false,
                            pipe_id,
                            stdin_pipe,
                            extra_pipes: Vec::new(),
                            others: Vec::new(),
                            output,
                        });
                        buf.current_fg = COLOR_DIM;
                        let msg = format!("[{}] {}\n", job_id, tid);
                        buf.write_str(&msg);
                    }
                } else if anyos_std::shell::is_app(&path) {
                    // GUI app: launch via sessionhost, return prompt immediately (fire-and-forget)
                    let tid = process::launch_app_in(&self.cwd, &path, full_args);
                    if tid == u32::MAX {
                        buf.current_fg = COLOR_FG;
                        buf.write_str(anyos_std::i18n::t("Unknown command: "));
                        self.status = 127;
                        buf.write_str(bg_cmd);
                        buf.write_str(anyos_std::i18n::t("\nType 'help' for available commands.\n"));
                    }
                } else {
                    // Foreground: capture output via pipe, poll in main loop
                    let pipe_id = anyos_std::shell::create_job_pipe();
                    let input = input_data.map(InputFeed::new);
                    let stdin_pipe = match &input {
                        Some(feed) => feed.pipe,
                        None => anyos_std::shell::create_job_pipe(),
                    };

                    // A split pane can be narrower than the window that created it.
                    anyos_std::env::set("COLUMNS", &buf.cols.to_string());
                    anyos_std::env::set("LINES", &buf.visible_rows.to_string());
                    let progress_args = if redirect.is_none() && buf.capture.is_none() {
                        activity::lxe_args(&path, full_args)
                    } else {
                        None
                    };
                    let full_args = progress_args.as_deref().unwrap_or(full_args);
                    let (tid, output) = anyos_std::shell::spawn_job(
                        &path, full_args, pipe_id, stdin_pipe, input.is_some(), redirect.take(),
                    );
                    if tid == u32::MAX {
                        ipc::pipe_close(pipe_id);
                        ipc::pipe_close(stdin_pipe);
                        buf.current_fg = COLOR_FG;
                        buf.write_str(anyos_std::i18n::t("Unknown command: "));
                        self.status = 127;
                        buf.write_str(bg_cmd);
                        buf.write_str(anyos_std::i18n::t("\nType 'help' for available commands.\n"));
                    } else {
                        fit(stdin_pipe, buf);
                        return (
                            true,
                            Some(ForegroundProcess {
                                filter_progress: progress_args.is_some(),
                                tid,
                                pipe_id,
                                stdin_pipe: if input.is_some() { 0 } else { stdin_pipe },
                                extra_pipes: if input.is_some() { [stdin_pipe].into() } else { Vec::new() },
                                others: Vec::new(),
                                input,
                                output,
                                command: String::from(cmd_line),
                            }),
                            None,
                        );
                    }
                }
            }
        }

        // Report finished background jobs
        for job in &mut self.bg_jobs {
            if !job.finished {
                let status = process::try_waitpid(job.tid);
                if status != process::STILL_RUNNING {
                    job.finish(status);
                    buf.current_fg = COLOR_DIM;
                    let done_str = if status == 0 { "Done" } else { "Exit" };
                    let msg = format!("[{}]  {}  {}\n", job.job_id, done_str, job.command);
                    buf.write_str(&msg);
                }
            }
        }
        self.bg_jobs.retain(|j| !j.finished);

        // Flush capture buffer for builtin commands with redirect
        if let Some(captured) = buf.capture.take() {
            if let Some(ref mut redir) = redirect {
                write_redirect(redir, &captured);
                if let Err(message) = anyos_std::shell::finish_redirect(redir) {
                    buf.write_str(&message);
                    buf.write_str("\n");
                    self.status = 1;
                }
            }
        }

        (true, None, None)
    }

    /// Resume execution of a pending `&&`/`||`/`;` chain.  Drains commands from
    /// `self.pending_chain` until either the chain is exhausted (returns no
    /// foreground process) or an external command needs to run (returns the
    /// `ForegroundProcess`; the remaining chain stays in `pending_chain` for
    /// `poll_fg_processes` to resume later).
    pub(crate) fn resume_pending_chain(
        &mut self,
        buf: &mut TerminalBuffer,
    ) -> (bool, Option<ForegroundProcess>, Option<String>) {
        while !self.pending_chain.is_empty() {
            let (op, cmd_str) = self.pending_chain.remove(0);
            let should_run = match op {
                LogicalOp::None | LogicalOp::Semicolon => true,
                LogicalOp::And => self.status == 0,
                LogicalOp::Or => self.status != 0,
            };
            if !should_run {
                continue;
            }
            let cmd_str = cmd_str.trim().to_string();
            if cmd_str.is_empty() {
                continue;
            }

            // Execute the sub-command directly (not via recursive submit, to
            // avoid polluting the history with partial commands).
            let saved_input = core::mem::replace(&mut self.line.text, cmd_str);
            let saved_cursor = self.line.cursor;
            self.line.cursor_end();
            let raw_line = self.line.text.trim_matches(|c: char| c == ' ').to_string();
            self.line.clear();

            // Run the single command via the main submit code path, but we
            // re-use execute_single_raw which is the part of submit after the
            // chain check.  For simplicity, just do a full submit — but mark
            // that we're inside a chain so it doesn't re-push to history.
            // Instead, we inline the execution directly.
            let result = self.execute_single_command(&raw_line, buf);
            self.line.text = saved_input;
            self.line.cursor = saved_cursor;

            match result {
                (_, Some(fg), su) => {
                    // External process — return it. pending_chain still has the
                    // remaining commands, which poll_fg_processes will resume.
                    return (true, Some(fg), su);
                }
                (false, None, _) => {
                    // exit command
                    self.pending_chain.clear();
                    return (false, None, None);
                }
                (true, None, Some(su)) => {
                    // su — can't chain further
                    self.pending_chain.clear();
                    return (true, None, Some(su));
                }
                (true, None, None) => {
                    // Builtin completed, its status decides about the next one.
                }
            }
        }
        (true, None, None)
    }

    /// Execute a single command by delegating to submit() with history suppressed.
    /// Used by resume_pending_chain to avoid duplicating all builtin handling.
    pub(crate) fn execute_single_command(
        &mut self,
        raw_line: &str,
        buf: &mut TerminalBuffer,
    ) -> (bool, Option<ForegroundProcess>, Option<String>) {
        let saved_input = core::mem::replace(&mut self.line.text, raw_line.to_string());
        let saved_cursor = self.line.cursor;
        self.line.cursor_end();
        self.suppress_history = true;
        let result = self.submit_with_newline(buf, false, None);
        self.suppress_history = false;
        self.line.text = saved_input;
        self.line.cursor = saved_cursor;
        result
    }

    fn execute_shell_script(
        &mut self,
        path: &str,
        args: &[String],
        buf: &mut TerminalBuffer,
    ) -> (bool, Option<ForegroundProcess>, Option<String>) {
        if self.script_depth >= MAX_SCRIPT_DEPTH {
            buf.current_fg = COLOR_FG;
            buf.write_str(anyos_std::i18n::t("sh: maximum script recursion depth reached\n"));
            self.status = 1;
            return (true, None, None);
        }

        let script = match libshellcommon::load_shell_script(path, &self.cwd) {
            Ok(script) => script,
            Err(err) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&err.message());
                buf.write_char('\n');
                self.status = 2;
                return (true, None, None);
            }
        };

        if script.commands.is_empty() {
            return (true, None, None);
        }

        libshellcommon::set_script_args(&script.path, args);
        let program = match libshellcommon::parse_shell_program(&script.commands) {
            Ok(program) => program,
            Err(err) => {
                buf.current_fg = COLOR_FG;
                buf.write_str(&err.message());
                buf.write_char('\n');
                self.status = 2;
                return (true, None, None);
            }
        };

        let saved_pending = core::mem::replace(&mut self.pending_chain, Vec::new());
        self.script_depth += 1;
        let script_result = {
            let mut executor = TerminalScriptExecutor { shell: self, buf };
            libshellcommon::run_shell_program(&program, &mut executor)
        };
        self.script_depth -= 1;
        self.pending_chain = saved_pending;
        self.status = script_result.status;

        match script_result.control {
            libshellcommon::ScriptControl::Exit => (false, None, None),
            libshellcommon::ScriptControl::Break | libshellcommon::ScriptControl::Continue => {
                buf.current_fg = COLOR_FG;
                buf.write_str(anyos_std::i18n::t("sh: break/continue outside loop\n"));
                (true, None, None)
            }
            libshellcommon::ScriptControl::Return => (true, None, None),
            libshellcommon::ScriptControl::None => (true, None, None),
        }
    }

    fn wait_foreground_blocking(
        &mut self,
        mut fp: ForegroundProcess,
        buf: &mut TerminalBuffer,
    ) -> u32 {
        loop {
            read_child(&mut fp, buf, 16);
            if let Some(input) = &mut fp.input {
                input.pump();
            }

            let status = process::try_waitpid(fp.tid);
            if status != process::STILL_RUNNING {
                read_child(&mut fp, buf, LAST_READS);
                if fp.pipe_id != 0 {
                    ipc::pipe_close(fp.pipe_id);
                }
                if fp.stdin_pipe != 0 {
                    ipc::pipe_close(fp.stdin_pipe);
                }
                for p in fp.extra_pipes {
                    ipc::pipe_close(p);
                }
                return status;
            }

            process::sleep(10);
        }
    }

    /// Execute a pipeline (cmd1 | cmd2 | cmd3).
    /// Returns a ForegroundProcess tracking the last command + display pipe.
    fn execute_pipeline(
        &mut self,
        line: &str,
        input: Option<Vec<u8>>,
        buf: &mut TerminalBuffer,
    ) -> Option<ForegroundProcess> {
        let started = anyos_std::shell::run_pipeline_err(line, &self.cwd, &mut self.pipe_counter, input);
        substitution::show_errors(buf);
        match started {
            Ok(r) => Some(ForegroundProcess {
                filter_progress: false,
                tid: r.last_tid,
                pipe_id: r.display_pipe,
                output: None,
                stdin_pipe: 0,
                extra_pipes: r.extra_pipes,
                others: r.others,
                input: Some(r.input),
                command: String::from(line),
            }),
            Err(error) => {
                use anyos_std::shell::PipelineError;
                buf.current_fg = COLOR_FG;
                buf.write_str(&match error {
                    PipelineError::Command(name) => anyos_std::i18n::tf("{}: command not found\n", &[&name]),
                    PipelineError::File(path) => format!("{}\n", anyos_std::i18n::tf("Cannot open {}", &[&path])),
                });
                None
            }
        }
    }
}

struct TerminalScriptExecutor<'a> {
    shell: &'a mut Shell,
    buf: &'a mut TerminalBuffer,
}

impl TerminalScriptExecutor<'_> {
    fn run(&mut self, command: &str) -> libshellcommon::ScriptExecResult {
        let trimmed = command.trim();
        if let Some(result) = libshellcommon::control_command(trimmed, &self.shell.cwd, &mut |message| {
            self.buf.current_fg = COLOR_FG;
            self.buf.write_str(anyos_std::i18n::t(message));
            self.buf.write_char('\n');
        }) {
            return result;
        }

        let (cont, fg, su) = self.shell.execute_single_command(trimmed, self.buf);
        if !cont {
            return libshellcommon::ScriptExecResult {
                status: 0,
                control: libshellcommon::ScriptControl::Exit,
            };
        }
        if su.is_some() {
            return libshellcommon::ScriptExecResult {
                status: 1,
                control: libshellcommon::ScriptControl::None,
            };
        }

        let mut status = if let Some(fp) = fg {
            self.shell.wait_foreground_blocking(fp, self.buf)
        } else {
            self.shell.status
        };

        while !self.shell.pending_chain.is_empty() {
            self.shell.status = status;
            let (cont, next_fg, next_su) = self.shell.resume_pending_chain(self.buf);
            if !cont {
                return libshellcommon::ScriptExecResult {
                    status,
                    control: libshellcommon::ScriptControl::Exit,
                };
            }
            if next_su.is_some() {
                status = 1;
                break;
            }
            if let Some(fp) = next_fg {
                status = self.shell.wait_foreground_blocking(fp, self.buf);
            } else {
                status = self.shell.status;
                break;
            }
        }

        libshellcommon::ScriptExecResult {
            status,
            control: libshellcommon::ScriptControl::None,
        }
    }
}

impl libshellcommon::ScriptExecutor for TerminalScriptExecutor<'_> {
    fn run_command(&mut self, command: &str) -> libshellcommon::ScriptExecResult {
        anyos_std::env::set("?", &self.shell.status.to_string());
        let result = self.run(command);
        self.shell.status = result.status;
        result
    }
    fn set_var(&mut self, name: &str, value: &str) {
        anyos_std::env::set(name, value);
    }

    fn expand_words(&mut self, words: &str) -> Vec<String> {
        let words = expand_args(words, &self.shell.cwd);
        substitution::show_errors(self.buf);
        words
    }

    fn error(&mut self, message: &str) {
        self.buf.current_fg = COLOR_FG;
        self.buf.write_str(message);
        self.buf.write_char('\n');
    }
}
