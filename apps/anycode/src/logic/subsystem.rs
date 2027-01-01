//! Toolchain probes are read-only and use the same locations as launch.
use super::{
    app_project, debugger,
    dotnet::{self, Action},
    driver_project, kernel_project,
    language_server::RUST,
    project::{BuildConfiguration, Project, ProjectType, TargetKind},
    go, gradle, java, python,
    tasks::{Task, TaskCategory},
    workloads::{self, ALL, APPS, C_TOOLS, DRIVERS, KERNEL, NODE_TOOLS, RUST_TOOLS},
    workspace::*,
};
use crate::util::path;
use super::config::Config;
use alloc::{boxed::Box, format, string::String, vec::Vec};

pub const TEST_DRIVER: &str = "Test Driver";
/// The same with a program that uses the driver and tells whether it works.
pub const RUN_DRIVER_PROGRAM: &str = "Run Test Program";
pub const RUN_KERNEL: &str = "Start Kernel";
/// Many mistakes only show with several processors.
pub const RUN_KERNEL_PARALLEL: &str = "Start Kernel (4 Processors)";
pub const PARALLEL: &str = " --cpus=4";
pub const RUN_APP: &str = "Run App";
pub const LOAD_DRIVER: &str = "Load driver";
const UNLOAD_DRIVER: &str = "Unload driver";
const MAX_PROGRAMS: usize = 16;

fn file(p: &str) -> bool {
    path::exists(p) && !path::is_directory(p)
}

/// Runs a Node.js project without scripts.
const RUN_INDEX: &str = "Run index.js";

/// What Node.js in the Linux environment gets for a run task of a project.
pub fn node_arguments(task: &Task) -> Vec<String> {
    match task.name.as_str() {
        RUN_INDEX => alloc::vec![String::from("index.js")],
        script => [NPM, "run", script].map(String::from).to_vec(),
    }
}

pub fn linux(tool: &str) -> bool {
    file("/System/bin/lxe")
        && file(&format!("{LINUX}/usr/local/bin/lxe-user"))
        && file(&format!("{LINUX}/usr/bin/env"))
        && file(&format!("{LINUX}/usr/bin/{tool}"))
}

/// Node.js with npm from anyOS Studio's tool setup.
pub fn node() -> bool {
    [NODE, NPM].iter().all(|tool| file(&format!("{LINUX}{tool}")))
}

/// A Rust compiler with Cargo, from anyOS Studio's tool setup or from Debian.
pub fn rust(config: &Config) -> bool {
    let own = own_rust();
    let installed = |name: &str, default: &str| {
        if name == default {
            own || linux(default)
        } else {
            name.starts_with('/') && file(&format!("{LINUX}{name}"))
        }
    };
    installed(&config.cargo_path, "cargo") && installed(&config.rustc_path, "rustc")
}

fn own_rust() -> bool {
    ["cargo", "rustc"]
        .iter()
        .all(|tool| file(&format!("{LINUX}{RUST}/bin/{tool}")))
}

pub fn missing_sdk() -> Option<&'static str> {
    let dir = format!("{WINDOWS}/Program Files/dotnet/sdk");
    let wxe = file("/System/bin/wxe");
    let host = wxe && file(&format!("{WINDOWS}{DOTNET}"));
    let installed = host
        && anyos_std::fs::read_dir(&dir).is_ok_and(|mut list| {
            list.any(|e| {
                e.is_dir()
                    && !e.name.starts_with('.')
                    && file(&format!("{dir}/{}/dotnet.dll", e.name))
                    && file(&format!("{dir}/{}/MSBuild.dll", e.name))
            })
        });
    sdk_hint(wxe, host, installed)
}

pub fn managed(project: &Project) -> bool {
    project.dotnet.is_some() || project.root.starts_with("/System/var/lxe/rootfs/")
}

pub fn detect(project: &Project, tasks: &mut Vec<Task>, config: &Config) -> Option<&'static str> {
    let hint = find_tasks(project, tasks, config);
    if project.graphical {
        let (program, before) = launcher(true).split_once(' ').unwrap_or_default();
        for task in tasks.iter_mut().filter(|t| t.category == TaskCategory::Run && t.command == "/System/bin/lxe") {
            if let Some(rest) = task.args.strip_prefix("run --user ") {
                task.args = format!("{before} {rest}");
                task.command = String::from(program);
            }
        }
    }
    hint
}

fn find_tasks(project: &Project, tasks: &mut Vec<Task>, config: &Config) -> Option<&'static str> {
    use TaskCategory::*;
    let root = &project.root;
    if let Some(targets) = &project.dotnet {
        if targets.names.is_empty() {
            return Some("No .NET target found. Open a project or solution file.");
        }
        let Some(name) = targets.selected() else {
            return Some("Choose a .NET project or solution in the status bar.");
        };
        if debugger::runs_dotnet(project) {
            return linux_dotnet_tasks(project, targets, name, tasks);
        }
        if relative(root, WINDOWS).is_none() {
            return Some("Open a project under /System/var/wxe/drive_c to build.");
        }
        if let Some(hint) = missing_sdk() {
            return Some(hint);
        }
        for (category, label) in [(Build, "Build"), (Run, "Run")] {
            if let Some(args) = dotnet_command(root, name, category == Run) {
                let mut task = Task::new(
                    label,
                    category,
                    "/System/bin/wxe",
                    &args,
                    root,
                );
                task.display_label = format!("Windows · dotnet {label} {name}");
                tasks.push(task);
            }
        }
        return tasks
            .is_empty()
            .then_some("Unsupported Windows path. Try a shorter project path.");
    }
    if linux_command(root, "cargo", "build").is_none() {
        return Some("Linux needs a short project path without spaces.");
    }
    if project.gtk && !file(&format!("{LINUX}/usr/include/gtk-4.0/gtk/gtk.h")) {
        return Some("The tools for desktop programs are missing. Choose Build > Install Tools.");
    }
    let release = project.active_configuration == BuildConfiguration::Release;
    let task = |category, label: &str, program: &str, arguments: &str| {
        if program == "cargo" {
            rust_task(config, root, category, label, &config.cargo_path, arguments)
        } else {
            linux_task_named(root, category, label, program, arguments)
        }
    };
    if project.kernel {
        if !own_rust() || !["make", "git", "nasm", "clang", "gcc"].iter().all(|tool| linux(tool)) {
            return Some("The kernel tools are missing. Choose Build > Install Tools.");
        }
        add_make(project, tasks);
        if path::exists(driver_project::TESTER) {
            for (label, option) in [(RUN_KERNEL, ""), (RUN_KERNEL_PARALLEL, PARALLEL)] {
                let args = format!("kernel {} -{option}", kernel_project::disk(root));
                let mut run = Task::new(label, Run, driver_project::TESTER, &args, root);
                run.display_label = format!("avm kernel ./build/kernel.img{option}");
                run.program = Some(kernel_project::program(root, release));
                tasks.push(run);
            }
        }
        return None;
    }
    if let Some(name) = &project.app {
        if !own_rust() || !["make", "git"].iter().all(|tool| linux(tool)) {
            return Some("The app tools are missing. Choose Build > Install Tools.");
        }
        add_make(project, tasks);
        // Started like this, its output arrives here.
        let program = app_project::program(root, name);
        let mut run = Task::new(RUN_APP, Run, &program, "", &app_project::bundle(root, name));
        run.display_label = format!("./build/{name}.app");
        run.program = Some(program);
        tasks.push(run);
        return None;
    }
    let mut add = |category, label: &str, program: &str, arguments: &str| {
        tasks.extend(task(category, label, program, arguments));
    };
    let missing = match project.project_type {
        ProjectType::Cargo if rust(config) => {
            let profile = if release { " --release" } else { "" };
            add(Build, "Build", "cargo", &format!("build{profile}"));
            for config in &project.run_configs {
                let kind = match config.kind {
                    TargetKind::Example => "example",
                    TargetKind::Bench => "bench",
                    TargetKind::Test => "test",
                    _ => "bin",
                };
                let own = if config.profile == BuildConfiguration::Release { " --release" } else { "" };
                let arguments = match config.args.trim() {
                    "" => String::new(),
                    text => format!(" -- {text}"),
                };
                add(Run, &config.name, "cargo", &format!("run{own} --{kind} {}{arguments}", config.target));
            }
            let programs: Vec<_> = project.cargo_targets.iter().filter(|t| t.kind == TargetKind::Binary).collect();
            let folder = path::join(root, if release { "target/release" } else { "target/debug" });
            for target in &programs {
                let (label, choice) = match programs.len() {
                    1 => ("Run", String::new()),
                    _ => (target.name.as_str(), format!(" --bin {}", target.name)),
                };
                let mut run = task(Run, label, "cargo", &format!("run{profile}{choice}"));
                if let Some(run) = &mut run {
                    run.program = Some(path::join(&folder, &target.name));
                }
                tasks.extend(run);
            }
            if programs.is_empty() {
                tasks.extend(task(Run, "Run", "cargo", &format!("run{profile}")));
            }
            let mut add = |category, label: &str, program: &str, arguments: &str| {
                tasks.extend(task(category, label, program, arguments));
            };
            add(Test, "Test", "cargo", &format!("test{profile}"));
            add(Check, "Check", "cargo", "check");
            None
        }
        ProjectType::Cargo => Some("Rust is missing. Choose Build > Install Tools."),
        ProjectType::CMake if linux("cmake") && linux("make") => {
            let kind = if release { "Release" } else { "Debug" };
            let mut build = task(Build, "Build", "cmake", "--build build");
            if let Some(build) = &mut build {
                let cache = anyos_std::fs::read_to_string(&path::join(root, "build/CMakeCache.txt"));
                let ready = cache.is_ok_and(|c| {
                    c.lines().any(|l| l.strip_prefix("CMAKE_BUILD_TYPE:").and_then(|l| l.split_once('=')).is_some_and(|l| l.1 == kind))
                });
                if !ready {
                    let setup = format!("-S . -B build -DCMAKE_BUILD_TYPE={kind}");
                    build.before = task(Build, "Configure", "cmake", &setup).map(Box::new);
                }
            }
            tasks.extend(build);
            built_programs(project, tasks, &task);
            None
        }
        ProjectType::CMake => Some("CMake is missing. Choose Build > Install Tools."),
        ProjectType::Make if project.driver.is_some() => {
            let kernel = anyos_std::sys::kernel_source().map_or(Default::default(), |s| s.id);
            let complete = driver_project::provide_interface(root, &kernel);
            if !["make", "gcc", "ld"].iter().all(|tool| linux(tool)) || !complete && !linux("git") {
                return Some("The driver tools are missing. Choose Build > Install Tools.");
            }
            add(Build, "Build", "make", &format!("KERNEL={kernel} PROFILE={}", if release { "release" } else { "debug" }));
            add(Clean, "Clean", "make", "clean");
            let name = project.driver.as_deref().unwrap_or_default();
            if driver_project::can_test() {
                for (label, option) in [(RUN_DRIVER_PROGRAM, " --test"), (TEST_DRIVER, "")] {
                    if label == RUN_DRIVER_PROGRAM && !project.driver_program {
                        continue;
                    }
                    let args = format!("driver {} -{option}", driver_project::module(root, name));
                    let mut task = Task::new(label, Run, driver_project::TESTER, &args, root);
                    task.display_label = format!("avm driver ./build/{name}.mod{option}");
                    tasks.push(task);
                }
            }
            // Only the host of a virtual machine can allow this. Everywhere
            // else the commands could do nothing but fail.
            const INVALID_NAME: i32 = -22;
            let live = anyos_std::sys::load_driver_module("") == INVALID_NAME;
            for (label, args) in [
                (LOAD_DRIVER, format!("load {}", driver_project::module(root, name))),
                (UNLOAD_DRIVER, format!("unload {name}")),
            ].into_iter().filter(|_| live) {
                let mut task = Task::new(label, Run, "/System/bin/driverctl", &args, root);
                task.display_label = format!("driverctl {}", args.replace(root.as_str(), "."));
                tasks.push(task);
            }
            return None;
        }
        ProjectType::Make if linux("make") => {
            add(Build, "Build", "make", "");
            if project
                .make_targets
                .iter()
                .any(|target| target.name == "run")
            {
                add(Run, "Run", "make", "run");
            } else {
                built_programs(project, tasks, &task);
            }
            None
        }
        ProjectType::Make => Some("Make is missing. Choose Build > Install Tools."),
        ProjectType::NodeJS if project.node_app.is_some() => {
            let main = project.node_app.as_deref().unwrap_or_default();
            let mut run = Task::new("Run", Run, "/System/bin/node", main, root);
            run.display_label = format!("node {main}");
            tasks.push(run);
            None
        }
        ProjectType::NodeJS if node() => {
            for (key, category) in [("start", Run), ("dev", Run), ("build", Build), ("test", Test)] {
                if project.npm_scripts.iter().any(|s| s.name == key) {
                    let mut script = task(category, key, "node", &format!("{NPM} run {key}"));
                    if let Some(script) = &mut script {
                        script.display_label = format!("Linux · npm run {key}");
                    }
                    tasks.extend(script);
                }
            }
            if file(&path::join(root, "index.js")) {
                tasks.extend(task(Run, RUN_INDEX, "node", "index.js"));
            }
            // The open file can be run, too.
            return None;
        }
        ProjectType::NodeJS => Some("Node.js is missing. Choose Build > Install Tools."),
        ProjectType::Python if linux("python3") => {
            for program in python::programs(root) {
                let name = path::basename(&program);
                let mut run = task(Run, name, "env", &format!("{} -u {name}", python::interpreter(root)));
                if let Some(run) = &mut run {
                    run.display_label = format!("Linux · python {name}");
                    run.program = Some(program.clone());
                }
                tasks.extend(run);
            }
            if let Some((make, fill)) = python::install_commands(root) {
                let mut install = task(Build, "Install Packages", "env", &fill);
                if let Some(install) = &mut install {
                    install.display_label = format!("Linux · {}", fill.replace(" --disable-pip-version-check --no-input", ""));
                    install.before = task(Build, "Environment", "env", &make).filter(|_| !python::has_environment(root)).map(Box::new);
                }
                tasks.extend(install);
            }
            // The open file can be run, too.
            return None;
        }
        ProjectType::Python => Some("Python is missing. Choose Build > Install Tools."),
        ProjectType::Go if go::installed() => {
            let programs = go::programs_of(root);
            if programs.is_empty() {
                // A library.
                add(Build, "Build", "go", "build ./...");
            } else if let Some(mut build) = task(Build, "Build", GO_TOOL, if release { "release" } else { "debug" }) {
                build.display_label = format!("Linux · go build -o {}/ ./...", go::PROGRAMS);
                tasks.push(build);
            }
            for program in programs.iter().filter(|p| !p.contains(' ')).take(MAX_PROGRAMS) {
                let name = path::basename(program);
                let mut run = task(Run, name, "env", &format!("./{}/{name}", go::PROGRAMS));
                if let Some(run) = &mut run {
                    run.program = Some(program.clone());
                }
                tasks.extend(run);
            }
            for (category, label, arguments) in [(Build, "Update Modules", "mod tidy"), (Test, "Test", "test ./..."), (Check, "Check", "vet ./...")] {
                tasks.extend(task(category, label, "go", arguments));
            }
            None
        }
        ProjectType::Go => Some("Go is missing. Choose Build > Install Tools."),
        ProjectType::Java if java::builder_of(root) == &java::GRADLE && gradle::is_android(root) => {
            if !ALL[workloads::ANDROID].installed() {
                return Some("The Android tools are missing. Choose Build > Install Tools.");
            }
            for (category, label, name) in [(Build, "Build", "build"), (Test, "Test", "test"), (Build, "Package", "package"), (Build, "Clean", "clean")] {
                if let Some(mut found) = task(category, label, java::TOOL, &format!("android {name}")) {
                    found.display_label = format!("Linux · gradle {name}");
                    tasks.push(found);
                }
            }
            None
        }
        ProjectType::Java if java::installed() && java::builder_of(root) == &java::GRADLE && !gradle::installed() => {
            Some("Gradle is missing. Choose Build > Install Tools.")
        }
        ProjectType::Java if java::installed() => {
            let mut add = |category, label: &str, arguments: &str, program: Option<&java::Source>| {
                let Some(mut found) = task(category, label, java::TOOL, arguments) else { return };
                found.display_label = match program {
                    Some(program) => format!("Linux · java {}", program.class),
                    None => format!("Linux · {} {arguments}", java::builder_of(root).command),
                };
                found.program = program.map(|p| p.file.clone());
                tasks.push(found);
            };
            add(Build, "Build", "build", None);
            for program in java::programs_of(root).iter().filter(|p| !p.file.contains(' ')).take(MAX_PROGRAMS) {
                add(Run, program.class.rsplit('.').next().unwrap_or(&program.class), &java::run_arguments(program), Some(program));
            }
            add(Test, "Test", "test", None);
            add(Build, "Package", "package", None);
            add(Build, "Clean", "clean", None);
            None
        }
        ProjectType::Java => Some("Java is missing. Choose Build > Install Tools."),
        _ => {
            for (file_name, compiler) in [("main.cpp", "g++"), ("main.c", "gcc")] {
                if file(&path::join(root, file_name)) && linux(compiler) {
                    if !libc_dev() {
                        return Some("The C headers are missing. Choose Build > Install Tools.");
                    }
                    add(
                        Build,
                        "Build",
                        compiler,
                        &format!("{file_name} {} -Wall -o anycode-app", if release { "-O2 -fno-omit-frame-pointer" } else { "-g -O0" }),
                    );
                    let mut run = task(Run, "Run", "env", "./anycode-app");
                    if let Some(run) = &mut run {
                        run.program = Some(path::join(root, "anycode-app"));
                    }
                    tasks.extend(run);
                    break;
                }
            }
            Some("This folder contains no project that can be built.")
        }
    };
    if tasks.is_empty() {
        missing.or(Some("Check the Linux project path."))
    } else {
        None
    }
}

/// C# in the Linux environment.
fn linux_dotnet_tasks(project: &Project, targets: &DotnetTargets, name: &str, tasks: &mut Vec<Task>) -> Option<&'static str> {
    use TaskCategory::*;
    if !ALL[workloads::DOTNET].installed() {
        return Some("The .NET tools are missing. Choose Build > Install Tools.");
    }
    let root = &project.root;
    let release = project.active_configuration == BuildConfiguration::Release;
    let tests = targets.names.iter().any(|name| {
        anyos_std::fs::read_to_string(&path::join(root, name)).is_ok_and(|text| dotnet::has_tests(&text))
    });
    for (category, label, action) in
        [(Build, "Build", Action::Build), (Run, "Run", Action::Run), (Test, "Test", Action::Test), (Clean, "Clean", Action::Clean)]
    {
        if category == Test && !tests {
            continue;
        }
        if let Some(args) = dotnet::command(root, name, action, release) {
            let mut task = Task::new(label, category, "/System/bin/lxe", &args, root);
            task.display_label = format!("dotnet {}", args.rsplit_once(dotnet::HOST).map_or("", |a| a.1.trim()));
            tasks.push(task);
        }
    }
    tasks.is_empty().then_some("Linux needs a short project path without spaces.")
}

/// Building with the sources of the running anyOS, and cleaning up.
fn add_make(project: &Project, tasks: &mut Vec<Task>) {
    let root = &project.root;
    let kernel = || anyos_std::sys::kernel_source().map_or(Default::default(), |s| s.id);
    let version = if project.app.is_some() {
        app_project::system_libraries().unwrap_or_else(kernel)
    } else {
        kernel()
    };
    let profile = if project.active_configuration == BuildConfiguration::Release { "release" } else { "debug" };
    for (category, label, arguments) in [
        (TaskCategory::Build, "Build", format!("ANYOS={version} PROFILE={profile}")),
        (TaskCategory::Clean, "Clean", String::from("clean")),
    ] {
        let Some(args) = rust_command(root, RUST, &format!("make {arguments}")) else { continue };
        let mut task = Task::new(label, category, "/System/bin/lxe", &args, root);
        // Nobody reads the whole number of the version.
        let short = arguments.replace(&*version, version.get(..9).unwrap_or(&version));
        task.display_label = format!("Linux · make {short}");
        tasks.push(task);
    }
}

/// One way to run each program that the build has made.
fn built_programs(
    project: &Project,
    tasks: &mut Vec<Task>,
    task: &dyn Fn(TaskCategory, &str, &str, &str) -> Option<Task>,
) {
    for program in super::debugger::programs(project).iter().take(MAX_PROGRAMS) {
        let Some(name) = program.strip_prefix(project.root.as_str()) else { continue };
        if !name.contains(' ') {
            let mut run = task(TaskCategory::Run, path::basename(program), "env", &format!(".{name}"));
            if let Some(run) = &mut run {
                run.program = Some(program.clone());
            }
            tasks.extend(run);
        }
    }
}

/// Our script for commands of Go that need options with spaces.
pub const GO_TOOL: &str = "go-tool.sh";

/// Use the same compiler for direct builds and for Cargo's child processes.
pub fn rust_task(config: &Config, root: &str, category: TaskCategory, label: &str, tool: &str, args: &str) -> Option<Task> {
    let invocation = super::rust_settings::invocation(tool, args, &config.cargo_path, &config.rustc_path)?;
    let folder = if own_rust() { RUST } else { "/usr" };
    let command = rust_command(root, folder, &invocation)?;
    let mut task = Task::new(label, category, "/System/bin/lxe", &command, root);
    task.display_label = format!("Linux · {tool} {args}");
    if tool == config.cargo_path {
        task.toolchain = super::tasks::ToolchainKind::Cargo;
    }
    Some(task)
}

fn linux_task_named(root: &str, category: TaskCategory, label: &str, program: &str, arguments: &str) -> Option<Task> {
    // Scripts find the same Cargo.
    let command = if program == "node" {
        super::workspace::node_command(root, arguments)
    } else if program == "go" {
        super::workspace::go_command(root, &format!("go {arguments}"))
    } else if program == GO_TOOL {
        super::extensions::script(GO_TOOL).and_then(|script| super::workspace::go_command(root, &format!("sh {script} {arguments}")))
    } else if program == java::TOOL {
        super::extensions::script(java::TOOL).and_then(|script| linux_command(root, "env", &format!("sh {script} {arguments}")))
    } else if matches!(program, "cargo" | "rustc" | "sh") && own_rust() {
        rust_command(root, RUST, &format!("{program} {arguments}"))
    } else {
        linux_command(root, program, arguments)
    };
    command.map(|args| {
        let mut task = Task::new(label, category, "/System/bin/lxe", &args, root);
        task.display_label = format!("Linux · {program} {arguments}");
        task
    })
}

/// A command in the Linux folder of the project, or None if it is too long.
pub fn linux_task(project: &Project, category: TaskCategory, program: &str, arguments: &str) -> Option<Task> {
    linux_task_named(&project.root, category, program, program, arguments)
}

/// The workload without which this project cannot be built.
pub fn missing_for(project: &Project) -> Option<usize> {
    let gtk = Some(workloads::WINDOWS).filter(|_| project.gtk && managed(project));
    let missing = |index: &usize| !ALL[*index].installed();
    workload_for(project).filter(missing).or(gtk.filter(missing))
}

pub fn rust_project(project: &Project) -> bool {
    if project.dotnet.is_some() || project.driver.is_some() || project.app.is_some() || project.kernel {
        return false;
    }
    matches!(project.project_type, ProjectType::Cargo | ProjectType::RustFolder)
        || (project.project_type == ProjectType::Generic
            && ["main.rs", "src/main.rs"].iter().any(|entry| file(&path::join(&project.root, entry))))
}

/// The workload that builds projects like this one.
pub fn workload_for(project: &Project) -> Option<usize> {
    if debugger::runs_dotnet(project) {
        return Some(workloads::DOTNET);
    }
    if rust_project(project) {
        return Some(RUST_TOOLS);
    }
    if !managed(project) || project.dotnet.is_some() {
        return None;
    }
    let has = |name: &str| path::exists(&path::join(&project.root, name));
    Some(match project.project_type {
        _ if project.driver.is_some() => DRIVERS,
        _ if project.app.is_some() => APPS,
        _ if project.kernel => KERNEL,
        ProjectType::Cargo => RUST_TOOLS,
        ProjectType::NodeJS if project.node_app.is_some() => return None,
        ProjectType::NodeJS => NODE_TOOLS,
        ProjectType::Python => workloads::PYTHON,
        ProjectType::Go => workloads::GO,
        ProjectType::Java => java::tools(&project.root),
        ProjectType::CMake | ProjectType::Make => C_TOOLS,
        _ if has("main.c") || has("main.cpp") => C_TOOLS,
        _ => return None,
    })
}

pub fn libc_dev() -> bool {
    file(&format!("{LINUX}/usr/include/stdio.h"))
        && file(&format!("{LINUX}/usr/lib/x86_64-linux-gnu/Scrt1.o"))
}
