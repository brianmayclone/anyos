//! Runs language servers from LXE next to the editor. A server starts with the
//! first open file it understands. Nothing is installed from here.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{ipc, json::Value, process};

use super::lsp::{self, Client, Event};
use super::{language, language::LanguageId, workspace};
use crate::util::path;

/// Where anyCode puts the official Rust toolchain inside LXE.
pub const RUST: &str = "/opt/rust";
const READ_LIMIT: usize = 1024 * 1024;
const RESTARTS: u32 = 3;
const MAX_SOURCES: usize = 1500;
const MAX_INCLUDES: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clangd,
    RustAnalyzer,
    Python,
}

impl Kind {
    pub fn for_file(file: &str) -> Option<Self> {
        match language::language_for_filename(path::basename(file)).id {
            LanguageId::C | LanguageId::Cpp => Some(Self::Clangd),
            LanguageId::Rust => Some(Self::RustAnalyzer),
            LanguageId::Python => Some(Self::Python),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Clangd => "clangd",
            Self::RustAnalyzer => "rust-analyzer",
            Self::Python => "pylsp",
        }
    }

    /// Program and arguments for env inside LXE.
    fn command(self) -> Option<String> {
        let exists = |p: &str| path::exists(&format!("{}{}", workspace::LINUX, p));
        match self {
            Self::Clangd => exists("/usr/bin/clangd")
                .then(|| String::from("/usr/bin/clangd --log=error --background-index")),
            Self::RustAnalyzer => exists(&format!("{RUST}/bin/rust-analyzer"))
                .then(|| {
                    // A project's Cargo settings may name programs to run in
                    // place of the compiler. These variables win over them.
                    format!(
                        "PATH={RUST}/bin:/usr/bin:/bin RUSTC={RUST}/bin/rustc RUSTC_WRAPPER= \
                         RUSTC_WORKSPACE_WRAPPER= {RUST}/bin/rust-analyzer"
                    )
                }),
            Self::Python => exists("/usr/bin/pylsp").then(|| String::from("/usr/bin/pylsp")),
        }
    }
}

fn language_id(file: &str) -> &'static str {
    match language::language_for_filename(path::basename(file)).id {
        LanguageId::Cpp => "cpp",
        LanguageId::C => "c",
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        _ => "plaintext",
    }
}

/// Build scripts, macros and checks run code of the project. Opening a folder
/// must not do that. The separate folder keeps builds from waiting.
fn rust_options(allowed: bool) -> Value {
    let enable = || lsp::object(&[("enable", Value::Bool(allowed))]);
    lsp::object(&[
        (
            "cargo",
            lsp::object(&[
                ("buildScripts", enable()),
                ("targetDir", Value::Bool(true)),
            ]),
        ),
        ("procMacro", enable()),
        ("checkOnSave", Value::Bool(allowed)),
    ])
}

/// Without a compilation database clangd only knows open files. Renaming
/// would then miss the others. The sources are listed for it. This runs
/// nothing from the project.
fn options(kind: Kind, root: &str, allowed: bool) -> Value {
    if kind == Kind::RustAnalyzer {
        return rust_options(allowed);
    }
    let database = |dir: &str| path::exists(&path::join(dir, "compile_commands.json"));
    if kind != Kind::Clangd || database(root) || database(&path::join(root, "build")) {
        return Value::Null;
    }
    let Some(directory) = workspace::relative(root, workspace::LINUX) else {
        return Value::Null;
    };
    // The project's own flags are better than any guess.
    let flags = anyos_std::fs::read_to_string(&path::join(root, "compile_flags.txt")).ok();
    let mut sources = Vec::new();
    let mut includes = Vec::from([format!("-I{directory}")]);
    let mut folders = Vec::from([(String::from(root), String::from(directory), 0)]);
    while let Some((native, linux, depth)) = folders.pop() {
        let Ok(entries) = anyos_std::fs::read_dir(&native) else {
            continue;
        };
        let mut headers = false;
        for entry in entries {
            let name = entry.name.as_str();
            if name.starts_with('.') || matches!(name, "build" | "target" | "node_modules") {
                continue;
            }
            if entry.is_dir() {
                if depth < 8 {
                    folders.push((path::join(&native, name), format!("{linux}/{name}"), depth + 1));
                }
                continue;
            }
            match name.rsplit_once('.').map(|n| n.1) {
                Some("h" | "hpp" | "hh" | "hxx") => headers = true,
                Some("c" | "cc" | "cpp" | "cxx") if sources.len() < MAX_SOURCES => {
                    sources.push(format!("{linux}/{name}"))
                }
                _ => {}
            }
        }
        if headers && depth > 0 && includes.len() < MAX_INCLUDES {
            includes.push(format!("-I{linux}"));
        }
    }
    let mut changes = Value::new_object();
    for source in sources {
        let compiler = if source.ends_with(".c") { "cc" } else { "c++" };
        let mut command = Value::new_array();
        command.push(compiler.into());
        match &flags {
            Some(flags) => {
                for flag in flags.lines().map(str::trim).filter(|f| !f.is_empty()) {
                    command.push(flag.into());
                }
            }
            None => {
                for include in &includes {
                    command.push(include.as_str().into());
                }
            }
        }
        command.push(source.as_str().into());
        changes.set(
            &source,
            lsp::object(&[
                ("workingDirectory", directory.into()),
                ("compilationCommand", command),
            ]),
        );
    }
    lsp::object(&[("compilationDatabaseChanges", changes)])
}

pub struct Server {
    pub kind: Kind,
    pub client: Client,
    tid: u32,
    input: u32,
    output: u32,
}

impl Server {
    fn start(kind: Kind, root: &str, allowed: bool) -> Option<Self> {
        let directory = workspace::relative(root, workspace::LINUX)?;
        if directory.contains(' ') || !path::exists("/System/bin/lxe") {
            return None;
        }
        let command = kind.command()?;
        let args = format!("lxe run --user /usr/bin/env -C {directory} {command}");
        if args.len() > 255 {
            return None;
        }
        // A second pipe of the same name would replace the first.
        let owner = format!("anycode:{}:{}", process::getpid(), kind.name());
        let input = ipc::pipe_create(&format!("{owner}:in"));
        let output = ipc::pipe_create(&format!("{owner}:out"));
        let tid = if input == 0 || output == 0 {
            u32::MAX
        } else {
            process::spawn_streams("/System/bin/lxe", &args, output, input)
        };
        if tid == u32::MAX {
            for pipe in [input, output] {
                if pipe != 0 {
                    ipc::pipe_close(pipe);
                }
            }
            return None;
        }
        let client = Client::new(
            workspace::LINUX,
            root,
            language_id,
            options(kind, root, allowed),
        );
        Some(Self {
            kind,
            client,
            tid,
            input,
            output,
        })
    }

    /// Moves bytes both ways. None when the server has ended.
    fn transfer(&mut self) -> Option<Vec<Event>> {
        let mut data = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        while data.len() < READ_LIMIT {
            let n = ipc::pipe_read(self.output, &mut buf);
            if n == 0 || n == u32::MAX {
                break;
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        let events = if data.is_empty() {
            Vec::new()
        } else {
            self.client.feed(&data)
        };
        self.flush();
        if data.is_empty() && process::try_waitpid(self.tid) != process::STILL_RUNNING {
            return None;
        }
        Some(events)
    }

    /// The pipe takes what fits. The rest follows with the next tick.
    pub fn flush(&mut self) {
        let mut sent = 0;
        while sent < self.client.outgoing.len() {
            let end = (sent + 32 * 1024).min(self.client.outgoing.len());
            let n = ipc::pipe_write(self.input, &self.client.outgoing[sent..end]);
            if n == 0 || n == u32::MAX {
                break;
            }
            sent += n as usize;
        }
        self.client.outgoing.drain(..sent);
    }

    fn close(mut self) {
        self.client.shutdown();
        self.flush();
        ipc::pipe_set_eof(self.input);
        process::kill(self.tid);
        ipc::pipe_close(self.input);
        ipc::pipe_close(self.output);
    }
}

#[derive(Default)]
pub struct Servers {
    root: String,
    running: Vec<Server>,
    crashes: Vec<(Kind, u32)>,
    /// Projects the user has built or run since anyCode was started.
    allowed: Vec<String>,
}

impl Servers {
    /// The server for a file, once it can answer.
    pub fn ready(&mut self, file: &str) -> Option<&mut Server> {
        let kind = Kind::for_file(file)?;
        self.running
            .iter_mut()
            .find(|s| s.kind == kind && s.client.is_open(file))
    }

    pub fn first(&mut self) -> Option<&mut Server> {
        self.running.iter_mut().find(|s| s.client.ready())
    }

    /// Starts what the file needs. False when no server can be used for it.
    pub fn ensure(&mut self, root: &str, file: &str) -> bool {
        let Some(kind) = Kind::for_file(file) else {
            return false;
        };
        if self.root != root {
            self.stop();
            self.root = String::from(root);
        }
        if self.running.iter().any(|s| s.kind == kind) {
            return true;
        }
        if self
            .crashes
            .iter()
            .any(|(k, n)| *k == kind && *n >= RESTARTS)
        {
            return false;
        }
        match Server::start(kind, root, self.allowed.iter().any(|r| r == root)) {
            Some(server) => {
                self.running.push(server);
                true
            }
            None => false,
        }
    }

    /// True when the Rust server was stopped to start again with more rights.
    pub fn allow(&mut self, root: &str) -> bool {
        if self.allowed.iter().any(|r| r == root) {
            return false;
        }
        self.allowed.push(String::from(root));
        let running = self.running.iter().position(|s| s.kind == Kind::RustAnalyzer);
        if let Some(i) = running {
            self.running.remove(i).close();
        }
        running.is_some()
    }

    /// The installed tools changed or the user asked for a new start.
    pub fn restart(&mut self) {
        self.stop();
        self.crashes.clear();
    }

    pub fn stop(&mut self) {
        for server in self.running.drain(..) {
            server.close();
        }
    }

    pub fn active(&self) -> bool {
        !self.running.is_empty()
    }

    pub fn waiting(&self) -> bool {
        self.running.iter().any(|s| s.client.waiting())
    }

    pub fn each(&mut self) -> impl Iterator<Item = &mut Server> {
        self.running.iter_mut()
    }

    /// Events of all servers. Second, the servers that ended by themselves.
    pub fn poll(&mut self) -> (Vec<(Kind, Event)>, Vec<Kind>) {
        let mut events = Vec::new();
        let mut ended = Vec::new();
        let mut i = 0;
        while i < self.running.len() {
            let kind = self.running[i].kind;
            if let Some(list) = self.running[i].transfer() {
                events.extend(list.into_iter().map(|e| (kind, e)));
                i += 1;
            } else {
                let server = self.running.remove(i);
                ipc::pipe_close(server.input);
                ipc::pipe_close(server.output);
                match self.crashes.iter_mut().find(|c| c.0 == kind) {
                    Some(c) => c.1 += 1,
                    None => self.crashes.push((kind, 1)),
                }
                ended.push(kind);
            }
        }
        (events, ended)
    }
}
