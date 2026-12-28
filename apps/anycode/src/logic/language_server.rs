//! Runs language servers from LXE next to the editor. A server starts with the
//! first open file it understands. Nothing is installed from here.
use alloc::{format, string::String, vec::Vec};
use anyos_std::json::Value;

use super::lsp::{self, Client, Event};
use super::{dotnet, go, java, java_library, language, language::LanguageId, linux_tool::LinuxTool, workspace};
use crate::util::path;

/// Where anyOS Studio puts the official Rust toolchain inside LXE.
pub const RUST: &str = "/opt/rust";
/// The same for the assistance for websites.
pub const WEB: &str = "/opt/web";
const RESTARTS: u32 = 3;
const MAX_SOURCES: usize = 1500;
const MAX_INCLUDES: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clangd,
    RustAnalyzer,
    Python,
    CSharp,
    Go,
    Java,
    /// JavaScript, too.
    TypeScript,
    /// HTML and CSS.
    Pages,
    /// The host of all extensions. It looks at every kind of file.
    Extensions,
}

impl Kind {
    pub fn for_file(file: &str) -> Option<Self> {
        match language::language_for_filename(path::basename(file)).id {
            LanguageId::C | LanguageId::Cpp => Some(Self::Clangd),
            LanguageId::Rust => Some(Self::RustAnalyzer),
            LanguageId::Python => Some(Self::Python),
            LanguageId::CSharp => Some(Self::CSharp),
            LanguageId::Go => Some(Self::Go),
            LanguageId::Java => (!java_library::holds(file)).then_some(Self::Java),
            LanguageId::JavaScript | LanguageId::TypeScript => Some(Self::TypeScript),
            LanguageId::Html | LanguageId::Css => Some(Self::Pages),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Clangd => "clangd",
            Self::RustAnalyzer => "rust-analyzer",
            Self::Python => "pylsp",
            Self::CSharp => "C#",
            Self::Go => "gopls",
            Self::Java => "Java",
            Self::TypeScript => "TypeScript",
            Self::Pages => "HTML and CSS",
            Self::Extensions => "Extensions",
        }
    }

    /// Program and arguments for env inside LXE.
    fn command(self, allowed: bool) -> Option<String> {
        let exists = |p: &str| path::exists(&format!("{}{}", workspace::LINUX, p));
        match self {
            Self::Clangd => exists("/usr/bin/clangd")
                .then(|| String::from("/usr/bin/clangd --log=error --background-index")),
            Self::RustAnalyzer => exists(&format!("{RUST}/bin/rust-analyzer"))
                .then(|| {
                    // A project's Cargo settings may name programs to run in
                    // place of the compiler. These variables win over them.
                    // The last one lets the Rust library load for the kernel's
                    // own target. The settings of a project do not reach it.
                    format!(
                        "PATH={RUST}/bin:/usr/bin:/bin RUSTC={RUST}/bin/rustc RUSTC_WRAPPER= \
                         RUSTC_WORKSPACE_WRAPPER= CARGO_UNSTABLE_JSON_TARGET_SPEC=true \
                         {RUST}/bin/rust-analyzer"
                    )
                }),
            Self::Python => exists("/usr/bin/pylsp").then(|| String::from("/usr/bin/pylsp")),
            Self::CSharp => [dotnet::HOST, dotnet::SERVER, dotnet::ICU].into_iter().all(exists).then(|| dotnet::server(allowed)),
            Self::Go => go::installed().then(|| go::server(allowed)),
            Self::Java => java::installed().then(|| super::extensions::script(java::TOOL)).flatten().map(|script| java::server(&script, allowed)),
            // Without npm in reach it cannot load packages by itself.
            Self::TypeScript => exists(&format!("{WEB}/typescript/lib/tsc"))
                .then(|| format!("PATH={WEB} {WEB}/typescript/lib/tsc --lsp --stdio")),
            Self::Pages => {
                let node = super::extensions::node().filter(|_| web())?;
                Some(format!("{node} {} {WEB}", super::extensions::script("web-pages.js")?))
            }
            Self::Extensions => super::extensions::host(),
        }
    }

    /// Whether the server wants to know this file.
    pub fn reads(self, file: &str) -> bool {
        self == Self::Extensions || Self::for_file(file) == Some(self)
    }
}

/// Whether the assistance for websites is installed.
pub fn web() -> bool {
    ["typescript/lib/tsc", "node_modules/vscode-html-languageservice/package.json", "node_modules/vscode-css-languageservice/package.json"]
        .iter()
        .all(|file| path::exists(&format!("{}{WEB}/{file}", workspace::LINUX)))
}

fn language_id(file: &str) -> &'static str {
    let ending = file.rsplit('.').next().unwrap_or_default();
    match language::language_for_filename(path::basename(file)).id {
        LanguageId::Cpp => "cpp",
        LanguageId::C => "c",
        LanguageId::Rust => "rust",
        LanguageId::Python => "python",
        LanguageId::CSharp => "csharp",
        LanguageId::Go if ending == "mod" => "go.mod",
        LanguageId::Go => "go",
        LanguageId::Java => "java",
        LanguageId::JavaScript if ending == "jsx" => "javascriptreact",
        LanguageId::JavaScript => "javascript",
        LanguageId::TypeScript if ending == "tsx" => "typescriptreact",
        LanguageId::TypeScript => "typescript",
        LanguageId::Html => "html",
        LanguageId::Css if ending == "scss" => "scss",
        LanguageId::Css if ending == "less" => "less",
        LanguageId::Css => "css",
        _ => "plaintext",
    }
}

/// Build scripts, macros and checks run code of the project. Opening a folder
/// must not do that. The separate folder keeps builds from waiting.
fn rust_options(root: &str, allowed: bool) -> Value {
    let own_system = crate::app().current_project.as_ref().is_some_and(|p| p.kernel || p.app.is_some());
    let enable = || lsp::object(&[("enable", Value::Bool(allowed))]);
    // The sources of anyOS lie below the project folder.
    let manifest = path::join(root, super::kernel_project::MANIFEST);
    let mut linked = Value::new_array();
    let mut included = Value::new_array();
    if let Some(manifest) = workspace::relative(&manifest, workspace::LINUX).filter(|_| path::exists(&manifest)) {
        linked.push(manifest.into());
        for folder in super::kernel_project::OUTSIDE {
            if let Some(folder) = workspace::relative(&path::join(root, folder), workspace::LINUX) {
                included.push(folder.into());
            }
        }
    }
    lsp::object(&[
        ("linkedProjects", linked),
        ("vfs", lsp::object(&[("extraIncludes", included)])),
        (
            "cargo",
            lsp::object(&[
                ("buildScripts", enable()),
                ("targetDir", Value::Bool(true)),
                // Tests need the standard library, which the kernel and apps do
                // not have. Checking them would only bring wrong errors.
                ("allTargets", Value::Bool(!own_system)),
            ]),
        ),
        ("procMacro", enable()),
        ("checkOnSave", Value::Bool(allowed)),
        // Functions belong to the symbols of a project, too.
        ("workspace", lsp::object(&[("symbol", lsp::object(&[("search", lsp::object(&[("kind", "all_symbols".into())]))]))])),
        // Code for other systems is no problem of this one.
        ("diagnostics", lsp::object(&[("disabled", {
            let mut names = Value::new_array();
            names.push("inactive-code".into());
            names
        })])),
    ])
}

/// Which hints JavaScript and TypeScript show within the text.
fn script_settings() -> Value {
    let hints = || {
        let on = |how: Value| lsp::object(&[("enabled", how)]);
        let hints = lsp::object(&[
            ("parameterNames", on("literals".into())),
            ("parameterTypes", on(Value::Bool(true))),
            ("variableTypes", on(Value::Bool(true))),
        ]);
        lsp::object(&[("inlayHints", hints)])
    };
    lsp::object(&["js/ts", "javascript", "typescript"].map(|name| (name, hints())))
}

/// Only real mistakes are problems, no matters of style. Looking into the
/// packages of a project starts its own Python, which needs a permission.
fn python_settings(root: &str, directory: &str, allowed: bool) -> Value {
    let enabled = |yes: bool| lsp::object(&[("enabled", Value::Bool(yes))]);
    let mut plugins = Value::new_object();
    for name in ["pycodestyle", "pydocstyle", "pylint", "flake8", "mccabe", "yapf", "rope_autoimport", "rope_completion"] {
        plugins.set(name, enabled(false));
    }
    for name in ["pyflakes", "autopep8"] {
        plugins.set(name, enabled(true));
    }
    if allowed && super::python::has_environment(root) {
        plugins.set("jedi", lsp::object(&[("environment", format!("{directory}/.venv").as_str().into())]));
    }
    lsp::object(&[("pylsp", lsp::object(&[("plugins", plugins)]))])
}

/// Without a compilation database clangd only knows open files. Renaming
/// would then miss the others. The sources are listed for it. This runs
/// nothing from the project.
fn options(kind: Kind, root: &str, allowed: bool) -> Value {
    if kind == Kind::Extensions {
        return super::extensions::options(allowed);
    }
    if kind == Kind::RustAnalyzer {
        return rust_options(root, allowed);
    }
    if kind == Kind::Java {
        return java::options(allowed, super::gradle::is_android(root));
    }
    if kind == Kind::Go {
        let hints = ["parameterNames", "assignVariableTypes", "rangeVariableTypes", "constantValues"];
        let hints = lsp::object(&hints.map(|name| (name, Value::Bool(true))));
        return lsp::object(&[("telemetryPrompt", Value::Bool(false)), ("hints", hints)]);
    }
    if kind == Kind::TypeScript {
        return lsp::object(&[("disableAutomaticTypeAcquisition", Value::Bool(true))]);
    }
    let database = |dir: &str| path::exists(&path::join(dir, "compile_commands.json"));
    if kind != Kind::Clangd || database(root) || database(&path::join(root, "build")) {
        return Value::Null;
    }
    let Some(directory) = workspace::relative(root, workspace::LINUX) else {
        return Value::Null;
    };
    // The project's own flags are better than any guess. The nearest file
    // counts, and its folder is where relative paths begin.
    let own_flags = |native: &str, linux: &str| {
        let text = anyos_std::fs::read_to_string(&path::join(native, "compile_flags.txt")).ok()?;
        Some(alloc::rc::Rc::new((text, String::from(linux))))
    };
    let mut sources = Vec::new();
    let mut includes = Vec::from([format!("-I{directory}")]);
    let mut folders = Vec::from([(String::from(root), String::from(directory), 0, None)]);
    while let Some((native, linux, depth, above)) = folders.pop() {
        let flags = own_flags(&native, &linux).or(above);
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
                    folders.push((path::join(&native, name), format!("{linux}/{name}"), depth + 1, flags.clone()));
                }
                continue;
            }
            match name.rsplit_once('.').map(|n| n.1) {
                Some("h" | "hpp" | "hh" | "hxx") => headers = true,
                Some("c" | "cc" | "cpp" | "cxx") if sources.len() < MAX_SOURCES => {
                    sources.push((format!("{linux}/{name}"), flags.clone()))
                }
                _ => {}
            }
        }
        if headers && depth > 0 && includes.len() < MAX_INCLUDES {
            includes.push(format!("-I{linux}"));
        }
    }
    let mut changes = Value::new_object();
    for (source, flags) in sources {
        let compiler = if source.ends_with(".c") { "cc" } else { "c++" };
        let mut command = Value::new_array();
        command.push(compiler.into());
        match &flags {
            Some(flags) => {
                for flag in flags.0.lines().map(str::trim).filter(|f| !f.is_empty()) {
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
                ("workingDirectory", flags.as_ref().map_or(directory, |f| f.1.as_str()).into()),
                ("compilationCommand", command),
            ]),
        );
    }
    lsp::object(&[("compilationDatabaseChanges", changes)])
}

pub struct Server {
    pub kind: Kind,
    pub client: Client,
    tool: LinuxTool,
}

impl Server {
    fn start(kind: Kind, root: &str, allowed: bool) -> Option<Self> {
        let directory = workspace::relative(root, workspace::LINUX)?;
        if directory.contains(' ') || !path::exists("/System/bin/lxe") {
            return None;
        }
        let mut command = kind.command(allowed)?;
        if kind == Kind::Extensions {
            command = format!("{command} {directory}");
        }
        // The debuggers of these open ports that ask for no password. What they
        // start is reached only by the same user on this computer as well.
        let alone = if matches!(kind, Kind::Java | Kind::Extensions) { "--local-only " } else { "" };
        let tool = LinuxTool::start(
            kind.name(),
            &format!("run {alone}--user /usr/bin/env -C {directory} {command}"),
        )?;
        let client = Client::new(
            workspace::LINUX,
            root,
            language_id,
            options(kind, root, allowed),
        );
        let mut client = match kind {
            Kind::Extensions => client.open(),
            Kind::CSharp => client.asking_for_problems(),
            Kind::TypeScript => client.asking_for_problems().with_sections(script_settings()),
            Kind::Java => client.telling_its_state(),
            Kind::Python => client.counting_characters().with_settings(python_settings(root, directory, allowed)),
            _ => client,
        };
        client.show_hints(crate::app().config.inline_hints);
        Some(Self { kind, client, tool })
    }

    /// Moves bytes both ways. None when the server has ended.
    fn transfer(&mut self) -> Option<Vec<Event>> {
        let data = self.tool.read();
        let events = if data.is_empty() {
            Vec::new()
        } else {
            self.client.feed(&data)
        };
        self.flush();
        if data.is_empty() && self.tool.ended() {
            return None;
        }
        Some(events)
    }

    pub fn flush(&mut self) {
        self.tool.write(&mut self.client.outgoing);
    }

    fn close(mut self) {
        self.client.shutdown();
        self.flush();
        self.tool.kill();
    }
}

#[derive(Default)]
pub struct Servers {
    root: String,
    running: Vec<Server>,
    crashes: Vec<(Kind, u32)>,
    /// Projects the user has built or run since anyOS Studio was started.
    allowed: Vec<String>,
}

impl Servers {
    /// The server for a file, once it can answer. Extensions stand in where
    /// no language server looks after the file.
    pub fn ready(&mut self, file: &str) -> Option<&mut Server> {
        let own = Kind::for_file(file);
        let known = |s: &Server| s.client.is_open(file);
        let index = self
            .running
            .iter()
            .position(|s| Some(s.kind) == own && known(s))
            .or_else(|| self.running.iter().position(|s| s.kind == Kind::Extensions && known(s)))?;
        self.running.get_mut(index)
    }

    pub fn of(&mut self, kind: Kind) -> Option<&mut Server> {
        self.running.iter_mut().find(|s| s.kind == kind)
    }

    pub fn first(&mut self) -> Option<&mut Server> {
        self.running.iter_mut().find(|s| s.client.ready())
    }

    /// Starts the host when there are extensions.
    pub fn ensure_extensions(&mut self, root: &str) -> bool {
        self.start(root, Kind::Extensions)
    }

    pub fn end(&mut self, kind: Kind) {
        if let Some(i) = self.running.iter().position(|s| s.kind == kind) {
            self.running.remove(i).close();
        }
        self.crashes.retain(|c| c.0 != kind);
    }

    /// Whether tools may run what belongs to the project.
    pub fn allows(&self, root: &str) -> bool {
        self.allowed.iter().any(|r| r == root)
    }

    /// Starts what the file needs. False when no server can be used for it.
    pub fn ensure(&mut self, root: &str, file: &str) -> bool {
        Kind::for_file(file).is_some_and(|kind| self.start(root, kind))
    }

    fn start(&mut self, root: &str, kind: Kind) -> bool {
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
        let allowed = self.allowed.iter().any(|r| r == root)
            || kind == Kind::Extensions && super::extensions::trusted(root);
        match Server::start(kind, root, allowed) {
            Some(server) => {
                self.running.push(server);
                true
            }
            None => false,
        }
    }

    /// True when a server was stopped to start again with more rights.
    pub fn allow(&mut self, root: &str) -> bool {
        if self.allowed.iter().any(|r| r == root) {
            return false;
        }
        self.allowed.push(String::from(root));
        if let Some(host) = self.of(Kind::Extensions) {
            host.client.tell("anycode/trusted", lsp::object(&[]));
            host.flush();
        }
        let running = self.running.iter().position(|s| matches!(s.kind, Kind::RustAnalyzer | Kind::CSharp | Kind::Python | Kind::Go | Kind::Java));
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
                self.running.remove(i);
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
