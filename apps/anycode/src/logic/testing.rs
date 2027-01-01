//! Runs the tests of the project and keeps their results. Cargo and CTest run
//! in Linux, the rest comes from extensions.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::{
    fs,
    i18n::{t, tf},
    json::Value,
};

use super::rust_backend::RustBuildBackend;
use super::coverage::{Coverage, Share};
use super::lsp::{self, Position};
use super::project::{Project, ProjectType};
use super::tasks::{Task, TaskCategory};
use super::test_list::{self, Case, Follower, Group, Kind, Package, Place, State, Tests};
use super::test_values::Values;
use super::{assist, commands, debugger, debugging, driver_project, extensions, go_tests, java_debug, java_tests, subsystem, workloads, workspace};
use crate::app;
use crate::ui::workloads_dialog;
use crate::util::path;

/// The side view of the tests.
pub const VIEW: u32 = 8;
/// Folders for the programs that count, below the root of the project.
const CARGO_FOLDER: &str = "target/coverage";
const CMAKE_FOLDER: &str = "build/coverage";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    Run,
    Debug,
    Coverage,
}

enum Step {
    /// Has to succeed for the rest to make sense.
    Prepare(Task),
    /// Its output tells about tests.
    Follow(Task),
    /// CTest counts its tests. The build before may have changed the numbers.
    CTest(Vec<String>),
    /// Makes a report of what the test programs of Cargo counted.
    Report,
    /// Maven wrote what the tests did.
    Results,
    Read(Kind),
    Debug(Place),
}

#[derive(Default)]
pub struct Testing {
    pub tests: Tests,
    pub coverage: Option<Coverage>,
    follower: Follower,
    steps: Vec<Step>,
    /// A step of ours runs now, and whether its output tells about tests.
    current: Option<bool>,
    /// Extensions run tests.
    remote: bool,
    /// Their coverage can be measured.
    covers: bool,
    started: bool,
    /// What the user started. Empty means all.
    chosen: Vec<(Kind, Vec<String>)>,
    /// A test program crashed or was ended.
    broken: bool,
    looked: bool,
}

impl Testing {
    pub fn running(&self) -> bool {
        self.current.is_some() || self.remote
    }

    /// The program that runs now has tested something.
    pub fn has_results(&self) -> bool {
        self.current == Some(true) && self.follower.results > 0
    }
}

fn status(text: &str) {
    app().status.set_analysis_status(text);
}

fn native(file: &str) -> String {
    format!("{}{file}", workspace::LINUX)
}

fn read(file: &str) -> Option<String> {
    fs::read_to_string(file).ok()
}

fn show() {
    let s = app();
    s.testing_panel.update(&s.testing);
}

// ── Finding ────────────────────────────────────────────────────

fn cargo(project: &Project) -> bool {
    project.project_type == ProjectType::Cargo && subsystem::managed(project)
}

fn cmake(project: &Project) -> bool {
    project.project_type == ProjectType::CMake && subsystem::managed(project)
}

fn go(project: &Project) -> bool {
    project.project_type == ProjectType::Go && subsystem::managed(project)
}

fn java(project: &Project) -> bool {
    project.project_type == ProjectType::Java && subsystem::managed(project)
}

/// A driver with a program that tests it.
fn driver(project: &Project) -> bool {
    project.driver_program && driver_project::can_test()
}

/// Whether lines can be counted while the tests run.
pub fn can_cover() -> bool {
    let s = app();
    s.testing.covers || s.current_project.as_ref().is_some_and(|p| cargo(p) || cmake(p) || go(p) || java(p))
}

/// Looks through the sources again if somebody sees the result.
pub fn changed() {
    app().testing.looked = false;
    if app().sidebar_view == VIEW {
        look();
    }
}

/// The user wants a fresh look.
pub fn look_again() {
    extensions::send(vec![("anycode/testLook", lsp::object(&[("again", Value::Bool(true))]))]);
    changed();
}

pub fn saved(file: &str) {
    // The host sees by itself when a file with tests of Node.js was saved.
    if matches!(path::extension(file), Some("rs" | "go" | "java" | "toml" | "txt" | "cmake" | "c")) {
        changed();
    }
}

/// Another project, or none.
pub fn forget() {
    let s = app();
    s.testing = Testing::default();
    show();
    refresh_lines();
}

/// Finds the tests if that did not happen yet.
pub fn look() {
    let s = app();
    if s.testing.running() || core::mem::replace(&mut s.testing.looked, true) {
        return show();
    }
    let Some(project) = s.current_project.as_ref() else { return show() };
    if debugger::runs_node(project) || debugger::runs_python(project) {
        // The host has the tests of Node.js and Python too.
        extensions::prepare_debugger();
    }
    let mut groups = Vec::new();
    let list = |folder: &str| -> Vec<String> {
        fs::read_dir(folder).map(|all| all.into_iter().map(|e| String::from(e.name.as_str())).filter(|n| n != "." && n != "..").collect()).unwrap_or_default()
    };
    if driver(project) {
        let cases = test_list::driver_tests(&path::join(&project.root, "test"), &read, &list);
        let title = project.driver.clone().unwrap_or_default();
        groups.extend((!cases.is_empty()).then(|| Group { title, kind: Kind::Driver, cases }));
    }
    if cargo(project) {
        for package in packages(project) {
            groups.append(&mut test_list::rust_tests(&package, &read, &list));
        }
    }
    if cmake(project) {
        groups.extend(ctest(project));
    }
    if go(project) {
        groups = go_tests::find(&project.root, &super::go::packages_of(&project.root), &read);
        go_tests::keep_parts(&s.testing.tests, &mut groups);
    }
    if java(project) {
        groups = java_tests::find(&super::java::test_sources(&project.root, &super::java::list, &read), &read);
        java_tests::keep_parts(&s.testing.tests, &mut groups);
    }
    s.testing.tests.replace(|k| !matches!(k, Kind::Extension(_)), groups);
    extensions::send(vec![("anycode/testLook", lsp::object(&[]))]);
    show();
}

fn packages(project: &Project) -> Vec<Package> {
    let mut all: Vec<Package> = project
        .workspace_members
        .iter()
        .map(|m| Package { name: m.name.clone(), root: path::join(&project.root, &m.path) })
        .collect();
    let own = read(&path::join(&project.root, "Cargo.toml")).is_some_and(|text| text.lines().any(|l| l.trim() == "[package]"));
    if own && !all.iter().any(|p| p.name == project.name) {
        all.insert(0, Package { name: project.name.clone(), root: project.root.clone() });
    }
    all
}

fn ctest(project: &Project) -> Option<Group> {
    let cases = test_list::ctest_tests(&path::join(&project.root, "build"), &read, &native);
    (!cases.is_empty()).then(|| Group { title: String::from("CTest"), kind: Kind::CTest, cases })
}

// ── Running ────────────────────────────────────────────────────

/// Whether the tests of this project are ours to run.
pub fn possible() -> bool {
    let s = app();
    s.current_project.as_ref().is_some_and(|p| cargo(p) || cmake(p) || driver(p) || go(p) || java(p))
        || s.testing.tests.groups.iter().any(|g| matches!(g.kind, Kind::Extension(_)))
}

pub fn run_all(how: How) {
    look();
    let all = app().testing.tests.places().map(|(at, _)| at).collect();
    run(all, how);
}

pub fn run_failed() {
    let failed = app().testing.tests.places().filter(|(_, c)| c.state == State::Failed).map(|(at, _)| at).collect();
    run(failed, How::Run);
}

/// Runs these tests, given in order.
pub fn run(chosen: Vec<Place>, how: How) {
    let s = app();
    if s.testing.running() || s.build_process.is_some() || s.debug.active() {
        return status(t("Something else is still running"));
    }
    let Some(project) = s.current_project.as_ref() else {
        return status(t("Open a project before running tests"));
    };
    if commands::offer_missing_tools() {
        return;
    }
    let android = java(project) && super::gradle::is_android(&project.root);
    if android && how != How::Run {
        return status(t("Tests of Android apps can only be run so far, without debugger and coverage."));
    }
    if how == How::Coverage && !can_cover() {
        return;
    }
    if debugger::runs_python(project) {
        if !workloads::ALL[workloads::PYTHON].installed() {
            return workloads_dialog::offer(workloads::PYTHON);
        }
        let again = chosen.clone();
        if commands::packages_first(move || run(again.clone(), how)) {
            return;
        }
    }
    let everything = chosen.len() == s.testing.tests.places().count();
    if how == How::Coverage && cargo(project) && !workloads::ALL[workloads::COVERAGE].installed() {
        return workloads_dialog::offer(workloads::COVERAGE);
    }
    if how == How::Debug && !matches!(chosen[..], [(g, _)] if matches!(s.testing.tests.groups[g].kind, Kind::Extension(_))) && !debugging::ready() {
        return;
    }
    let mut steps = Vec::new();
    let mut remote = Vec::new();
    if everything && cargo(project) && how != How::Debug {
        let workspace = if project.workspace_members.is_empty() { "" } else { " --workspace" };
        cargo_steps(&s.config, project, vec![format!("test --no-fail-fast{workspace}")], how, &mut steps);
    }
    if everything && go(project) && how != How::Debug {
        go_steps(project, &[String::from("./...")], how, &mut steps);
    }
    if java(project) && how != How::Debug {
        java_steps(project, &s.testing.tests, &chosen, everything, how, &mut steps);
    }
    if cmake(project) && (everything && chosen.is_empty()) {
        // There is no list before the first build.
        ctest_steps(project, Vec::new(), how, &mut steps);
    }
    for (g, group) in s.testing.tests.groups.iter().enumerate() {
        let cases: Vec<usize> = chosen.iter().filter(|at| at.0 == g).map(|at| at.1).collect();
        if cases.is_empty() {
            continue;
        }
        match &group.kind {
            Kind::Extension(controller) => {
                let ids = cases.iter().map(|c| Value::from(group.cases[*c].id)).collect::<Vec<_>>();
                remote.push((*controller, ids));
            }
            Kind::Cargo { package, choice, .. } if how == How::Debug => {
                let package = if package.is_empty() { String::new() } else { format!(" -p {package}") };
                if choice == "--doc" {
                    return status(t("Examples in the documentation cannot be debugged"));
                }
                let build = format!("test --no-run{package} {choice}");
                steps.extend(RustBuildBackend::from_config(&s.config).cargo(project, TaskCategory::Build, &build).map(Step::Prepare));
                steps.push(Step::Debug((g, cases[0])));
            }
            Kind::Go { folder, .. } if how == How::Debug => {
                let place = go_tests::place(folder);
                let build = subsystem::linux_task(project, TaskCategory::Build, subsystem::GO_TOOL, &format!("test {place}"));
                if let Some(mut build) = build {
                    build.display_label = format!("Linux · go test -c {place}");
                    steps.push(Step::Prepare(build));
                    steps.push(Step::Debug((g, cases[0])));
                }
            }
            Kind::Go { folder, .. } if !everything => {
                let place = go_tests::place(folder);
                let chosen = go_tests::pattern(group, &cases).map(|p| format!("-run {p} {place}"));
                // A very long choice runs the whole package.
                let options: Vec<String> = chosen.into_iter().chain([place]).collect();
                go_steps(project, &options, how, &mut steps);
            }
            Kind::Go { .. } => {}
            Kind::Java { .. } if how == How::Debug => steps.push(Step::Debug((g, cases[0]))),
            Kind::Java { .. } => {}
            Kind::Cargo { .. } if !everything => cargo_steps(&s.config, project, test_list::cargo_arguments(group, &cases), how, &mut steps),
            Kind::Cargo { .. } => {}
            Kind::CTest | Kind::Driver if how == How::Debug => {
                build_steps(&mut steps);
                steps.push(Step::Debug((g, cases[0])));
            }
            Kind::CTest => {
                let names = if cases.len() == group.cases.len() { Vec::new() } else { cases.iter().map(|c| group.cases[*c].name()).collect() };
                ctest_steps(project, names, how, &mut steps);
            }
            Kind::Driver => {
                build_steps(&mut steps);
                steps.extend(driver_task(project, group, &cases).map(Step::Follow));
            }
        }
    }
    if steps.is_empty() && remote.is_empty() {
        return status(t(if chosen.is_empty() { "There are no tests to run" } else { "The path or the arguments are too long." }));
    }

    s.testing.follower = Follower::default();
    s.testing.follower.go = go(project).then(Default::default);
    let reported = java(project);
    s.testing.follower.reported = reported;
    s.testing.steps = steps;
    s.testing.started = true;
    let tests = &s.testing.tests;
    let names = chosen.iter().filter(|_| !everything).filter_map(|at| Some((tests.groups[at.0].kind.clone(), tests.case(*at)?.path.clone())));
    s.testing.chosen = names.collect();
    s.testing.broken = false;
    if how == How::Coverage {
        s.testing.coverage = Some(Coverage::default());
        refresh_lines();
    }
    for at in &chosen {
        if let Some(case) = s.testing.tests.case_mut(*at) {
            // Maven tells nothing before the end.
            case.state = if reported { State::Running } else { State::Waiting };
        }
    }
    if s.sidebar_view != VIEW && how != How::Debug {
        commands::switch_sidebar_view(VIEW);
    }
    s.output.clear();
    s.testing.remote = !remote.is_empty();
    if !remote.is_empty() {
        commands::save_all();
        let runs = remote.into_iter().map(|(controller, ids)| lsp::object(&[("controller", controller.into()), ("tests", Value::Array(ids))])).collect();
        let how = match how {
            How::Run => 1,
            How::Debug => 2,
            How::Coverage => 3,
        };
        extensions::send(vec![("anycode/testRun", lsp::object(&[("kind", how.into()), ("runs", Value::Array(runs))]))]);
        s.output.show_output();
    }
    next();
}

/// The first of these commands that is short enough.
fn cargo_steps(config: &super::config::Config, project: &Project, options: Vec<String>, how: How, steps: &mut Vec<Step>) {
    if how == How::Coverage {
        let Some(arguments) = options.first() else { return };
        // One report for all.
        if matches!(steps.last(), Some(Step::Read(_))) {
            steps.truncate(steps.len() - 2);
        }
        let count = steps.len();
        let clear = if count == 0 { format!("rm -rf {CARGO_FOLDER}/data\n") } else { String::new() };
        // The coverage script runs under sh. Keep configured Linux paths
        // literal, even if a directory name contains shell punctuation.
        let quote = |name: &str| format!("'{}'", name.replace('\'', "'\\''"));
        let cargo = quote(&config.cargo_path);
        let compiler = quote(&config.rustc_path);
        let script = format!(
            "{clear}export CARGO_TARGET_DIR={CARGO_FOLDER} RUSTFLAGS=\"$RUSTFLAGS -Cinstrument-coverage\"\n\
             export LLVM_PROFILE_FILE=\"$PWD/{CARGO_FOLDER}/data/%p-%m.profraw\"\n\
             exec env RUSTC={compiler} {cargo} {arguments}\n"
        );
        steps.extend(script_task(project, CARGO_FOLDER, &format!("test-{count}.sh"), &script, "cargo test").map(Step::Follow));
        steps.push(Step::Report);
        steps.push(Step::Read(Kind::Cargo { package: String::new(), source: String::new(), choice: String::new() }));
        return;
    }
    let task = options.iter().find_map(|o| RustBuildBackend::from_config(config).cargo(project, TaskCategory::Test, o));
    steps.extend(task.map(Step::Follow));
}

/// Tests of Go with the first of these choices that is short enough.
fn go_steps(project: &Project, options: &[String], how: How, steps: &mut Vec<Step>) {
    // Go would repeat old results otherwise.
    let mut start = String::from("test -v -count=1");
    if how == How::Coverage {
        let folder = path::join(&project.root, super::go::PROGRAMS);
        if !path::exists(&folder) {
            fs::mkdir(&folder);
        }
        start.push_str(&format!(" -coverprofile={}", super::go::PROFILE));
    }
    let task = options.iter().find_map(|o| subsystem::linux_task(project, TaskCategory::Test, "go", &format!("{start} {o}")));
    let Some(task) = task else { return };
    steps.push(Step::Follow(task));
    if how == How::Coverage {
        // The next package writes to the same file.
        steps.push(Step::Read(Kind::Go { package: String::new(), folder: String::new() }));
    }
}

/// All chosen tests in one run of Maven or Gradle.
fn java_steps(project: &Project, tests: &Tests, chosen: &[Place], everything: bool, how: How, steps: &mut Vec<Step>) {
    let task = if how == How::Coverage { "cover" } else { "test" };
    let mut arguments = String::from(task);
    if !everything {
        let groups = tests.groups.iter().enumerate().map(|(g, group)| {
            (group, chosen.iter().filter(|at| at.0 == g).map(|at| at.1).collect::<Vec<_>>())
        });
        let groups: Vec<_> = groups.filter(|(group, cases)| matches!(group.kind, Kind::Java { .. }) && !cases.is_empty()).collect();
        if groups.is_empty() {
            return;
        }
        let groups: Vec<_> = groups.iter().map(|(group, cases)| (*group, &cases[..])).collect();
        // A very long choice runs everything.
        if let Some(option) = java_tests::option(&groups) {
            arguments = format!("{task} {option}");
        }
    }
    let start = if super::gradle::is_android(&project.root) { "android " } else { "" };
    let command = format!("{start}{arguments}");
    let Some(mut task) = subsystem::linux_task(project, TaskCategory::Test, super::java::TOOL, &command) else { return };
    task.display_label = format!("Linux · {} {}", super::java::builder_of(&project.root).command, arguments.replacen("cover", "test", 1));
    steps.push(Step::Follow(task));
    steps.push(Step::Results);
    if how == How::Coverage {
        steps.push(Step::Read(Kind::Java { module: String::new(), class: String::new() }));
    }
}

/// Reads what the build wrote about the tests. Tells how many ran.
fn java_results() -> usize {
    let s = app();
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else { return 0 };
    let modules = super::java::modules(&root, &read);
    let place = |class: &str, file: &str| super::java::file_of(&root, &modules, class, file, &path::exists);
    let mut count = 0;
    for module in &modules {
        let folder = path::join(&path::join(&root, module), super::java::builder_of(&root).reports);
        for (name, _) in super::java::list(&folder) {
            if name.starts_with("TEST-") && name.ends_with(".xml") {
                let text = read(&path::join(&folder, &name)).unwrap_or_default();
                count += java_tests::report(&mut s.testing.tests, module, &text, &place);
            }
        }
    }
    count
}

fn build_steps(steps: &mut Vec<Step>) {
    let Some(build) = app().task_mgr.selected_build().cloned() else { return };
    if let Some(first) = &build.before {
        steps.push(Step::Prepare((**first).clone()));
    }
    steps.push(Step::Prepare(Task { before: None, ..build }));
}

fn ctest_steps(project: &Project, names: Vec<String>, how: How, steps: &mut Vec<Step>) {
    if how != How::Coverage {
        build_steps(steps);
        steps.push(Step::CTest(names));
        return;
    }
    let group = app().testing.tests.groups.iter().find(|g| g.kind == Kind::CTest);
    let arguments = group.and_then(|g| test_list::ctest_arguments(CMAKE_FOLDER, g, &numbers(g, &names)).into_iter().next());
    let arguments = arguments.unwrap_or_else(|| format!("--test-dir {CMAKE_FOLDER} --output-on-failure"));
    let script = format!(
        "cmake -S . -B {CMAKE_FOLDER} -DCMAKE_BUILD_TYPE=Debug -DCMAKE_C_FLAGS=--coverage -DCMAKE_CXX_FLAGS=--coverage || exit 1\n\
         cmake --build {CMAKE_FOLDER} || exit 1\n\
         find {CMAKE_FOLDER} -name '*.gcda' -delete\n\
         ctest {arguments}\n\
         result=$?\n\
         find {CMAKE_FOLDER} -name '*.gcda' -exec gcov -t -r -s \"$PWD\" {{}} + > {CMAKE_FOLDER}/report.txt\n\
         exit $result\n"
    );
    steps.extend(script_task(project, CMAKE_FOLDER, "test.sh", &script, "ctest").map(Step::Follow));
    steps.push(Step::Read(Kind::CTest));
}

/// The driver and its test program in a virtual machine.
fn driver_task(project: &Project, group: &Group, chosen: &[usize]) -> Option<Task> {
    /// The kernel takes 256 bytes, with the name of the command.
    const MOST: usize = 235;
    let name = project.driver.as_deref()?;
    let start = format!("driver {} - ", driver_project::module(&project.root, name));
    let options = test_list::driver_arguments(group, chosen);
    let option = options.iter().find(|o| start.len() + o.len() <= MOST)?;
    let mut task = Task::new("Test Driver", TaskCategory::Test, driver_project::TESTER, &format!("{start}{option}"), &project.root);
    task.display_label = format!("avm driver ./build/{name}.mod {option}");
    Some(task)
}

/// A crash of the test program or system, whose place was looked up later.
pub fn crashed_at(file: &str, line: u32, message: &str) {
    let testing = &mut app().testing;
    let cases = testing.tests.groups.iter_mut().filter(|g| g.kind == Kind::Driver).flat_map(|g| &mut g.cases);
    if let Some(case) = cases.filter(|c| c.state == State::Failed && c.failed_at.is_none()).last() {
        case.failed_at = Some((file.into(), line));
        case.message = message.into();
        show();
    }
}

/// Where these tests stand now. No names mean all.
fn numbers(group: &Group, names: &[String]) -> Vec<usize> {
    (0..group.cases.len()).filter(|i| names.is_empty() || names.contains(&group.cases[*i].name())).collect()
}

/// A command that is too long for a single line.
fn script_task(project: &Project, folder: &str, name: &str, script: &str, label: &str) -> Option<Task> {
    let mut place = project.root.clone();
    for part in folder.split('/') {
        place = path::join(&place, part);
        if !path::exists(&place) {
            fs::mkdir(&place);
        }
    }
    fs::write_bytes(&path::join(&place, name), script.as_bytes()).ok()?;
    let mut task = subsystem::linux_task(project, TaskCategory::Test, "sh", &format!("{folder}/{name}"))?;
    task.display_label = format!("Linux · {label}");
    Some(task)
}

/// Starts what comes next, or ends the run.
fn next() {
    let s = app();
    while !s.testing.steps.is_empty() {
        let Some(project) = s.current_project.as_ref() else { break };
        let (task, follow) = match s.testing.steps.remove(0) {
            Step::Prepare(task) => (Some(task), false),
            Step::Follow(task) => (Some(task), true),
            Step::CTest(names) => {
                s.testing.tests.replace(|k| *k == Kind::CTest, ctest(project).into_iter().collect());
                let Some(group) = s.testing.tests.groups.iter_mut().find(|g| g.kind == Kind::CTest) else {
                    status(t("The build made no tests. CMake needs enable_testing() and add_test()."));
                    break;
                };
                let chosen = numbers(group, &names);
                for at in &chosen {
                    group.cases[*at].state = State::Waiting;
                }
                let options = test_list::ctest_arguments("build", group, &chosen);
                (options.iter().find_map(|o| subsystem::linux_task(project, TaskCategory::Test, "ctest", o)), true)
            }
            Step::Report => (report(project, &s.testing.follower.programs), false),
            Step::Results => continue,
            Step::Read(kind) => {
                read_report(&kind);
                continue;
            }
            Step::Debug(at) => {
                s.testing.started = false;
                debug(at);
                break;
            }
        };
        let Some(task) = task else { continue };
        s.testing.current = Some(follow);
        if commands::execute_step(&task) {
            show();
            return;
        }
        break;
    }
    s.testing.steps.clear();
    s.testing.current = None;
    if !s.testing.remote {
        finish();
    }
}

/// Output of a program that anyOS Studio started.
pub fn output(text: &str) {
    let testing = &mut app().testing;
    if testing.current == Some(true) {
        testing.follower.text(&mut testing.tests, text);
        show();
    }
}

/// The program ended. False if it was not one of ours.
pub fn step_ended(code: u32) -> bool {
    let testing = &mut app().testing;
    let Some(follow) = testing.current.take() else { return false };
    if follow && matches!(testing.steps.first(), Some(Step::Results)) {
        testing.steps.remove(0);
        testing.follower.results += java_results();
    }
    if follow {
        testing.follower.end(&mut testing.tests);
    }
    let begun = testing.follower.results > 0 || !testing.follower.programs.is_empty();
    testing.broken |= follow && code != 0 && testing.tests.count(State::Failed) == 0;
    // Failing tests are no reason to stop, but a failing compiler is.
    if code != 0 && !(follow && begun) {
        testing.steps.clear();
        testing.tests.settle();
        testing.started = false;
        status(t("The tests could not be built"));
    }
    next();
    true
}

/// Ends a run of tests. Tells whether there was one.
pub fn stop() -> bool {
    let testing = &mut app().testing;
    if !testing.running() {
        return false;
    }
    if testing.remote {
        extensions::send(vec![("anycode/testStop", lsp::object(&[]))]);
    }
    testing.steps.clear();
    testing.current = None;
    testing.remote = false;
    testing.started = false;
    testing.tests.settle();
    show();
    true
}

/// The host of the extensions ended.
pub fn host_ended() {
    let testing = &mut app().testing;
    testing.tests.replace(|k| matches!(k, Kind::Extension(_)), Vec::new());
    if core::mem::take(&mut testing.remote) && testing.current.is_none() {
        finish();
    }
    show();
}

fn finish() {
    let s = app();
    s.testing.tests.settle();
    if core::mem::take(&mut s.testing.started) {
        let chosen = core::mem::take(&mut s.testing.chosen);
        // Older results of other tests are not news.
        let ran = |at: Place, case: &Case| {
            let kind = &s.testing.tests.groups[at.0].kind;
            chosen.is_empty() || chosen.iter().any(|(k, path)| k == kind && case.path.starts_with(path))
        };
        let failed = s.testing.tests.places().filter(|(at, c)| !c.holds && c.state == State::Failed && ran(*at, c)).count();
        status(&match failed {
            0 if s.testing.broken => String::from(t("A test program ended early. The output shows why.")),
            0 => String::from(t("All tests that ran passed")),
            1 => String::from(t("One test failed")),
            _ => tf("{} tests failed", &[&failed]),
        });
    }
    // Files may have changed meanwhile.
    look();
    refresh_lines();
    commands::update_action_state();
}

// ── Debugging ──────────────────────────────────────────────────

fn debug(at: Place) {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let group = &s.testing.tests.groups[at.0];
    let Some(case) = group.cases.get(at.1) else { return };
    let (program, arguments, folder) = match &group.kind {
        Kind::Cargo { package, source, .. } => {
            // "  Executable unittests src/lib.rs (target/debug/deps/x-1)"
            let built = s.build_output_buffer.lines().filter_map(|l| l.trim_start().strip_prefix("Executable ")?.strip_suffix(')')?.rsplit_once(" ("));
            let Some((_, program)) = built.filter(|(name, _)| name.ends_with(source.as_str())).last() else {
                return status(t("No program found to debug"));
            };
            let ignored = if case.ignored { "--include-ignored " } else { "" };
            let folder = packages(project).into_iter().find(|p| p.name == *package).map_or(project.root.clone(), |p| p.root);
            let program = if program.starts_with('/') { native(program) } else { path::join(&project.root, program) };
            (program, format!("{ignored}--exact {} --nocapture --test-threads=1", case.name()), folder)
        }
        Kind::Go { folder, .. } => {
            let choice = go_tests::pattern(group, &[at.1]).unwrap_or_default();
            (path::join(&project.root, super::go::DEBUG_TEST), format!("-test.v -test.run={choice}"), path::join(&project.root, folder))
        }
        Kind::Java { module, .. } => {
            let choice = java_tests::choice(group, &[at.1]).unwrap_or_default();
            return java_debug::launch_test(module, &choice, &case.name());
        }
        Kind::Driver => {
            let module = driver_project::module(&project.root, project.driver.as_deref().unwrap_or_default());
            let name = case.name();
            return debugging::launch_driver_test(&module, &name);
        }
        _ => {
            let Some((program, arguments)) = case.command.split_first() else { return };
            (native(program), arguments.join(" "), path::join(&project.root, "build"))
        }
    };
    debugging::launch_test(&program, &arguments, &folder);
}

// ── Coverage ───────────────────────────────────────────────────

fn report(project: &Project, programs: &[String]) -> Option<Task> {
    let (first, rest) = programs.split_first()?;
    let quoted = |p: &str| format!("'{}'", p.replace('\'', "'\\''"));
    let rest: String = rest.iter().map(|p| format!(" --object {}", quoted(p))).collect();
    let script = format!(
        "export LD_LIBRARY_PATH=/opt/rust/lib\n\
         tools={}/bin\n\
         $tools/llvm-profdata merge -sparse {CARGO_FOLDER}/data/*.profraw -o {CARGO_FOLDER}/all.profdata || exit 1\n\
         exec $tools/llvm-cov export --format=lcov --instr-profile={CARGO_FOLDER}/all.profdata {}{rest} > {CARGO_FOLDER}/report.txt\n",
        workloads::COVERAGE_TOOLS,
        quoted(first),
    );
    script_task(project, CARGO_FOLDER, "report.sh", &script, "llvm-cov")
}

fn read_report(kind: &Kind) {
    let s = app();
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else { return };
    let coverage = s.testing.coverage.get_or_insert_with(Coverage::default);
    // Only sources of the project, not what a build made.
    let own = |rel: &str| (!rel.starts_with("target/") && !rel.starts_with("build/")).then(|| path::join(&root, rel));
    if *kind == Kind::CTest {
        let text = read(&format!("{root}/{CMAKE_FOLDER}/report.txt")).unwrap_or_default();
        coverage.read_gcov(&text, &|f| if f.starts_with('/') { None } else { own(f) });
    } else if matches!(kind, Kind::Java { .. }) {
        for module in super::java::modules(&root, &read) {
            let folder = path::join(&root, &module);
            let text = read(&path::join(&folder, super::java::builder_of(&root).profile)).unwrap_or_default();
            coverage.read_jacoco(&text, &|f| Some(path::join(&folder, &format!("{}/{f}", super::java::SOURCES))).filter(|f| path::exists(f)));
        }
    } else if matches!(kind, Kind::Go { .. }) {
        let module = read(&path::join(&root, super::go::MANIFEST)).unwrap_or_default();
        let inside = super::go::module(&module).map(|m| format!("{m}/")).unwrap_or_default();
        let file = path::join(&root, super::go::PROFILE);
        coverage.read_go(&read(&file).unwrap_or_default(), &|f| own(f.strip_prefix(&inside)?));
        fs::unlink(&file);
    } else {
        let inside = workspace::relative(&root, workspace::LINUX).map(|r| format!("{r}/")).unwrap_or_default();
        let text = read(&format!("{root}/{CARGO_FOLDER}/report.txt")).unwrap_or_default();
        coverage.read_lcov(&text, &|f| own(f.strip_prefix(&inside)?));
    }
    if coverage.files.is_empty() {
        s.output.append_line(t("There is no coverage to show."));
    }
}

pub fn forget_coverage() {
    app().testing.coverage = None;
    show();
    refresh_lines();
}

/// The lines moved, so the colours would be wrong.
pub fn edited(index: usize) {
    let s = app();
    let Some(file) = s.file_mgr.files.get(index) else { return };
    if s.testing.coverage.as_mut().is_some_and(|c| c.files.remove(&file.path).is_some()) {
        refresh_lines();
        show();
    }
}

/// Colours the lines of all open files.
pub fn refresh_lines() {
    let s = app();
    for (files, view) in [(&s.file_mgr, &s.editor_view), (&s.side_file_mgr, &s.side_editor_view)] {
        for index in 0..files.files.len() {
            let Some(editor) = view.editor_widget(index) else { continue };
            editor.clear_highlights();
            let Some(lines) = s.testing.coverage.as_ref().and_then(|c| c.files.get(&files.files[index].path)) else { continue };
            let tc = libanyui_client::theme::colors();
            for (line, count) in lines {
                let color = if *count > 0 { tc.success } else { tc.destructive };
                editor.highlight_line(line.saturating_sub(1), color & 0x00FF_FFFF | 0x2600_0000);
            }
        }
    }
}

/// Files with their share, the least covered first.
pub fn covered(coverage: &Coverage) -> Vec<(&str, Share)> {
    let mut files: Vec<(&str, Share)> = coverage.files.iter().map(|(f, l)| (f.as_str(), Share::of(l))).collect();
    files.sort_by_key(|f| f.1.percent());
    files
}

// ── Places ─────────────────────────────────────────────────────

/// Shows the source of a test, or where it failed.
pub fn open(at: Place, failure: bool) {
    let s = app();
    let Some(case) = s.testing.tests.case(at) else { return };
    let (file, line) = match &case.failed_at {
        Some((file, line)) if failure => (file.clone(), *line),
        _ => (case.file.clone(), case.line),
    };
    let root = s.current_project.as_ref().map_or("", |p| p.root.as_str());
    // Panics name files as the compiler got them.
    let file = match &file {
        f if f.starts_with('/') && path::exists(f) => file,
        f if f.starts_with('/') => native(f),
        f => path::join(root, f),
    };
    if line == 0 || !path::exists(&file) {
        return status(t("The source of this test is unknown"));
    }
    assist::open_at(&file, Position { line: line - 1, column: 0 });
}

// ── Extensions ─────────────────────────────────────────────────

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[][..], |a| &a[..])
}

fn number(v: &Value) -> u32 {
    v.as_i64().unwrap_or(0) as u32
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// A message of the extension host.
pub fn told(method: &str, params: &Value) {
    let s = app();
    let testing = &mut s.testing;
    match method {
        "anycode/tests" => {
            testing.covers = list(&params["controllers"]).iter().any(|c| c["covers"].as_bool() == Some(true) && !list(&c["tests"]).is_empty());
            let groups = list(&params["controllers"]).iter().map(|c| {
                let mut above: Vec<String> = Vec::new();
                let cases = list(&c["tests"]).iter().map(|item| {
                    above.truncate(number(&item["depth"]) as usize);
                    above.push(String::from(text(&item["label"])));
                    let file = text(&item["file"]);
                    let file = if file.is_empty() { String::new() } else { native(file) };
                    let mut case = Case::new(above.clone(), &file, number(&item["line"]));
                    case.id = number(&item["id"]);
                    case
                });
                let mut cases: Vec<Case> = cases.collect();
                for i in 1..cases.len() {
                    cases[i - 1].holds = cases[i].path.len() > cases[i - 1].path.len();
                }
                Group { title: String::from(text(&c["label"])), kind: Kind::Extension(number(&c["id"])), cases }
            });
            let groups = groups.filter(|g| !g.cases.is_empty()).collect();
            testing.tests.replace(|k| matches!(k, Kind::Extension(_)), groups);
        }
        "anycode/testStates" => {
            for item in list(&params["tests"]) {
                let (controller, id) = (number(&params["controller"]), number(&item["id"]));
                let group = testing.tests.groups.iter_mut().find(|g| g.kind == Kind::Extension(controller));
                let Some(case) = group.and_then(|g| g.cases.iter_mut().find(|c| c.id == id)) else { continue };
                case.state = match text(&item["state"]) {
                    "waiting" => State::Waiting,
                    "running" => State::Running,
                    "passed" => State::Passed,
                    "failed" => State::Failed,
                    "new" => State::New,
                    _ => State::Skipped,
                };
                case.millis = item["millis"].as_i64().map(|n| n as u32);
                case.message = String::from(text(&item["message"]));
                let of = &item["values"];
                case.values = of["left"].as_str().zip(of["right"].as_str()).map(|(left, right)| Values {
                    left: left.into(),
                    right: right.into(),
                    expected: of["expected"].as_bool().unwrap_or(false),
                });
                let file = text(&item["file"]);
                case.failed_at = (!file.is_empty()).then(|| (native(file), number(&item["line"])));
            }
        }
        "anycode/testCoverage" => {
            let coverage = testing.coverage.get_or_insert_with(Coverage::default);
            for file in list(&params["files"]) {
                let name = native(text(&file["file"]));
                for pair in list(&file["lines"]).chunks_exact(2) {
                    coverage.add(&name, number(&pair[0]), number(&pair[1]).into());
                }
            }
        }
        "anycode/testOutput" => return s.output.append(text(&params["text"])),
        "anycode/testEnd" => {
            let problem = text(&params["problem"]);
            if !problem.is_empty() {
                testing.started = false;
                status(t(problem));
            }
            if core::mem::take(&mut testing.remote) && testing.current.is_none() {
                return finish();
            }
        }
        _ => return,
    }
    show();
}
