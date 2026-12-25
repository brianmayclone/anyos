//! Go modules in the Linux environment: what they contain and how they are
//! built. `lxe toolchain` installs Go and its language server.
use alloc::{format, string::String, vec, vec::Vec};

use super::workspace::LINUX;
use crate::util::path;

pub const ROOT: &str = "/opt/go";
pub const SERVER: &str = "/opt/go/bin/gopls";
/// Go describes there how GDB shows its values.
pub const PRINTERS: &str = "/opt/go/src/runtime";
/// Programs of a module go there, below its root.
pub const PROGRAMS: &str = "bin";
/// The tests of one package, built for the debugger.
pub const DEBUG_TEST: &str = "bin/debug.test";
/// What the tests reached.
pub const PROFILE: &str = "bin/coverage.txt";
/// Marks a module.
pub const MANIFEST: &str = "go.mod";
const MOST_FOLDERS: usize = 2000;
const DEEPEST: u32 = 12;

pub fn installed() -> bool {
    ["bin/go", "bin/gopls"].iter().all(|file| path::exists(&format!("{LINUX}{ROOT}/{file}")))
}

/// Program and arguments of the language server. It may only load modules from
/// the network once the user has built something.
pub fn server(allowed: bool) -> String {
    let network = if allowed { "" } else { " GOPROXY=off" };
    format!("PATH={ROOT}/bin:/usr/bin:/bin GOTOOLCHAIN=local{network} {SERVER}")
}

/// The name in `go.mod`.
pub fn module(text: &str) -> Option<&str> {
    let line = text.lines().map(|l| l.split("//").next().unwrap_or("").trim()).find_map(|l| l.strip_prefix("module"))?;
    let name = line.trim().trim_matches(['"', '`']);
    (!name.is_empty() && line.starts_with([' ', '\t'])).then_some(name)
}

/// How Go calls the program in the package: the last part that is no version.
pub fn program_name(package: &str) -> &str {
    let version = |part: &str| part.strip_prefix('v').is_some_and(|n| n.parse::<u32>().is_ok_and(|n| n > 1));
    match package.rsplit_once('/') {
        Some((before, last)) if version(last) => path::basename(before),
        Some((_, last)) => last,
        None => package,
    }
}

/// A folder with sources.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    /// How others import it.
    pub name: String,
    /// Below the root of the module, or empty for the root itself.
    pub folder: String,
    pub files: Vec<String>,
}

/// `list` gives the names in a folder and whether they are folders, too.
pub fn packages(root: &str, module: &str, list: &dyn Fn(&str) -> Vec<(String, bool)>) -> Vec<Package> {
    let mut found = Vec::new();
    let mut folders = vec![(String::new(), 0)];
    let mut looked = 0;
    while let Some((folder, depth)) = folders.pop() {
        looked += 1;
        if looked > MOST_FOLDERS {
            break;
        }
        let entries = list(&if folder.is_empty() { String::from(root) } else { path::join(root, &folder) });
        // Another module of its own.
        if !folder.is_empty() && entries.iter().any(|e| e.0 == MANIFEST) {
            continue;
        }
        let mut files = Vec::new();
        for (name, is_folder) in entries {
            if name.starts_with(['.', '_']) {
                continue;
            }
            if !is_folder {
                files.extend(name.ends_with(".go").then_some(name));
            } else if depth < DEEPEST && !matches!(name.as_str(), "testdata" | "vendor" | "node_modules") {
                folders.push((if folder.is_empty() { name } else { format!("{folder}/{name}") }, depth + 1));
            }
        }
        if !files.is_empty() {
            files.sort();
            let name = if folder.is_empty() { String::from(module) } else { format!("{module}/{folder}") };
            found.push(Package { name, folder, files });
        }
    }
    found.sort_by(|a, b| a.folder.cmp(&b.folder));
    found
}

/// Whether the file belongs to a program and not to a library. Files that are
/// only started on their own do not count.
fn starts_program(text: &str) -> bool {
    let mut comment = false;
    for line in text.lines().map(str::trim) {
        if comment {
            comment = !line.contains("*/");
        } else if line.starts_with("//go:build") && line.contains("ignore") {
            return false;
        } else if line.starts_with("/*") {
            comment = !line.contains("*/");
        } else if let Some(name) = line.strip_prefix("package ") {
            return name.split("//").next().is_some_and(|n| n.trim() == "main");
        } else if !line.is_empty() && !line.starts_with("//") {
            return false;
        }
    }
    false
}

/// Names of the programs of a module, that of the root first.
pub fn programs(root: &str, packages: &[Package], read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for package in packages {
        let folder = path::join(root, &package.folder);
        let sources = package.files.iter().filter(|f| !f.ends_with("_test.go"));
        if sources.filter_map(|f| read(&path::join(&folder, f))).any(|text| starts_program(&text)) {
            let name = String::from(program_name(&package.name));
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn read(file: &str) -> Option<String> {
    anyos_std::fs::read_to_string(file).ok()
}

/// The packages of the module in this folder of the disk.
pub fn packages_of(root: &str) -> Vec<Package> {
    let text = read(&path::join(root, MANIFEST)).unwrap_or_default();
    packages(root, module(&text).unwrap_or(path::basename(root)), &|folder| {
        let entries = anyos_std::fs::read_dir(folder).into_iter().flatten();
        entries.map(|e| (String::from(e.name.as_str()), e.is_dir())).collect()
    })
}

/// Paths of the programs, built or not.
pub fn programs_of(root: &str) -> Vec<String> {
    let folder = path::join(root, PROGRAMS);
    programs(root, &packages_of(root), &read).iter().map(|name| path::join(&folder, name)).collect()
}

// ── New projects ───────────────────────────────────────────────

const IGNORED: &str = "/bin/\n/.anycode-workspace\n";

/// A name for `go.mod` made from that of the project.
fn module_name(title: &str) -> String {
    let words = title.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let name = words.collect::<Vec<_>>().join("-").to_ascii_lowercase();
    if name.is_empty() { String::from("program") } else { name }
}

fn manifest(title: &str) -> String {
    format!("module {}\n\ngo 1.27\n", module_name(title))
}

/// Files of a new program with a test.
pub fn program_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        (MANIFEST, manifest(title)),
        ("main.go", include_str!("../../templates/go/program/main.go").into()),
        ("average.go", include_str!("../../templates/go/program/average.go").into()),
        ("average_test.go", include_str!("../../templates/go/program/average_test.go").into()),
        (".gitignore", IGNORED.into()),
    ]
}

/// Files of a new web service. The page lies in the folder `pages`.
pub fn web_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        (MANIFEST, manifest(title)),
        ("main.go", include_str!("../../templates/go/web/main.go").into()),
        ("main_test.go", include_str!("../../templates/go/web/main_test.go").into()),
        ("pages/home.html", include_str!("../../templates/python/web/home.html").replace("@TITLE@", title)),
        (".gitignore", IGNORED.into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_modules_and_programs() {
        assert_eq!(module("// a\nmodule example.com/shop // old\n\ngo 1.27\n"), Some("example.com/shop"));
        assert_eq!(module("module \"x\""), Some("x"));
        assert_eq!(module("modules x\n"), None);
        assert_eq!(program_name("example.com/shop/v2"), "shop");
        assert_eq!(program_name("example.com/shop/v1"), "v1");
        assert_eq!(program_name("shop"), "shop");
        assert_eq!(module_name("My  Web Shop"), "my-web-shop");
    }

    #[test]
    fn finds_programs() {
        let files = [
            ("/p/go.mod", ""), ("/p/main.go", "// x\n/* a\n b */\npackage main // y\n"), ("/p/gen.go", "//go:build ignore\n\npackage main\n"),
            ("/p/calc/calc.go", "package calc\n"), ("/p/cmd/tool/tool.go", "package main\n"), ("/p/cmd/tool/x_test.go", "package main\n"),
            ("/p/lib/lib_test.go", "package main\n"), ("/p/other/go.mod", ""), ("/p/other/main.go", "package main\n"),
            ("/p/vendor/a/main.go", "package main\n"), ("/p/_old/main.go", "package main\n"),
        ];
        let list = |folder: &str| {
            let mut names: Vec<(String, bool)> = Vec::new();
            for (file, _) in files {
                let Some(rest) = file.strip_prefix(folder).and_then(|r| r.strip_prefix('/')) else { continue };
                let entry = rest.split_once('/').map_or((rest.into(), false), |(f, _)| (f.into(), true));
                if !names.contains(&entry) {
                    names.push(entry);
                }
            }
            names
        };
        let all = packages("/p", "example.com/shop", &list);
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["example.com/shop", "example.com/shop/calc", "example.com/shop/cmd/tool", "example.com/shop/lib"]);
        let read = |file: &str| files.iter().find(|f| f.0 == file.replace("//", "/")).map(|f| String::from(f.1));
        assert_eq!(programs("/p", &all, &read), ["shop", "tool"]);
    }

    #[test]
    fn templates_are_complete() {
        assert!(web_files("My Shop").iter().any(|f| f.1.contains("<h1>My Shop</h1>")));
        assert!(program_files("My Shop")[0].1.starts_with("module my-shop\n"));
    }
}
