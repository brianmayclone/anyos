//! New projects: the folder, its files and the first build.
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use anyos_std::i18n::t;

use crate::app;
use crate::logic::{
    app_project, designer, dotnet, driver_project, go, java, kernel_project, node_project,
    program_project, project, python, storyboard, web_project, window_project, windows_project,
};
use crate::util::path;
use super::{build, open_file, open_workspace, restart_due, update_status};

pub fn new_file() {
    crate::ui::new_item_dialog::show();
}

pub fn show_new_project_dialog() {
    crate::ui::new_project_dialog::show();
}

/// Whether a project that is built in LXE can be made there. Says why not.
fn new_linux_project(name: &str, root: &str) -> bool {
    let problem = if !is_valid_project_name(name) {
        Some("Start the name with a letter and use only letters, digits, spaces and hyphens.")
    } else if root.is_empty() || path::exists(root) {
        Some("Choose a new empty project folder")
    } else if !path::is_directory(path::parent(root)) {
        Some("Project parent folder does not exist")
    } else if crate::logic::workspace::linux_command(root, "make", "").is_none() {
        Some("Choose a folder without spaces in the Linux environment.")
    } else {
        None
    };
    if let Some(problem) = problem {
        app().status.set_analysis_status(anyos_std::i18n::t(problem));
    }
    problem.is_none()
}

fn write_project(root: &str, folders: &[&str], files: &[(impl AsRef<str>, String)]) -> bool {
    let created = mkdir_ok(root)
        && folders.iter().all(|folder| mkdir_ok(&format!("{root}/{folder}")))
        && files.iter().all(|(file, text)| {
            anyos_std::fs::write_bytes(&format!("{root}/{}", file.as_ref()), text.as_bytes()).is_ok()
        });
    if !created {
        app().status.set_analysis_status(anyos_std::i18n::t("Could not create project folders"));
    }
    created
}

/// False if the user is asked about unsaved changes in the old project first.
fn open_new_project(root: &str, file: &str) -> bool {
    open_workspace(root, false);
    let opened = app().current_project.as_ref().is_some_and(|p| p.root == root);
    if opened {
        open_file(&format!("{root}/{file}"));
        update_status();
    }
    opened
}

/// Builds a new project, or offers the tools that are missing for it.
fn first_build(workloads: &[usize]) {
    if restart_due() {
        return;
    }
    let s = app();
    if let (Some(_), Some(project)) = (s.task_mgr.hint, &s.current_project) {
        crate::ui::workloads_dialog::offer_for_new(workloads, &project.root);
    } else {
        build();
    }
}

/// An anyOS app in Rust. Its first build loads the matching libraries.
pub fn create_rust_ui_project_named(project_name: String, project_root: String) -> bool {
    let s = app();
    let project_name = project_name.trim();
    let project_root = project_root.trim();
    if !new_linux_project(project_name, project_root) {
        return false;
    }
    let files = app_project::files(&app_project::bundle_name(project_name), &to_crate_name(project_name));
    if !write_project(project_root, &[".cargo", "src", "src/ui"], &files) {
        return false;
    }

    if let Err(err) = designer::create_form_files(project_root, "MainForm") {
        s.status.set_analysis_status(err);
        return false;
    }
    if open_new_project(project_root, "src/ui/main_form/MainForm.Designer") {
        first_build(&[crate::logic::workloads::APPS]);
    }
    true
}

/// A program for the Linux environment.
pub fn create_program_project_named(language: program_project::Language, project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let name = program_project::program_name(&to_crate_name(project_name.trim()));
    if !new_linux_project(project_name.trim(), project_root)
        || !write_project(project_root, program_project::folders(language), &program_project::files(language, &name))
    {
        return false;
    }
    if open_new_project(project_root, program_project::main_file(language)) {
        first_build(&[match language {
            program_project::Language::Rust => crate::logic::workloads::RUST_TOOLS,
            _ => crate::logic::workloads::C_TOOLS,
        }]);
    }
    true
}

/// A program with windows for the Linux environment.
pub fn create_window_project_named(language: program_project::Language, project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let title = project_name.trim();
    let name = program_project::program_name(&to_crate_name(title));
    if !new_linux_project(title, project_root)
        || !write_project(project_root, &["src"], &window_project::files(language, title, &name))
    {
        return false;
    }
    if open_new_project(project_root, window_project::WINDOW) {
        let mut needed = vec![crate::logic::workloads::WINDOWS];
        if language == program_project::Language::Rust {
            needed.push(crate::logic::workloads::RUST_TOOLS);
        }
        first_build(&needed);
    }
    true
}

/// A program with a form for Windows, in C#.
pub fn create_windows_project_named(project_name: String, project_root: String) -> bool {
    use crate::logic::workspace::{relative, WINDOWS};
    let (name, root) = (project_name.trim(), project_root.trim());
    // The usual folder for projects may be a new one.
    if path::is_directory(WINDOWS) && path::parent(root) == format!("{WINDOWS}/Projects") {
        let _ = anyos_std::fs::mkdir(path::parent(root));
    }
    let problem = if !is_valid_project_name(name) {
        "Start the name with a letter and use only letters, digits, spaces and hyphens."
    } else if !path::is_directory(WINDOWS) {
        "Windows support is missing. Set it up before building .NET projects."
    } else if root.is_empty() || path::exists(root) {
        "Choose a new empty project folder"
    } else if !path::is_directory(path::parent(root)) {
        "Project parent folder does not exist"
    } else if relative(root, WINDOWS).is_none() {
        "Choose a folder on the drive of the Windows programs."
    } else {
        ""
    };
    if !problem.is_empty() {
        app().status.set_analysis_status(anyos_std::i18n::t(problem));
        return false;
    }
    if !write_project(root, &[], &windows_project::files(name)) {
        return false;
    }
    if open_new_project(root, windows_project::FORM) && app().task_mgr.hint.is_none() {
        build();
    }
    true
}

/// A C# program for the Linux environment.
pub fn create_dotnet_project_named(project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    if !new_linux_project(name, root) || !write_project(root, &[], &dotnet::files(name)) {
        return false;
    }
    if open_new_project(root, dotnet::MAIN) {
        first_build(&[crate::logic::workloads::DOTNET]);
    }
    true
}

#[derive(Clone, Copy, PartialEq)]
pub enum PythonKind {
    Program,
    Web,
    /// Tools for assistants.
    Tools,
    /// Notebooks.
    Data,
    /// Models that learn.
    Learning,
    /// A program with a database.
    Database,
}

/// A Python program or service for the Linux environment.
pub fn create_python_project_named(kind: PythonKind, project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    let (files, folders, main): (_, &[&str], _) = match kind {
        PythonKind::Web => (python::web_files(name), &["templates"], "app.py"),
        PythonKind::Tools => (python::mcp_files(name), &[], "server.py"),
        PythonKind::Data => (python::data_files(name), &[], "analysis.ipynb"),
        PythonKind::Learning => (python::learning_files(name), &[], "training.ipynb"),
        PythonKind::Database => (python::database_files(), &[], "main.py"),
        PythonKind::Program => (python::program_files(), &[], "main.py"),
    };
    if !new_linux_project(name, root) || !write_project(root, folders, &files) {
        return false;
    }
    let opened = open_new_project(root, main);
    let notebook = match kind {
        PythonKind::Data => Some(crate::logic::workloads::DATA),
        PythonKind::Learning => Some(crate::logic::workloads::LEARNING),
        _ => None,
    };
    if let Some(tools) = notebook {
        if opened && !crate::logic::workloads::ALL[tools].installed() {
            crate::ui::workloads_dialog::offer(tools);
        }
        return true;
    }
    if opened && (app().task_mgr.hint.is_some() || python::needs_packages(root)) {
        match kind {
            PythonKind::Database => first_build(&[crate::logic::workloads::PYTHON, crate::logic::workloads::DATABASE]),
            _ => first_build(&[crate::logic::workloads::PYTHON]),
        }
    }
    true
}

/// A Go program or web service for the Linux environment.
pub fn create_go_project_named(web: bool, project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    let (files, folders): (_, &[&str]) = if web { (go::web_files(name), &["pages"]) } else { (go::program_files(name), &[]) };
    if !new_linux_project(name, root) || !write_project(root, folders, &files) {
        return false;
    }
    if open_new_project(root, "main.go") {
        first_build(&[crate::logic::workloads::GO]);
    }
    true
}

/// A Java program or web service for the Linux environment.
pub fn create_java_project_named(web: bool, builder: &java::Builder, project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    let files = if web { java::web_files(name) } else { java::program_files(name, builder) };
    let more = if web { java::WEB_FOLDERS } else { &[] };
    let folders: Vec<&str> = java::FOLDERS.iter().chain(more).copied().collect();
    if !new_linux_project(name, root) || !write_project(root, &folders, &files) {
        return false;
    }
    if open_new_project(root, java::MAIN) {
        first_build(&[if builder == &java::GRADLE { crate::logic::workloads::JAVA_GRADLE } else { crate::logic::workloads::JAVA }]);
    }
    true
}

/// An app for Android devices.
pub fn create_android_project_named(project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    if !new_linux_project(name, root) || !write_project(root, crate::logic::android::FOLDERS, &crate::logic::android::files(name)) {
        return false;
    }
    if open_new_project(root, crate::logic::android::MAIN) {
        first_build(&[crate::logic::workloads::ANDROID]);
    }
    true
}

/// Pages for a browser, alone or with a server in Node.js.
pub fn create_web_project_named(served: bool, project_name: String, project_root: String) -> bool {
    let (name, root) = (project_name.trim(), project_root.trim());
    if !served {
        // Pages alone need no Linux and may lie everywhere.
        let problem = if !is_valid_project_name(name) {
            Some("Start the name with a letter and use only letters, digits, spaces and hyphens.")
        } else if root.is_empty() || path::exists(root) {
            Some("Choose a new empty project folder")
        } else if !path::is_directory(path::parent(root)) {
            Some("Project parent folder does not exist")
        } else {
            None
        };
        if let Some(problem) = problem {
            app().status.set_analysis_status(t(problem));
            return false;
        }
        return write_project(root, &[], &web_project::site(name)) && open_new_project(root, "index.html");
    }
    if !new_linux_project(name, root) || !write_project(root, &["public", "test"], &web_project::service(name)) {
        return false;
    }
    if open_new_project(root, "server.js") && !crate::logic::workloads::ALL[crate::logic::workloads::NODE_TOOLS].installed() {
        crate::ui::workloads_dialog::offer(crate::logic::workloads::NODE_TOOLS);
    }
    true
}

/// An anyOS driver in C. Its first build loads the matching sources.
pub fn create_driver_project_named(project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let name = driver_project::module_name(&project_name);
    if !new_linux_project(project_name.trim(), project_root)
        || !write_project(project_root, &["src", "test"], &driver_project::files(&name))
    {
        return false;
    }
    if open_new_project(project_root, "src/driver.c") {
        first_build(&[crate::logic::workloads::DRIVERS]);
    }
    true
}

/// The kernel of the running anyOS. Its first build loads the sources.
pub fn create_kernel_project_named(project_name: String, project_root: String) -> bool {
    let project_root = project_root.trim();
    let files = kernel_project::files().map(|(name, text)| (name, String::from(text)));
    if !new_linux_project(project_name.trim(), project_root) || !write_project(project_root, &[".cargo"], &files) {
        return false;
    }
    if open_new_project(project_root, "Makefile") {
        first_build(&[crate::logic::workloads::KERNEL]);
    }
    true
}

pub fn create_node_ui_project_named(project_name: String, project_root: String) -> bool {
    let s = app();
    let project_name = project_name.trim();
    let project_root = project_root.trim();
    if !is_valid_project_name(project_name) {
        s.status
            .set_analysis_status("Begin the project name with a letter. Letters, digits and _ may follow.");
        return false;
    }
    if project_root.is_empty() || path::exists(project_root) {
        s.status
            .set_analysis_status("Choose a new empty project folder");
        return false;
    }
    let parent = path::parent(project_root);
    if parent.is_empty() || !path::is_directory(parent) {
        s.status
            .set_analysis_status("Project parent folder does not exist");
        return false;
    }
    if !mkdir_ok(project_root)
        || !mkdir_ok(&format!("{}/src", project_root))
        || !mkdir_ok(&format!("{}/src/ui", project_root))
    {
        s.status
            .set_analysis_status("Could not create project folders");
        return false;
    }

    let package_name = to_crate_name(project_name);
    let package_json = node_project::package_json(&package_name);
    if anyos_std::fs::write_bytes(
        &format!("{}/package.json", project_root),
        package_json.as_bytes(),
    )
    .is_err()
    {
        s.status.set_analysis_status("Could not write package.json");
        return false;
    }
    if let Err(err) = node_project::ensure_support_files(project_root) {
        s.status.set_analysis_status(err);
        return false;
    }
    if let Err(err) = designer::create_form_files_for_target(
        project_root,
        "MainForm",
        designer::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }
    let storyboard_path = format!("{}/src/ui/Main.Storyboard", project_root);
    let designer_path = designer::designer_file_path(project_root, "MainForm");
    let storyboard_doc = storyboard::StoryboardDocument {
        name: String::from("Main"),
        scenes: vec![storyboard::StoryboardScene {
            form_name: String::from("MainForm"),
            designer_path,
            x: 48,
            y: 48,
        }],
        segues: Vec::new(),
    };
    if let Err(err) = storyboard::save_storyboard_for_target(
        &storyboard_path,
        &storyboard_doc,
        storyboard::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }
    if let Err(err) = storyboard::ensure_startup_main_for_target(
        project_root,
        &storyboard_path,
        storyboard::UiCodeTarget::Node,
    ) {
        s.status.set_analysis_status(err);
        return false;
    }

    let project = project::Project::open(project_root);
    let mut solution = crate::logic::solution::SolutionMetadata::load(&project);
    solution.startup_storyboard = storyboard_path;
    let _ = solution.save();
    open_workspace(project_root, false);
    s.status
        .set_analysis_status(&anyos_std::i18n::tf("Created Node UI App {}", &[&project_name]));
    true
}

fn is_valid_project_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    for (idx, ch) in trimmed.chars().enumerate() {
        if ch == ' ' || ch == '-' {
            continue;
        }
        if idx == 0 && ch.is_ascii_digit() {
            return false;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_') {
            return false;
        }
    }
    true
}

fn to_crate_name(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch == ' ' || ch == '-' || ch == '_') && !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() {
        String::from("anycode_app")
    } else {
        String::from(out)
    }
}

fn mkdir_ok(path: &str) -> bool {
    anyos_std::fs::mkdir(path) != u32::MAX || crate::util::path::is_directory(path)
}
