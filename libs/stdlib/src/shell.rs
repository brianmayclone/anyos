//! Shared POSIX-style shell utilities.
//!
//! Used by both `terminal` (GUI) and `textmode_console` (nogui) to avoid
//! duplicating tokenization, expansion, redirect parsing, and pipeline
//! execution logic.
//!
//! # Pipeline execution
//! [`run_pipeline`] spawns all commands in a `cmd1 | cmd2 | cmd3` pipeline,
//! wiring up intermediate named pipes, and returns the last process TID plus
//! the display pipe ID.  The caller is responsible for draining the display
//! pipe and closing all pipes when done.
//!
//! # Redirect parsing
//! [`parse_redirects`] and [`parse_input_redirect`] strip redirect operators
//! from a command line and return the cleaned command together with a
//! [`Redirect`] / [`InputRedirect`] descriptor.  Use [`write_redirect`] to
//! flush captured output to the target file.

use crate::format;
use crate::String;
use crate::Vec;
use crate::{env, fs, icons, ipc, process};
use crate::shell_line::{split_marked, unmark, LITERAL};

pub use crate::shell_line::{
    parse_input_redirect, parse_redirects, split_logical_operators, split_pipe_segments, tokenize,
    unquoted, InputRedirect, LogicalOp, Redirect,
};

// ─── Public types ─────────────────────────────────────────────────────────────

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

// ─── Joining ────────────────────────────────────────────────────────────────

/// Re-join tokens into a shell-safe string (quote tokens containing spaces).
pub fn join(tokens: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for token in tokens {
        if token.contains(' ')
            || token.contains('\t')
            || token.contains('"')
            || token.contains('\'')
            || token.contains('\\')
        {
            let mut q = String::with_capacity(token.len() + 2);
            q.push('"');
            for ch in token.chars() {
                if ch == '"' || ch == '\\' {
                    q.push('\\');
                }
                q.push(ch);
            }
            q.push('"');
            parts.push(q);
        } else {
            parts.push(token.clone());
        }
    }
    parts.join(" ")
}

// ─── Redirect output ────────────────────────────────────────────────────────

/// Creates the file of a redirect. It is there even if nothing is printed.
pub fn open_redirect(redirect: &mut Option<Redirect>) {
    if let Some(redirect) = redirect {
        write_redirect(redirect, b"");
    }
}

/// Write data to a redirect target file. The first call opens it, and empties
/// it for `>`. It stays open until the redirect is dropped.
pub fn write_redirect(redirect: &mut Redirect, data: impl AsRef<[u8]>) {
    if redirect.target == "/dev/null" {
        return;
    }
    if redirect.file.is_none() {
        let mode = if redirect.append { fs::O_APPEND } else { fs::O_TRUNC };
        let flags = fs::O_WRITE | fs::O_CREATE | mode;
        redirect.file = fs::File::open_with(&redirect.target, flags).ok().map(alloc::rc::Rc::new);
    }
    let Some(file) = &redirect.file else { return };
    let mut data = data.as_ref();
    while !data.is_empty() {
        match fs::write(file.fd(), data) {
            0 | u32::MAX => return,
            n => data = &data[(n as usize).min(data.len())..],
        }
    }
}

/// Output of a running program on its way to a file.
pub struct FileOutput {
    redirect: Redirect,
    pipe: u32,
    /// The pipe carries only this output, the rest goes to the terminal.
    own_pipe: bool,
}

impl FileOutput {
    /// For a program whose whole output comes through `pipe`. Its errors are
    /// mixed in there, so there is nothing to save for `2>`.
    pub fn all(redirect: Option<Redirect>, pipe: u32) -> Option<Self> {
        redirect.filter(|r| !r.errors).map(|redirect| Self { redirect, pipe, own_pipe: false })
    }

    /// Nothing is left for the terminal.
    pub fn is_all(&self) -> bool {
        !self.own_pipe
    }

    /// Writes what is there. A program that prints a lot gets a part of each
    /// call, the window needs the rest. `last` takes all that is left.
    pub fn save(&mut self, last: bool) {
        let mut bytes = alloc::vec![0u8; 64 * 1024];
        let start = crate::sys::uptime_ms();
        let mut any = false;
        while last || crate::sys::uptime_ms().wrapping_sub(start) < 25 {
            match ipc::pipe_read(self.pipe, &mut bytes) {
                0 | u32::MAX if any && !last => {
                    any = false;
                    process::sleep(1);
                }
                0 | u32::MAX => return,
                n => {
                    any = true;
                    write_redirect(&mut self.redirect, &bytes[..n as usize]);
                }
            }
        }
    }
}

impl Drop for FileOutput {
    fn drop(&mut self) {
        if self.own_pipe {
            ipc::pipe_close(self.pipe);
        }
    }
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

// ─── PATH resolution ─────────────────────────────────────────────────────────

/// Search PATH env var for `cmd`. Returns the full path or None.
pub fn resolve_from_path(cmd: &str) -> Option<String> {
    let mut path_buf = [0u8; 256];
    let len = env::get("PATH", &mut path_buf);
    if len == u32::MAX {
        return None;
    }
    let path_str = core::str::from_utf8(&path_buf[..len as usize]).ok()?;
    let mut stat_buf = [0u32; 7];
    for dir in path_str.split(':') {
        let dir = dir.trim();
        if dir.is_empty() {
            continue;
        }
        let candidate = format!("{}/{}", dir, cmd);
        if fs::stat(&candidate, &mut stat_buf) == 0 && stat_buf[0] == 0 {
            return Some(candidate);
        }
    }
    None
}

/// Search /Applications/ for an app bundle matching `cmd` (case-insensitive).
/// Returns the full path to the executable inside the bundle, e.g.
/// `/Applications/Notepad.app/Notepad`, or None if not found.
pub fn resolve_from_applications(cmd: &str) -> Option<String> {
    let bundle = icons::find_app_bundle_by_stem(cmd)?;
    let stem = bundle
        .rsplit('/')
        .next()
        .and_then(|name| name.strip_suffix(".app"))?;
    let candidate = format!("{}/{}", bundle, stem);
    let mut stat_buf = [0u32; 7];
    if fs::stat(&candidate, &mut stat_buf) == 0 && stat_buf[0] == 0 {
        Some(candidate)
    } else {
        None
    }
}

/// Resolve command to full path (absolute, relative ./, or PATH search).
pub fn resolve_cmd_path(cmd: &str, cwd: &str) -> String {
    if cmd.starts_with('/') {
        String::from(cmd)
    } else if cmd.starts_with("./") || cmd.starts_with("../") {
        let rel = cmd.strip_prefix("./").unwrap_or(cmd);
        if cwd == "/" {
            format!("/{}", rel)
        } else {
            format!("{}/{}", cwd, rel)
        }
    } else {
        if let Some(p) = resolve_from_path(cmd) {
            return p;
        }
        if let Some(p) = resolve_from_applications(cmd) {
            return p;
        }
        // Check /System/sbin/ for admin tools (fdisk, mkfs.corefs, etc.)
        let sbin_path = format!("/System/sbin/{}", cmd);
        {
            let mut st = [0u32; 7];
            if crate::fs::stat(&sbin_path, &mut st) == 0 {
                return sbin_path;
            }
        }
        format!("/System/bin/{}", cmd)
    }
}

// ─── Variable & tilde expansion ──────────────────────────────────────────────

/// Expand `~` or `~/` to the HOME env var value.
pub fn expand_tilde(token: &str) -> String {
    if !token.starts_with('~') {
        return String::from(token);
    }
    let mut home_buf = [0u8; 128];
    let hlen = env::get("HOME", &mut home_buf);
    if hlen == u32::MAX || hlen == 0 {
        return String::from(token);
    }
    let home = core::str::from_utf8(&home_buf[..hlen as usize]).unwrap_or("");
    if token.len() == 1 {
        String::from(home)
    } else if token.as_bytes()[1] == b'/' {
        format!("{}{}", home, &token[1..])
    } else {
        String::from(token)
    }
}

/// Expand `$VAR`, `${VAR}`, `$(cmd)`, `` `cmd` ``, `$$`, `$?` in a single token.
pub fn expand_vars(token: &str) -> String {
    let bytes = token.as_bytes();
    let len = bytes.len();
    let mut result = String::new();
    let mut i = 0;
    while i < len {
        if bytes[i] == LITERAL as u8 && i + 1 < len {
            // Quoted: the mark stays for the expansions that follow.
            result.push(LITERAL);
            let c = token[i + 1..].chars().next().unwrap_or(' ');
            result.push(c);
            i += 1 + c.len_utf8();
        } else if bytes[i] == b'$' && i + 1 < len {
            if bytes[i + 1] == b'(' && i + 2 < len && bytes[i + 2] == b'(' {
                let start = i + 3;
                let mut end = start;
                while end + 1 < len && !(bytes[end] == b')' && bytes[end + 1] == b')') {
                    end += 1;
                }
                if end + 1 < len {
                    result.push_str(&format!("{}", eval_arithmetic(&token[start..end])));
                    i = end + 2;
                } else {
                    result.push('$');
                    result.push('(');
                    result.push('(');
                    i = start;
                }
            } else if bytes[i + 1] == b'(' {
                let start = i + 2;
                let mut depth = 1;
                let mut end = start;
                while end < len && depth > 0 {
                    if bytes[end] == b'(' {
                        depth += 1;
                    }
                    if bytes[end] == b')' {
                        depth -= 1;
                    }
                    if depth > 0 {
                        end += 1;
                    }
                }
                if depth == 0 {
                    result.push_str(&capture_command_output(&unmark(&token[start..end])));
                    i = end + 1;
                } else {
                    result.push('$');
                    result.push('(');
                    i = start;
                }
            } else if bytes[i + 1] == b'{' {
                let start = i + 2;
                let mut end = start;
                while end < len && bytes[end] != b'}' {
                    end += 1;
                }
                if end < len {
                    result.push_str(&expand_braced_param(&token[start..end]));
                    i = end + 1;
                } else {
                    result.push('$');
                    result.push('{');
                    i = start;
                }
            } else if bytes[i + 1] == b'?' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("?", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                } else {
                    result.push('0');
                }
                i += 2;
            } else if bytes[i + 1] == b'@' {
                let mut val_buf = [0u8; 512];
                let vlen = env::get("@", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'*' {
                let mut val_buf = [0u8; 512];
                let vlen = env::get("@", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'#' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("#", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                } else {
                    result.push('0');
                }
                i += 2;
            } else if bytes[i + 1] == b'!' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("!", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'-' {
                let mut val_buf = [0u8; 32];
                let vlen = env::get("-", &mut val_buf);
                if vlen != u32::MAX {
                    if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                        result.push_str(v);
                    }
                }
                i += 2;
            } else if bytes[i + 1] == b'$' {
                result.push_str(&format!("{}", process::getpid()));
                i += 2;
            } else {
                let start = i + 1;
                let mut end = start;
                while end < len && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                    end += 1;
                }
                if end > start {
                    let var_name = &token[start..end];
                    let mut val_buf = [0u8; 512];
                    let vlen = env::get(var_name, &mut val_buf);
                    if vlen != u32::MAX {
                        if let Ok(v) = core::str::from_utf8(&val_buf[..vlen as usize]) {
                            result.push_str(v);
                        }
                    }
                    i = end;
                } else {
                    result.push('$');
                    i += 1;
                }
            }
        } else if bytes[i] == b'`' {
            let start = i + 1;
            let mut end = start;
            while end < len && bytes[end] != b'`' {
                end += 1;
            }
            if end < len {
                result.push_str(&capture_command_output(&unmark(&token[start..end])));
                i = end + 1;
            } else {
                result.push('`');
                i += 1;
            }
        } else {
            let c = token[i..].chars().next().unwrap_or(' ');
            result.push(c);
            i += c.len_utf8();
        }
    }
    result
}

fn expand_braced_param(expr: &str) -> String {
    if let Some(name) = expr.strip_prefix('#') {
        return format!("{}", read_env(name).unwrap_or_default().len());
    }

    for op in [":-", ":=", ":?", ":+", "-", "=", "?", "+"] {
        if let Some(pos) = expr.find(op) {
            let name = expr[..pos].trim();
            let word = &expr[pos + op.len()..];
            let value = read_env(name);
            let is_set = value.is_some();
            let is_nonempty = value.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
            let colon = op.starts_with(':');
            let use_default = if colon { !is_nonempty } else { !is_set };
            return match op {
                ":-" | "-" => {
                    if use_default {
                        expand_vars(word)
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":=" | "=" => {
                    if use_default {
                        let expanded = expand_vars(word);
                        env::set(name, &expanded);
                        expanded
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":?" | "?" => {
                    if use_default {
                        String::new()
                    } else {
                        value.unwrap_or_default()
                    }
                }
                ":+" | "+" => {
                    if use_default {
                        String::new()
                    } else {
                        expand_vars(word)
                    }
                }
                _ => String::new(),
            };
        }
    }

    read_env(expr).unwrap_or_default()
}

fn read_env(name: &str) -> Option<String> {
    let mut val_buf = [0u8; 512];
    let vlen = env::get(name, &mut val_buf);
    if vlen == u32::MAX {
        return None;
    }
    core::str::from_utf8(&val_buf[..vlen as usize])
        .ok()
        .map(String::from)
}

fn eval_arithmetic(expr: &str) -> i64 {
    let mut parser = ArithParser {
        bytes: expr.as_bytes(),
        pos: 0,
    };
    parser.parse_expr()
}

struct ArithParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ArithParser<'a> {
    fn parse_expr(&mut self) -> i64 {
        let mut value = self.parse_term();
        loop {
            self.skip_ws();
            if self.eat(b'+') {
                value += self.parse_term();
            } else if self.eat(b'-') {
                value -= self.parse_term();
            } else {
                return value;
            }
        }
    }

    fn parse_term(&mut self) -> i64 {
        let mut value = self.parse_factor();
        loop {
            self.skip_ws();
            if self.eat(b'*') {
                value *= self.parse_factor();
            } else if self.eat(b'/') {
                let rhs = self.parse_factor();
                value = if rhs == 0 { 0 } else { value / rhs };
            } else if self.eat(b'%') {
                let rhs = self.parse_factor();
                value = if rhs == 0 { 0 } else { value % rhs };
            } else {
                return value;
            }
        }
    }

    fn parse_factor(&mut self) -> i64 {
        self.skip_ws();
        if self.eat(b'(') {
            let value = self.parse_expr();
            let _ = self.eat(b')');
            return value;
        }
        if self.eat(b'-') {
            return -self.parse_factor();
        }
        if self.eat(b'+') {
            return self.parse_factor();
        }
        if self.peek_is_name_start() {
            let name = self.parse_name();
            return read_env(&name)
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
        }
        self.parse_number()
    }

    fn parse_number(&mut self) -> i64 {
        self.skip_ws();
        let start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0)
    }

    fn parse_name(&mut self) -> String {
        let start = self.pos;
        self.pos += 1;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'_' || self.bytes[self.pos].is_ascii_alphanumeric())
        {
            self.pos += 1;
        }
        core::str::from_utf8(&self.bytes[start..self.pos])
            .unwrap_or("")
            .into()
    }

    fn peek_is_name_start(&self) -> bool {
        self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b'_' || self.bytes[self.pos].is_ascii_alphabetic())
    }

    fn eat(&mut self, ch: u8) -> bool {
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == ch {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos] == b' ' || self.bytes[self.pos] == b'\t')
        {
            self.pos += 1;
        }
    }
}

fn expand_vars_vec(tokens: Vec<String>) -> Vec<String> {
    tokens.into_iter().map(|t| expand_vars(&t)).collect()
}

fn expand_tildes_vec(tokens: Vec<String>) -> Vec<String> {
    tokens.into_iter().map(|t| expand_tilde(&t)).collect()
}

// ─── Glob expansion ──────────────────────────────────────────────────────────

pub fn has_glob_chars(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if (b[i] == b'\\' || b[i] == LITERAL as u8) && i + 1 < b.len() {
            i += 2;
        } else if b[i] == b'*' || b[i] == b'?' || b[i] == b'[' {
            return true;
        } else {
            i += 1;
        }
    }
    false
}

pub fn glob_match(name: &str, pattern: &str) -> bool {
    let pat = pattern.as_bytes();
    let nam = name.as_bytes();
    let mut pi = 0;
    let mut ni = 0;
    let mut star_pi = usize::MAX;
    let mut star_ni: usize = 0;
    while ni < nam.len() {
        if pi < pat.len() && pat[pi] == b'*' {
            star_pi = pi;
            star_ni = ni;
            pi += 1;
        } else if pi < pat.len() && pat[pi] == b'?' {
            pi += 1;
            ni += 1;
        } else if pi < pat.len() && pat[pi] == b'[' {
            pi += 1;
            let negate = pi < pat.len() && (pat[pi] == b'!' || pat[pi] == b'^');
            if negate {
                pi += 1;
            }
            let mut matched = false;
            let ch = nam[ni];
            while pi < pat.len() && pat[pi] != b']' {
                if pi + 2 < pat.len() && pat[pi + 1] == b'-' {
                    if ch >= pat[pi] && ch <= pat[pi + 2] {
                        matched = true;
                    }
                    pi += 3;
                } else {
                    if ch == pat[pi] {
                        matched = true;
                    }
                    pi += 1;
                }
            }
            if pi < pat.len() {
                pi += 1;
            }
            if matched == negate {
                if star_pi != usize::MAX {
                    pi = star_pi + 1;
                    star_ni += 1;
                    ni = star_ni;
                } else {
                    return false;
                }
            } else {
                ni += 1;
            }
        } else if pi + 1 < pat.len() && pat[pi] == LITERAL as u8 && pat[pi + 1] == nam[ni] {
            pi += 2;
            ni += 1;
        } else if pi < pat.len() && pat[pi] == nam[ni] {
            pi += 1;
            ni += 1;
        } else if star_pi != usize::MAX {
            pi = star_pi + 1;
            star_ni += 1;
            ni = star_ni;
        } else {
            return false;
        }
    }
    while pi < pat.len() && pat[pi] == b'*' {
        pi += 1;
    }
    pi == pat.len()
}

fn expand_glob_token(token: &str, cwd: &str) -> Vec<String> {
    let (dir_to_read, pattern, user_prefix) = if let Some(pos) = token.rfind('/') {
        let dir_part = unmark(&token[..=pos]);
        let pat_part = &token[pos + 1..];
        let full_dir = if dir_part.starts_with('/') {
            dir_part.clone()
        } else if cwd == "/" {
            format!("/{}", dir_part)
        } else {
            format!("{}/{}", cwd, dir_part)
        };
        (full_dir, pat_part, dir_part)
    } else {
        (String::from(cwd), token, String::new())
    };
    if pattern.is_empty() {
        return Vec::new();
    }

    let mut matches: Vec<String> = Vec::new();
    let dir = match fs::read_dir(&dir_to_read) {
        Ok(dir) => dir,
        Err(_) => return matches,
    };
    for entry in dir {
        let name = entry.name.as_str();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        if !pattern.starts_with('.') && name.starts_with('.') {
            continue;
        }
        if glob_match(name, pattern) {
            if user_prefix.is_empty() {
                matches.push(String::from(name));
            } else {
                matches.push(format!("{}{}", user_prefix, name));
            }
        }
    }
    matches.sort_unstable();
    matches
}

fn expand_globs_vec(tokens: Vec<String>, cwd: &str) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();
    for tok in tokens {
        if has_glob_chars(&tok) {
            let expanded = expand_glob_token(&tok, cwd);
            if expanded.is_empty() {
                result.push(tok);
            } else {
                result.extend(expanded);
            }
        } else {
            result.push(tok);
        }
    }
    result
}

/// Allocate a pipe for one command, unique across shell instances and panes.
/// Creating a named pipe replaces any existing pipe with the same name.
pub fn create_job_pipe() -> u32 {
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    ipc::pipe_create(&format!("sh:job:{}:{}", process::getpid(), seq))
}

// ─── Command substitution ────────────────────────────────────────────────────

/// Run `cmd` in a shell of its own and return its output without the line
/// ends at the end.
pub fn capture_command_output(cmd: &str) -> String {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return String::new();
    }
    let pipe_id = create_job_pipe();
    let args = join(&[String::from("sh"), String::from("-c"), String::from(cmd)]);
    let tid = process::spawn_piped("/System/bin/sh", &args, pipe_id);
    if tid == 0 || tid >= process::STOPPED {
        ipc::pipe_close(pipe_id);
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
    let mut output = String::from_utf8_lossy(&output).into_owned();
    while output.ends_with('\n') {
        output.pop();
    }
    while output.ends_with('\r') {
        output.pop();
    }
    output
}

// ─── Full expansion pipeline ─────────────────────────────────────────────────

/// Tokenize + expand vars + expand tildes + expand globs.
/// This is the canonical POSIX-style argument expansion pipeline.
/// Quoted text stays as it is, only `"$x"` still expands variables.
pub fn expand_args(raw: &str, cwd: &str) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }
    let tokens = split_marked(raw);
    let tokens = expand_vars_vec(tokens);
    let tokens = expand_tildes_vec(tokens);
    expand_globs_vec(tokens, cwd).iter().map(|token| unmark(token)).collect()
}

/// `NAME=value` as the whole line, with the expanded value. Quotes and
/// `$(command)` may contain spaces.
pub fn assignment(line: &str) -> Option<(String, String)> {
    let tokens = split_marked(line);
    let [token] = tokens.as_slice() else { return None };
    let (name, value) = token.split_once('=')?;
    let mut chars = name.chars();
    if !chars.next().is_some_and(|c| c == '_' || c.is_ascii_alphabetic())
        || !chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some((String::from(name), unmark(&expand_tilde(&expand_vars(value)))))
}

// ─── Pipeline execution ──────────────────────────────────────────────────────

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
