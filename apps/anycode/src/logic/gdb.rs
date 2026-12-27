//! Talks to GDB through its machine interface. This part only turns requests
//! into text and answers into state, the caller moves the bytes.
use alloc::{format, string::String, vec::Vec};

use super::debug_engine::{Engine, Stop, Touched, View};

const MAX_FRAMES: u32 = 200;
const MAX_CHILDREN: u32 = 200;

/// A value in an answer. Names inside lists only repeat the kind of entry.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Text(String),
    Tuple(Vec<(String, Item)>),
    List(Vec<Item>),
}

impl Item {
    fn get(&self, key: &str) -> Option<&Item> {
        match self {
            Self::Tuple(fields) => fields.iter().find(|f| f.0 == key).map(|f| &f.1),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Self::Text(text)) => text,
            _ => "",
        }
    }

    fn string(&self, key: &str) -> String {
        String::from(self.text(key))
    }

    fn number(&self, key: &str) -> u32 {
        self.text(key).parse().unwrap_or(0)
    }

    fn list(&self, key: &str) -> &[Item] {
        match self.get(key) {
            Some(Self::List(items)) => items,
            _ => &[],
        }
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn peek(&self) -> u8 {
        self.data.get(self.at).copied().unwrap_or(0)
    }

    fn take(&mut self, c: u8) -> bool {
        let found = self.peek() == c;
        self.at += found as usize;
        found
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while !matches!(self.peek(), 0 | b'=' | b',' | b'{' | b'}' | b'[' | b']' | b'"') {
            self.at += 1;
        }
        String::from_utf8_lossy(&self.data[start..self.at]).into_owned()
    }

    fn quoted(&mut self) -> String {
        let mut out = Vec::new();
        self.take(b'"');
        while self.at < self.data.len() {
            let c = self.data[self.at];
            self.at += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let next = self.peek();
                    self.at += 1;
                    match next {
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'e' => out.push(27),
                        b'0'..=b'7' => {
                            // Other bytes come as three octal digits.
                            let mut value = (next - b'0') as u32;
                            for _ in 0..2 {
                                if let digit @ b'0'..=b'7' = self.peek() {
                                    value = value * 8 + (digit - b'0') as u32;
                                    self.at += 1;
                                }
                            }
                            out.push(value as u8);
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn value(&mut self, depth: u32) -> Item {
        match self.peek() {
            b'{' if depth < 32 => {
                self.at += 1;
                let fields = self.fields(depth + 1);
                self.take(b'}');
                Item::Tuple(fields)
            }
            b'[' if depth < 32 => {
                self.at += 1;
                let mut items = Vec::new();
                while !matches!(self.peek(), b']' | 0) {
                    let start = self.at;
                    if !matches!(self.peek(), b'"' | b'{' | b'[') {
                        self.word();
                        self.take(b'=');
                    }
                    items.push(self.value(depth + 1));
                    self.take(b',');
                    if self.at == start {
                        break;
                    }
                }
                self.take(b']');
                Item::List(items)
            }
            _ => Item::Text(self.quoted()),
        }
    }

    fn fields(&mut self, depth: u32) -> Vec<(String, Item)> {
        let mut fields = Vec::new();
        while !matches!(self.peek(), b'}' | 0) {
            let start = self.at;
            let name = self.word();
            self.take(b'=');
            fields.push((name, self.value(depth)));
            self.take(b',');
            if self.at == start {
                break;
            }
        }
        fields
    }
}

fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Loads symbols and waits for the program.
    Starting,
    Running,
    Stopped,
    Ended,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breakpoint {
    pub file_path: String,
    /// Counted from zero, as in the editor.
    pub line: u32,
    pub enabled: bool,
    pub condition: String,
    /// The program goes on until it came here this often. Zero: always stop.
    pub hits: u32,
    /// Written instead of stopping, with expressions in braces.
    pub message: String,
    /// Stop where this function begins. Then the file is only the folder of the
    /// project, and the line has no meaning.
    pub function: String,
}

impl Breakpoint {
    /// Whether the program does not stop here each time.
    pub fn special(&self) -> bool {
        !self.condition.is_empty() || self.hits > 1 || !self.message.is_empty()
    }

    /// The line after an edit that changed the number of lines and left the
    /// caret in `row`. `pushed` when the text of the first line moved too.
    pub fn moved(&self, before: u32, after: u32, row: u32, pushed: bool) -> u32 {
        moved(self.line, before, after, row, pushed)
    }
}

pub fn moved(line: u32, before: u32, after: u32, row: u32, pushed: bool) -> u32 {
    if after > before {
        let added = after - before;
        let start = row.saturating_sub(added);
        line + if line > start || (pushed && line == start) { added } else { 0 }
    } else {
        let gone = before - after;
        if line > row + gone { line - gone } else { line.min(row) }
    }
}

/// A breakpoint as the debugger knows it.
#[derive(Clone, Debug)]
struct Placed {
    wanted: Breakpoint,
    number: Option<u32>,
    outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Not sent yet, or its code is not loaded.
    Waiting,
    /// Set at this line, counted from zero.
    Set(u32),
    Failed(String),
}

/// Lets a breakpoint write a message, see there.
const LOG: &str = include_str!("breakpoint_log.py");
/// Lets the program go on elsewhere, see there.
const JUMP: &str = include_str!("jump.py");
const LOGGED: &str = "anyos-log:";

const RUST_PANIC: &str = "std::panicking::rust_panic";
const GO_PANIC: &str = "runtime.fatalpanic";
const GO_FATAL: &str = "runtime.fatalthrow";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub level: u32,
    pub function: String,
    /// Empty without debug information.
    pub file_path: String,
    pub line: u32,
    pub address: String,
}

impl Frame {
    fn position(&self) -> u64 {
        u64::from_str_radix(self.address.trim_start_matches("0x"), 16).unwrap_or(0)
    }

    /// Whether the program came from `before` without leaving its line.
    /// Going back in the code is another round of a loop, or another call.
    fn continues(&self, before: &Frame) -> bool {
        self.line == before.line
            && self.function == before.function
            && self.file_path == before.file_path
            && self.position() > before.position()
    }
}

/// The rest of a kernel stack belongs to the program that called the kernel.
/// Its values are no callers.
fn stack_depth(frames: &[Frame]) -> usize {
    let address = Frame::position;
    const KERNEL: u64 = 0xffff_8000_0000_0000;
    let end = frames.windows(2).position(|f| address(&f[0]) >= KERNEL && address(&f[1]) < KERNEL && f[1].file_path.is_empty());
    end.map_or(frames.len(), |i| i + 1)
}

impl Frame {
    /// Only the address is known, as in a library without debug information.
    pub fn is_nameless(&self) -> bool {
        self.file_path.is_empty() && (self.function.is_empty() || self.function.starts_with("0x"))
    }

    /// Part of ending the program after a failure. Its cause is in a caller.
    pub fn handles_failure(&self) -> bool {
        let name = self.function.split(['<', '(']).next().unwrap_or("");
        let mut parts = name.split("::");
        matches!(parts.next(), Some("core" | "std" | "alloc" | "abort" | "raise" | "panic" | "rust_panic"))
            || parts.any(|p| matches!(p, "panicking" | "rust_begin_unwind"))
            || name.starts_with("__")
            || name.starts_with("runtime.")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Thread {
    pub id: u32,
    pub name: String,
    pub frame: Frame,
}

#[derive(Clone, Debug, Default)]
pub struct Variable {
    pub name: String,
    pub type_name: String,
    pub value: String,
    /// The expression has no value in this frame.
    pub missing: bool,
    /// Has parts that can be shown.
    pub parts: bool,
    pub open: bool,
    pub changed: bool,
    pub children: Vec<Variable>,
    /// Name of the object in the debugger, empty when it has none.
    pub object: String,
    /// Stays the same between stops.
    pub path: String,
    /// How the program itself names it, if that is known.
    pub expression: String,
}

#[derive(Clone, Debug)]
pub struct Instruction {
    pub address: String,
    pub bytes: String,
    pub text: String,
    pub current: bool,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// The program stopped. The text names the reason for the user.
    Stopped(String),
    Running,
    /// Some shown data is new.
    Changed,
    Console(String),
    /// Answer to `peek`, nothing if this is no value.
    Value(String, Option<String>),
    /// Exit code, None if the program was ended or left alone.
    Ended(Option<u32>),
    /// The session cannot go on.
    Failed(String),
    /// What a breakpoint writes instead of stopping.
    Message(String),
    /// The variable cannot be watched.
    Refused,
    /// The program cannot go on at the wanted line.
    CannotJump,
}

/// Most bytes of a variable that the processor watches: four places of eight.
const MOST_WATCHED: u32 = 32;

#[derive(Clone, Debug)]
enum Ask {
    Ignore,
    /// Stop where the program begins.
    Entry,
    Program,
    Connect,
    Resume,
    Break(Breakpoint),
    /// Stop at every exception of C++.
    Catch,
    /// Steps to watch a variable: how the program names it, how large it is,
    /// whether it has a place in memory.
    ChangeName { name: String },
    ChangeSize { name: String, expression: String },
    ChangePlace { name: String, expression: String },
    Change { name: String },
    Threads,
    Frames,
    Locals,
    Create { path: String },
    Children { object: String },
    Assign,
    RegisterNames,
    Registers,
    Code,
    Memory(String),
    Console,
    Jump,
    Peek(String),
}

/// The variable or member at `column` of a line. Never a call, because
/// looking at a value must not change the program.
pub fn expression_at(line: &str, column: usize) -> Option<&str> {
    let bytes = line.as_bytes();
    let word = |i: usize| bytes.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
    if !word(column) {
        return None;
    }
    let mut end = column;
    while word(end) {
        end += 1;
    }
    let mut start = column;
    loop {
        while start > 0 && word(start - 1) {
            start -= 1;
        }
        let link = ["->", "::", "."].iter().find(|l| bytes[..start].ends_with(l.as_bytes()));
        let Some(link) = link else { break };
        // What comes before may be the result of a call.
        if start == link.len() || !word(start - link.len() - 1) {
            return None;
        }
        start -= link.len();
    }
    let call = line.get(end..)?.trim_start().starts_with(['(', '!']) && !line[end..].trim_start().starts_with("!=");
    (!call && !bytes[start].is_ascii_digit()).then(|| line.get(start..end)).flatten()
}

pub struct Gdb {
    pub outgoing: Vec<u8>,
    pub view: View,
    pub registers: Vec<(String, String)>,
    pub code: Vec<Instruction>,
    /// Start address and bytes.
    pub memory: Option<(u64, Vec<u8>)>,
    pub memory_error: String,
    pub memory_at: String,
    /// Registers, instructions and memory are only read while they are shown.
    pub low_level: bool,
    /// Where the Linux files are for this system.
    mount: String,
    input: Vec<u8>,
    token: u32,
    pending: Vec<(u32, u32, Ask)>,
    /// Counts the stops. Answers for an earlier one are dropped.
    stop: u32,
    placed: Vec<Placed>,
    /// Breakpoints with a message so far, which gives each its number.
    logs: u32,
    wanted: Vec<Breakpoint>,
    /// Whether every exception is wanted, and the number once GDB knows.
    exceptions: bool,
    catching: Option<u32>,
    /// Watched variables to give up at the next stop.
    given_up: Vec<u32>,
    /// The condition of the breakpoint that comes next could not be checked.
    unknown: bool,
    /// Stopped only to change breakpoints, goes on by itself.
    silent: bool,
    /// The running step to the next line, and where it began.
    step: Option<(&'static str, Frame)>,
    open: Vec<String>,
    before: Vec<(String, String)>,
    objects: u32,
    register_names: Vec<String>,
    pub attached: bool,
    stop_at_main: bool,
    /// The first function, with options for its breakpoint.
    /// Function where the program begins. Without it, `main` is taken.
    entry: String,
    /// Functions that end the program after a failure.
    ends: &'static [&'static str],
    /// Symbols of a kernel, which the machine provides before it waits.
    kernel: Option<String>,
    socket: String,
    symbols: bool,
    waiting: bool,
}

/// Function names of the kernel without what only the compiler needs.
/// "anyos_kernel[85ffd465cda5e294]::task::run" becomes "task::run".
fn readable(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some((before, after)) = rest.split_once('[') {
        out.push_str(before);
        match after.split_once(']') {
            Some((id, after)) if id.len() >= 14 && id.bytes().all(|b| b.is_ascii_hexdigit()) => rest = after,
            _ => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace("anyos_kernel::", "")
}

impl core::ops::Deref for Gdb {
    type Target = View;
    fn deref(&self) -> &View {
        &self.view
    }
}

impl core::ops::DerefMut for Gdb {
    fn deref_mut(&mut self) -> &mut View {
        &mut self.view
    }
}

impl Gdb {
    /// `program` and `socket` are paths in the Linux environment.
    pub fn new(mount: &str, program: &str, socket: &str, breakpoints: &[Breakpoint]) -> Self {
        let mut gdb = Self::prepared(mount, socket, breakpoints);
        gdb.send(Ask::Program, &format!("-file-exec-and-symbols {}", quote(program)));
        gdb
    }

    /// A machine whose kernel loads the driver from `folder`. The machine
    /// reports where, so GDB finds it before it runs.
    pub fn driver(mount: &str, folder: &str, socket: &str, breakpoints: &[Breakpoint]) -> Self {
        let mut gdb = Self::prepared(mount, socket, breakpoints);
        // Else GDB would look for the libraries of a Linux process.
        gdb.view.machine = true;
        gdb.view.can_watch = false;
        gdb.send(Ask::Ignore, "-gdb-set osabi none");
        gdb.send(Ask::Ignore, "-gdb-set architecture i386:x86-64");
        gdb.send(Ask::Program, &format!("-gdb-set solib-search-path {folder}"));
        gdb.entry = String::from("-f anyos_module_init");
        gdb.kernel = Some(format!("{folder}/kernel.sym"));
        gdb
    }

    /// A machine that starts the kernel `program`.
    pub fn kernel(mount: &str, program: &str, socket: &str, breakpoints: &[Breakpoint]) -> Self {
        let mut gdb = Self::prepared(mount, socket, breakpoints);
        gdb.view.machine = true;
        gdb.view.can_watch = false;
        gdb.send(Ask::Ignore, "-gdb-set osabi none");
        gdb.send(Ask::Program, &format!("-file-exec-and-symbols {}", quote(program)));
        gdb.entry = String::from("kernel_main");
        gdb
    }

    fn prepared(mount: &str, socket: &str, breakpoints: &[Breakpoint]) -> Self {
        let mut gdb = Self {
            outgoing: Vec::new(),
            view: View::default(),
            registers: Vec::new(),
            code: Vec::new(),
            memory: None,
            memory_error: String::new(),
            memory_at: String::from("$sp"),
            low_level: false,
            mount: String::from(mount),
            input: Vec::new(),
            token: 0,
            pending: Vec::new(),
            stop: 0,
            placed: Vec::new(),
            logs: 0,
            wanted: breakpoints.to_vec(),
            exceptions: false,
            catching: None,
            given_up: Vec::new(),
            unknown: false,
            silent: false,
            step: None,
            open: Vec::new(),
            before: Vec::new(),
            objects: 0,
            register_names: Vec::new(),
            attached: false,
            stop_at_main: false,
            entry: String::from("main"),
            ends: &[],
            kernel: None,
            socket: String::from(socket),
            symbols: false,
            waiting: false,
        };
        for option in [
            "mi-async on",
            "confirm off",
            "pagination off",
            "width 0",
            "debuginfod enabled off",
            // The debugger sees the same files as the program.
            "sysroot /",
            "print elements 200",
            "disassembly-flavor intel",
        ] {
            gdb.send(Ask::Ignore, &format!("-gdb-set {option}"));
        }
        // Programs in Go name the script there that shows their values.
        let trusted = quote(&format!("add-auto-load-safe-path {}", super::go::PRINTERS));
        gdb.send(Ask::Ignore, &format!("-interpreter-exec console {trusted}"));
        gdb.send(Ask::Ignore, "-enable-pretty-printing");
        gdb.view.can_watch = true;
        for script in [LOG, JUMP] {
            gdb.python(&format!("exec(bytes.fromhex('{}').decode())", hex(script)));
        }
        gdb
    }

    fn python(&mut self, code: &str) {
        self.send(Ask::Ignore, &format!("-interpreter-exec console {}", quote(&format!("python {code}"))));
    }

    /// Leave the program running at the end instead of ending it.
    pub fn attached(mut self) -> Self {
        self.attached = true;
        self
    }

    /// Stop at the first line of the program.
    pub fn stop_at_main(mut self) -> Self {
        self.stop_at_main = true;
        self
    }

    /// Readable Rust collections. The folder comes with the toolchain. Its
    /// script fails with structures of C that have no name.
    pub fn rust_printers(&mut self, folder: &str) {
        let script = format!(
            "python import sys; sys.path.insert(0, '{folder}'); import gdb_lookup; \
             gdb.pretty_printers.append(lambda v: gdb_lookup.printer(v) if v.type.tag else None)"
        );
        self.send(Ask::Ignore, &format!("-interpreter-exec console {}", quote(&script)));
        // A panic only unwinds the thread, and the cause would be lost.
        if self.ends.is_empty() {
            self.ends = &[RUST_PANIC];
        }
    }

    /// Go ends a program by itself when nothing handles a panic. It has to stop
    /// before that.
    pub fn go_program(&mut self) {
        self.entry = String::from("main.main");
        self.ends = &[GO_PANIC, GO_FATAL];
    }

    /// `main` alone is the start of Rust itself, which has no source text. The
    /// one of the program is in a module with the name of its file.
    pub fn rust_program(&mut self, program: &str) {
        let name = program.rsplit('/').next().unwrap_or(program);
        self.entry = format!("{}::main", name.replace('-', "_"));
    }

    fn send(&mut self, ask: Ask, command: &str) {
        self.token += 1;
        self.pending.push((self.token, self.stop, ask));
        self.outgoing
            .extend_from_slice(format!("{}{command}\n", self.token).as_bytes());
    }

    /// The program waits at the socket.
    pub fn program_waits(&mut self) {
        self.waiting = true;
        self.connect();
    }

    fn connect(&mut self) {
        if !self.waiting || !self.symbols || self.state != State::Starting {
            return;
        }
        self.waiting = false;
        if let Some(file) = self.kernel.take() {
            self.send(Ask::Ignore, &format!("-file-symbol-file {}", quote(&file)));
        }
        self.place_breakpoints();
        if self.stop_at_main {
            let command = format!("-break-insert -t {}", self.entry);
            self.send(Ask::Entry, &command);
        }
        for function in self.ends {
            self.send(Ask::Ignore, &format!("-break-insert {function}"));
        }
        let command = format!("-target-select remote {}", self.socket);
        self.send(Ask::Connect, &command);
    }

    // ── Running ────────────────────────────────────────────────

    fn run(&mut self, command: &str) -> bool {
        if self.state != State::Stopped {
            return false;
        }
        self.remember();
        self.step = None;
        let command = format!("{command} --thread {}", self.thread);
        self.send(Ask::Resume, &command);
        true
    }

    /// A step to the next line.
    fn step_line(&mut self, command: &'static str) -> bool {
        let from = self.frames.first().cloned();
        let sent = self.run(command);
        if sent {
            self.step = from.map(|frame| (command, frame));
        }
        sent
    }

    /// The code of one line can lie in several pieces, as with the macros of
    /// Rust. GDB stops at each of them.
    fn same_line(&mut self, reason: &str, answer: &Item) -> bool {
        let Some((command, from)) = self.step.take() else { return false };
        let Some(frame) = answer.get("frame").map(|f| self.read_frame(f)) else { return false };
        if reason != "end-stepping-range" || answer.number("thread-id") != self.thread || !frame.continues(&from) {
            return false;
        }
        self.send(Ask::Resume, &format!("{command} --thread {}", self.thread));
        self.step = Some((command, frame));
        true
    }

    /// Steps work on instructions where the source is unknown.
    fn has_lines(&self) -> bool {
        self.frames.first().is_some_and(|f| !f.file_path.is_empty())
    }

    // ── Breakpoints ────────────────────────────────────────────

    fn differs(&self) -> bool {
        self.exceptions != self.catching.is_some()
            || !self.given_up.is_empty()
            || self.wanted.len() != self.placed.len()
            || self.wanted.iter().any(|w| !self.placed.iter().any(|p| p.wanted == *w))
    }

    fn place(&self, path: &str, line: u32) -> Option<String> {
        let path = path.strip_prefix(self.mount.as_str())?;
        Some(quote(&format!("{path}:{}", line + 1)))
    }

    fn place_breakpoints(&mut self) {
        for number in core::mem::take(&mut self.given_up) {
            self.send(Ask::Ignore, &format!("-break-delete {number}"));
        }
        match self.catching {
            None if self.exceptions && !self.machine => {
                // The answer brings the number.
                self.catching = Some(0);
                self.send(Ask::Catch, "-catch-throw");
            }
            Some(number) if !self.exceptions && number > 0 => {
                self.catching = None;
                self.send(Ask::Ignore, &format!("-break-delete {number}"));
            }
            _ => {}
        }
        let mut kept = Vec::new();
        for placed in core::mem::take(&mut self.placed) {
            if self.wanted.contains(&placed.wanted) {
                kept.push(placed);
            } else if let Some(number) = placed.number {
                self.send(Ask::Ignore, &format!("-break-delete {number}"));
            }
        }
        self.placed = kept;
        for wanted in self.wanted.clone() {
            if self.placed.iter().any(|p| p.wanted == wanted) {
                continue;
            }
            let place = match wanted.function.as_str() {
                "" => self.place(&wanted.file_path, wanted.line),
                name => Some(quote(name)),
            };
            self.placed.push(Placed {
                wanted: wanted.clone(),
                number: None,
                outcome: Outcome::Waiting,
            });
            let Some(place) = place else { continue };
            let mut command = String::from("-break-insert -f");
            if !wanted.enabled {
                command.push_str(" -d");
            }
            if !wanted.message.is_empty() {
                self.logs += 1;
                let (n, condition, message) = (self.logs, hex(&wanted.condition), hex(&wanted.message));
                self.python(&format!("anyos_log.add({n}, {}, '{condition}', '{message}')", wanted.hits));
                command.push_str(&format!(" -c \"$anyos_log({n})\""));
            } else {
                if !wanted.condition.is_empty() {
                    command.push_str(" -c ");
                    command.push_str(&quote(&wanted.condition));
                }
                if wanted.hits > 1 {
                    command.push_str(&format!(" -i {}", wanted.hits - 1));
                }
            }
            command.push(' ');
            command.push_str(&place);
            self.send(Ask::Break(wanted), &command);
        }
    }

    fn placed_at(&mut self, answer: &Item) {
        let Some(info) = answer.get("bkpt") else { return };
        let number = info.number("number");
        if let Some(placed) = self.placed.iter_mut().find(|p| p.number == Some(number)) {
            placed.outcome = outcome(info);
        }
    }

    // ── Looking at the program ─────────────────────────────────

    fn here(&self) -> String {
        format!("--thread {} --frame {}", self.thread, self.frame)
    }

    /// Asks for everything that is shown for the chosen thread and frame.
    fn look(&mut self) {
        self.stop += 1;
        self.send(Ask::Threads, "-thread-info");
        let frames = format!("-stack-list-frames --thread {} 0 {MAX_FRAMES}", self.thread);
        self.send(Ask::Frames, &frames);
        let mut old = Vec::new();
        for variable in self.locals.iter().chain(&self.watches) {
            if !variable.object.is_empty() {
                old.push(variable.object.clone());
            }
        }
        for object in old {
            self.send(Ask::Ignore, &format!("-var-delete {object}"));
        }
        self.locals.clear();
        let locals = format!("-stack-list-variables {} --no-values", self.here());
        self.send(Ask::Locals, &locals);
        for i in 0..self.watches.len() {
            let name = self.watches[i].name.clone();
            self.watches[i] = Variable { path: watch_path(&name), name: name.clone(), ..Default::default() };
            self.create(watch_path(&name), &name);
        }
        self.look_closer();
    }

    /// Registers, instructions and memory.
    pub fn look_closer(&mut self) {
        if !self.low_level || !self.is_stopped() {
            return;
        }
        let here = self.here();
        if self.register_names.is_empty() {
            self.send(Ask::RegisterNames, "-data-list-register-names");
        }
        let registers: Vec<String> = (0..24).map(|n| format!("{n}")).collect();
        self.send(
            Ask::Registers,
            &format!("-data-list-register-values {here} --skip-unavailable x {}", registers.join(" ")),
        );
        self.send(Ask::Code, &format!("-data-disassemble {here} -s $pc -e \"$pc + 96\" -- 2"));
        self.read_memory();
    }

    pub fn show_memory(&mut self, at: &str) {
        self.memory_at = String::from(at.trim());
        if self.is_stopped() {
            self.read_memory();
        }
    }

    fn read_memory(&mut self) {
        if self.memory_at.is_empty() {
            return;
        }
        let command = format!(
            "-data-read-memory-bytes {} {} 256",
            self.here(),
            quote(&self.memory_at)
        );
        self.send(Ask::Memory(self.memory_at.clone()), &command);
    }

    // ── Variables ──────────────────────────────────────────────

    fn create(&mut self, path: String, expression: &str) {
        self.objects += 1;
        let command = format!(
            "-var-create {} v{} * {}",
            self.here(),
            self.objects,
            quote(expression)
        );
        self.send(Ask::Create { path }, &command);
    }

    fn children(&mut self, object: String) {
        let command = format!("-var-list-children --all-values {object} 0 {MAX_CHILDREN}");
        self.send(Ask::Children { object }, &command);
    }

    /// Keeps the values to mark what the next step changes.
    fn remember(&mut self) {
        fn collect(list: &[Variable], prefix: &str, out: &mut Vec<(String, String)>) {
            for v in list {
                out.push((format!("{prefix}{}", v.path), v.value.clone()));
                collect(&v.children, prefix, out);
            }
        }
        let mut before = Vec::new();
        let scope = self.scope();
        collect(&self.locals, &scope, &mut before);
        collect(&self.watches, &scope, &mut before);
        self.before = before;
    }

    fn scope(&self) -> String {
        let function = self.current_frame().map_or("", |f| f.function.as_str());
        format!("{} {function} ", self.thread)
    }

    fn fill(&mut self, info: &Item, path: String, name: String) -> Variable {
        let value = info.string("value");
        let key = format!("{}{path}", self.scope());
        let changed = self.before.iter().any(|b| b.0 == key && b.1 != value);
        let dynamic = info.text("dynamic") == "1";
        Variable {
            name,
            type_name: info.string("type"),
            parts: info.number("numchild") > 0
                || (dynamic && info.text("displayhint") != "string" && info.text("has_more") != "0"),
            open: self.open.contains(&path),
            changed,
            children: Vec::new(),
            object: info.string("name"),
            missing: false,
            path,
            value,
            expression: String::new(),
        }
    }

    // ── Answers ────────────────────────────────────────────────

    fn line(&mut self, line: &[u8], events: &mut Vec<Event>) {
        let digits = line.iter().take_while(|b| b.is_ascii_digit()).count();
        let token = core::str::from_utf8(&line[..digits]).unwrap_or("").parse::<u32>().ok();
        let Some(&kind) = line.get(digits) else { return };
        let mut reader = Reader { data: line, at: digits + 1 };
        match kind {
            b'~' | b'&' => {
                let text = reader.quoted();
                // The echo of commands and the chatter at the start stay hidden.
                if self.pending.iter().any(|p| matches!(p.2, Ask::Console)) && kind == b'~' {
                    events.push(Event::Console(text));
                } else if let Some(message) = text.strip_prefix(LOGGED) {
                    events.push(Event::Message(String::from(message)));
                } else if text.starts_with("Error in testing") {
                    // GDB stops then, whatever the condition would say.
                    self.unknown = true;
                    events.push(Event::Console(text));
                }
            }
            b'^' | b'*' | b'=' => {
                let name = reader.word();
                reader.take(b',');
                let answer = Item::Tuple(reader.fields(0));
                match kind {
                    b'^' => self.result(token, &name, &answer, events),
                    b'*' if name == "stopped" => self.stopped(&answer, events),
                    b'*' if name == "running" && self.state == State::Stopped => {
                        self.state = State::Running;
                        self.stop += 1;
                        events.push(Event::Running);
                    }
                    b'=' if name == "breakpoint-modified" => {
                        self.placed_at(&answer);
                        events.push(Event::Changed);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn result(&mut self, token: Option<u32>, name: &str, answer: &Item, events: &mut Vec<Event>) {
        let Some(i) = self.pending.iter().position(|p| Some(p.0) == token) else {
            return;
        };
        let (_, stop, ask) = self.pending.remove(i);
        let failed = name == "error";
        let message = answer.string("msg");
        match ask {
            Ask::Ignore => return,
            Ask::Entry => {
                if failed && self.entry != "main" {
                    self.send(Ask::Ignore, "-break-insert -t main");
                }
                return;
            }
            Ask::Program if failed => return self.fail(message, events),
            Ask::Program => {
                self.symbols = true;
                self.connect();
                return;
            }
            Ask::Connect if failed => return self.fail(message, events),
            Ask::Connect => {
                // The stop at the very first instruction is not interesting.
                if self.state == State::Starting {
                    self.state = State::Running;
                    self.send(Ask::Resume, "-exec-continue");
                    events.push(Event::Running);
                }
                return;
            }
            Ask::Catch => {
                self.catching = answer.get("bkpt").map(|b| b.number("number")).filter(|_| !failed);
                if failed {
                    // Else it would be asked for at every stop.
                    self.exceptions = false;
                }
                return;
            }
            Ask::ChangeName { name } => {
                let expression = answer.string("path_expr");
                if failed || expression.is_empty() {
                    events.push(Event::Refused);
                } else if stop == self.stop {
                    self.watch_change(name, expression);
                }
                return;
            }
            Ask::ChangeSize { name, expression } => {
                if failed || !(1..=MOST_WATCHED).contains(&answer.number("value")) {
                    events.push(Event::Refused);
                } else if stop == self.stop {
                    let command = format!("-data-evaluate-expression {} {}", self.here(), quote(&format!("&({expression})")));
                    self.send(Ask::ChangePlace { name, expression }, &command);
                }
                return;
            }
            Ask::ChangePlace { name, expression } => {
                if failed {
                    // It lives in a register. GDB would then stop the program
                    // after every single instruction to look.
                    events.push(Event::Refused);
                } else if stop == self.stop {
                    let command = format!("-break-watch {} {}", self.here(), quote(&expression));
                    self.send(Ask::Change { name }, &command);
                }
                return;
            }
            Ask::Change { name } => {
                match answer.get("wpt").filter(|_| !failed) {
                    Some(info) => {
                        let id = info.number("number");
                        self.stops.push(Stop { id, name });
                        events.push(Event::Changed);
                    }
                    None => events.push(Event::Refused),
                }
                return;
            }
            Ask::Resume if failed => {
                events.push(Event::Console(format!("{message}\n")));
                return;
            }
            Ask::Resume => return,
            Ask::Break(wanted) => {
                if let Some(placed) = self.placed.iter_mut().find(|p| p.wanted == wanted) {
                    if failed {
                        placed.outcome = Outcome::Failed(message);
                    } else if let Some(info) = answer.get("bkpt") {
                        placed.number = Some(info.number("number"));
                        placed.outcome = outcome(info);
                    }
                } else if let Some(info) = answer.get("bkpt") {
                    // Removed again before the answer came.
                    let command = format!("-break-delete {}", info.number("number"));
                    self.send(Ask::Ignore, &command);
                }
                events.push(Event::Changed);
                return;
            }
            Ask::Peek(name) => {
                let value = Some(answer.string("value")).filter(|v| !failed && stop == self.stop && !v.is_empty());
                events.push(Event::Value(name, value));
                return;
            }
            Ask::Jump if failed => {
                events.push(Event::CannotJump);
                return;
            }
            Ask::Console | Ask::Jump => {
                if failed {
                    events.push(Event::Console(format!("{message}\n")));
                } else if self.is_stopped() {
                    self.remember();
                    self.look();
                }
                return;
            }
            Ask::RegisterNames => {
                self.register_names = texts(answer.list("register-names"));
                return;
            }
            _ => {}
        }
        if stop != self.stop || !self.is_stopped() {
            return;
        }
        match ask {
            Ask::Threads => {
                let threads = answer.list("threads").iter().map(|t| Thread {
                    id: t.number("id"),
                    name: match t.text("name") {
                        "" => t.string("target-id"),
                        name => String::from(name),
                    },
                    frame: t.get("frame").map_or_else(Frame::default, |f| self.read_frame(f)),
                });
                self.threads = threads.collect();
                if self.machine {
                    // "Thread 1" is the processor that the kernel calls 0.
                    for thread in &mut self.view.threads {
                        let number = thread.name.rsplit(' ').next().and_then(|n| n.parse::<u32>().ok());
                        thread.name = format!("{}", number.unwrap_or(thread.id).saturating_sub(1));
                    }
                    self.view.threads.sort_by_key(|t| t.name.parse::<u32>().unwrap_or(0));
                }
            }
            Ask::Frames => {
                self.frames = answer.list("stack").iter().map(|f| self.read_frame(f)).collect();
                // The stack of a kernel thread begins with an empty entry.
                let depth = stack_depth(&self.frames);
                self.frames.truncate(depth);
                if self.frames.len() > 1 && self.frames.last().is_some_and(|f| f.address.trim_start_matches("0x").trim_matches('0').is_empty()) {
                    self.frames.pop();
                }
            }
            Ask::Locals => {
                let mut names: Vec<String> = Vec::new();
                for variable in answer.list("variables") {
                    // Inner variables hide outer ones of the same name.
                    let name = variable.string("name");
                    // The compiler makes these for a loop over a range.
                    let made = ["__for_range", "__for_begin", "__for_end"].contains(&name.as_str())
                        // Results without a name in Go.
                        || name.starts_with('~');
                    if !made && !names.contains(&name) {
                        names.push(name);
                    }
                }
                for name in names {
                    self.locals.push(Variable {
                        name: name.clone(),
                        path: name.clone(),
                        ..Default::default()
                    });
                    self.create(name.clone(), &name);
                }
            }
            Ask::Create { path } => {
                let Some(old) = self.variable(|v| v.path == path) else { return };
                let name = old.name.clone();
                let new = if failed {
                    Variable { name, missing: true, path: path.clone(), ..Default::default() }
                } else {
                    self.fill(answer, path.clone(), name)
                };
                let load = (new.open && new.parts).then(|| new.object.clone());
                if let Some(old) = self.variable(|v| v.path == path) {
                    *old = new;
                }
                if let Some(object) = load {
                    self.children(object);
                }
            }
            Ask::Children { object } => self.read_children(&object, answer),
            Ask::Assign => {
                if failed {
                    events.push(Event::Console(format!("{message}\n")));
                }
                self.remember();
                self.look();
            }
            Ask::Registers if !failed => {
                self.registers = answer
                    .list("register-values")
                    .iter()
                    .filter_map(|r| {
                        let name = self.register_names.get(r.number("number") as usize)?;
                        Some((name.clone(), r.string("value")))
                    })
                    .collect();
            }
            Ask::Code => {
                self.code = answer
                    .list("asm_insns")
                    .iter()
                    .enumerate()
                    .map(|(i, line)| Instruction {
                        address: line.string("address"),
                        bytes: line.string("opcodes"),
                        text: line.string("inst"),
                        current: i == 0,
                    })
                    .collect();
            }
            Ask::Memory(at) if at == self.memory_at => {
                self.memory = answer.list("memory").first().and_then(|block| {
                    let start = block.text("begin").strip_prefix("0x")?;
                    Some((u64::from_str_radix(start, 16).ok()?, bytes(block.text("contents"))))
                });
                self.memory_error = message;
            }
            _ => {}
        }
        events.push(Event::Changed);
    }

    fn read_children(&mut self, object: &str, answer: &Item) {
        // GDB groups the members of a class by their access. The groups have
        // no type, their members belong directly under the object.
        let group = |c: &Item| {
            c.text("type").is_empty() && matches!(c.text("exp"), "public" | "private" | "protected")
        };
        let mut parent = object;
        let mut target = self.variable(|v| v.object == parent).map(|v| v.path.clone());
        if target.is_none() {
            parent = object.rsplit_once('.').map_or("", |p| p.0);
            target = self.variable(|v| v.object == parent).map(|v| v.path.clone());
        }
        let Some(path) = target else { return };
        let mut list = Vec::new();
        for child in answer.list("children") {
            if group(child) {
                self.children(child.string("name"));
                continue;
            }
            let name = child.string("exp");
            list.push(self.fill(child, format!("{path}/{name}"), name));
        }
        for child in &list {
            if child.open && child.parts {
                self.children(child.object.clone());
            }
        }
        if let Some(variable) = self.variable(|v| v.path == path) {
            if parent == object {
                variable.children = list;
            } else {
                variable.children.extend(list);
            }
        }
    }

    fn read_frame(&self, info: &Item) -> Frame {
        let file = info.text("fullname");
        Frame {
            level: info.number("level"),
            function: match info.text("func") {
                "" | "??" => info.string("addr"),
                name => readable(name),
            },
            file_path: if file.is_empty() { String::new() } else { format!("{}{file}", self.mount) },
            line: info.number("line").saturating_sub(1),
            address: info.string("addr"),
        }
    }

    fn fail(&mut self, message: String, events: &mut Vec<Event>) {
        self.state = State::Ended;
        events.push(Event::Failed(message));
    }

    fn stopped(&mut self, answer: &Item, events: &mut Vec<Event>) {
        if matches!(self.state, State::Starting | State::Ended) {
            return;
        }
        let reason = answer.text("reason");
        let unknown = core::mem::take(&mut self.unknown);
        if reason.starts_with("exited") {
            self.state = State::Ended;
            // The exit code is written in octal.
            let code = match reason {
                "exited-normally" => Some(0),
                "exited" => u32::from_str_radix(answer.text("exit-code"), 8).ok(),
                "exited-signalled" => super::program_end::signal_code(answer.text("signal-name")),
                _ => None,
            };
            events.push(Event::Ended(code));
            return;
        }
        if self.same_line(reason, answer) {
            self.state = State::Running;
            return;
        }
        self.state = State::Stopped;
        self.stop += 1;
        let interrupted = reason == "signal-received"
            && matches!(answer.text("signal-name"), "SIGINT" | "0");
        if core::mem::take(&mut self.silent) && interrupted {
            self.place_breakpoints();
            self.send(Ask::Resume, "-exec-continue");
            // The user does not see this stop.
            self.state = State::Running;
            return;
        }
        self.aborted = answer.text("signal-name") == "SIGABRT";
        self.failed = reason == "signal-received" && !interrupted && !self.aborted;
        self.place_breakpoints();
        self.thread = answer.number("thread-id").max(1);
        self.frame = 0;
        self.frames = answer.get("frame").map(|f| self.read_frame(f)).into_iter().collect();
        let function = self.frames.first().map_or("", |f| f.function.as_str());
        let fatal = self.ends.contains(&function);
        let panicked = matches!(function, GO_PANIC | RUST_PANIC);
        let thrown = reason == "breakpoint-hit" && self.catching.is_some_and(|n| n > 0 && n == answer.number("bkptno"));
        self.aborted |= fatal || thrown;
        self.touched = self.touch(reason, answer);
        let text = match reason {
            "breakpoint-hit" if fatal => String::from(if panicked { "The program panicked" } else { "The program aborted" }),
            "breakpoint-hit" if thrown => String::from("An exception was thrown"),
            "watchpoint-trigger" => String::from("A variable changed"),
            "watchpoint-scope" => String::from("The function has returned"),
            "breakpoint-hit" if unknown => String::from("The condition cannot be checked here"),
            "breakpoint-hit" => String::from("Breakpoint"),
            "end-stepping-range" | "location-reached" => String::from("Step"),
            "function-finished" => String::from("Function finished"),
            "signal-received" if interrupted => String::from("Paused"),
            "signal-received" => match answer.text("signal-name") {
                "SIGSEGV" => String::from("Invalid memory access"),
                "SIGFPE" => String::from("Arithmetic error"),
                "SIGABRT" => String::from("The program aborted"),
                "SIGILL" => String::from("Invalid instruction"),
                name => String::from(name),
            },
            _ => String::from("Paused"),
        };
        self.look();
        events.push(Event::Stopped(text));
    }
}

impl Gdb {
    fn watch_change(&mut self, name: String, expression: String) {
        let command = format!("-data-evaluate-expression {} {}", self.here(), quote(&format!("sizeof ({expression})")));
        self.send(Ask::ChangeSize { name, expression }, &command);
    }

    /// The watched variable that a stop is about.
    fn touch(&mut self, reason: &str, answer: &Item) -> Option<Touched> {
        let (id, values) = match reason {
            "watchpoint-trigger" => {
                let value = answer.get("value")?;
                (answer.get("wpt")?.number("number"), Some((value.string("old"), value.string("new"))))
            }
            "watchpoint-scope" => (answer.number("wpnum"), None),
            _ => return None,
        };
        let name = self.stops.iter().find(|s| s.id == id)?.name.clone();
        let gone = values.is_none();
        if gone {
            self.stops.retain(|s| s.id != id);
        }
        Some(Touched { name, values, gone })
    }
}

impl Engine for Gdb {
    fn view(&self) -> &View {
        &self.view
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty()
    }

    fn outgoing(&mut self) -> &mut Vec<u8> {
        &mut self.outgoing
    }

    fn machine(&self) -> Option<&Gdb> {
        Some(self)
    }

    fn machine_mut(&mut self) -> Option<&mut Gdb> {
        Some(self)
    }

    fn resume(&mut self) -> bool {
        self.run("-exec-continue")
    }

    fn pause(&mut self) -> bool {
        if self.state != State::Running {
            return false;
        }
        self.silent = false;
        self.send(Ask::Ignore, "-exec-interrupt --all");
        true
    }

    fn step_over(&mut self) -> bool {
        if self.has_lines() { self.step_line("-exec-next") } else { self.run("-exec-next-instruction") }
    }

    fn step_into(&mut self) -> bool {
        if self.has_lines() { self.step_line("-exec-step") } else { self.run("-exec-step-instruction") }
    }

    fn step_out(&mut self) -> bool {
        if self.frames.len() < 2 {
            return false;
        }
        self.run("-exec-finish")
    }

    fn run_to(&mut self, path: &str, line: u32) -> bool {
        let Some(place) = self.place(path, line).filter(|_| self.is_stopped()) else {
            return false;
        };
        self.send(Ask::Ignore, &format!("-break-insert -t {place}"));
        self.resume()
    }

    fn jump_to(&mut self, path: &str, line: u32) -> bool {
        let Some(path) = path.strip_prefix(self.mount.as_str()).filter(|_| self.is_stopped()) else {
            return false;
        };
        let code = format!("python anyos_jump(bytes.fromhex('{}').decode())", hex(&format!("{path}:{}", line + 1)));
        self.frame = 0;
        let command = format!("-interpreter-exec {} console {}", self.here(), quote(&code));
        self.send(Ask::Jump, &command);
        true
    }

    fn select_thread(&mut self, id: u32) {
        if self.is_stopped() && self.threads.iter().any(|t| t.id == id) {
            self.remember();
            self.thread = id;
            self.frame = 0;
            self.look();
        }
    }

    fn select_frame(&mut self, level: u32) {
        if self.is_stopped() && self.frames.iter().any(|f| f.level == level) {
            self.remember();
            self.frame = level;
            self.look();
        }
    }

    fn watch(&mut self, expression: &str) {
        let expression = expression.trim();
        if expression.is_empty() || self.watches.iter().any(|w| w.name == expression) {
            return;
        }
        self.watches.push(Variable {
            name: String::from(expression),
            path: watch_path(expression),
            ..Default::default()
        });
        if self.is_stopped() {
            self.create(watch_path(expression), expression);
        }
    }

    fn unwatch(&mut self, expression: &str) {
        if let Some(i) = self.watches.iter().position(|w| w.name == expression) {
            let object = self.watches.remove(i).object;
            if !object.is_empty() && self.is_stopped() {
                self.send(Ask::Ignore, &format!("-var-delete {object}"));
            }
        }
    }

    fn set_open(&mut self, path: &str, open: bool) {
        self.open.retain(|p| p != path);
        if open {
            self.open.push(String::from(path));
        }
        let stopped = self.is_stopped();
        let Some(variable) = self.variable(|v| v.path == path) else {
            return;
        };
        variable.open = open;
        if open && stopped && variable.children.is_empty() && !variable.object.is_empty() {
            let object = variable.object.clone();
            self.children(object);
        }
    }

    fn assign(&mut self, path: &str, value: &str) -> bool {
        let object = match self.variable(|v| v.path == path) {
            Some(v) if !v.object.is_empty() => v.object.clone(),
            _ => return false,
        };
        self.is_stopped() && {
            self.send(Ask::Assign, &format!("-var-assign {object} {}", quote(value)));
            true
        }
    }

    /// Asks for the value of an expression from `expression_at`.
    fn peek(&mut self, expression: &str) -> bool {
        self.is_stopped() && self.thread != 0 && {
            let command = format!("-data-evaluate-expression {} {}", self.here(), quote(expression));
            self.send(Ask::Peek(String::from(expression)), &command);
            true
        }
    }

    /// Runs a command as typed at the debugger's own prompt.
    fn command(&mut self, text: &str) {
        let command = if self.thread != 0 && self.is_stopped() {
            format!("-interpreter-exec {} console {}", self.here(), quote(text))
        } else {
            format!("-interpreter-exec console {}", quote(text))
        };
        self.send(Ask::Console, &command);
    }

    /// Ends the session. An attached program goes on without the debugger.
    fn finish(&mut self) {
        if self.state == State::Stopped {
            // There is no machine command to end a program.
            let command = match self.attached {
                true => "-target-detach",
                false => "-interpreter-exec console \"kill\"",
            };
            self.send(Ask::Ignore, command);
        }
        self.send(Ask::Ignore, "-gdb-exit");
    }

    fn feed(&mut self, data: &[u8]) -> Vec<Event> {
        self.input.extend_from_slice(data);
        let mut events = Vec::new();
        while let Some(end) = self.input.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.input.drain(..=end).collect();
            let line = line.trim_ascii();
            if !line.is_empty() {
                self.line(line, &mut events);
            }
        }
        events
    }

    fn outcome(&self, breakpoint: &Breakpoint) -> Outcome {
        self.placed
            .iter()
            .find(|p| p.wanted == *breakpoint)
            .map_or(Outcome::Waiting, |p| p.outcome.clone())
    }

    fn set_breakpoints(&mut self, wanted: &[Breakpoint]) {
        self.wanted = wanted.to_vec();
        self.apply();
    }

    fn set_every_exception(&mut self, on: bool) {
        self.exceptions = on;
        self.apply();
    }

    fn stop_on_change(&mut self, path: &str) -> bool {
        if !self.is_stopped() || !self.can_watch {
            return false;
        }
        let Some(variable) = self.variable(|v| v.path == path && !v.object.is_empty()) else { return false };
        let (name, object) = (variable.name.clone(), variable.object.clone());
        self.send(Ask::ChangeName { name }, &format!("-var-info-path-expression {object}"));
        true
    }

    fn forget_change(&mut self, id: u32) {
        self.stops.retain(|s| s.id != id);
        self.given_up.push(id);
        self.apply();
    }
}

impl Gdb {
    /// Tells GDB about changed breakpoints as soon as the program stands still.
    fn apply(&mut self) {
        match self.state {
            State::Stopped => self.place_breakpoints(),
            // The program has to stand still for the change.
            State::Running if self.differs() && !self.silent => {
                self.silent = true;
                self.send(Ask::Ignore, "-exec-interrupt --all");
            }
            _ => {}
        }
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn watch_path(expression: &str) -> String {
    format!("watch {expression}")
}

fn outcome(info: &Item) -> Outcome {
    match info.text("addr") {
        "<PENDING>" => Outcome::Waiting,
        _ => {
            // Code for several places has the line only in the places.
            let line = match info.number("line") {
                0 => info.list("locations").first().map_or(0, |l| l.number("line")),
                line => line,
            };
            Outcome::Set(line.saturating_sub(1))
        }
    }
}

fn texts(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .map(|i| match i {
            Item::Text(text) => text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn bytes(hex: &str) -> Vec<u8> {
    let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
    hex.as_bytes()
        .chunks_exact(2)
        .map(|c| digit(c[0]) << 4 | digit(c[1]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_with_nesting_and_escapes() {
        let text = br#"a="x\"\n\303\244",b={c="1",d=[]},e=[f={g="2"},f={g="3"}],h=["p","q"]"#;
        let item = Item::Tuple(Reader { data: text, at: 0 }.fields(0));
        assert_eq!(item.text("a"), "x\"\n\u{e4}");
        assert_eq!(item.get("b").unwrap().number("c"), 1);
        assert_eq!(item.list("e")[1].text("g"), "3");
        assert_eq!(texts(item.list("h")), ["p", "q"]);
    }

    #[test]
    fn names_of_kernel_functions() {
        assert_eq!(readable("anyos_kernel[85ffd465cda5e294]::task::run"), "task::run");
        assert_eq!(readable("<[u8; 4] as core[85ffd465cda5e294]::fmt::Debug>::fmt"), "<[u8; 4] as core::fmt::Debug>::fmt");
        assert_eq!(readable("operator[]"), "operator[]");
    }

    #[test]
    fn frames_that_handle_a_failure() {
        let handles = |function: &str| Frame { function: function.into(), ..Default::default() }.handles_failure();
        for name in ["panic::panic", "core::panicking::panic_fmt", "std::panicking::begin_panic_handler::{closure#0}", "abort", "__pthread_kill_implementation", "core::option::unwrap_failed", "runtime.gopanic"] {
            assert!(handles(name), "{name}");
        }
        for name in ["main", "drivers::usb::uhci::init_controller", "tasks::panic", "<Store as core::ops::Drop>::drop", ""] {
            assert!(!handles(name), "{name}");
        }
    }

    #[test]
    fn frames_without_a_name() {
        let nameless = |function: &str, file: &str| Frame { function: function.into(), file_path: file.into(), ..Default::default() }.is_nameless();
        assert!(nameless("0x00000000047ee0b1", "") && nameless("", ""));
        assert!(!nameless("__libc_start_main", "") && !nameless("0x1000", "/p/a.c"));
    }

    #[test]
    fn kernel_stacks_end_at_the_program() {
        let depth = |all: &[&str]| {
            let frames: Vec<Frame> = all.iter().map(|a| Frame { address: (*a).into(), ..Default::default() }).collect();
            stack_depth(&frames)
        };
        assert_eq!(depth(&["0xffffffff86c79aa4", "0xffffffff80100000", "0x0000000000000001", "0x47bda8"]), 2);
        assert_eq!(depth(&["0x401000", "0x7f0000001000"]), 2);
        assert_eq!(depth(&["0xffffffff80100000"]), 1);
        assert_eq!(depth(&[]), 0);
    }

    #[test]
    fn breakpoints_stay_with_their_text() {
        let at = |line| Breakpoint { line, ..Default::default() };
        // Enter in line 4, at its end and at its start.
        assert_eq!(at(4).moved(10, 11, 5, false), 4);
        assert_eq!(at(4).moved(10, 11, 5, true), 5);
        assert_eq!(at(7).moved(10, 11, 5, false), 8);
        assert_eq!(at(3).moved(10, 11, 5, true), 3);
        // Three lines gone below line 4.
        assert_eq!(at(8).moved(10, 7, 4, false), 5);
        assert_eq!(at(6).moved(10, 7, 4, false), 4);
        assert_eq!(at(2).moved(10, 7, 4, false), 2);
    }

    #[test]
    fn values_under_the_pointer() {
        let at = |line: &'static str, word: &str| expression_at(line, line.find(word).unwrap());
        assert_eq!(at("    sum += p.x * i + q->next.y;", "sum"), Some("sum"));
        assert_eq!(at("    sum += p.x * i + q->next.y;", "x"), Some("p.x"));
        assert_eq!(at("    sum += p.x * i + q->next.y;", "next"), Some("q->next"));
        assert_eq!(at("    sum += p.x * i + q->next.y;", "y"), Some("q->next.y"));
        assert_eq!(at("std::cout << limits::most", "most"), Some("limits::most"));
        for (line, word) in [("run(a)", "run"), ("make().size", "size"), ("list[2].size", "size"), ("println!(x)", "println"), ("x = 42", "42"), (".y", "y")] {
            assert_eq!(at(line, word), None, "{line}");
        }
        assert_eq!(at("if (a != b)", "a"), Some("a"));
        assert_eq!(expression_at("a b", 1), None);
        assert_eq!(expression_at("ä", 0), None);
        assert_eq!(expression_at("a", 9), None);
    }

    #[test]
    fn broken_answers_end() {
        for text in ["a=[", "a={b", "]]]", "a=[x=[y={", "=,=,", "\"\\"] {
            let _ = Reader { data: text.as_bytes(), at: 0 }.fields(0);
        }
        let mut gdb = Gdb::new("", "/p", "/s", &[]);
        gdb.feed(b"^\n*\n99^done\n*stopped\n~\n\xff\xfe\n");
        assert_eq!(gdb.state, State::Starting);
    }

    /// Debugs tests/compat/debuggee.c with the GDB of this computer.
    #[cfg(target_os = "linux")]
    mod real {
        use super::*;
        use std::io::{Read, Write};
        use std::process::{Child, Command, Stdio};
        use std::sync::mpsc::{channel, Receiver};
        use std::time::{Duration, Instant};

        struct Session {
            gdb: Gdb,
            child: Child,
            output: Receiver<Vec<u8>>,
            events: Vec<Event>,
        }

        const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/compat/debuggee.c");

        fn line(text: &str) -> u32 {
            let source = std::fs::read_to_string(SOURCE).unwrap();
            source.lines().position(|l| l.contains(text)).unwrap() as u32
        }

        fn at(text: &str, condition: &str) -> Breakpoint {
            let path = std::fs::canonicalize(SOURCE).unwrap();
            Breakpoint {
                file_path: format!("/mnt{}", path.display()),
                line: line(text),
                enabled: true,
                condition: String::from(condition),
                ..Default::default()
            }
        }

        impl Session {
            fn new(name: &str, breakpoints: &[Breakpoint]) -> Option<Self> {
                let source = std::fs::canonicalize(SOURCE).unwrap();
                Self::of(name, "cc", &["-O0", "-pthread"], source.to_str().unwrap(), breakpoints)
            }

            /// Builds a source text of the test itself.
            fn written(name: &str, compiler: &str, text: &str, breakpoints: &[u32]) -> Option<Self> {
                let kind = if compiler == "rustc" { "rs" } else { "cpp" };
                let source = std::env::temp_dir().join(format!("anycode-{name}-{}.{kind}", std::process::id()));
                std::fs::write(&source, text).unwrap();
                let source = source.to_str().unwrap();
                let stops: Vec<Breakpoint> = breakpoints
                    .iter()
                    .map(|&line| Breakpoint { file_path: format!("/mnt{source}"), line, enabled: true, ..Default::default() })
                    .collect();
                Self::of(name, compiler, &[], source, &stops)
            }

            fn of(name: &str, compiler: &str, options: &[&str], source: &str, breakpoints: &[Breakpoint]) -> Option<Self> {
                if Command::new("gdb").arg("--version").output().is_err() {
                    std::eprintln!("gdb is missing, nothing was checked");
                    return None;
                }
                let folder = std::env::temp_dir().join(format!("anycode-gdb-{name}-{}", std::process::id()));
                std::fs::create_dir_all(&folder).unwrap();
                let program = folder.join("debuggee");
                let built = Command::new(compiler).arg("-g").args(options).arg("-o")
                    .arg(&program).arg(source).status().unwrap();
                assert!(built.success());
                let mut child = Command::new("gdb").args(["-q", "-nx", "--interpreter=mi3"])
                    .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
                    .spawn().unwrap();
                let mut stdout = child.stdout.take().unwrap();
                let (send, output) = channel();
                std::thread::spawn(move || {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = stdout.read(&mut buf) {
                        if send.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                });
                let mut gdb = Gdb::new("/mnt", program.to_str().unwrap(), "/s", breakpoints);
                if compiler == "rustc" {
                    gdb.ends = &[RUST_PANIC];
                }
                gdb.low_level = true;
                if name.starts_with("entry") {
                    gdb.rust_program(source.strip_suffix(".rs").unwrap());
                    gdb.stop_at_main = true;
                }
                gdb.program_waits();
                Some(Self { gdb, child, output, events: Vec::new() })
            }

            fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
                let end = Instant::now() + Duration::from_secs(20);
                loop {
                    let data = core::mem::take(&mut self.gdb.outgoing);
                    let text = String::from_utf8(data).unwrap();
                    if let Some(at) = text.find("-target-select") {
                        // A program of this computer takes the place of the
                        // one at the socket. It stops in main.
                        let (first, rest) = text.split_at(at);
                        let token = first.lines().last().unwrap();
                        self.write(&first[..first.len() - token.len()]);
                        // With a stop of its own there, even before that.
                        self.write(if self.gdb.stop_at_main { "-interpreter-exec console starti\n" } else { "-exec-run --start\n" });
                        let mut seen = Vec::new();
                        while !String::from_utf8_lossy(&seen).contains("*stopped") {
                            seen.extend(self.output.recv_timeout(Duration::from_secs(20)).unwrap());
                        }
                        let events = self.gdb.feed(&seen);
                        self.events.extend(events);
                        self.write(&format!("{token}-gdb-version\n"));
                        self.write(rest.split_once('\n').unwrap().1);
                    } else {
                        self.write(&text);
                    }
                    if self.gdb.outgoing.is_empty() && done(self) {
                        return;
                    }
                    assert!(Instant::now() < end, "{what}: {:?} {:?}", self.gdb.state, self.events);
                    if let Ok(data) = self.output.recv_timeout(Duration::from_millis(50)) {
                        let events = self.gdb.feed(&data);
                        self.events.extend(events);
                    }
                }
            }

            fn write(&mut self, text: &str) {
                self.child.stdin.as_mut().unwrap().write_all(text.as_bytes()).unwrap();
            }

            /// Waits for the next stop and all data that is shown for it.
            fn stop(&mut self, reason: &str) {
                self.until(reason, |s| {
                    s.events.iter().any(|e| matches!(e, Event::Stopped(_))) && !s.gdb.busy()
                });
                assert!(self.events.contains(&Event::Stopped(reason.into())), "{:?}", self.events);
                self.events.clear();
            }

            fn local(&self, name: &str) -> &Variable {
                self.gdb.locals.iter().find(|v| v.name == name).unwrap()
            }
        }

        impl Drop for Session {
            fn drop(&mut self) {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }

        #[test]
        fn a_condition_that_fails_is_named() {
            let first = at("int sum = 0;", "*(int *)0 == 1");
            let Some(mut s) = Session::new("condition", &[first]) else { return };
            s.stop("The condition cannot be checked here");
            assert!(s.gdb.step_over());
            s.stop("Step");
        }

        #[test]
        fn a_start_with_a_stop_shows_the_first_line() {
            let text = "fn main() {\n    let a = std::process::id();\n    println!(\"{a}\");\n}\n";
            let Some(mut s) = Session::written("entry", "rustc", text, &[]) else { return };
            s.stop("Breakpoint");
            assert!(s.gdb.frames[0].file_path.ends_with(".rs"), "{:?}", s.gdb.frames[0]);
            assert_eq!(s.gdb.frames[0].line, 1);
            s.gdb.resume();
            s.until("end", |s| s.events.iter().any(|e| matches!(e, Event::Ended(Some(0)))));
        }

        #[test]
        fn a_step_leaves_the_line() {
            let text = "fn main() {\n    let values = [3.0, 4.0];\n    for (i, value) in values.iter().enumerate() {\n        println!(\"{}: {value}\", i + 1);\n    }\n}\n";
            let Some(mut s) = Session::written("line", "rustc", text, &[3]) else { return };
            for _ in 0..2 {
                s.stop("Breakpoint");
                assert_eq!(s.gdb.frames[0].line, 3);
                assert!(s.gdb.step_over());
                s.stop("Step");
                assert_eq!(s.gdb.frames[0].line, 2);
                s.gdb.resume();
            }
            s.until("end", |s| s.events.iter().any(|e| matches!(e, Event::Ended(Some(0)))));
        }

        const CHANGING: &str = "\
#include <stdexcept>
struct Point { int x; int y; };
struct Big { long many[9]; };
static int work(int n) {
    int total = 0;
    Point place{1, 2};
    Big big{};
    for (int i = 0; i < n; i++) total += i;
    place.y = total;
    return place.y + big.many[0];
}
int main() {
    int all = work(3);
    try { throw std::runtime_error(\"first\"); } catch (const std::exception &) { all++; }
    return all;
}
";

        #[test]
        fn goes_on_at_another_line_and_stops_at_functions() {
            let Some(mut s) = Session::written("jump", "g++", CHANGING, &[]) else { return };
            let name = |function: &str| Breakpoint { function: function.into(), enabled: true, ..Default::default() };
            s.gdb.set_breakpoints(&[name("work"), name("nowhere")]);
            s.stop("Breakpoint");
            assert_eq!(s.gdb.frames[0].function, "work");
            assert!(matches!(s.gdb.outcome(&name("work")), Outcome::Set(_)));
            assert_eq!(s.gdb.outcome(&name("nowhere")), Outcome::Waiting);
            let line = |text: &str| CHANGING.lines().position(|l| l.contains(text)).unwrap() as u32;
            let file = s.gdb.frames[0].file_path.clone();
            assert!(s.gdb.jump_to(&file, line("place.y = total")));
            s.until("jump", |s| s.gdb.frames.first().is_some_and(|f| f.line == line("place.y = total")));
            // The stack of another function would not fit.
            assert!(s.gdb.jump_to(&file, line("int all")));
            s.until("no jump", |s| s.events.iter().any(|e| matches!(e, Event::CannotJump)));
            assert_eq!(s.gdb.frames[0].line, line("place.y = total"));
        }

        fn touched(s: &Session) -> (String, Option<(String, String)>, bool) {
            let t = s.gdb.touched.clone().unwrap();
            (t.name, t.values, t.gone)
        }

        fn watch(s: &mut Session, path: &str) {
            let before = s.gdb.stops.len();
            assert!(s.gdb.stop_on_change(path));
            s.until("watch", |s| s.gdb.stops.len() > before);
            s.events.clear();
        }

        #[test]
        fn a_change_stops_the_program() {
            let Some(mut s) = Session::written("watched", "g++", CHANGING, &[7]) else { return };
            s.stop("Breakpoint");
            watch(&mut s, "total");
            s.gdb.set_open("place", true);
            s.until("parts", |s| s.local("place").children.len() == 2 && !s.gdb.busy());
            let member = s.local("place").children[1].path.clone();
            watch(&mut s, &member);
            // Larger than what the processor can watch.
            assert!(s.gdb.stop_on_change("big"));
            s.until("refused", |s| s.events.contains(&Event::Refused));
            s.events.clear();
            s.gdb.set_breakpoints(&[]);
            let values = |a: &str, b: &str| Some((a.into(), b.into()));
            s.gdb.resume();
            s.stop("A variable changed");
            // Adding zero is no change.
            assert_eq!(touched(&s), ("total".into(), values("0", "1"), false));
            let total = s.gdb.stops[0].id;
            s.gdb.forget_change(total);
            s.gdb.resume();
            s.stop("A variable changed");
            assert_eq!(touched(&s), ("y".into(), values("2", "3"), false));
            s.gdb.resume();
            s.stop("The function has returned");
            assert_eq!(touched(&s), ("y".into(), None, true));
            assert!(s.gdb.stops.is_empty());
        }

        #[test]
        fn every_exception_stops_the_program() {
            let Some(mut s) = Session::written("throw", "g++", CHANGING, &[13]) else { return };
            s.gdb.set_every_exception(true);
            s.stop("Breakpoint");
            s.until("catch", |s| s.gdb.catching.is_some_and(|n| n > 0));
            s.gdb.resume();
            s.stop("An exception was thrown");
            assert!(s.gdb.aborted);
            assert!(s.gdb.frames.iter().any(|f| f.function == "main" && f.line == 13));
            s.gdb.set_every_exception(false);
            s.gdb.resume();
            s.until("end", |s| s.events.iter().any(|e| matches!(e, Event::Ended(_))));
        }

        #[test]
        fn a_panic_stops_a_rust_program() {
            let text = "fn main() {\n    let v = vec![1];\n    let i = std::env::args().count() + 4;\n    println!(\"{}\", v[i]);\n}\n";
            let Some(mut s) = Session::written("panic", "rustc", text, &[2]) else { return };
            s.stop("Breakpoint");
            assert!(s.gdb.resume());
            s.stop("The program panicked");
            let cause = s.gdb.frames.iter().find(|f| !f.handles_failure()).unwrap();
            assert_eq!(cause.line, 3);
        }

        #[test]
        fn a_breakpoint_counts() {
            let third = Breakpoint { hits: 3, ..at("p.x * i", "") };
            let Some(mut s) = Session::new("count", &[third]) else { return };
            s.stop("Breakpoint");
            assert_eq!(s.local("i").value, "2");
            s.gdb.resume();
            s.stop("Breakpoint");
            // The next call of the function.
            assert_eq!(s.local("i").value, "0");
        }

        #[test]
        fn a_breakpoint_writes_a_message() {
            let log = Breakpoint { hits: 2, message: "i={i} \"{p.name}\" ü {missing}".into(), ..at("p.x * i", "i > 0") };
            let start = at("int sum = 0;", "");
            let Some(mut s) = Session::new("message", &[log.clone(), start]) else { return };
            s.stop("Breakpoint");
            assert_eq!(s.gdb.outcome(&log), Outcome::Set(log.line));
            let mut told = Vec::new();
            // Steps are not disturbed by the messages.
            for _ in 0..6 {
                assert!(s.gdb.step_over());
                s.until("step", |s| s.events.iter().any(|e| matches!(e, Event::Stopped(_))) && !s.gdb.busy());
                assert!(s.events.contains(&Event::Stopped("Step".into())), "{:?}", s.events);
                told.extend(s.events.drain(..).filter_map(|e| match e {
                    Event::Message(text) => Some(text),
                    _ => None,
                }));
                assert_eq!(s.gdb.current_frame().unwrap().function, "compute");
            }
            assert_eq!(told.len(), 1, "{told:?}");
            assert!(told[0].starts_with("i=2 \"") && told[0].contains(" ü <No symbol"), "{told:?}");
        }

        #[test]
        fn a_program_is_debugged_from_start_to_end() {
            let first = at("int sum = 0;", "");
            let Some(mut s) = Session::new("whole", &[first.clone()]) else { return };
            s.gdb.watch("a + b");
            s.gdb.watch("nothing");
            s.stop("Breakpoint");
            assert_eq!(s.gdb.outcome(&first), Outcome::Set(first.line));
            let frame = s.gdb.current_frame().unwrap().clone();
            assert_eq!((frame.function.as_str(), frame.line), ("compute", first.line));
            assert_eq!(frame.file_path, first.file_path);
            assert_eq!(s.gdb.frames[1].function, "main");
            assert_eq!(s.gdb.threads.len(), 3);
            assert_eq!(s.local("a").value, "1");
            assert_eq!(s.gdb.watches[0].value, "11");
            assert!(s.gdb.watches[1].missing && !s.gdb.watches[0].missing);
            assert!(s.gdb.registers.iter().any(|r| r.0 == "rip" && r.1.starts_with("0x")));
            assert!(s.gdb.code[0].current && !s.gdb.code[0].text.is_empty());
            assert_eq!(s.gdb.memory.as_ref().unwrap().1.len(), 256);

            // Parts of a structure, which stay open for the next step.
            assert!(s.local("p").parts);
            s.gdb.set_open("p", true);
            s.until("children", |s| !s.gdb.busy());
            let parts: Vec<_> = s.local("p").children.iter().map(|c| c.name.clone()).collect();
            assert_eq!(parts, ["x", "y", "name"]);
            assert!(s.gdb.step_over());
            s.stop("Step");
            assert_eq!(s.local("sum").value, "0");
            assert_eq!(s.local("p").children[1].value, "10");
            assert!(!s.local("a").changed);

            assert!(s.gdb.assign("sum", "5"));
            s.until("assign", |s| !s.gdb.busy());
            assert_eq!(s.local("sum").value, "5");
            assert!(s.local("sum").changed);

            s.gdb.select_frame(1);
            s.until("frame", |s| !s.gdb.busy());
            assert_eq!(s.local("argc").value, "1");
            s.gdb.command("print argc + 1");
            s.until("console", |s| !s.gdb.busy());
            assert!(s.events.iter().any(|e| matches!(e, Event::Console(t) if t.contains("= 2"))));
            s.events.clear();

            assert!(s.gdb.step_out());
            s.stop("Function finished");
            assert_eq!(s.gdb.current_frame().unwrap().function, "main");

            let second = at("int second", "");
            s.gdb.set_breakpoints(&[second.clone()]);
            s.gdb.resume();
            s.stop("Breakpoint");
            assert_eq!(s.gdb.current_frame().unwrap().line, second.line);
            assert!(s.gdb.step_into());
            s.stop("Step");
            assert_eq!(s.gdb.current_frame().unwrap().function, "compute");
            s.gdb.set_breakpoints(&[]);
            s.gdb.resume();
            s.stop("Invalid memory access");
            s.gdb.resume();
            s.until("end", |s| s.gdb.state == State::Ended);
            assert!(s.events.contains(&Event::Ended(Some(42))), "{:?}", s.events);
        }

        #[test]
        fn breakpoints_change_while_the_program_runs() {
            let never = at("int sum = 0;", "a == 12345");
            let wrong = at("p.x * i", "missing > 1");
            let start = at("while (!ready)", "");
            let Some(mut s) = Session::new("change", &[never.clone(), wrong.clone(), start]) else {
                return;
            };
            s.stop("Breakpoint");
            assert!(matches!(s.gdb.outcome(&wrong), Outcome::Failed(_)));
            // Now main() stays in its loop, as with the argument "loop".
            s.gdb.command("set var argc = 2");
            s.gdb.command("set var argv[1] = \"loop\"");
            s.until("commands", |s| !s.gdb.busy());
            s.gdb.set_breakpoints(&[never]);
            s.gdb.resume();
            s.until("running", |s| s.gdb.state == State::Running && !s.gdb.busy());
            s.events.clear();
            let inside = at("return sum", "sum == 9");
            s.gdb.set_breakpoints(&[inside.clone()]);
            s.stop("Breakpoint");
            assert_eq!(s.gdb.current_frame().unwrap().line, inside.line);
            assert_eq!(s.local("sum").value, "9");
            s.gdb.set_breakpoints(&[]);
            s.gdb.resume();
            s.until("running", |s| s.gdb.state == State::Running && !s.gdb.busy());
            s.events.clear();
            s.gdb.pause();
            s.stop("Paused");
        }

        #[test]
        fn a_missing_program_is_reported() {
            let mut gdb = Gdb::new("", "/does/not/exist", "/s", &[]);
            let answer = format!("{}^error,msg=\"No such file\"\n", gdb.token);
            gdb.program_waits();
            assert_eq!(gdb.feed(answer.as_bytes()), [Event::Failed("No such file".into())]);
            assert_eq!(gdb.state, State::Ended);
        }
    }
}
