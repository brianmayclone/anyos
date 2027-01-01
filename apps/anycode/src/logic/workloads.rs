//! Groups of development tools which anyOS Studio installs in LXE after asking.
use alloc::{format, string::String, vec::Vec};

use super::{language_server::RUST, workspace::LINUX};
use crate::util::path;

/// The kernel takes 256 bytes of arguments.
const MAX_ARGS: usize = 250;
pub const COVERAGE_TOOLS: &str = "/opt/rust-coverage";

pub struct Workload {
    pub title: &'static str,
    pub detail: &'static str,
    pub icon: &'static str,
    /// Debian package and a file which shows that it is installed.
    packages: &'static [(&'static str, &'static str)],
    /// What `lxe toolchain` installs.
    toolchains: &'static [&'static str],
}

pub const ALL: &[Workload] = &[
    Workload {
        title: "C and C++",
        detail: "Compiler, CMake, debugger and code assistance",
        icon: "code",
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("g++", "/usr/bin/g++"),
            ("libc6-dev", "/usr/include/stdio.h"),
            ("make", "/usr/bin/make"),
            ("cmake", "/usr/bin/cmake"),
            ("gdb", "/usr/bin/gdb"),
            ("clangd", "/usr/bin/clangd"),
        ],
        toolchains: &[],
    },
    Workload {
        title: "Rust",
        detail: "Compiler, Cargo and code assistance",
        icon: "settings",
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("libc6-dev", "/usr/include/stdio.h"),
            ("gdb", "/usr/bin/gdb"),
        ],
        toolchains: &["rust"],
    },
    Workload {
        title: "Node.js and Web",
        detail: "JavaScript, TypeScript, HTML and CSS with debugger",
        icon: "world",
        packages: &[],
        // The debugger is controlled by the host of the extensions.
        toolchains: &["node", "web"],
    },
    Workload {
        title: "anyOS Drivers",
        detail: "Compiler, debugger and the matching sources",
        icon: "cpu",
        // Drivers do not use the C library, so its headers are not needed.
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("make", "/usr/bin/make"),
            ("clangd", "/usr/bin/clangd"),
            ("gdb", "/usr/bin/gdb"),
            ("git", "/usr/bin/git"),
            ("ca-certificates", "/etc/ssl/certs/ca-certificates.crt"),
        ],
        toolchains: &[],
    },
    Workload {
        title: "anyOS Apps",
        detail: "Rust, debugger and the matching libraries",
        icon: "app-window",
        // Rust alone links programs for anyOS. The build also makes Rust's own
        // library, and the build script in it is a Linux program.
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("libc6-dev", "/usr/include/stdio.h"),
            ("make", "/usr/bin/make"),
            ("gdb", "/usr/bin/gdb"),
            ("git", "/usr/bin/git"),
            ("ca-certificates", "/etc/ssl/certs/ca-certificates.crt"),
        ],
        toolchains: &["rust"],
    },
    Workload {
        title: "anyOS Kernel",
        detail: "Rust, assembler, debugger and the matching sources",
        icon: "stack",
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("libc6-dev", "/usr/include/stdio.h"),
            ("clang", "/usr/bin/clang"),
            ("nasm", "/usr/bin/nasm"),
            ("make", "/usr/bin/make"),
            ("gdb", "/usr/bin/gdb"),
            ("git", "/usr/bin/git"),
            ("ca-certificates", "/etc/ssl/certs/ca-certificates.crt"),
        ],
        toolchains: &["rust"],
    },
    Workload {
        title: "Extensions",
        detail: "Runs extensions for languages, formatters and checks",
        icon: "puzzle",
        packages: &[],
        toolchains: &["node"],
    },
    Workload {
        title: "Rust Test Coverage",
        detail: "Shows which lines the tests reach",
        icon: "chart-bar",
        packages: &[],
        toolchains: &["rust", "coverage"],
    },
    Workload {
        title: "Desktop Programs",
        detail: "GTK 4 for programs in C, C++ and Rust",
        icon: "app-window",
        packages: &[
            ("gcc", "/usr/bin/gcc"),
            ("g++", "/usr/bin/g++"),
            ("libc6-dev", "/usr/include/stdio.h"),
            ("make", "/usr/bin/make"),
            ("cmake", "/usr/bin/cmake"),
            ("gdb", "/usr/bin/gdb"),
            ("clangd", "/usr/bin/clangd"),
            ("pkg-config", "/usr/bin/pkg-config"),
            ("libgtk-4-dev", "/usr/include/gtk-4.0/gtk/gtk.h"),
            ("libgtk-4-bin", "/usr/bin/gtk4-builder-tool"),
        ],
        toolchains: &[],
    },
    Workload {
        title: "C# and .NET",
        detail: ".NET SDK, debugger and code assistance",
        icon: "hash",
        packages: &[("libicu72", super::dotnet::ICU)],
        // The debugger is controlled by the host of the extensions.
        toolchains: &["dotnet", "node"],
    },
    Workload {
        title: "Python",
        detail: "Python, debugger, test tools and code assistance",
        icon: "braces",
        packages: &[
            ("python3", super::python::SYSTEM),
            ("python3-venv", "/usr/lib/python3.11/ensurepip/__init__.py"),
            ("python3-pip", "/usr/bin/pip3"),
            ("python3-pylsp", "/usr/bin/pylsp"),
            ("python3-pyflakes", "/usr/lib/python3/dist-packages/pyflakes/__init__.py"),
            ("python3-autopep8", "/usr/lib/python3/dist-packages/autopep8.py"),
            ("python3-debugpy", "/usr/lib/python3/dist-packages/debugpy/__init__.py"),
            ("python3-pytest", "/usr/bin/pytest-3"),
        ],
        // The debugger and the tests are controlled by the host of the extensions.
        toolchains: &["node"],
    },
    Workload {
        title: "Data Analysis",
        detail: "Notebooks, tables and charts in Python",
        icon: "chart-histogram",
        packages: &[
            ("python3", super::python::SYSTEM),
            ("python3-venv", "/usr/lib/python3.11/ensurepip/__init__.py"),
            ("python3-pip", "/usr/bin/pip3"),
            ("python3-ipython", "/usr/lib/python3/dist-packages/IPython/__init__.py"),
            ("python3-matplotlib-inline", "/usr/lib/python3/dist-packages/matplotlib_inline/__init__.py"),
            ("python3-numpy", "/usr/lib/python3/dist-packages/numpy/__init__.py"),
            ("python3-pandas", "/usr/lib/python3/dist-packages/pandas/__init__.py"),
            ("python3-matplotlib", "/usr/lib/python3/dist-packages/matplotlib/__init__.py"),
            ("python3-openpyxl", "/usr/lib/python3/dist-packages/openpyxl/__init__.py"),
        ],
        toolchains: &[],
    },
    Workload {
        title: "Machine Learning",
        detail: "Train, check and use models with scikit-learn",
        icon: "brain",
        packages: &[
            ("python3", super::python::SYSTEM),
            ("python3-venv", "/usr/lib/python3.11/ensurepip/__init__.py"),
            ("python3-pip", "/usr/bin/pip3"),
            ("python3-ipython", "/usr/lib/python3/dist-packages/IPython/__init__.py"),
            ("python3-matplotlib-inline", "/usr/lib/python3/dist-packages/matplotlib_inline/__init__.py"),
            ("python3-numpy", "/usr/lib/python3/dist-packages/numpy/__init__.py"),
            ("python3-pandas", "/usr/lib/python3/dist-packages/pandas/__init__.py"),
            ("python3-matplotlib", "/usr/lib/python3/dist-packages/matplotlib/__init__.py"),
            ("python3-openpyxl", "/usr/lib/python3/dist-packages/openpyxl/__init__.py"),
            ("python3-scipy", "/usr/lib/python3/dist-packages/scipy/__init__.py"),
            ("python3-sklearn", "/usr/lib/python3/dist-packages/sklearn/__init__.py"),
            ("python3-joblib", "/usr/lib/python3/dist-packages/joblib/__init__.py"),
        ],
        toolchains: &[],
    },
    Workload {
        title: "Databases",
        detail: "Tables, queries and changes in SQLite files",
        icon: "database",
        packages: &[("python3", super::python::SYSTEM), ("sqlite3", "/usr/bin/sqlite3")],
        toolchains: &[],
    },
    Workload {
        title: "Go",
        detail: "Compiler, debugger and code assistance",
        icon: "brand-golang",
        // Modules come over secure connections.
        packages: &[("gdb", "/usr/bin/gdb"), ("ca-certificates", "/etc/ssl/certs/ca-certificates.crt")],
        toolchains: &["go"],
    },
    Workload {
        title: "Java",
        detail: "Compiler, Maven, debugger and code assistance",
        icon: "coffee",
        packages: &[],
        toolchains: &["java", "node"],
    },
    Workload {
        title: "Java with Gradle",
        detail: "For projects that are built by Gradle",
        icon: "coffee",
        packages: &[],
        toolchains: &["java", "gradle", "node"],
    },
    Workload {
        title: "Android Apps",
        detail: "SDK of Google for Android devices, with its own license",
        icon: "device-mobile",
        packages: &[],
        toolchains: &["java", "gradle", "node", super::android::TOOLCHAIN],
    },
    Workload {
        title: "Git",
        detail: "Versions of your files, and repositories on servers",
        icon: "git-branch",
        packages: &[("git", "/usr/bin/git"), ("ca-certificates", "/etc/ssl/certs/ca-certificates.crt")],
        toolchains: &[],
    },
];

/// Workloads that belong to one purpose, shown together.
pub struct Scenario {
    pub title: &'static str,
    pub members: &'static [usize],
}

pub const SCENARIOS: &[Scenario] = &[
    Scenario { title: "Source Control", members: &[GIT] },
    Scenario { title: "Linux Programs", members: &[C_TOOLS, RUST_TOOLS, DOTNET, PYTHON, GO, JAVA, JAVA_GRADLE, WINDOWS] },
    Scenario { title: "Web and Services", members: &[NODE_TOOLS] },
    Scenario { title: "Data and Learning", members: &[DATABASE, DATA, LEARNING] },
    Scenario { title: "Mobile Devices", members: &[ANDROID] },
    Scenario { title: "anyOS Development", members: &[APPS, DRIVERS, KERNEL] },
    Scenario { title: "Tests and Extensions", members: &[COVERAGE, EXTENSIONS] },
];

pub const C_TOOLS: usize = 0;
pub const RUST_TOOLS: usize = 1;
pub const NODE_TOOLS: usize = 2;
/// Index of the tools for anyOS drivers.
pub const DRIVERS: usize = 3;
/// Index of the tools for anyOS apps.
pub const APPS: usize = 4;
/// Index of the tools for the anyOS kernel.
pub const KERNEL: usize = 5;
/// Index of the environment for extensions.
pub const EXTENSIONS: usize = 6;
/// Index of the tools that measure what Rust tests reach.
pub const COVERAGE: usize = 7;
/// Index of the tools for windows in the Linux environment.
pub const WINDOWS: usize = 8;
/// Index of the tools for C# programs.
pub const DOTNET: usize = 9;
/// Index of the tools for Python programs.
pub const PYTHON: usize = 10;
/// Index of the tools for notebooks.
pub const DATA: usize = 11;
/// Index of the tools for models that learn.
pub const LEARNING: usize = 12;
/// Index of the tools for databases.
pub const DATABASE: usize = 13;
/// Index of the tools for Go programs.
pub const GO: usize = 14;
/// Index of the tools for Java programs.
pub const JAVA: usize = 15;
/// Index of the tools for Java projects that Gradle builds.
pub const JAVA_GRADLE: usize = 16;
/// Index of the tools for Android apps.
pub const ANDROID: usize = 17;
/// Index of Git alone.
pub const GIT: usize = 18;

fn present(file: &str) -> bool {
    path::exists(&format!("{LINUX}{file}"))
}

fn toolchain(name: &str) -> bool {
    match name {
        "rust" => ["rustc", "cargo", "rust-analyzer"].iter().all(|tool| present(&format!("{RUST}/bin/{tool}"))),
        "coverage" => ["llvm-cov", "llvm-profdata"].iter().all(|tool| present(&format!("{COVERAGE_TOOLS}/bin/{tool}"))),
        "dotnet" => super::dotnet::installed(),
        "web" => super::language_server::web(),
        "go" => super::go::installed(),
        "java" => super::java::installed(),
        "gradle" => super::gradle::installed(),
        super::android::TOOLCHAIN => super::android::installed(),
        // Extensions, the debugger and projects share it.
        _ => super::subsystem::node(),
    }
}

impl Workload {
    pub fn installed(&self) -> bool {
        self.packages.iter().all(|(_, file)| present(file)) && self.toolchains.iter().all(|t| toolchain(t))
    }
}

/// What has to be installed for a choice of workloads.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Needs {
    /// The Linux environment itself is missing and comes first.
    pub setup: bool,
    pub packages: Vec<&'static str>,
    pub toolchains: Vec<&'static str>,
    /// The user has accepted the license of the tools that have one.
    pub agreed: bool,
}

pub fn needs(chosen: &[usize]) -> Needs {
    let mut needs = collect(chosen, present, toolchain);
    needs.setup = !needs.is_empty() && !super::linux_base::ready();
    needs
}

fn collect(chosen: &[usize], present: impl Fn(&str) -> bool, toolchain: impl Fn(&str) -> bool) -> Needs {
    let mut needs = Needs::default();
    for workload in chosen.iter().filter_map(|&i| ALL.get(i)) {
        for (package, file) in workload.packages {
            if !present(file) && !needs.packages.contains(package) {
                needs.packages.push(package);
            }
        }
        for name in workload.toolchains {
            if !toolchain(name) && !needs.toolchains.contains(name) {
                needs.toolchains.push(name);
            }
        }
    }
    needs
}

impl Needs {
    pub fn is_empty(&self) -> bool {
        self.packages.is_empty() && self.toolchains.is_empty()
    }

    /// Whether something has a license that nobody has accepted yet.
    pub fn asks_for_license(&self) -> bool {
        !self.agreed && self.toolchains.contains(&super::android::TOOLCHAIN)
    }

    pub fn commands(&self, verb: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.setup && verb == "install" {
            out.push(String::from(SETUP));
        }
        if !self.packages.is_empty() {
            let yes = if verb == "install" { " -y" } else { "" };
            let start = format!("lxe --progress apt {verb}{yes}");
            let mut command = start.clone();
            for package in &self.packages {
                if command.len() + 1 + package.len() > MAX_ARGS {
                    out.push(core::mem::replace(&mut command, start.clone()));
                }
                command.push(' ');
                command.push_str(package);
            }
            out.push(command);
        }
        out.extend(self.toolchains.iter().map(|name| {
            let accepted = verb == "install" && self.agreed && *name == super::android::TOOLCHAIN;
            format!("lxe --progress toolchain {verb} {name}{}", if accepted { " --accept-license" } else { "" })
        }));
        debug_assert!(out.iter().all(|c| c.len() <= MAX_ARGS));
        out
    }
}

pub const SETUP: &str = "lxe --progress setup";

/// Sizes in bytes. None if the package list is not available offline.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Size {
    pub download: u64,
    pub disk: u64,
}

/// "LXE-PLAN <packages> <download> <cached> <installed>"
pub fn plan(line: &str) -> Option<Size> {
    let mut fields = line.strip_prefix("LXE-PLAN ")?.split_ascii_whitespace();
    let _packages: u32 = fields.next()?.parse().ok()?;
    let download = fields.next()?.parse().ok()?;
    let _cached: u64 = fields.next()?.parse().ok()?;
    let disk = fields.next()?.parse().ok()?;
    fields.next().is_none().then_some(Size { download, disk })
}

pub fn readable(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    if bytes >= 1000 * MB {
        format!("{} GB", anyos_std::i18n::decimal(bytes / (100 * MB)))
    } else {
        format!("{} MB", bytes.div_ceil(MB))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Prepare,
    Download,
    Install,
    /// The archive holds only sources of a part.
    Build,
}

/// "LXE-PROGRESS <phase> <done> <total>"
pub fn progress(line: &str) -> Option<(Step, u32)> {
    let mut fields = line.strip_prefix("LXE-PROGRESS ")?.split_ascii_whitespace();
    let phase = fields.next()?;
    let done: u64 = fields.next()?.parse().ok()?;
    let total: u64 = fields.next()?.parse().ok()?;
    let share = |from: u64, width: u64| match total {
        0 => from as u32,
        _ => (from + done.min(total) * width / total) as u32,
    };
    match phase {
        "resolve" => Some((Step::Prepare, 0)),
        "fetch" => Some((Step::Download, share(0, 50))),
        "unpack" => Some((Step::Install, share(50, 48))),
        // The program is there, its sources are built for some minutes.
        "build" => Some((Step::Build, 75)),
        "finish" => Some((Step::Install, 98)),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Failure {
    NotApproved,
    NoSpace,
    /// Other Linux programs kept running.
    InUse,
    /// File names differ only in case and the disk cannot keep them apart.
    Names,
    Network,
    Failed,
    Cancelled,
}

pub fn error_text(line: &str) -> Option<&str> {
    line.strip_prefix("[ERROR]")
        .or_else(|| line.strip_prefix("E: "))
        .map(str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_listed_once_and_only_if_missing() {
        let all = collect(&[0, 1], |file| file == "/usr/bin/make", |_| false);
        assert_eq!(all.packages.iter().filter(|p| **p == "gcc").count(), 1);
        assert!(!all.packages.contains(&"make"));
        assert_eq!(all.toolchains, ["rust"]);
        assert!(collect(&[0, 1, 2], |_| true, |_| true).is_empty());
        assert!(collect(&[99], |_| false, |_| false).is_empty());
    }

    #[test]
    fn linux_is_set_up_before_the_tools() {
        let mut needs = collect(&[RUST_TOOLS], |_| false, |_| false);
        assert!(!needs.commands("install").contains(&String::from(SETUP)));
        needs.setup = true;
        let commands = needs.commands("install");
        assert_eq!(commands[0], SETUP);
        assert_eq!(commands.len(), 3);
        assert!(!needs.commands("plan").contains(&String::from(SETUP)));
    }

    #[test]
    fn every_choice_fits_into_one_command() {
        let all: Vec<usize> = (0..ALL.len()).collect();
        for command in collect(&all, |_| false, |_| false).commands("install") {
            assert!(command.len() <= MAX_ARGS, "{command}");
        }
    }

    #[test]
    fn rust_has_a_linker_for_build_scripts() {
        for workload in ALL.iter().filter(|w| w.toolchains == ["rust"]) {
            for package in ["gcc", "libc6-dev"] {
                assert!(workload.packages.iter().any(|(name, _)| *name == package), "{}: {package}", workload.title);
            }
        }
    }

    #[test]
    fn app_template_installs_the_host_linker_even_if_rust_is_present() {
        let fresh = collect(&[APPS], |_| false, |_| false).commands("install");
        let rust = fresh.iter().position(|c| c == "lxe --progress toolchain install rust").unwrap();
        for package in ["gcc", "libc6-dev"] {
            assert!(fresh[..rust].iter().any(|c| c.starts_with("lxe --progress apt install -y ")
                && c.split_ascii_whitespace().any(|word| word == package)));
        }

        // A previous installation can already have Rust and all the other tools.
        for (missing, package) in [("/usr/bin/gcc", "gcc"), ("/usr/include/stdio.h", "libc6-dev")] {
            let repair = collect(&[APPS], |file| file != missing, |_| true);
            assert_eq!(repair.commands("install"), [format!("lxe --progress apt install -y {package}")]);
        }
        assert!(collect(&[APPS], |_| true, |_| true).commands("install").is_empty());
    }

    #[test]
    fn drivers_and_apps_have_their_tools() {
        assert_eq!(ALL[DRIVERS].title, "anyOS Drivers");
        assert_eq!(ALL[KERNEL].title, "anyOS Kernel");
        assert_eq!(ALL[APPS].title, "anyOS Apps");
        assert_eq!(ALL[EXTENSIONS].title, "Extensions");
        assert_eq!(ALL[COVERAGE].title, "Rust Test Coverage");
        assert_eq!(ALL[WINDOWS].title, "Desktop Programs");
        assert_eq!(ALL[PYTHON].title, "Python");
        assert_eq!(ALL[DATA].title, "Data Analysis");
        assert_eq!(ALL[GO].title, "Go");
        assert_eq!(ALL[JAVA].title, "Java");
        assert_eq!(ALL[JAVA_GRADLE].title, "Java with Gradle");
        assert_eq!(ALL[LEARNING].title, "Machine Learning");
        assert_eq!(ALL[ANDROID].title, "Android Apps");
        assert_eq!(ALL[GIT].title, "Git");
    }

    #[test]
    fn license_is_only_accepted_by_the_user() {
        let mut needs = collect(&[ANDROID], |_| true, |name| name != "android");
        assert!(needs.asks_for_license());
        assert_eq!(needs.commands("install"), ["lxe --progress toolchain install android"]);
        needs.agreed = true;
        assert!(!needs.asks_for_license());
        assert_eq!(needs.commands("install"), ["lxe --progress toolchain install android --accept-license"]);
        assert_eq!(needs.commands("plan"), ["lxe --progress toolchain plan android"]);
        assert!(!collect(&[JAVA_GRADLE], |_| true, |_| false).asks_for_license());
    }

    #[test]
    fn every_choice_has_one_scenario() {
        let mut members: Vec<usize> = SCENARIOS.iter().flat_map(|s| s.members).copied().collect();
        members.sort();
        assert_eq!(members, (0..ALL.len()).collect::<Vec<_>>());
    }

    #[test]
    fn records_of_lxe() {
        assert_eq!(
            plan("LXE-PLAN 12 1000 20 5000"),
            Some(Size { download: 1000, disk: 5000 })
        );
        assert_eq!(plan("LXE-PLAN unknown"), None);
        assert_eq!(plan("LXE-PLAN 1 2 3 4 5"), None);
        assert_eq!(progress("LXE-PROGRESS fetch 1 2"), Some((Step::Download, 25)));
        assert_eq!(progress("LXE-PROGRESS unpack 9 3"), Some((Step::Install, 98)));
        assert_eq!(progress("LXE-PROGRESS unpack 0 0"), Some((Step::Install, 50)));
        assert_eq!(progress("Setting up gcc"), None);
        assert_eq!(error_text("E: no network"), Some("no network"));
    }

    #[test]
    fn sizes_for_people() {
        assert_eq!(readable(1), "1 MB");
        assert_eq!(readable(145_300_000), "146 MB");
        assert_eq!(readable(1_250_000_000), "1.2 GB");
    }
}
