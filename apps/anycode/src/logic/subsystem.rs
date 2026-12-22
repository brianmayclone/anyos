//! Toolchain probes are read-only and use the same locations as launch.
use super::{
    language_server::RUST,
    project::{Project, ProjectType},
    tasks::{Task, TaskCategory},
    workspace::*,
};
use crate::util::path;
use alloc::{format, vec::Vec};

pub const LOAD_DRIVER: &str = "Load driver";
const UNLOAD_DRIVER: &str = "Unload driver";

fn file(p: &str) -> bool {
    path::exists(p) && !path::is_directory(p)
}

pub fn linux(tool: &str) -> bool {
    file("/System/bin/lxe")
        && file(&format!("{LINUX}/usr/local/bin/lxe-user"))
        && file(&format!("{LINUX}/usr/bin/env"))
        && file(&format!("{LINUX}/usr/bin/{tool}"))
}

/// A Rust compiler with Cargo, from anyCode's tool setup or from Debian.
pub fn rust() -> bool {
    own_rust() || (linux("cargo") && linux("rustc"))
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

pub fn detect(project: &Project, tasks: &mut Vec<Task>) -> Option<&'static str> {
    use TaskCategory::*;
    let root = &project.root;
    if let Some(targets) = &project.dotnet {
        if targets.names.is_empty() {
            return Some("No .NET target found. Open a project or solution file.");
        }
        let Some(name) = targets.selected() else {
            return Some("Choose a .NET project or solution in the toolbar.");
        };
        if relative(root, WINDOWS).is_none() {
            return Some("Open a project under /System/var/wxe/drive_c to build.");
        }
        if let Some(hint) = missing_sdk() {
            return Some(hint);
        }
        for (category, label) in [(Build, "Build"), (Run, "Run")] {
            if let Some(args) = dotnet_command(root, name, category == Run) {
                let mut task = Task::new(
                    &format!("{label} · WXE"),
                    category,
                    "/System/bin/wxe",
                    &args,
                    root,
                );
                task.display_label = format!("WXE · dotnet {label} {name}");
                tasks.push(task);
            }
        }
        return tasks
            .is_empty()
            .then_some("Unsupported WXE path. Try a shorter project path.");
    }
    if linux_command(root, "cargo", "build").is_none() {
        return Some("LXE needs a short project path without spaces.");
    }
    let mut add = |category, label: &str, program: &str, arguments: &str| {
        let command = if program == "cargo" && own_rust() {
            cargo_command(root, RUST, arguments)
        } else {
            linux_command(root, program, arguments)
        };
        if let Some(args) = command {
            let mut task = Task::new(
                &format!("{label} · LXE"),
                category,
                "/System/bin/lxe",
                &args,
                root,
            );
            task.display_label = format!("LXE · {program} {arguments}");
            tasks.push(task);
        }
    };
    let missing = match project.project_type {
        ProjectType::Cargo if rust() => {
            add(Build, "Build", "cargo", "build");
            add(Run, "Run", "cargo", "run");
            add(Test, "Test", "cargo", "test");
            add(Check, "Check", "cargo", "check");
            None
        }
        ProjectType::Cargo => Some("Rust is missing. Choose Build > Install Tools."),
        ProjectType::CMake if linux("cmake") && linux("make") => {
            if !file(&path::join(root, "build/CMakeCache.txt")) {
                add(Build, "Configure", "cmake", "-S . -B build");
            }
            add(Build, "Build", "cmake", "--build build");
            None
        }
        ProjectType::CMake => Some("CMake is missing. Choose Build > Install Tools."),
        ProjectType::Make if project.driver.is_some() => {
            if !["make", "gcc", "ld", "git"].iter().all(|tool| linux(tool)) {
                return Some("The driver tools are missing. Choose Build > Install Tools.");
            }
            let kernel = anyos_std::sys::kernel_source().map_or(Default::default(), |s| s.id);
            add(Build, "Build", "make", &format!("KERNEL={kernel}"));
            add(Clean, "Clean", "make", "clean");
            let name = project.driver.as_deref().unwrap_or_default();
            for (label, args) in [
                (LOAD_DRIVER, format!("load {root}/build/{name}.mod")),
                (UNLOAD_DRIVER, format!("unload {name}")),
            ] {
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
            }
            None
        }
        ProjectType::Make => Some("Make is missing. Choose Build > Install Tools."),
        ProjectType::NodeJS if linux("node") => {
            if linux("npm") {
                for (key, category) in [
                    ("start", Run),
                    ("dev", Run),
                    ("build", Build),
                    ("test", Test),
                ] {
                    if project.npm_scripts.iter().any(|s| s.name == key) {
                        add(category, key, "node", &format!("/usr/bin/npm run {key}"));
                    }
                }
            }
            if file(&path::join(root, "index.js")) {
                add(Run, "Run index.js", "node", "index.js");
            }
            Some("Check npm in LXE and package.json scripts.")
        }
        ProjectType::NodeJS => Some("Node.js is missing. Choose Build > Install Tools."),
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
                        &format!("{file_name} -o anycode-app"),
                    );
                    add(Run, "Run", "env", "./anycode-app");
                    break;
                }
            }
            Some("Open an LXE project with a supported toolchain.")
        }
    };
    if tasks.is_empty() {
        missing.or(Some("Check the LXE project path."))
    } else {
        None
    }
}

pub fn libc_dev() -> bool {
    file(&format!("{LINUX}/usr/include/stdio.h"))
        && file(&format!("{LINUX}/usr/lib/x86_64-linux-gnu/Scrt1.o"))
}
