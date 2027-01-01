//! `sh -t columns rows`: the shell behind a terminal view. The view passes
//! keys on as they are; the line, its history and Ctrl+C are handled here. A
//! new size arrives between the keys, as `ESC [ 8 ; rows ; columns t`.
use anyos_std::{format, fs, ipc, process, String, Vec};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use libshellcommon::{
    interpreter::{AppBuiltins, ShellOutput, ShellState},
    CompletionResult,
};

/// Columns and rows, 0 without a terminal.
static SIZE: AtomicU32 = AtomicU32::new(0);

fn size() -> (usize, usize) {
    let packed = SIZE.load(Ordering::Relaxed) as usize;
    (packed >> 16, packed & 0xffff)
}

/// The terminal belongs to this shell. Then the kernel knows its size.
static OWN: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    size().0 != 0
}

fn set_size(columns: u32, rows: u32) {
    SIZE.store(columns.clamp(2, 1000) << 16 | rows.clamp(1, 1000), Ordering::Relaxed);
}

/// Tells the program with this input how much room it has.
pub fn fit(stdin: u32) {
    let (columns, rows) = size();
    if stdin != 0 && columns != 0 {
        ipc::pty_set_winsize(stdin, columns as u16, rows as u16);
    }
}

pub struct Screen;
impl AppBuiltins for Screen {
    fn handle(&mut self, _: &str, _: &str, _: &mut ShellState, _: &mut dyn ShellOutput) -> bool {
        false
    }
    fn on_cd(&mut self, _: &str) {}
    fn clear_screen(&mut self) {
        if active() {
            write("\x1b[H\x1b[2J\x1b[3J");
        }
    }
}

/// The view is connected by a pipe, so nobody else completes the line ends.
static PIPE: AtomicBool = AtomicBool::new(false);
/// What was written last.
static LAST: AtomicU8 = AtomicU8::new(0);

/// Text of the shell, and of programs that have no terminal.
pub fn show(fd: u32, text: &[u8]) {
    if !PIPE.load(Ordering::Relaxed) {
        fs::write(fd, text);
        return;
    }
    let mut last = LAST.load(Ordering::Relaxed);
    fs::write(fd, &libshellcommon::complete_line_ends(text, &mut last));
    LAST.store(last, Ordering::Relaxed);
}

/// What the terminal of a program sends. There a bare LF only goes down.
pub fn pass_on(bytes: &[u8]) {
    fs::write(1, bytes);
    if let Some(&last) = bytes.last() {
        LAST.store(last, Ordering::Relaxed);
    }
}

fn write(text: &str) {
    show(1, text.as_bytes());
}

/// What was typed since the last time, without the messages about the size.
/// `None` when the terminal is gone.
fn typed() -> Option<(Vec<u8>, bool)> {
    let mut buf = [0u8; 1024];
    let n = match fs::read_nonblock(0, &mut buf) {
        n @ 1.. => n as usize,
        -11 => 0, // nothing typed
        _ => return None,
    };
    let mut keys = Vec::from(&buf[..n]);
    let mut resized = false;
    if n == 0 && OWN.load(Ordering::Relaxed) {
        let before = size();
        let (columns, rows) = ipc::terminal_keys(true)?;
        set_size(columns, rows);
        resized = size() != before;
    }
    let mut at = 0;
    while at < keys.len() {
        if let Some((columns, rows, length)) = size_message(&keys[at..]) {
            set_size(columns, rows);
            keys.drain(at..at + length);
            resized = true;
        } else {
            at += 1;
        }
    }
    Some((keys, resized))
}

fn size_message(bytes: &[u8]) -> Option<(u32, u32, usize)> {
    let rest = bytes.strip_prefix(b"\x1b[8;")?;
    let end = rest.iter().take(12).position(|b| *b == b't')?;
    let (rows, columns) = core::str::from_utf8(&rest[..end]).ok()?.split_once(';')?;
    Some((columns.parse().ok()?, rows.parse().ok()?, end + 5))
}

/// The terminal is gone. A Windows program has a few seconds to save its work.
fn hang_up(tid: u32, stdin: u32) {
    let mut left = ipc::pty_hang_up(stdin, true);
    for _ in 0..100 {
        if left == 0 {
            break;
        }
        process::sleep(50);
        left = ipc::pty_hang_up(stdin, false);
    }
    process::kill(tid);
}

/// Passes keys on to the running program. Ctrl+C ends a native one.
pub fn forward(tid: u32, stdin: u32) {
    if !active() {
        return;
    }
    let Some((keys, resized)) = typed() else {
        hang_up(tid, stdin);
        process::exit(0);
    };
    if resized {
        fit(stdin);
    }
    if keys.contains(&3) && !ipc::pty_takes_interrupt(stdin) {
        write("^C\n");
        process::kill(tid);
    } else if stdin != 0 && !keys.is_empty() {
        ipc::pipe_write(stdin, &keys);
    }
}

/// Draws prompt and line. `row` is where the cursor is, counted from the prompt.
fn draw(state: &ShellState, row: &mut usize) {
    let columns = size().0;
    let prompt = state.prompt();
    let before = prompt.chars().count();
    let end = before + state.line.char_count();
    let at = before + state.line.cursor;
    let mut out = String::new();
    if *row > 0 {
        out.push_str(&format!("\x1b[{}A", row));
    }
    out.push_str(&format!("\r\x1b[J\x1b[34m{}\x1b[0m{}", prompt, state.line.text));
    if end % columns == 0 {
        // The cursor goes to the next line only with the next character.
        out.push_str(" \r\x1b[K");
    }
    *row = at / columns;
    if end / columns > *row {
        out.push_str(&format!("\x1b[{}A", end / columns - *row));
    }
    out.push('\r');
    if at % columns > 0 {
        out.push_str(&format!("\x1b[{}C", at % columns));
    }
    write(&out);
}

fn complete(state: &mut ShellState, row: &mut usize) {
    let before = &state.line.text[..state.cursor_byte_pos()];
    let builtins = ["alias", "cd", "clear", "echo", "exit", "export", "history", "jobs", "pwd", "set", "unset"];
    match libshellcommon::complete(before, &state.cwd, &builtins) {
        CompletionResult::None => {}
        CompletionResult::Single(rest, folder) => {
            state.line.insert_str(&rest);
            if !folder {
                state.insert_char(' ');
            }
        }
        CompletionResult::Multiple(rest, all) => {
            state.line.insert_str(&rest);
            if rest.is_empty() {
                let names: Vec<&str> = all
                    .iter()
                    .map(|name| {
                        let start = name.trim_end_matches('/').rfind('/').map_or(0, |i| i + 1);
                        &name[start..]
                    })
                    .collect();
                write(&format!("\n{}\n", names.join("  ")));
                *row = 0;
            }
        }
    }
}

/// The length of the first key, and whether it is one like the cursor keys.
fn key(bytes: &[u8]) -> (usize, bool) {
    if bytes[0] != 0x1b || bytes.len() < 3 || !matches!(bytes[1], b'[' | b'O') {
        let length = match bytes[0] {
            0xf0.. => 4,
            0xe0.. => 3,
            0xc0.. => 2,
            _ => 1,
        };
        return (length.min(bytes.len()), false);
    }
    let end = bytes[2..].iter().position(|b| (0x40..0x7f).contains(b)).map_or(bytes.len(), |i| i + 3);
    (end, true)
}

/// Moves over spaces and the word next to them.
fn move_word(state: &mut ShellState, right: bool) {
    let text: Vec<char> = state.line.text.chars().collect();
    let mut at = state.line.cursor;
    let next = |at: usize| if right { text.get(at) } else { at.checked_sub(1).and_then(|i| text.get(i)) };
    for space in [true, false] {
        while next(at).is_some_and(|c| (*c == ' ') == space) {
            at = if right { at + 1 } else { at - 1 };
        }
    }
    state.line.cursor = at;
}

/// The shell in the terminal of this program, which goes back to whole lines
/// when the shell ends.
pub fn run_here(state: &mut ShellState) -> u32 {
    let (columns, rows) = ipc::terminal_keys(true).unwrap_or((80, 24));
    OWN.store(true, Ordering::Relaxed);
    let status = run(state, &format!("{columns} {rows}"));
    write("\n");
    fs::set_fd_nonblock(0, false);
    ipc::terminal_keys(false);
    status
}

pub fn run(state: &mut ShellState, given: &str) -> u32 {
    let mut numbers = given.split_whitespace().filter_map(|n| n.parse().ok());
    set_size(numbers.next().unwrap_or(80), numbers.next().unwrap_or(24));
    fs::set_fd_nonblock(0, true);
    PIPE.store(fs::isatty(1) == 0, Ordering::Relaxed);
    for alias in libshellcommon::load_dotenv() {
        state.aliases.push((alias.name, alias.value));
    }
    let mut row = 0;
    let mut status = 0;
    let mut waiting = Vec::new();
    draw(state, &mut row);
    loop {
        let Some((keys, resized)) = typed() else { return status };
        waiting.extend_from_slice(&keys);
        if waiting.is_empty() && !resized {
            process::sleep(16);
            continue;
        }
        let mut changed = resized;
        while !waiting.is_empty() {
            let (length, special) = key(&waiting);
            let bytes: Vec<u8> = waiting.drain(..length).collect();
            changed = true;
            if special {
                let cursor = &bytes[2..];
                match cursor {
                    b"A" => state.history_up(),
                    b"B" => state.history_down(),
                    b"C" => state.cursor_right(),
                    b"D" => state.cursor_left(),
                    b"1;5C" => move_word(state, true),
                    b"1;5D" => move_word(state, false),
                    b"H" | b"1~" => state.cursor_home(),
                    b"F" | b"4~" => state.cursor_end(),
                    b"3~" => state.delete_at_cursor(),
                    _ => {}
                }
                continue;
            }
            match bytes[0] {
                b'\r' | b'\n' => {
                    let line = core::mem::take(&mut state.line.text);
                    state.line.clear();
                    write("\n");
                    let line = line.trim();
                    if !line.is_empty() {
                        state.history.push(line);
                        state.history.save();
                        status = super::run(state, line);
                    }
                    state.history.reset_index();
                    state.check_bg_jobs(&mut super::Output(false));
                    // A program may leave colours and a line without an end.
                    write("\x1b[0m\x1b[?25h");
                    row = 0;
                    draw(state, &mut row);
                    changed = false;
                }
                1 => state.cursor_home(),
                3 => {
                    write("^C\n");
                    state.line.clear();
                    state.history.reset_index();
                    row = 0;
                }
                4 if state.line.text.is_empty() => return status,
                5 => state.cursor_end(),
                8 | 127 => state.backspace(),
                9 => complete(state, &mut row),
                12 => {
                    Screen.clear_screen();
                    row = 0;
                }
                21 => state.line.clear(),
                0..=31 => {}
                _ => String::from_utf8_lossy(&bytes).chars().for_each(|c| state.insert_char(c)),
            }
        }
        if changed {
            draw(state, &mut row);
        }
    }
}
