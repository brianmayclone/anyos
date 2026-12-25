//! Debugging Java. The debugger is a part of the language server, which has to
//! know the project first. It then names the port that the host talks to.
use alloc::{format, string::String, vec::Vec};
use anyos_std::{i18n::t, json::Value};

use super::debugging::{self, Begin};
use super::language_server::Kind;
use super::{assist, commands, extensions, java, lsp, workspace};
use crate::app;
use crate::util::path;

const FIND_PROGRAMS: &str = "vscode.java.resolveMainClass";
const START: &str = "vscode.java.startDebugSession";

enum What {
    /// The file with the main method.
    Program(String),
    /// How Maven chooses the test.
    Test(String),
}

/// A start that is not with the host yet.
pub struct Waiting {
    run: u32,
    name: String,
    begin: Begin,
    what: What,
    /// The folder of the module below the root.
    module: String,
    /// What the language server calls the module.
    project: String,
}

/// Debugs a built program.
pub fn launch(program: &str, begin: Begin) {
    let Some(project) = app().current_project.as_ref() else { return };
    let Some((source, _)) = java::source(&project.root, program) else { return };
    let name = format!("{} ({})", project.name, source.class);
    start(What::Program(program.into()), source.module, name, begin);
}

/// Debugs one test. Maven builds it first.
pub fn launch_test(module: &str, choice: &str, name: &str) {
    start(What::Test(choice.into()), module.into(), name.into(), Begin::Debug);
}

fn start(what: What, module: String, name: String, begin: Begin) {
    // The program reads the files from the disk.
    commands::save_all();
    let s = app();
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else { return };
    let manifest = java::read(&path::join(&path::join(&root, &module), java::MANIFEST)).unwrap_or_default();
    let project = java::project_name(&manifest).unwrap_or_default();
    if !extensions::prepare_debugger() || !s.assist.servers.ensure(&root, "Main.java") {
        return s.status.set_analysis_status(t("The debugger cannot start"));
    }
    assist::hurry();
    let run = debugging::begin_remote(&name, false);
    if let Some(remote) = remote(run) {
        remote.held = true;
    }
    s.debug.java = Some(Waiting { run, name, begin, what, module, project });
    let server = s.assist.servers.of(Kind::Java);
    if server.is_some_and(|server| server.client.settled()) {
        settled();
    } else {
        s.status.set_analysis_status(t("The debugger starts as soon as the project is loaded"));
    }
}

fn remote(run: u32) -> Option<&'static mut super::debug_engine::Remote> {
    app().debug.session.as_mut()?.engine.remote().filter(|r| r.run == run)
}

/// The start that waits, unless the user has given it up.
fn waiting() -> Option<&'static mut Waiting> {
    let s = app();
    if s.debug.java.as_ref().is_some_and(|w| !remote(w.run).is_some_and(|r| r.held)) {
        s.debug.java = None;
    }
    s.debug.java.as_mut()
}

/// The language server knows the project now.
pub fn settled() {
    if waiting().is_some() {
        ask(FIND_PROGRAMS);
    }
}

fn ask(command: &str) {
    if let Some(server) = app().assist.servers.of(Kind::Java) {
        server.client.run(command, Vec::new());
        server.flush();
        assist::hurry();
    }
}

pub fn answered(command: &str, result: Result<Value, String>) {
    let Some(waiting) = waiting() else { return };
    match (command, result) {
        (FIND_PROGRAMS, result) => {
            // Without an answer the name from the manifest has to do.
            if let Ok(Value::Array(found)) = &result {
                if let Some(name) = project_of(found, waiting) {
                    waiting.project = name;
                }
            }
            ask(START);
        }
        (START, Ok(port)) if port.as_i64().is_some() => hand_over(port),
        (START, Err(message)) => fail(&message),
        (START, _) => fail(t("The debugger cannot start")),
        _ => {}
    }
}

/// The name of the module, from one of the programs in it.
fn project_of(found: &[Value], waiting: &Waiting) -> Option<String> {
    let root = &app().current_project.as_ref()?.root;
    let inside = |file: &str| java::source(root, &format!("{}{file}", workspace::LINUX)).is_some_and(|(source, _)| source.module == waiting.module);
    let known = found.iter().find(|p| p["filePath"].as_str().is_some_and(inside))?;
    known["projectName"].as_str().filter(|name| !name.is_empty()).map(String::from)
}

/// The host talks to the debugger from now on.
fn hand_over(port: Value) {
    let s = app();
    let Some(waiting) = s.debug.java.take() else { return };
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else { return };
    let Some(folder) = workspace::relative(&root, workspace::LINUX) else { return };
    let mut configuration = lsp::object(&[
        ("type", "anycode-java".into()),
        ("name", waiting.name.as_str().into()),
        ("cwd", folder.into()),
        ("server", port),
        ("projectName", waiting.project.as_str().into()),
    ]);
    match &waiting.what {
        What::Test(choice) => {
            configuration.set("request", "attach".into());
            configuration.set("tests", choice.as_str().into());
        }
        What::Program(program) => {
            let Some((source, _)) = java::source(&root, program) else { return };
            let listed = java::read(&path::join(&path::join(&root, &source.module), java::CLASSPATH)).unwrap_or_default();
            let strings = |list: Vec<String>| Value::Array(list.iter().map(|w| w.as_str().into()).collect());
            configuration.set("request", "launch".into());
            configuration.set("mainClass", source.class.as_str().into());
            configuration.set("javaExec", format!("{}/jdk/bin/java", java::ROOT).as_str().into());
            configuration.set("modulePaths", Value::new_array());
            configuration.set("classPaths", strings(java::classpath(folder, &source.module, &listed)));
            // One text, a list is not understood. The debugger splits it.
            configuration.set("args", s.debug.arguments(program).into());
        }
    }
    if let Some(remote) = remote(waiting.run) {
        remote.held = false;
    }
    extensions::debug(waiting.run, &waiting.name, configuration, waiting.begin, &s.debug.breakpoints, &s.debug.watches);
}

fn fail(message: &str) {
    if let Some(waiting) = app().debug.java.take() {
        debugging::told("anycode/debugEnded", &lsp::object(&[("run", waiting.run.into()), ("error", message.into())]));
    }
}

/// The language server ended by itself.
pub fn server_ended() {
    if waiting().is_some() {
        fail(t("The debugger ended unexpectedly"));
    }
}
