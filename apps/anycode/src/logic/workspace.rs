//! Translate only workspaces visible to the selected subsystem. No probes
//! execute binaries, manifests or package hooks.
extern crate alloc;
use alloc::{format, string::String};

pub const LINUX: &str = "/System/var/lxe/rootfs";
pub const WINDOWS: &str = "/System/var/wxe/drive_c";
pub const DOTNET: &str = "/Program Files/dotnet/dotnet.exe";

pub fn dotnet(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".csproj", ".sln", ".slnx"]
        .iter()
        .any(|e| n.len() > e.len() && n.ends_with(e))
}

pub fn manifest(name: &str) -> bool {
    matches!(
        name,
        "Cargo.toml" | "CMakeLists.txt" | "Makefile" | "GNUmakefile" | "makefile" | "package.json"
    ) || dotnet(name)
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

pub fn dotnet_command(root: &str, project: &str, run: bool) -> Option<String> {
    let dir = relative(root, WINDOWS)?;
    if project.contains(['/', '\\', '"'])
        || project.chars().any(char::is_control)
        || !dotnet(project)
        || (run && !project.to_ascii_lowercase().ends_with(".csproj"))
    {
        return None;
    }
    let action = if run { "run --project" } else { "build" };
    let project = format!("C:{dir}/{project}").replace('/', "\\");
    limited(format!(
        "run -- {WINDOWS}{DOTNET} -- {action} \"{project}\""
    ))
}

// spawn_piped includes "lxe " / "wxe " in its 256-byte buffer.
fn limited(args: String) -> Option<String> {
    (args.len() < 252).then_some(args)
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
