//! Java projects in the Linux environment: what they contain and how Maven or
//! Gradle build them. `lxe toolchain` installs all that and the language server.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{json::Value, xml};

use super::{gradle, lsp, workspace::LINUX};
use crate::util::path;

pub const ROOT: &str = "/opt/java";
/// Marks a project.
pub const MANIFEST: &str = "pom.xml";
/// Our script that starts Java, Maven and Gradle.
pub const TOOL: &str = "java-tool.sh";
/// The debugger inside the language server.
const DEBUGGER: &str = "/opt/java/server/debug.jar";
pub const SOURCES: &str = "src/main/java";
const TESTS: &str = "src/test/java";
const MOST_FOLDERS: usize = 2000;
const MOST_MODULES: usize = 100;

/// Names in a folder and whether they are folders, too.
pub type List<'a> = &'a dyn Fn(&str) -> Vec<(String, bool)>;
pub type Read<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Where a build puts its results, below a module.
#[derive(PartialEq, Debug)]
pub struct Builder {
    /// The program in commands.
    pub command: &'static str,
    /// Lists what a program needs.
    pub classpath: &'static str,
    /// The classes of the module, unless the list has them, too.
    classes: Option<&'static str>,
    /// What the tests did.
    pub reports: &'static str,
    /// What the tests reached.
    pub profile: &'static str,
}

pub const MAVEN: Builder = Builder {
    command: "mvn",
    classpath: "target/anycode-classpath",
    classes: Some("target/classes"),
    reports: "target/surefire-reports",
    profile: "target/site/jacoco/jacoco.xml",
};

/// These files come from our `java.gradle`.
pub const GRADLE: Builder = Builder {
    command: "gradle",
    classpath: "build/anycode-classpath",
    classes: None,
    reports: "build/anycode-tests",
    profile: "build/anycode-coverage.xml",
};

/// Who builds the project. `java-tool.sh` decides in the same way.
pub fn builder(root: &str, read: Read) -> &'static Builder {
    if read(&path::join(root, MANIFEST)).is_some() { &MAVEN } else { &GRADLE }
}

pub fn builder_of(root: &str) -> &'static Builder {
    if path::exists(&path::join(root, MANIFEST)) { &MAVEN } else { &GRADLE }
}

/// Whether the file says how a project is built.
pub fn describes_build(file: &str) -> bool {
    let name = path::basename(file);
    name == MANIFEST || gradle::MANIFESTS.contains(&name)
}

/// The name that the project gives itself.
pub fn title(root: &str) -> Option<String> {
    if builder_of(root) == &MAVEN {
        return manifest(&read(&path::join(root, MANIFEST))?).0;
    }
    gradle::name(&gradle::settings(root, &read)?)
}

/// The group of tools that this project needs.
pub fn tools(root: &str) -> usize {
    match builder_of(root) == &GRADLE {
        true if gradle::is_android(root) => super::workloads::ANDROID,
        true => super::workloads::JAVA_GRADLE,
        false => super::workloads::JAVA,
    }
}

pub fn installed() -> bool {
    ["jdk/bin/javac", "maven/bin/mvn", "server/debug.jar"].iter().all(|file| path::exists(&format!("{LINUX}{ROOT}/{file}")))
}

/// Program and arguments of the language server. A project can name programs
/// that the build loads, so it only gets to see the build once the user has built
/// something.
pub fn server(script: &str, allowed: bool) -> String {
    format!("sh {script} server {}", if allowed { "full" } else { "safe" })
}

/// What the language server is told at the start.
pub fn options(allowed: bool, android: bool) -> Value {
    let enabled = |yes: bool| lsp::object(&[("enabled", Value::Bool(yes))]);
    let java = lsp::object(&[
        ("import", lsp::object(&[("maven", enabled(allowed)), ("gradle", gradle::options(allowed, android))])),
        ("jdt", lsp::object(&[("ls", lsp::object(&[("androidSupport", enabled(android))]))])),
        // The build writes the classes.
        ("autobuild", enabled(false)),
        ("configuration", lsp::object(&[("updateBuildConfiguration", "automatic".into())])),
        ("signatureHelp", enabled(true)),
        // It would fill in arguments that only look right.
        ("completion", lsp::object(&[("guessMethodArguments", "off".into())])),
    ]);
    let mut bundles = Value::new_array();
    bundles.push(DEBUGGER.into());
    lsp::object(&[
        ("bundles", bundles),
        ("settings", lsp::object(&[("java", java)])),
        ("extendedClientCapabilities", lsp::object(&[("classFileContentsSupport", Value::Bool(true))])),
    ])
}

/// The name in `pom.xml` and the folders of its modules.
pub fn manifest(text: &str) -> (Option<String>, Vec<String>) {
    let Ok(document) = xml::Document::parse(text) else { return (None, Vec::new()) };
    let content = |e: &xml::Element| Some(String::from(e.text_content().trim())).filter(|t| !t.is_empty());
    let name = document.root.child("artifactId").and_then(content);
    let modules = document.root.child("modules").into_iter().flat_map(|m| m.children_named("module"));
    (name, modules.filter_map(content).collect())
}

/// How the language server calls a module, below the root.
pub fn project_name(root: &str, module: &str) -> String {
    if builder_of(root) == &MAVEN {
        let text = read(&path::join(&inside(root, module), MANIFEST)).unwrap_or_default();
        return maven_name(&text).unwrap_or_default();
    }
    match module.rsplit('/').next() {
        Some(name) if !name.is_empty() => name.into(),
        _ => title(root).unwrap_or_else(|| path::basename(root).into()),
    }
}

/// Modules can take the group from the project above.
fn maven_name(text: &str) -> Option<String> {
    let document = xml::Document::parse(text).ok()?;
    let root = &document.root;
    let group = root.child("groupId").or_else(|| root.child("parent")?.child("groupId"))?.text_content();
    Some(format!("{}-{}", group.trim(), root.child("artifactId")?.text_content().trim()))
}

/// Folders of the modules below the root, which is the empty name.
pub fn modules(root: &str, read: Read) -> Vec<String> {
    if builder(root, read) == &GRADLE {
        let settings = gradle::settings(root, read).unwrap_or_default();
        let others = gradle::modules(&settings).into_iter().take(MOST_MODULES - 1);
        return core::iter::once(String::new()).chain(others).collect();
    }
    let mut found = vec![String::new()];
    let mut at = 0;
    while at < found.len() {
        let folder = found[at].clone();
        at += 1;
        let text = read(&path::join(&inside(root, &folder), MANIFEST)).unwrap_or_default();
        for name in manifest(&text).1 {
            let name = name.trim_end_matches('/');
            // Others would lie outside of the project or name a file.
            if name.starts_with('/') || name.split('/').any(|p| matches!(p, "" | "." | "..")) || name.ends_with(".xml") {
                continue;
            }
            let module = inside(&folder, name);
            if found.len() < MOST_MODULES && !found.contains(&module) {
                found.push(module);
            }
        }
    }
    found
}

/// `name` below `folder`, where both can be empty.
fn inside(folder: &str, name: &str) -> String {
    match (folder, name) {
        (_, "") => folder.into(),
        ("", _) => name.into(),
        _ => format!("{folder}/{name}"),
    }
}

/// A source file.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub file: String,
    /// The class that has the same name, with its packages.
    pub class: String,
    /// The folder of its module below the root.
    pub module: String,
}

fn sources(root: &str, folder: &str, list: List, read: Read) -> Vec<Source> {
    let mut found = Vec::new();
    for module in modules(root, read) {
        let top = path::join(&inside(root, &module), folder);
        let mut folders = vec![String::new()];
        let mut looked = 0;
        while let Some(package) = folders.pop() {
            looked += 1;
            if looked > MOST_FOLDERS {
                break;
            }
            for (name, is_folder) in list(&inside(&top, &package)) {
                if name.starts_with('.') {
                    continue;
                }
                let place = inside(&package, &name);
                if is_folder {
                    folders.push(place);
                } else if let Some(class) = place.strip_suffix(".java") {
                    found.push(Source { file: inside(&top, &place), class: class.replace('/', "."), module: module.clone() });
                }
            }
        }
    }
    found.sort_by(|a, b| (&a.module, &a.class).cmp(&(&b.module, &b.class)));
    found
}

/// Files that may hold tests.
pub fn test_sources(root: &str, list: List, read: Read) -> Vec<Source> {
    sources(root, TESTS, list, read)
}

/// Whether the text has a method that Java can start.
fn starts_program(text: &str) -> bool {
    let mut comment = false;
    text.lines().map(str::trim).any(|line| {
        if comment || line.starts_with("/*") {
            comment = !line.contains("*/");
            return false;
        }
        let Some((before, after)) = line.split_once("void main(") else { return false };
        let argument = after.trim_start();
        !before.contains("//")
            && before.split_whitespace().all(|w| matches!(w, "public" | "static" | "final"))
            && (argument.starts_with(')') || argument.starts_with("String") || argument.starts_with("final String"))
    })
}

/// Source files of the programs of a project.
pub fn programs(root: &str, list: List, read: Read) -> Vec<Source> {
    let mut found = sources(root, SOURCES, list, read);
    found.retain(|s| read(&s.file).is_some_and(|text| starts_program(&text)));
    found
}

/// What a source file below the root stands for. Second, whether it is a test.
pub fn source(root: &str, file: &str) -> Option<(Source, bool)> {
    let place = file.strip_prefix(root)?.strip_prefix('/')?;
    let (at, folder, test) = [(SOURCES, false), (TESTS, true)].into_iter().find_map(|(folder, test)| {
        let at = place.match_indices(folder).map(|m| m.0).find(|at| *at == 0 || place[..*at].ends_with('/'))?;
        Some((at, folder, test))
    })?;
    let class = place[at + folder.len()..].strip_prefix('/')?.strip_suffix(".java")?;
    Some((Source { file: file.into(), class: class.replace('/', "."), module: place[..at].trim_end_matches('/').into() }, test))
}

pub fn read(file: &str) -> Option<String> {
    anyos_std::fs::read_to_string(file).ok()
}

pub fn list(folder: &str) -> Vec<(String, bool)> {
    let entries = anyos_std::fs::read_dir(folder).into_iter().flatten();
    entries.map(|e| (String::from(e.name.as_str()), e.is_dir())).collect()
}

/// The programs of the project in this folder of the disk.
pub fn programs_of(root: &str) -> Vec<Source> {
    programs(root, &list, &read)
}

/// The arguments of our script that start a program.
pub fn run_arguments(program: &Source) -> String {
    let module = if program.module.is_empty() { "." } else { &program.module };
    format!("run {module} {}", program.class)
}

/// The class path of a built program, as the Linux environment names it. The
/// root is a path there, too.
pub fn classpath(builder: &Builder, root: &str, module: &str, listed: &str) -> Vec<String> {
    let others = listed.trim().split(':').filter(|p| !p.is_empty()).map(String::from);
    builder.classes.iter().map(|classes| format!("{}/{classes}", inside(root, module))).chain(others).collect()
}

// ── Problems ───────────────────────────────────────────────────

/// "[ERROR] /p/A.java:[13,20] cannot find symbol" of Maven or
/// "/p/A.java:13: error: cannot find symbol" of Java: file, line, column, text
/// and whether it is only a warning.
pub fn problem(line: &str) -> Option<(&str, u32, u32, &str, bool)> {
    if !line.starts_with('[') {
        return gradle::problem(line);
    }
    let (rest, warning) = match line.strip_prefix("[ERROR] ") {
        Some(rest) => (rest, false),
        None => (line.strip_prefix("[WARNING] ")?, true),
    };
    let (file, rest) = rest.split_once(":[")?;
    let (place, message) = rest.split_once("] ")?;
    let (line, column) = place.split_once(',')?;
    file.ends_with(".java").then_some((file, line.parse().ok()?, column.parse().ok()?, message.trim(), warning))
}

/// "\tat app.Main.main(Main.java:7)": the class, the file and the line.
pub fn trace_place(line: &str) -> Option<(&str, &str, u32)> {
    let (place, rest) = line.trim().strip_prefix("at ")?.split_once('(')?;
    let (file, number) = rest.split_once(')')?.0.split_once(':')?;
    // "java.base/java.util.List.get" is of the library.
    let class = place.rsplit_once('.')?.0;
    (!class.contains('/')).then_some((class, file, number.parse().ok()?))
}

/// The source of a class that a trace names, if it belongs to the project.
pub fn file_of(root: &str, modules: &[String], class: &str, name: &str, exists: &dyn Fn(&str) -> bool) -> Option<String> {
    let package = class.rsplit_once('.').map_or(String::new(), |c| c.0.replace('.', "/"));
    let place = inside(&package, name);
    let folders = modules.iter().flat_map(|m| [SOURCES, TESTS].map(|folder| path::join(&inside(root, m), folder)));
    folders.map(|folder| path::join(&folder, &place)).find(|file| exists(file))
}

// ── New projects ───────────────────────────────────────────────

const IGNORED: &str = "target/\nbuild/\n.gradle/\n.classpath\n.project\n.settings/\n/.anycode-workspace\n";
/// Folders of a new project, those above first.
pub const FOLDERS: &[&str] = &["src", "src/main", "src/main/java", "src/main/java/app", "src/test", "src/test/java", "src/test/java/app"];
/// More of them for a web service.
pub const WEB_FOLDERS: &[&str] = &["src/main/resources", "src/main/resources/pages"];
pub const MAIN: &str = "src/main/java/app/Main.java";

/// A name for `pom.xml` made from that of the project.
fn artifact(title: &str) -> String {
    let words = title.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let name = words.collect::<Vec<_>>().join("-").to_ascii_lowercase();
    if name.is_empty() { String::from("program") } else { name }
}

/// The name in `settings.gradle`. The language server renames the project of a
/// folder to it. If only the case differs, that fails on anyOS.
fn gradle_name(title: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    if !title.is_empty() && title.chars().all(plain) { title.into() } else { artifact(title) }
}

fn new_manifest(title: &str) -> (&'static str, String) {
    (MANIFEST, include_str!("../../templates/java/pom.xml").replace("@NAME@", &artifact(title)))
}

/// Files of a new program with a test.
pub fn program_files(title: &str, builder: &Builder) -> Vec<(&'static str, String)> {
    let mut files = if builder == &MAVEN { vec![new_manifest(title)] } else { gradle::new_manifests(&gradle_name(title)) };
    files.extend([
        (MAIN, include_str!("../../templates/java/program/Main.java").into()),
        ("src/main/java/app/Average.java", include_str!("../../templates/java/program/Average.java").into()),
        ("src/test/java/app/AverageTest.java", include_str!("../../templates/java/program/AverageTest.java").into()),
        (".gitignore", IGNORED.into()),
    ]);
    files
}

/// Files of a new web service. The page lies in the folder `pages`.
pub fn web_files(title: &str) -> Vec<(&'static str, String)> {
    vec![
        new_manifest(title),
        (MAIN, include_str!("../../templates/java/web/Main.java").into()),
        ("src/main/java/app/Service.java", include_str!("../../templates/java/web/Service.java").into()),
        ("src/test/java/app/ServiceTest.java", include_str!("../../templates/java/web/ServiceTest.java").into()),
        ("src/main/resources/pages/home.html", include_str!("../../templates/python/web/home.html").replace("@TITLE@", title)),
        (".gitignore", IGNORED.into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &str); 8] = [
        ("/p/pom.xml", "<?xml version=\"1.0\"?>\n<!-- x --><project xmlns=\"a\"><parent><artifactId>old</artifactId></parent><artifactId> shop </artifactId><modules><module>core</module><module>../x</module></modules></project>"),
        ("/p/core/pom.xml", "<project><artifactId>core</artifactId></project>"),
        ("/p/src/main/java/app/Main.java", "package app;\n/* void main() */\npublic class Main {\n    public static void main(String[] args) {\n"),
        ("/p/src/main/java/app/Other.java", "// static void main(String[] a)\nclass Other { }"),
        ("/p/core/src/main/java/Tool.java", "void main() {\n}\n"),
        ("/p/core/src/test/java/a/b/ToolTest.java", ""),
        ("/p/core/src/main/java/Domain.java", "    void main(int x) {}\n"),
        ("/p/other/src/main/java/No.java", "void main() {}"),
    ];

    fn list(folder: &str) -> Vec<(String, bool)> {
        let mut names: Vec<(String, bool)> = Vec::new();
        for (file, _) in FILES {
            let Some(rest) = file.strip_prefix(folder).and_then(|r| r.strip_prefix('/')) else { continue };
            let entry = rest.split_once('/').map_or((rest.into(), false), |(f, _)| (f.into(), true));
            if !names.contains(&entry) {
                names.push(entry);
            }
        }
        names
    }

    fn read(file: &str) -> Option<String> {
        FILES.iter().find(|f| f.0 == file).map(|f| f.1.into())
    }

    #[test]
    fn gradle_projects_are_called_like_their_folder() {
        assert_eq!(gradle_name("MyProgram_2"), "MyProgram_2");
        assert_eq!(gradle_name("it's \"mine\""), "it-s-mine");
        assert_eq!(gradle_name(""), "program");
    }

    #[test]
    fn reads_manifests() {
        assert_eq!(manifest(FILES[0].1), (Some("shop".into()), vec!["core".into(), "../x".into()]));
        assert_eq!(manifest("<project"), (None, vec![]));
        assert_eq!(modules("/p", &read), ["", "core"]);
        assert_eq!(maven_name("<project><parent><groupId>g</groupId></parent><artifactId>a</artifactId></project>").as_deref(), Some("g-a"));
    }

    #[test]
    fn finds_programs_and_tests() {
        let all = programs("/p", &list, &read);
        assert_eq!(all.iter().map(|s| s.class.as_str()).collect::<Vec<_>>(), ["app.Main", "Tool"]);
        assert_eq!(all.iter().map(run_arguments).collect::<Vec<_>>(), ["run . app.Main", "run core Tool"]);
        let tests = test_sources("/p", &list, &read);
        assert_eq!((tests.len(), tests[0].class.as_str(), tests[0].module.as_str()), (1, "a.b.ToolTest", "core"));
        assert_eq!(source("/p", &all[1].file), Some((all[1].clone(), false)));
        assert_eq!(source("/p", &tests[0].file), Some((tests[0].clone(), true)));
        assert_eq!(source("/p", "/p/x/Main.java"), None);
        assert_eq!(classpath(&MAVEN, "/h/p", "core", "/m/a.jar:/m/b.jar\n"), ["/h/p/core/target/classes", "/m/a.jar", "/m/b.jar"]);
        assert_eq!(classpath(&GRADLE, "/h/p", "core", "/h/a:/m/b.jar\n"), ["/h/a", "/m/b.jar"]);
        assert_eq!(classpath(&MAVEN, "/h/p", "", ""), ["/h/p/target/classes"]);
    }

    #[test]
    fn reads_problems_and_traces() {
        assert_eq!(problem("[ERROR] /p/A.java:[13,20] cannot find symbol"), Some(("/p/A.java", 13, 20, "cannot find symbol", false)));
        assert_eq!(problem("[ERROR] COMPILATION ERROR : "), None);
        assert_eq!(trace_place("\tat shop.ShopTest$Empty.nothing(ShopTest.java:32)"), Some(("shop.ShopTest$Empty", "ShopTest.java", 32)));
        assert_eq!(trace_place("\tat java.base/java.util.List.get(List.java:3)"), None);
        assert_eq!(trace_place("\tat a.B.c(Native Method)"), None);
        let exists = |file: &str| read(file).is_some();
        let place = file_of("/p", &modules("/p", &read), "a.b.ToolTest$X", "ToolTest.java", &exists);
        assert_eq!(place.as_deref(), Some("/p/core/src/test/java/a/b/ToolTest.java"));
        assert_eq!(file_of("/p", &modules("/p", &read), "org.x.Y", "Y.java", &exists), None);
    }

    #[test]
    fn templates_are_complete() {
        let web = web_files("My Shop");
        assert!(web.iter().any(|f| f.1.contains("<h1>My Shop</h1>")));
        assert_eq!(manifest(&web[0].1).0.as_deref(), Some("my-shop"));
        let folders: Vec<&str> = FOLDERS.iter().chain(WEB_FOLDERS).copied().collect();
        for (file, _) in web.iter().chain(&program_files("x", &MAVEN)).chain(&program_files("x", &GRADLE)).filter(|f| f.0.contains('/')) {
            assert!(folders.contains(&path::parent(file)), "{file}");
        }
        assert!(starts_program(&program_files("x", &MAVEN)[1].1) && starts_program(&web[1].1));
    }
}
