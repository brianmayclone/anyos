//! C# programs in the Linux environment: how they are built, run and debugged.
use alloc::{format, string::String, vec::Vec};

use super::workspace::{self, DotnetTargets, LINUX};
use crate::util::path;

// `lxe toolchain` puts the .NET SDK, the language server and the debugger here.
pub const HOST: &str = "/opt/dotnet/dotnet";
pub const SERVER: &str = "/opt/dotnet/roslyn/Microsoft.CodeAnalysis.LanguageServer.dll";
pub const DEBUGGER: &str = "/opt/dotnet/debugger/netcoredbg";
/// Nothing about the user's work leaves the computer.
pub const PRIVATE: &str = "DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1";

/// .NET looks for the names of languages and dates in it, and does not start without.
pub const ICU: &str = "/usr/lib/x86_64-linux-gnu/libicuuc.so.72";

/// Program and arguments of the language server. Loading a project runs code
/// that it may bring, so that has to be allowed.
pub fn server(allowed: bool) -> String {
    let load = if allowed { " --autoLoadProjects" } else { "" };
    format!("DOTNET_CLI_TELEMETRY_OPTOUT=1 {HOST} {SERVER} --stdio --telemetryLevel off{load}")
}

/// Whether everything of the .NET tools is there.
pub fn installed() -> bool {
    [HOST, SERVER, DEBUGGER].iter().all(|file| path::exists(&format!("{LINUX}{file}")))
}

/// What the user can do with a project or solution.
#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Build,
    Run,
    Test,
    Clean,
}

fn is_project(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".csproj")
}

/// The arguments for lxe. LXE splits at spaces, so no name may have one.
pub fn command(root: &str, target: &str, action: Action, release: bool) -> Option<String> {
    let folder = workspace::relative(root, LINUX)?;
    if folder.contains(' ') || target.contains(' ') || !workspace::valid_target(target) {
        return None;
    }
    let profile = if release { " -c Release" } else { "" };
    let words = match action {
        // Problems on one line, however long.
        Action::Build => format!("build {target}{profile} -clp:ForceNoAlign"),
        // It is built already.
        Action::Run if is_project(target) => format!("run --no-build --project {target}{profile}"),
        Action::Run => return None,
        Action::Test => format!("test {target}{profile}"),
        Action::Clean => format!("clean {target}{profile}"),
    };
    workspace::limited(format!("run --user /usr/bin/env -C {folder} {PRIVATE} {HOST} {words}"))
}

/// Folders with the built programs of the chosen project, or of all projects of
/// a solution. Each has one folder for every .NET version it is built for.
pub fn outputs(root: &str, targets: &DotnetTargets, release: bool) -> Vec<String> {
    let selected = targets.selected().unwrap_or("");
    let chosen = targets.names.iter().filter(|name| is_project(name) && (!is_project(selected) || *name == selected));
    let folders = chosen.map(|project| match project.rsplit_once('/') {
        Some((folder, _)) => path::join(root, folder),
        None => String::from(root),
    });
    folders.map(|folder| path::join(&folder, if release { "bin/Release" } else { "bin/Debug" })).collect()
}

/// The program that a file in such a folder belongs to. Only programs have
/// this file, libraries do not.
pub fn program_of(file: &str) -> Option<String> {
    file.strip_suffix(".runtimeconfig.json").map(|name| format!("{name}.dll"))
}

/// The arguments in a line that the user wrote. Quotes keep spaces together.
pub fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut open = None;
    let mut letters = line.chars();
    while let Some(c) = letters.next() {
        match (c, open) {
            (c, Some(quote)) if c == quote => open = None,
            ('\\', None | Some('"')) => word.get_or_insert_default().extend(letters.next()),
            ('"' | '\'', None) => {
                open = Some(c);
                word.get_or_insert_default();
            }
            (c, None) if c.is_whitespace() => words.extend(word.take()),
            (c, _) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// Whether the text of a project file asks for the test tools.
pub fn has_tests(project: &str) -> bool {
    ["Microsoft.NET.Test.Sdk", "MSTest.Sdk"].iter().any(|name| project.contains(name))
}

/// Projects for programs in the Linux environment.
pub fn files(title: &str) -> Vec<(String, String)> {
    let name = super::windows_project::namespace(title);
    let fill = |text: &str| text.replace("@NAMESPACE@", &name);
    let file = |name: &str, text: &str| (String::from(name), fill(text));
    alloc::vec![
        file(&format!("{name}.csproj"), include_str!("../../templates/dotnet/project.csproj")),
        file(MAIN, include_str!("../../templates/dotnet/Program.cs")),
        file("Average.cs", include_str!("../../templates/dotnet/Average.cs")),
        file(".gitignore", "bin/\nobj/\n.anycode-workspace\n"),
    ]
}

/// The file that a new project opens.
pub const MAIN: &str = "Program.cs";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_fit_the_limits() {
        let root = format!("{LINUX}/home/me/demo");
        let build = command(&root, "Demo.csproj", Action::Build, false).unwrap();
        assert!(build.contains("-C /home/me/demo ") && build.contains("TELEMETRY_OPTOUT=1"));
        assert!(build.ends_with("/opt/dotnet/dotnet build Demo.csproj -clp:ForceNoAlign"));
        let run = command(&root, "src/Demo.csproj", Action::Run, true).unwrap();
        assert!(run.ends_with("run --no-build --project src/Demo.csproj -c Release"));
        assert!(command(&root, "All.sln", Action::Run, false).is_none());
        assert!(command(&root, "All.sln", Action::Test, false).is_some());
        for bad in ["My Demo.csproj", "../Demo.csproj", "a.txt"] {
            assert!(command(&root, bad, Action::Build, false).is_none(), "{bad}");
        }
        assert!(command("/System/var/wxe/drive_c/Demo", "Demo.csproj", Action::Build, false).is_none());
    }

    #[test]
    fn quotes_keep_words_together() {
        assert_eq!(words(r#" a "b c"d '' 'x "y' \  \\ "#), ["a", "b cd", "", "x \"y", " ", "\\"]);
        assert!(words("  ").is_empty());
    }

    #[test]
    fn outputs_follow_the_choice() {
        let names = || ["All.sln", "App/App.csproj", "Lib/Lib.csproj"].map(String::from).to_vec();
        let of = |choice| outputs("/p", &DotnetTargets::from_files(names(), Some(choice)), false);
        assert_eq!(of("App/App.csproj"), ["/p/App/bin/Debug"]);
        assert_eq!(of("All.sln"), ["/p/App/bin/Debug", "/p/Lib/bin/Debug"]);
        let single = DotnetTargets::from_files(["A.csproj".into()].to_vec(), None);
        assert_eq!(outputs("/p", &single, true), ["/p/bin/Release"]);
        assert_eq!(program_of("/p/App.runtimeconfig.json").as_deref(), Some("/p/App.dll"));
        assert_eq!(program_of("/p/App.dll"), None);
    }

    #[test]
    fn test_projects_are_known() {
        assert!(has_tests(r#"<PackageReference Include="Microsoft.NET.Test.Sdk" Version="18.0.0" />"#));
        assert!(!has_tests(r#"<Project Sdk="Microsoft.NET.Sdk">"#));
    }

    #[test]
    fn new_projects_are_complete() {
        let files = files("my first app");
        assert_eq!(files[0].0, "MyFirstApp.csproj");
        assert!(files.iter().any(|(name, text)| name == MAIN && text.contains("MyFirstApp")));
        assert!(files.iter().all(|(_, text)| !text.contains('@')));
    }
}
