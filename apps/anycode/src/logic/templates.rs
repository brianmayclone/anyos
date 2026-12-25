//! What a new project can start with, in groups by purpose.
use super::workloads;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    App,
    NodeApp,
    Driver,
    Kernel,
    C,
    Cpp,
    Rust,
    CSharp,
    Python,
    CWindow,
    CppWindow,
    RustWindow,
    WindowsForm,
    Website,
    NodeWeb,
    PythonWeb,
    PythonTools,
    PythonData,
    PythonLearning,
    PythonDatabase,
    Go,
    GoWeb,
    Java,
    JavaGradle,
    JavaWeb,
    Android,
}

pub struct Template {
    pub kind: Kind,
    pub title: &'static str,
    pub detail: &'static str,
    pub icon: &'static str,
    /// Suggested for the project, a number is added when it exists.
    pub name: &'static str,
    /// Tools in the Linux environment that the project cannot do without.
    pub tools: Option<usize>,
}

pub struct Group {
    pub title: &'static str,
    pub members: &'static [Template],
}

const fn template(
    kind: Kind,
    icon: &'static str,
    title: &'static str,
    detail: &'static str,
    name: &'static str,
    tools: Option<usize>,
) -> Template {
    Template { kind, title, detail, icon, name, tools }
}

const PROGRAM: &str = "Start with a small program for the Linux environment and a test for it.";
const WINDOW: &str = "Start with a window for the Linux environment that you can design.";

pub const GROUPS: &[Group] = &[
    Group {
        title: "anyOS Development",
        members: &[
            template(Kind::App, "app-window", "anyOS App", "Start with a window and a form that you can design.", "MyApp", Some(workloads::APPS)),
            template(Kind::NodeApp, "hexagon", "Node.js UI App", "Start with a window and a form that you can design.", "MyApp", None),
            template(Kind::Driver, "cpu", "anyOS Driver", "Start with a driver in C that can be loaded and unloaded.", "MyDriver", Some(workloads::DRIVERS)),
            template(Kind::Kernel, "settings", "anyOS Kernel", "Change the kernel of this anyOS and try it in a virtual machine.", "MyKernel", Some(workloads::KERNEL)),
        ],
    },
    Group {
        title: "Linux Programs",
        members: &[
            template(Kind::C, "code", "C Program", PROGRAM, "MyProgram", Some(workloads::C_TOOLS)),
            template(Kind::Cpp, "code", "C++ Program", PROGRAM, "MyProgram", Some(workloads::C_TOOLS)),
            template(Kind::Rust, "settings", "Rust Program", PROGRAM, "MyProgram", Some(workloads::RUST_TOOLS)),
            template(Kind::CSharp, "hash", "C# Program", "Start with a small C# program for the Linux environment.", "MyProgram", Some(workloads::DOTNET)),
            template(Kind::Python, "braces", "Python Program", "Start with a small Python program and a test for it.", "MyProgram", Some(workloads::PYTHON)),
            template(Kind::Go, "brand-golang", "Go Program", "Start with a small Go program and a test for it.", "MyProgram", Some(workloads::GO)),
            template(Kind::Java, "coffee", "Java Program", "Start with a small Java program and a test for it.", "MyProgram", Some(workloads::JAVA)),
            template(Kind::JavaGradle, "coffee", "Java Program with Gradle", "The same program, built by Gradle instead of Maven.", "MyProgram", Some(workloads::JAVA_GRADLE)),
        ],
    },
    Group {
        title: "Desktop Programs",
        members: &[
            template(Kind::CWindow, "code", "C Desktop Program", WINDOW, "MyApp", Some(workloads::WINDOWS)),
            template(Kind::CppWindow, "code", "C++ Desktop Program", WINDOW, "MyApp", Some(workloads::WINDOWS)),
            template(Kind::RustWindow, "settings", "Rust Desktop Program", WINDOW, "MyApp", Some(workloads::WINDOWS)),
            template(Kind::WindowsForm, "hash", "C# Windows Program", "Design a form for Windows. It can be built here but not started yet.", "MyApp", None),
        ],
    },
    Group {
        title: "Web and Services",
        members: &[
            template(Kind::Website, "world", "Website", "Start with a page, a style sheet and a script. It opens in the browser.", "MySite", None),
            template(Kind::NodeWeb, "hexagon", "Node.js Web Service", "Start with a small website, its server in JavaScript and a test for it.", "MyService", Some(workloads::NODE_TOOLS)),
            template(Kind::PythonWeb, "braces", "Python Web Service", "Start with a small website in Python and a test for it.", "MyService", Some(workloads::PYTHON)),
            template(Kind::GoWeb, "brand-golang", "Go Web Service", "Start with a small website in Go and a test for it.", "MyService", Some(workloads::GO)),
            template(Kind::JavaWeb, "coffee", "Java Web Service", "Start with a small website in Java and a test for it.", "MyService", Some(workloads::JAVA)),
            template(Kind::PythonTools, "sparkles", "MCP Server", "Offer your own functions to AI assistants as tools.", "MyTools", Some(workloads::PYTHON)),
        ],
    },
    Group {
        title: "Mobile Devices",
        members: &[template(
            Kind::Android,
            "device-mobile",
            "Android App",
            "Start with an app in Java for Android devices and a test for it.",
            "MyApp",
            Some(workloads::ANDROID),
        )],
    },
    Group {
        title: "Data and Learning",
        members: &[
            template(Kind::PythonDatabase, "database", "Database Program", "Start with a small program that keeps its data in a database, and a test for it.", "MyDatabase", Some(workloads::PYTHON)),
            template(Kind::PythonData, "chart-histogram", "Data Analysis", "Start with a notebook that reads a table, adds it up and draws it.", "MyAnalysis", Some(workloads::DATA)),
            template(Kind::PythonLearning, "brain", "Machine Learning", "Start with a notebook that trains a model and a program that uses it.", "MyModel", Some(workloads::LEARNING)),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn every_template_is_offered_once() {
        let all: Vec<&Template> = GROUPS.iter().flat_map(|group| group.members).collect();
        for (at, one) in all.iter().enumerate() {
            assert!(all[at + 1..].iter().all(|other| other.kind != one.kind && other.title != one.title), "{}", one.title);
            assert!(one.tools.map_or(true, |tools| tools < workloads::ALL.len()));
            assert!(!one.name.contains(' ') && !one.detail.is_empty());
        }
        assert_eq!(GROUPS[0].members[0].kind, Kind::App);
    }
}
