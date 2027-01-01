//! Translate only workspaces visible to the selected subsystem. No probes
//! execute binaries, manifests or package hooks.
extern crate alloc;
use alloc::{format, string::String, vec::Vec};

pub const LINUX: &str = "/System/var/lxe/rootfs";
pub const WINDOWS: &str = "/System/var/wxe/drive_c";
pub const DOTNET: &str = "/Program Files/dotnet/dotnet.exe";

pub fn sdk_hint(wxe: bool, dotnet: bool, sdk: bool) -> Option<&'static str> {
    match (wxe, dotnet, sdk) {
        (false, _, _) => Some("Windows support is missing. Set it up before building .NET projects."),
        (true, false, _) => {
            Some(r"Install the Windows .NET SDK under C:\Program Files\dotnet.")
        }
        (true, true, false) => Some("Windows has dotnet but needs the full .NET SDK to build."),
        (true, true, true) => None,
    }
}

pub fn dotnet(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".csproj", ".sln", ".slnx"]
        .iter()
        .any(|e| n.len() > e.len() && n.ends_with(e))
}

/// Solution targets must be relative to the open workspace. Never resolve
/// parent, drive-qualified, UNC, or placeholder paths as discovered targets.
pub fn valid_target(name: &str) -> bool {
    dotnet(name)
        && !name.contains(['|', ':', '\\', '"'])
        && !name.chars().any(char::is_control)
        && !name.split('/').any(|p| matches!(p, "." | ".." | ""))
}

pub fn solution_project(name: &str) -> Option<String> {
    let value = name.replace('\\', "/");
    let relative = value.strip_prefix("./").unwrap_or(&value);
    (relative.to_ascii_lowercase().ends_with(".csproj") && valid_target(relative))
        .then(|| String::from(relative))
}

pub fn sln_projects(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().filter_map(|line| {
        let (_, fields) = line
            .trim_start()
            .strip_prefix("Project(")?
            .split_once('=')?;
        // Visual Studio quotes the display name, project path and GUID.
        solution_project(fields.split('"').nth(3)?)
    })
}

/// Keep project choices stable across directory enumeration and UI refreshes.
/// A unique solution is the natural folder build target. Multiple solutions
/// or multiple loose projects require an explicit choice.
#[derive(Default)]
pub struct DotnetTargets {
    pub names: Vec<String>,
    selected: Option<usize>,
}

impl DotnetTargets {
    pub fn from_files(mut names: Vec<String>, explicit: Option<&str>) -> Self {
        names.retain(|n| valid_target(n));
        let project = |n: &str| n.to_ascii_lowercase().ends_with(".csproj");
        names.sort_by_cached_key(|n| (project(n), n.to_ascii_lowercase(), n.clone()));
        names.dedup();
        let selected = match explicit {
            Some(name) => names.iter().position(|n| n == name).or_else(|| {
                // exFAT can return different spelling than the path used to open it.
                let mut matches = names
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| n.eq_ignore_ascii_case(name));
                let (index, _) = matches.next()?;
                matches.next().is_none().then_some(index)
            }),
            None if names.len() == 1 || names.iter().filter(|n| !project(n)).count() == 1 => {
                Some(0)
            }
            _ => None,
        };
        Self { names, selected }
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected
            .and_then(|i| self.names.get(i))
            .map(String::as_str)
    }

    pub fn items(&self) -> String {
        if self.names.is_empty() {
            return String::from("No .NET target found");
        }
        let list = self.names.join("|");
        if self.selected.is_none() {
            format!("Choose .NET target|{list}")
        } else {
            list
        }
    }

    pub fn selected_index(&self) -> u32 {
        self.selected.unwrap_or(0) as u32
    }

    pub fn choice(&self, index: usize) -> Option<&str> {
        let i = index.checked_sub(usize::from(self.selected.is_none()))?;
        self.names.get(i).map(String::as_str)
    }
}

pub fn manifest(name: &str) -> bool {
    matches!(
        name,
        "Cargo.toml" | "CMakeLists.txt" | "Makefile" | "GNUmakefile" | "makefile" | "package.json" | "go.mod" | "pom.xml"
    ) || super::gradle::MANIFESTS.contains(&name)
        || dotnet(name)
}

/// Explicit selections win. Folder discovery gives root-level manifests
/// precedence over solutions and nested Cargo workspaces.
pub fn select_entry<'a>(
    selected: Option<&'a str>,
    exists: impl Fn(&str) -> bool,
    solution: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if let Some(name) = selected {
        return manifest(name).then(|| String::from(name));
    }
    for name in [
        "Cargo.toml",
        "CMakeLists.txt",
        // Its makefile only calls Go.
        "go.mod",
        "pom.xml",
        "settings.gradle",
        "settings.gradle.kts",
        "build.gradle",
        "build.gradle.kts",
        "Makefile",
        "makefile",
        "GNUmakefile",
        "package.json",
    ] {
        if exists(name) {
            return Some(String::from(name));
        }
    }
    solution()
}

pub fn relative<'a>(root: &'a str, prefix: &str) -> Option<&'a str> {
    let path = root.strip_prefix(prefix)?;
    (path.starts_with('/')
        && !path.contains(['\\', '"'])
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|p| matches!(p, "." | "..")))
    .then_some(path)
}

pub fn linux_command(root: &str, program: &str, args: &str) -> Option<String> {
    let dir = relative(root, LINUX)?;
    // LXE currently tokenizes on whitespace. Never split the workspace
    // path into extra arguments, even if it happens to contain options.
    if dir.contains(' ') {
        return None;
    }
    limited(format!(
        "run --user /usr/bin/env -C {dir} /usr/bin/{program} {args}"
    ))
}

/// Node.js from the tool setup of anyOS Studio.
pub const NODE: &str = "/opt/node/bin/node";
pub const NPM: &str = "/opt/node/lib/node_modules/npm/bin/npm-cli.js";

/// Node.js in the folder of a project. Scripts find it and npm, too. Newer
/// versions of npm come with those of Node.js, so it need not tell about them.
pub fn node_command(root: &str, args: &str) -> Option<String> {
    let dir = relative(root, LINUX).filter(|dir| !dir.contains(' '))?;
    limited(format!(
        "run --user /usr/bin/env -C {dir} PATH=/opt/node/bin:/usr/bin:/bin npm_config_update_notifier=false \
         node {args}"
    ))
}

/// `command` with Go in reach. It must not load another version of itself.
pub fn go_command(root: &str, command: &str) -> Option<String> {
    let dir = relative(root, LINUX).filter(|dir| !dir.contains(' '))?;
    limited(format!(
        "run --user /usr/bin/env -C {dir} PATH=/opt/go/bin:/usr/bin:/bin GOTOOLCHAIN=local {command}"
    ))
}

/// LXE exposes the account's own /Users paths under their original names.
pub fn rust_path(path: &str) -> Option<&str> {
    let path = relative(path, LINUX).or_else(|| relative(path, "/Users").map(|_| path))?;
    (!path.chars().any(char::is_whitespace)).then_some(path)
}

/// `command` with the Rust toolchain in `folder`.
pub fn rust_command(root: &str, folder: &str, command: &str) -> Option<String> {
    let dir = rust_path(root)?;
    limited(format!(
        "run --user /usr/bin/env -C {dir} PATH={folder}/bin:/usr/bin:/bin {command}"
    ))
}

pub fn dotnet_command(root: &str, project: &str, run: bool) -> Option<String> {
    let dir = relative(root, WINDOWS)?;
    if !valid_target(project) || (run && !project.to_ascii_lowercase().ends_with(".csproj")) {
        return None;
    }
    let action = if run { "run --project" } else { "build" };
    // Problems on one line, however long.
    let style = if run { "" } else { " -clp:ForceNoAlign" };
    let project = format!("C:{dir}/{project}").replace('/', "\\");
    limited(format!(
        "run -- {WINDOWS}{DOTNET} -- {action} \"{project}\"{style}"
    ))
}

/// Whether a project file asks for one of the libraries for windows. A
/// program that opens none runs with a display as well.
pub fn uses_windows(manifest: &str) -> bool {
    const LIBRARIES: [&str; 14] = [
        "gtk", "gtk4", "gtkmm", "qt5", "qt6", "sdl", "sdl2", "sdl3", "x11", "glfw", "glfw3", "winit", "eframe", "wxwidgets",
    ];
    uses(manifest, &LIBRARIES)
}

/// Whether one of the words stands in a project file outside of comments.
pub fn uses(manifest: &str, words: &[&str]) -> bool {
    let lines = manifest.lines().map(|line| line.split('#').next().unwrap_or(""));
    lines.flat_map(|line| line.split(|c: char| !c.is_ascii_alphanumeric())).any(|word| words.iter().any(|l| word.eq_ignore_ascii_case(l)))
}

/// What starts a program of the Linux environment, up to its path.
pub fn launcher(graphical: bool) -> &'static str {
    if graphical { "/System/bin/lxegui /usr/local/bin/lxe-user" } else { "/System/bin/lxe run --user" }
}

// spawn_piped includes "lxe " / "wxe " in its 256-byte buffer.
pub fn limited(args: String) -> Option<String> {
    (args.len() < 252).then_some(args)
}

/// The path in anyOS of a file on the C: drive of Windows programs.
pub fn from_windows(file: &str) -> Option<String> {
    let rest = file.strip_prefix("C:\\").or_else(|| file.strip_prefix("c:\\"))?;
    Some(format!("{WINDOWS}/{}", rest.replace('\\', "/")))
}

/// Hides what the launcher says about the program file and its end.
#[derive(Default)]
pub struct LauncherLines {
    held: String,
    header: bool,
}

impl LauncherLines {
    /// The text to show. The start of a line that may still turn out to be
    /// one of the launcher waits for the rest.
    pub fn filter(&mut self, text: &str) -> String {
        const START: &str = "PE32";
        const LAST: &str = "  wxe-tier0:";
        const END: &str = "wxe run: process ";
        self.held.push_str(text);
        let held = core::mem::take(&mut self.held);
        let mut shown = String::new();
        for line in held.split_inclusive('\n') {
            let whole = line.ends_with('\n');
            let ours = line.starts_with(END)
                || (line.starts_with(START) && line.trim_end().ends_with(" image"));
            if !whole && (self.header || [START, END].iter().any(|s| s.starts_with(line) || line.starts_with(s))) {
                self.held = String::from(line);
            } else if self.header {
                self.header = !line.starts_with(LAST);
            } else if ours {
                self.header = line.starts_with(START);
            } else {
                shown.push_str(line);
            }
        }
        shown
    }
}

// WXE reports the child status separately from its launcher result.
pub fn windows_status(output: &str) -> Option<u32> {
    let line = output
        .lines()
        .rev()
        .find_map(|s| s.strip_prefix("wxe run: process "))?;
    let (tid, code) = line.split_once(" exited with ")?;
    tid.parse::<u32>().ok()?;
    code.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knows_programs_with_windows() {
        assert!(uses_windows("pkg_check_modules(GTK REQUIRED IMPORTED_TARGET gtk4)"));
        assert!(uses_windows("find_package(Qt6 COMPONENTS Widgets)"));
        assert!(uses_windows("gtk = { package = \"gtk4\" }"));
        assert!(!uses_windows("# gtk4 comes later\nproject(sums C)"));
        assert!(!uses("gtk+-3.0", &["gtk4"]));
    }

    #[test]
    fn launcher_lines_stay_out_of_the_output() {
        let all = "PE32+ image\n  machine: amd64\n  wxe-tier0: candidate\nName? PE\nwxe\nwxe run: process 5 exited with 0\n";
        for at in 0..=all.len() {
            let mut lines = LauncherLines::default();
            let shown = lines.filter(&all[..at]) + &lines.filter(&all[at..]);
            assert_eq!(shown, "Name? PE\nwxe\n", "{at}");
        }
        assert_eq!(LauncherLines::default().filter("Name? "), "Name? ");
        assert_eq!(from_windows("C:\\My App\\a.cs").as_deref(), Some("/System/var/wxe/drive_c/My App/a.cs"));
        assert_eq!(from_windows("src/a.cs"), None);
    }

    #[test]
    fn solution_references_are_local_projects_only() {
        let text = r#"Project("{abc}") = "App", "src\App\App.csproj", "{id}"
Project("{abc}") = "Other", "..\other\unrelated.csproj", "{id}"
Project("{abc}") = "Bin", "bin\bin.vcxproj", "{id}""#;
        assert_eq!(
            sln_projects(text).collect::<Vec<_>>(),
            ["src/App/App.csproj"]
        );
        assert_eq!(
            solution_project("./src/App/App.csproj").as_deref(),
            Some("src/App/App.csproj")
        );
        let root = format!("{WINDOWS}/Demo");
        assert!(dotnet_command(&root, "src/App/App.csproj", true)
            .unwrap()
            .ends_with(r#""C:\Demo\src\App\App.csproj""#));
        for n in [
            "a/../b.csproj",
            "/hello.csproj",
            "C:/apps/a.csproj",
            "bad|name.csproj",
            "a//b.csproj",
        ] {
            assert!(solution_project(n).is_none());
            assert!(dotnet_command(&root, n, true).is_none());
        }
    }

    #[test]
    fn exact_names_win_and_case_fallback_must_be_unique() {
        let files = vec!["Demo.CSPROJ".into(), "demo.csproj".into()];
        assert_eq!(
            DotnetTargets::from_files(files.clone(), Some("demo.csproj")).selected(),
            Some("demo.csproj")
        );
        assert_eq!(
            DotnetTargets::from_files(files, Some("demo.CSPROJ")).selected(),
            None
        );
        assert_eq!(
            DotnetTargets::from_files(vec!["Example.CsProj".into()], Some("example.csproj"))
                .selected(),
            Some("Example.CsProj")
        );
    }

    #[test]
    fn removed_last_project_has_no_empty_dropdown_item() {
        let targets = DotnetTargets::from_files(vec![], Some("gone.csproj"));
        assert_eq!(targets.items(), "No .NET target found");
        assert!(targets.choice(0).is_none());
    }

    #[test]
    fn launcher_and_runtime_alone_are_not_an_sdk() {
        assert!(sdk_hint(false, true, true)
            .unwrap()
            .contains("Windows support is missing"));
        assert!(sdk_hint(true, false, false)
            .unwrap()
            .contains("Install the Windows .NET SDK"));
        assert!(sdk_hint(true, true, false)
            .unwrap()
            .contains("full .NET SDK"));
        assert_eq!(sdk_hint(true, true, true), None);
    }

    #[test]
    fn ambiguous_dotnet_folders_need_an_explicit_choice() {
        let files = [
            "Z.csproj",
            "B.slnx",
            "A.SLN",
            "a.csproj",
            "bad|name.csproj",
            "README",
        ];
        let choices = DotnetTargets::from_files(files.map(String::from).to_vec(), None);
        assert_eq!(choices.selected(), None);
        assert_eq!(choices.choice(0), None);
        assert_eq!(
            choices.items(),
            "Choose .NET target|A.SLN|B.slnx|a.csproj|Z.csproj"
        );
        assert_eq!(choices.choice(3), Some("a.csproj"));
        let reloaded =
            DotnetTargets::from_files(files.map(String::from).to_vec(), choices.choice(3));
        assert_eq!(reloaded.selected(), Some("a.csproj"));
        assert_eq!(
            reloaded.choice(reloaded.selected_index() as usize),
            reloaded.selected()
        );
        assert_eq!(reloaded.choice(4), None);
        assert_eq!(
            DotnetTargets::from_files(vec!["A.csproj".into(), "B.csproj".into()], None).selected(),
            None
        );
    }

    #[test]
    fn solution_default_does_not_override_explicit_project() {
        let files = vec!["run.csproj".into(), "Lib.csproj".into(), "Build.sln".into()];
        assert_eq!(
            DotnetTargets::from_files(files.clone(), None).selected(),
            Some("Build.sln")
        );
        assert_eq!(
            DotnetTargets::from_files(files.clone(), Some("run.csproj")).selected(),
            Some("run.csproj")
        );
        assert_eq!(
            DotnetTargets::from_files(files, Some("missing.csproj")).selected(),
            None
        );
    }

    #[test]
    fn entry_precedence() {
        let folder = || Some(String::from("Demo.sln"));
        assert_eq!(
            select_entry(None, |name| name == "package.json", folder).as_deref(),
            Some("package.json")
        );
        assert_eq!(
            select_entry(None, |_| true, folder).as_deref(),
            Some("Cargo.toml")
        );
        assert_eq!(
            select_entry(Some("Demo.sln"), |_| true, folder).as_deref(),
            Some("Demo.sln")
        );
        assert_eq!(
            select_entry(Some("CMakeLists.txt"), |_| true, folder).as_deref(),
            Some("CMakeLists.txt")
        );
        assert_eq!(
            select_entry(None, |_| false, folder).as_deref(),
            Some("Demo.sln")
        );
    }

    #[test]
    fn exact_mount_and_manifest() {
        for name in ["Cargo.toml", "CMakeLists.txt", "package.json", "App.CSPROJ"] {
            assert!(manifest(name));
        }
        assert!(!manifest("Cargo.toml.bak"));
        for tail in ["2/foo", "/../foo", "/a b", "/a\nb"] {
            assert!(linux_command(&format!("{LINUX}{tail}"), "cargo", "run").is_none());
        }
        assert_eq!(
            linux_command(&format!("{LINUX}/home/src"), "cargo", "build").unwrap(),
            "run --user /usr/bin/env -C /home/src /usr/bin/cargo build"
        );
        assert_eq!(
            rust_command(&format!("{LINUX}/home/src"), "/opt/rust", "cargo build").unwrap(),
            "run --user /usr/bin/env -C /home/src PATH=/opt/rust/bin:/usr/bin:/bin cargo build"
        );
        assert_eq!(
            rust_command("/Users/example/Projects/hello", "/opt/rust", "cargo check").unwrap(),
            "run --user /usr/bin/env -C /Users/example/Projects/hello PATH=/opt/rust/bin:/usr/bin:/bin cargo check"
        );
        for root in ["/UsersX/project", "/Users/me/../x", "/Users/me/a b", "/System/bin"] {
            assert!(rust_command(root, "/opt/rust", "cargo build").is_none());
        }
        assert!(rust_command(&format!("{LINUX}/a b"), "/opt/rust", "build").is_none());
    }
    #[test]
    fn windows_paths() {
        assert_eq!(
            windows_status("wxe run: process 15 exited with 8\n"),
            Some(8)
        );
        assert_eq!(windows_status("unavailable"), None);
        let root = format!("{WINDOWS}/My Code");
        assert!(dotnet_command(&root, "Hello.csproj", true)
            .unwrap()
            .ends_with(r#"-- run --project "C:\My Code\Hello.csproj""#));
        assert!(dotnet_command(&root, "../Other.csproj", false).is_none());
        assert!(dotnet_command(&root, "App.sln", true).is_none());
        assert!(dotnet_command(&root, "App.slnx", false).is_some());
        assert!(linux_command(&format!("{LINUX}/{}", "x".repeat(220)), "gcc", "").is_none());
        assert!(dotnet_command("/Users", "Hello.csproj", false).is_none());
    }
}
