//! A debug session: the program under `dbgserver`, and GDB in LXE. Or the
//! debugger of an extension, which starts the program itself.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::process;

use super::{app_project, dotnet, driver_project, kernel_project, workloads};
use super::debug_engine::{Engine, Remote};
use super::gdb::{Breakpoint, Event, Gdb};
use super::language_server::RUST;
use super::linux_tool::LinuxTool;
use super::project::{BuildConfiguration, Project, ProjectType};
use super::workspace;
use crate::util::path;

const SERVER: &str = "/System/bin/dbgserver";
/// Printed by the server once GDB can connect.
const WAITING: &str = "Waiting for the debugger";
const GDB: &str = "/usr/bin/gdb";
pub use super::workspace::NODE;

pub struct Debugger {
    pub engine: Box<dyn Engine>,
    /// GDB. The host of the extensions runs anyway.
    tool: Option<LinuxTool>,
    /// Shown name of the program.
    pub name: String,
    /// The program goes on without the debugger.
    pub attached: bool,
    /// It only runs, nothing stops it.
    pub plain: bool,
    waiting: bool,
}

pub fn available(project: &Project) -> bool {
    if runs_dotnet(project) {
        return workloads::ALL[workloads::DOTNET].installed();
    }
    if runs_python(project) {
        return workloads::ALL[workloads::PYTHON].installed();
    }
    if runs_java(project) {
        return workloads::ALL[super::java::tools(&project.root)].installed();
    }
    if runs_node(project) {
        return path::exists(&format!("{}{NODE}", workspace::LINUX));
    }
    let server = if project.driver.is_some() || project.kernel { driver_project::TESTER } else { SERVER };
    path::exists(server) && path::exists(&format!("{}{GDB}", workspace::LINUX))
}

/// Projects whose programs GDB understands.
pub fn supports(project: &Project) -> bool {
    (project.driver.is_none() || driver_project::can_test())
        && project.dotnet.is_none()
        && workspace::relative(&project.root, workspace::LINUX).is_some()
        && matches!(
            project.project_type,
            ProjectType::Cargo | ProjectType::CMake | ProjectType::Make | ProjectType::Go | ProjectType::Generic
        )
}

/// Programs for Node.js in the Linux environment. Our own debugger for them
/// runs in the host of the extensions.
pub fn runs_node(project: &Project) -> bool {
    project.project_type == ProjectType::NodeJS
        && project.node_app.is_none()
        && workspace::relative(&project.root, workspace::LINUX).is_some()
}

/// C# programs in the Linux environment. The host of the extensions talks to
/// their debugger.
pub fn runs_dotnet(project: &Project) -> bool {
    project.dotnet.is_some() && workspace::relative(&project.root, workspace::LINUX).is_some()
}

/// Python programs in the Linux environment, also debugged through the host.
pub fn runs_python(project: &Project) -> bool {
    project.project_type == ProjectType::Python && workspace::relative(&project.root, workspace::LINUX).is_some()
}

/// Java programs in the Linux environment. Their debugger is a part of the
/// language server.
pub fn runs_java(project: &Project) -> bool {
    project.project_type == ProjectType::Java && workspace::relative(&project.root, workspace::LINUX).is_some()
}

/// Whether the host of the extensions debugs this project without any of them.
pub fn hosted(project: &Project) -> bool {
    runs_node(project) || runs_dotnet(project) || runs_python(project) || runs_java(project)
}

/// Built C# programs, as `programs` lists others.
fn dotnet_programs(project: &Project) -> Vec<String> {
    let Some(targets) = &project.dotnet else { return Vec::new() };
    let release = project.active_configuration == BuildConfiguration::Release;
    let inside = |folder: &String| -> Vec<(String, bool)> {
        let entries = anyos_std::fs::read_dir(folder).into_iter().flatten();
        entries.filter(|e| !e.name.starts_with('.')).map(|e| (path::join(folder, &e.name), e.is_dir())).collect()
    };
    let folders = dotnet::outputs(&project.root, targets, release);
    let versions = folders.iter().flat_map(inside).filter(|e| e.1);
    let mut found: Vec<String> = versions.flat_map(|e| inside(&e.0)).filter_map(|e| dotnet::program_of(&e.0)).collect();
    found.retain(|program| path::exists(program));
    found.sort();
    found
}

/// The open file as the Linux environment names it, if Node.js or Python can
/// run it.
pub fn open_script(project: &Project) -> Option<String> {
    let endings: &[&str] = if runs_node(project) {
        &["js", "mjs", "cjs", "ts", "mts", "cts"]
    } else if runs_python(project) {
        &["py"]
    } else {
        return None;
    };
    let file = &crate::app().file_mgr.active_file()?.path;
    let script = path::extension(file).is_some_and(|e| endings.contains(&e));
    let own = workspace::relative(file, &project.root).is_some();
    workspace::relative(file, workspace::LINUX).filter(|_| script && own).map(String::from)
}

/// Built programs of the project, the most likely one first.
pub fn programs(project: &Project) -> Vec<String> {
    let root = project.root.as_str();
    if project.dotnet.is_some() {
        return dotnet_programs(project);
    }
    if runs_python(project) {
        return super::python::programs(root);
    }
    if runs_java(project) {
        return super::java::programs_of(root).into_iter().map(|p| p.file).collect();
    }
    if project.project_type == ProjectType::Go {
        return super::go::programs_of(root).into_iter().filter(|program| is_program(program)).collect();
    }
    if project.kernel {
        let program = kernel_project::program(root, project.active_configuration == BuildConfiguration::Release);
        return if path::exists(&program) { alloc::vec![program] } else { Vec::new() };
    }
    if let Some(name) = &project.driver {
        let module = driver_project::module(root, name);
        return if path::exists(&module) { alloc::vec![module] } else { Vec::new() };
    }
    if let Some(name) = &project.app {
        let program = app_project::program(root, name);
        return if path::exists(&program) { alloc::vec![program] } else { Vec::new() };
    }
    let folders: &[(&str, u32)] = match project.project_type {
        ProjectType::Cargo if project.active_configuration == BuildConfiguration::Release => &[("target/release", 0)],
        ProjectType::Cargo => &[("target/debug", 0)],
        ProjectType::CMake => &[("build", 5)],
        _ => &[("", 0), ("build", 3), ("bin", 2), ("out", 2)],
    };
    let mut found = Vec::new();
    for (folder, depth) in folders {
        let folder = if folder.is_empty() { String::from(root) } else { path::join(root, folder) };
        collect(&folder, *depth, &mut found);
    }
    found.sort_by_key(|p: &String| {
        let name = path::basename(p);
        (name != project.name && name != path::basename(root) && name != "anycode-app", p.clone())
    });
    found
}

fn collect(folder: &str, depth: u32, found: &mut Vec<String>) {
    let Ok(entries) = anyos_std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries {
        let name = entry.name.as_str();
        if name.starts_with('.') || matches!(name, "CMakeFiles" | "deps" | "incremental") {
            continue;
        }
        let file = path::join(folder, name);
        if entry.is_dir() {
            if depth > 0 {
                collect(&file, depth - 1, found);
            }
        } else if !name.contains(".so") && !name.ends_with(".o") && is_program(&file) {
            found.push(file);
        }
    }
}

/// An x86-64 ELF file that can be started.
fn is_program(file: &str) -> bool {
    let fd = anyos_std::fs::open(file, 0);
    if fd == u32::MAX {
        return false;
    }
    let mut head = [0u8; 32];
    let n = anyos_std::fs::read(fd, &mut head);
    anyos_std::fs::close(fd);
    n == 32
        && head.starts_with(b"\x7fELF\x02\x01")
        && matches!(head[16], 2 | 3)
        && head[18] == 62
        && head[24..32] != [0; 8]
}

/// Processes that run a program of the project: number and program.
pub fn running(project: &Project) -> Vec<(u32, String)> {
    const ENTRY: usize = 80;
    let programs = programs(project);
    let Some(buf) = anyos_std::sys::threads() else { return Vec::new() };
    let mut spaces = Vec::new();
    let mut found = Vec::new();
    for entry in buf.chunks_exact(ENTRY) {
        let name = &entry[8..32];
        let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
        // The system keeps only the start of a long name.
        let program = programs.iter().find(|p| {
            let full = path::basename(p).as_bytes();
            full == name || (name.len() >= 23 && full.starts_with(name))
        });
        let Some(program) = program else { continue };
        let id = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]);
        // Threads of one process share their memory.
        let mut info = anyos_std::debug::ThreadInfoEx::default();
        if anyos_std::debug::thread_info_ex(id, &mut info) && !spaces.contains(&info.cr3) {
            spaces.push(info.cr3);
            found.push((id, program.clone()));
        }
    }
    found
}

/// How the program is reached.
pub enum Target<'a> {
    Launch { program: &'a str, arguments: &'a str, folder: &'a str, stop_at_main: bool },
    /// A program of anyOS itself.
    Native { program: &'a str, arguments: &'a str, stop_at_main: bool },
    Attach { id: u32, program: &'a str },
    /// In a virtual machine, which starts for this.
    Driver { module: &'a str, stop_at_init: bool, tests: Option<&'a str> },
    /// Also in a virtual machine, which starts it from `disk`.
    Kernel { program: &'a str, disk: &'a str, option: &'a str, stop_at_main: bool },
    /// What a virtual machine kept when the driver or the kernel crashed.
    Crash { program: &'a str, file: &'a str, kernel: bool },
}

impl Target<'_> {
    /// The program that GDB connects to.
    pub fn server(&self) -> &'static str {
        match self {
            Self::Driver { .. } | Self::Kernel { .. } | Self::Crash { .. } => driver_project::TESTER,
            _ => SERVER,
        }
    }
}

/// The kernel takes 256 bytes. The name of the server comes on top.
const MOST: usize = 240;

/// Begins the names of our files in the home folder in Linux.
fn private_name() -> String {
    format!("/home/lxe-{}/.anycode-{}", process::getuid(), process::getpid())
}

fn script_file() -> String {
    format!("{}{}.sh", workspace::LINUX, private_name())
}

impl Debugger {
    /// Second, the arguments to start the server with.
    pub fn start(target: Target, breakpoints: &[Breakpoint]) -> Option<(Self, String)> {
        // Only this user may enter the folder, so nobody else can connect.
        let socket = private_name();
        let native = match target {
            Target::Launch { program, .. } | Target::Native { program, .. } | Target::Attach { program, .. } | Target::Kernel { program, .. } | Target::Crash { program, .. } => program,
            Target::Driver { module, .. } => module,
        };
        let program = workspace::relative(native, workspace::LINUX)?;
        if program.contains(' ') {
            return None;
        }
        let name = path::basename(program);
        let mut arguments = format!("--sibling-socket {socket} ");
        match target {
            Target::Launch { arguments: own, folder, .. } => {
                let folder = workspace::relative(folder, workspace::LINUX)?;
                let graphical = crate::app().current_project.as_ref().is_some_and(|p| p.graphical);
                let start = format!("--linux {name} {}", workspace::launcher(graphical));
                let own = own.trim();
                let direct = format!("{start} /usr/bin/env -C {folder} {program} {own}");
                if arguments.len() + direct.len() <= MOST {
                    arguments.push_str(direct.trim_end());
                } else {
                    // The folder is private, so nobody can change the script.
                    let quoted = |word: &str| format!(" '{}'", word.replace('\'', "'\\''"));
                    let words: String = own.split_whitespace().map(quoted).collect();
                    let script = format!("cd{} && exec{}{words}\n", quoted(folder), quoted(program));
                    anyos_std::fs::write_bytes(&script_file(), script.as_bytes()).ok()?;
                    arguments.push_str(&format!("{start} /usr/bin/env sh {socket}.sh"));
                }
            }
            Target::Native { program, arguments: own, .. } => {
                arguments.push_str(&format!("{program} {}", own.trim()));
            }
            Target::Attach { id, .. } => arguments.push_str(&format!("--attach {id}")),
            Target::Driver { module, tests, .. } => {
                let option = match tests {
                    None => String::new(),
                    Some("") => String::from(" --test"),
                    Some(names) => format!(" --test={names}"),
                };
                arguments = format!("driver {module} {socket}{option}");
            }
            Target::Crash { file, .. } => arguments = format!("crash {file} {socket}"),
            Target::Kernel { disk, option, .. } => arguments = format!("kernel {disk} {socket}{option}"),
        }
        if arguments.len() > MOST {
            return None;
        }
        // A project must not bring its own commands for GDB.
        let tool = LinuxTool::start("gdb", &format!("run --user {GDB} -q -nx --interpreter=mi3"))?;
        let mut gdb = match target {
            Target::Driver { .. } | Target::Crash { kernel: false, .. } => Gdb::driver(workspace::LINUX, path::parent(program), &socket, breakpoints),
            Target::Kernel { .. } | Target::Crash { .. } => Gdb::kernel(workspace::LINUX, program, &socket, breakpoints),
            _ => Gdb::new(workspace::LINUX, program, &socket, breakpoints),
        };
        match target {
            Target::Driver { stop_at_init: true, .. } => gdb = gdb.stop_at_main(),
            Target::Launch { stop_at_main: true, .. } | Target::Native { stop_at_main: true, .. } | Target::Kernel { stop_at_main: true, .. } => gdb = gdb.stop_at_main(),
            Target::Attach { .. } => gdb = gdb.attached(),
            _ => {}
        }
        if crate::app().current_project.as_ref().is_some_and(|p| p.project_type == ProjectType::Go) {
            gdb.go_program();
        }
        if crate::app().current_project.as_ref().is_some_and(|p| p.project_type == ProjectType::Cargo) && matches!(target, Target::Launch { .. }) {
            gdb.rust_program(program);
        }
        let attached = matches!(target, Target::Attach { .. });
        let printers = format!("{RUST}/lib/rustlib/etc");
        if path::exists(&format!("{}{printers}/gdb_lookup.py", workspace::LINUX)) {
            gdb.rust_printers(&printers);
        }
        let (engine, tool) = (Box::new(gdb), Some(tool));
        Some((Self { engine, tool, name: String::from(name), attached, plain: false, waiting: false }, arguments))
    }

    pub fn of_extension(run: u32, name: &str, plain: bool) -> Self {
        Self {
            engine: Box::new(Remote::new(run, workspace::LINUX)),
            tool: None,
            name: String::from(name),
            attached: false,
            plain,
            waiting: true,
        }
    }

    /// Whether anyOS Studio itself has started a server for the program.
    pub fn has_server(&self) -> bool {
        self.tool.is_some()
    }

    fn send(&mut self) {
        if let Some(tool) = &mut self.tool {
            tool.write(self.engine.outgoing());
        }
        if let Some(remote) = self.engine.remote() {
            super::extensions::send(core::mem::take(&mut remote.messages));
        }
    }

    /// Looks for the server's own line in the output and takes it out.
    pub fn filter(&mut self, text: &mut String) {
        if self.waiting {
            return;
        }
        if let Some(at) = text.find(WAITING) {
            let end = text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
            text.replace_range(at..end, "");
            self.waiting = true;
            if let Some(gdb) = self.engine.machine_mut() {
                gdb.program_waits();
            }
            self.send();
        }
    }

    /// Moves bytes both ways. Second, whether GDB is gone.
    pub fn poll(&mut self) -> (Vec<Event>, bool) {
        let data = self.tool.as_mut().map(|tool| tool.read()).unwrap_or_default();
        let events = self.engine.feed(&data);
        self.send();
        (events, data.is_empty() && self.tool.as_mut().is_some_and(|tool| tool.ended()))
    }

    pub fn close(mut self) {
        self.engine.finish();
        self.send();
        if let Some(tool) = self.tool {
            tool.kill();
            anyos_std::fs::unlink(&script_file());
        }
    }
}
