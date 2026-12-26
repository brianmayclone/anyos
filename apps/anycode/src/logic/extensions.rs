//! Extensions made for VS Code. They run in the Linux environment, in a host of
//! our own which talks to anyOS Studio like a language server. The catalogue is
//! open-vsx.org.
use alloc::{format, string::String, vec::Vec};
use anyos_std::fs;
use anyos_std::i18n::{t, tf};
use anyos_std::json::Value;
use libanyui_client as anyui;

use super::debug_engine::Remote;
use super::gdb::Breakpoint;
use super::language_server::Kind;
use super::linux_tool::{self, LinuxTool};
use super::lsp;
use super::workspace::LINUX;
use super::{assist, commands, debugger, debugging, installer, workspace::NODE};
use crate::app;
use crate::ui::editor_view::{self, Theme};
use crate::ui::notice;
use crate::util::path;

const CATALOG: &str = "https://open-vsx.org/extension";
/// How much output of one extension is kept.
const LOG: usize = 64 * 1024;

/// Name and text of every file of the extension host.
const HOST: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/extension_host.rs"));

/// One extension of the catalogue or of the installed ones.
#[derive(Clone, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub publisher: String,
    pub about: String,
    pub version: String,
    pub downloads: u64,
    /// A picture as a native path.
    pub icon: String,
}

/// Something a debugger can start: the open file or an entry of the project.
#[derive(Clone)]
pub struct Profile {
    pub name: String,
    pub detail: String,
}

#[derive(Clone, PartialEq)]
enum Task {
    List,
    Search(String),
    Install(String),
    Remove(String),
}

struct Job {
    task: Task,
    tool: LinuxTool,
    pending: Vec<u8>,
    entries: Vec<Entry>,
    /// Set by the last message, true if everything went well.
    done: Option<bool>,
    message: String,
    /// All results are there, only pictures follow.
    shown: bool,
}

#[derive(Default)]
pub struct Extensions {
    pub installed: Vec<Entry>,
    pub found: Vec<Entry>,
    /// What `found` belongs to.
    pub query: String,
    /// Shown above the list, such as a missing network.
    pub note: String,
    /// The names of commands which extensions have added.
    commands: Vec<String>,
    /// Extensions that wait until the user trusts the project.
    waiting: Vec<String>,
    /// What debuggers of extensions can start now.
    pub debuggers: Vec<Profile>,
    logs: Vec<(String, String)>,
    /// The one that the output view shows.
    pub shown: String,
    job: Option<Job>,
    next: Vec<Task>,
    /// Done, but the list of installed ones is still the old one.
    settling: Vec<Task>,
    listed: bool,
    /// The host also runs without extensions, for our own debugger.
    debugs: bool,
    percent: u32,
    timer: u32,
    words: String,
    /// Ticks until the typed words are looked up.
    typed: u32,
}

fn state() -> &'static mut Extensions {
    &mut app().extensions
}

fn home() -> String {
    format!("{}/.anycode", linux_tool::user_home())
}

fn native_home() -> String {
    format!("{LINUX}{}", home())
}

/// Whether the environment for extensions is installed.
pub fn available() -> bool {
    path::exists(&format!("{LINUX}{NODE}")) && path::exists("/System/bin/lxe")
}

fn make_folder(folder: &str) -> bool {
    for (at, _) in folder.match_indices('/').filter(|m| m.0 > LINUX.len()).chain([(folder.len(), "")]) {
        if !path::exists(&folder[..at]) {
            fs::mkdir(&folder[..at]);
        }
    }
    path::is_directory(folder)
}

/// Puts our own scripts where Linux programs can read them.
fn prepare() -> bool {
    let folder = format!("{}/host", native_home());
    // Installed extensions show that programs of the user start.
    if !any_installed() && !linux_tool::home_ready() || !make_folder(&folder) {
        return false;
    }
    HOST.iter().all(|(name, text)| {
        let file = format!("{folder}/{name}");
        fs::read_to_string(&file).is_ok_and(|old| old == *text)
            || fs::write_bytes(&file, text.as_bytes()).is_ok()
    })
}

/// The Node.js for our own scripts, if it is installed.
pub fn node() -> Option<&'static str> {
    available().then_some(NODE)
}

/// The path of one of our scripts for Linux programs.
pub fn script(name: &str) -> Option<String> {
    prepare().then(|| format!("{}/host/{name}", home()))
}

fn any_installed() -> bool {
    fs::read_dir(&format!("{}/extensions", native_home()))
        .is_ok_and(|mut list| list.any(|e| e.is_dir() && !e.name.starts_with('.')))
}

/// Program and arguments of the host. The project follows. None when there is
/// nothing to run.
pub fn host() -> Option<String> {
    let node = node()?;
    ((state().debugs || any_installed()) && prepare())
        .then(|| format!("{node} {0}/host/host.js {0}", home()))
}

/// Starts the host for our own debuggers and the tests of Node.js, if it does not run yet.
pub fn prepare_debugger() -> bool {
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return false };
    s.extensions.debugs = true;
    let runs = s.assist.servers.ensure_extensions(&project.root);
    if runs {
        assist::hurry();
    }
    runs
}

pub fn options(trusted: bool) -> Value {
    lsp::object(&[
        ("trusted", Value::Bool(trusted)),
        ("locale", anyos_std::i18n::lang().into()),
        ("dark", Value::Bool(!anyui::theme::is_light())),
    ])
}

/// The system changed between light and dark.
pub fn appearance_changed() {
    editor_view::recolor();
    app().terminals.recolor();
    super::profiling::show();
    send(alloc::vec![("anycode/appearance", lsp::object(&[("dark", Value::Bool(!anyui::theme::is_light()))]))]);
}

// ── Trust ──

pub fn trusted(root: &str) -> bool {
    app().config.trusted_projects.iter().any(|p| p == root)
}

/// Whether extensions wait for the user.
pub fn wants_trust() -> bool {
    !state().waiting.is_empty()
}

pub fn trust() {
    let s = app();
    let Some(root) = s.current_project.as_ref().map(|p| p.root.clone()) else {
        return;
    };
    if !trusted(&root) {
        s.config.trusted_projects.push(root);
        s.config.save_layout();
    }
    s.extensions.waiting.clear();
    if let Some(host) = s.assist.servers.of(Kind::Extensions) {
        host.client.tell("anycode/trusted", lsp::object(&[]));
        host.flush();
    }
    notice::remove(TRUST);
    s.extensions_panel.update();
}

const TRUST: &str = "trust";

// ── Jobs ──

/// The view was opened.
pub fn show() {
    let s = state();
    if available() && !s.listed {
        s.listed = true;
        queue(Task::List);
        queue(Task::Search(String::new()));
    }
    app().extensions_panel.update();
}

/// Looks up what the user types, a moment after the last key.
pub fn typed(words: &str) {
    let s = state();
    if available() && s.words != words {
        s.words = String::from(words);
        s.typed = 8;
        watch();
    }
}

pub fn install(id: &str) {
    queue(Task::Install(String::from(id)));
    app().extensions_panel.refresh();
}

/// Installs a file from the disk of the user.
pub fn install_file() {
    if !available() {
        crate::ui::workloads_dialog::offer(super::workloads::EXTENSIONS);
        return;
    }
    let Some(file) = anyui::FileDialog::open_file() else {
        return;
    };
    if !file.to_ascii_lowercase().ends_with(".vsix") {
        app().status.set_analysis_status(t("Choose a file with the ending .vsix"));
        return;
    }
    // Linux programs do not see every folder, and names may have blanks.
    let copy = format!("{}/file.vsix", native_home());
    make_folder(&native_home());
    let copied = fs::read_to_vec(&file).is_ok_and(|data| fs::write_bytes(&copy, &data).is_ok());
    if copied {
        let title = tf("Install {}?", &[&path::basename(&file)]);
        ask(&title, "", move || install(&format!("{}/file.vsix", home())));
    } else {
        app().status.set_analysis_status(t("The file could not be read"));
    }
}

/// Extensions are programs, so the user confirms every one.
pub fn ask(title: &str, publisher: &str, done: impl Fn() + 'static) {
    if !app().config.allow_extensions {
        app().status.set_analysis_status(t("This computer does not allow new extensions."));
        return;
    }
    let risk = t("It can read and change your Linux files.");
    let detail = match publisher.is_empty() {
        true => String::from(risk),
        false => format!("{} {risk}", tf("From {}.", &[&publisher])),
    };
    crate::ui::confirm_dialog::ask(
        t("Install Extension"),
        title,
        &detail,
        t("Install"),
        done,
    );
}

pub fn remove(id: &str) {
    queue(Task::Remove(String::from(id)));
    app().extensions_panel.refresh();
}

/// What happens with an extension: percent while it is installed, None if
/// nothing does.
pub fn progress(id: &str) -> Option<Option<u32>> {
    let s = state();
    let about = |task: &Task| matches!(task, Task::Install(i) | Task::Remove(i) if i == id);
    match &s.job {
        Some(job) if job.task == Task::Install(String::from(id)) => Some(Some(s.percent)),
        Some(job) if about(&job.task) => Some(None),
        _ if s.settling.iter().any(about) => Some(Some(100)),
        _ => s.next.iter().any(about).then_some(None),
    }
}

pub fn searching() -> bool {
    let s = state();
    s.typed > 0
        || s.next.iter().chain(s.job.as_ref().map(|j| &j.task)).any(|t| matches!(t, Task::Search(_)))
}

fn queue(task: Task) {
    let s = state();
    if let Task::Search(_) = task {
        // Only the latest words matter.
        s.next.retain(|t| !matches!(t, Task::Search(_)));
        if s.job.as_ref().is_some_and(|j| matches!(j.task, Task::Search(_))) {
            if let Some(job) = s.job.take() {
                job.tool.kill();
            }
        }
    }
    if !s.next.contains(&task) {
        s.next.push(task);
    }
    watch();
}

fn watch() {
    let s = state();
    if s.timer == 0 {
        s.timer = anyui::set_timer(50, tick);
    }
}

/// Arguments of programs are split at blanks.
fn encoded(words: &str) -> String {
    let mut out = String::new();
    for b in words.trim().bytes().take(60) {
        if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn begin(task: Task) {
    let request = match &task {
        Task::List => String::from("list"),
        Task::Search(words) => format!("search {}", encoded(words)),
        Task::Install(id) => format!("install {id}"),
        Task::Remove(id) => format!("remove {id}"),
    };
    let tool = prepare()
        .then(|| {
            LinuxTool::start(
                "extensions",
                &format!("run --user {NODE} {0}/host/catalog.js {0} {request}", home()),
            )
        })
        .flatten();
    let s = state();
    s.percent = 0;
    match tool {
        Some(tool) => {
            s.job = Some(Job {
                task,
                tool,
                pending: Vec::new(),
                entries: Vec::new(),
                done: None,
                message: String::new(),
                shown: false,
            })
        }
        None => s.note = String::from(t("The Linux environment could not be started.")),
    }
}

fn tick() {
    let s = state();
    if s.typed > 0 {
        s.typed -= 1;
        if s.typed == 0 {
            queue(Task::Search(s.words.clone()));
        }
    }
    if let Some(job) = &mut s.job {
        // Look at the state first, so that the last lines are not lost.
        let ended = job.tool.ended();
        let data = job.tool.read();
        job.pending.extend_from_slice(&data);
        let before = s.percent;
        while let Some(end) = job.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = job.pending.drain(..=end).collect();
            if let Ok(message) = Value::parse(String::from_utf8_lossy(&line).trim()) {
                read(job, &message, &mut s.percent);
            }
        }
        if ended && data.is_empty() {
            if let Some(job) = s.job.take() {
                finish(job);
            }
        } else if core::mem::take(&mut job.shown) {
            if let Task::Search(words) = &job.task {
                s.found = job.entries.clone();
                s.query = words.clone();
                s.note.clear();
            }
            app().extensions_panel.update();
        } else if s.percent != before {
            app().extensions_panel.refresh();
        }
        return;
    }
    // Changes to the Linux environment need it for themselves.
    if installer::installing() {
        return;
    }
    if !s.next.is_empty() {
        let task = s.next.remove(0);
        begin(task);
        app().extensions_panel.refresh();
    } else if s.typed == 0 {
        anyui::kill_timer(s.timer);
        s.timer = 0;
    }
}

fn read(job: &mut Job, message: &Value, percent: &mut u32) {
    let text = |key: &str| String::from(message[key].as_str().unwrap_or(""));
    if let Some(progress) = message["progress"].as_array() {
        let number = |v: &Value| v.as_i64().unwrap_or(0).max(0) as u64;
        if let [now, total] = &progress[..] {
            *percent = (number(now) * 100 / number(total).max(1)).min(100) as u32;
        }
    } else if !message["id"].is_null() {
        let icon = text("icon");
        job.entries.push(Entry {
            id: text("id"),
            title: text("title"),
            publisher: text("publisher"),
            about: text("about"),
            version: text("version"),
            downloads: message["downloads"].as_i64().unwrap_or(0).max(0) as u64,
            icon: if icon.is_empty() { icon } else { format!("{LINUX}{icon}") },
        });
    } else if let Some(id) = message["picture"].as_str() {
        if let Some(entry) = job.entries.iter_mut().find(|e| e.id == id) {
            entry.icon = format!("{LINUX}{}", text("file"));
        }
    } else if message["shown"].as_bool() == Some(true) {
        job.shown = true;
    } else if message["done"].as_bool() == Some(true) {
        job.done = Some(true);
    } else if !message["failed"].is_null() {
        job.done = Some(false);
        job.message = match message["failed"].as_str() {
            Some("network") => String::from(t("The catalogue cannot be reached. Please check the network connection.")),
            Some("space") => String::from(t("There is not enough space on the disk.")),
            _ => text("message"),
        };
    }
}

fn finish(job: Job) {
    let s = app();
    let good = job.done == Some(true);
    let state = &mut s.extensions;
    state.note.clear();
    if !good {
        state.note = match job.message.is_empty() {
            true => String::from(t("The Linux environment has ended unexpectedly.")),
            false => job.message,
        };
    }
    if job.task == Task::List {
        state.settling.clear();
    }
    match job.task {
        Task::List if good => {
            state.installed = job.entries;
            if state.installed.is_empty() {
                editor_view::set_theme(None);
            }
        }
        Task::Search(words) if good => {
            state.found = job.entries;
            state.query = words;
        }
        // A later look at the view tries again.
        Task::List | Task::Search(_) => state.listed = false,
        Task::Install(_) | Task::Remove(_) => {
            if good {
                state.settling.push(job.task);
                queue(Task::List);
                assist::restart_extensions();
            } else {
                s.status.set_analysis_status(&s.extensions.note);
            }
        }
    }
    s.extensions_panel.update();
}

// ── What extensions show and ask ──

/// The host has ended or will start again.
pub fn ended() {
    let s = app();
    s.extensions.commands.clear();
    s.extensions.waiting.clear();
    s.command_palette.set_extension_commands(Vec::new());
    s.status.clear_items();
    notice::remove(TRUST);
    s.extensions.debuggers.clear();
    s.extensions.debugs = false;
    super::webviews::ended();
    s.views_panel.set_views(&Value::Null);
    s.activity_bar.offer_views(false);
    debugging::host_ended();
    super::testing::host_ended();
    s.terminals.host_ended();
}

/// How the extensions call a file. None while they do not run.
pub fn uri_of(path: &str) -> Option<String> {
    app().assist.servers.of(Kind::Extensions).map(|host| host.client.uri(path))
}

pub fn path_of(uri: &str) -> Option<String> {
    app().assist.servers.of(Kind::Extensions)?.client.native(uri)
}

/// Messages for the host, which starts soon if it does not run yet.
pub fn send(messages: Vec<(&'static str, Value)>) {
    if messages.is_empty() {
        return;
    }
    if let Some(host) = app().assist.servers.of(Kind::Extensions) {
        for (method, params) in messages {
            host.client.tell(method, params);
        }
        host.flush();
        assist::hurry();
    }
}

/// Starts a debugger. Its state comes with the number `run`.
pub fn debug(run: u32, name: &str, configuration: Value, begin: debugging::Begin, breakpoints: &[Breakpoint], watches: &[String]) {
    let watches = watches.iter().map(|w| w.as_str().into()).collect();
    let params = lsp::object(&[
        ("run", run.into()),
        ("name", name.into()),
        ("configuration", configuration),
        ("stopAtStart", Value::Bool(begin == debugging::Begin::StopAtMain)),
        ("plain", Value::Bool(begin == debugging::Begin::Plain)),
        ("breakpoints", Remote::breakpoints(LINUX, breakpoints)),
        ("functions", Remote::functions(breakpoints)),
        ("watches", Value::Array(watches)),
        ("everyException", Value::Bool(app().config.every_exception)),
    ]);
    send(alloc::vec![("anycode/debugStart", params)]);
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

pub fn told(method: &str, params: &Value) {
    let s = app();
    match method {
        "anycode/commands" => {
            let mut names = Vec::new();
            let mut labels = Vec::new();
            for c in params["commands"].as_array().map_or(&[][..], |a| &a[..]) {
                names.push(String::from(text(&c["command"])));
                labels.push((String::from(text(&c["title"])), String::from(text(&c["category"]))));
            }
            s.extensions.commands = names;
            s.command_palette.set_extension_commands(labels);
        }
        "anycode/status" => s.status.set_item(
            text(&params["id"]),
            text(&params["text"]),
            text(&params["tooltip"]),
        ),
        "anycode/views" => {
            let any = s.views_panel.set_views(params);
            s.activity_bar.offer_views(any);
            if !any && s.sidebar_view == 7 {
                commands::switch_sidebar_view(6);
            }
        }
        "anycode/viewRows" => s.views_panel.set_rows(params),
        "anycode/editors" => super::webviews::told(method, params),
        "anycode/scroll" => {
            let s = app();
            let file = path_of(params["uri"].as_str().unwrap_or(""));
            let shown = s.file_mgr.active_file().map(|f| f.path.clone());
            if let (true, Some(line)) = (file.is_some() && file == shown, params["line"].as_i64()) {
                if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
                    editor.ensure_line_visible(line.max(0) as u32);
                }
            }
        }
        method if method.starts_with("anycode/page") => super::webviews::told(method, params),
        method if method.starts_with("anycode/test") => super::testing::told(method, params),
        method if method.starts_with("anycode/terminal") => s.terminals.told(method, params),
        "anycode/viewFocus" => {
            s.views_panel.choose(text(&params["id"]));
            if s.sidebar_view != 7 {
                commands::switch_sidebar_view(7);
            }
        }
        "anycode/debugChoices" => {
            let list = params["choices"].as_array().map_or(&[][..], |a| &a[..]);
            s.extensions.debuggers = list
                .iter()
                .map(|c| Profile { name: String::from(text(&c["name"])), detail: String::from(text(&c["detail"])) })
                .collect();
            commands::update_action_state();
        }
        method if method.starts_with("anycode/debug") => debugging::told(method, params),
        "anycode/theme" => {
            editor_view::set_theme(theme(params));
            super::webviews::set_theme(params);
        }
        "anycode/note" => s.status.set_analysis_status(text(&params["text"])),
        "anycode/output" => output(params),
        "anycode/text" => commands::show_text(text(&params["text"])),
        "anycode/settings" if params["file"].as_bool() == Some(true) => {
            crate::ui::extension_settings::close();
            open_settings();
        }
        "anycode/settings" => crate::ui::extension_settings::show(text(&params["words"])),
        "anycode/settingsList" | "anycode/settingState" => crate::ui::extension_settings::told(method, params),
        "anycode/install" => {
            let id = String::from(text(&params["id"]));
            let valid = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
            if let Some((publisher, _)) = id.split_once('.').filter(|_| id.chars().all(valid)) {
                let title = notice::fitted(&tf("Install {}?", &[&id]), 388, 17);
                let id = id.clone();
                ask(&title, publisher, move || install(&id));
            }
        }
        "anycode/search" => {
            commands::switch_sidebar_view(6);
            s.extensions_panel.search(text(&params["words"]));
        }
        "anycode/restart" => assist::restart_extensions(),
        "anycode/trust" => {
            let name = String::from(text(&params["extension"]));
            let known = s.extensions.waiting.contains(&name);
            // The user may have closed the question and now wants the command.
            if !known || params["asked"].as_bool() == Some(true) {
                if !known {
                    s.extensions.waiting.push(name);
                }
                notice::show(
                    TRUST,
                    notice::Level::Info,
                    t("Trust this project?"),
                    t("Some extensions run programs of the project. They start when you trust it."),
                    &[t("Trust")],
                    |choice| {
                        if choice.is_some() {
                            trust();
                        }
                    },
                );
                s.extensions_panel.refresh();
            }
        }
        "window/showMessage" => {
            let message = text(&params["message"]);
            let level = level(params);
            notice::show("", level, text(&params["source"]), message, &[], |_| {});
        }
        "window/showDocument" => show_document(params),
        _ => {}
    }
}

fn level(params: &Value) -> notice::Level {
    match params["type"].as_i64() {
        Some(1) => notice::Level::Error,
        Some(2) => notice::Level::Warning,
        _ => notice::Level::Info,
    }
}

/// The colours of a theme, None for our own.
fn theme(params: &Value) -> Option<Theme> {
    let color = |v: &Value| v.as_i64().unwrap_or(0) as u32;
    params["editor"].as_object()?;
    let editor = ["background", "text", "selection", "line", "numbers"].map(|k| color(&params["editor"][k]));
    let mut kinds = String::from("\n");
    for kind in ["keyword", "type", "builtin", "string", "comment", "number", "operator"] {
        kinds.push_str(&format!("{kind}_color=0x{:08X}\n", color(&params["kinds"][kind])));
    }
    Some(Theme { editor, kinds })
}

/// Colours the lines of an open file. False if its text is another one now.
fn color_lines(params: &Value) -> bool {
    let s = app();
    let number = |v: &Value| v.as_i64().unwrap_or(0) as u32;
    let Some(place) = s.assist.servers.of(Kind::Extensions).and_then(|h| h.client.place(params)) else {
        return false;
    };
    let Some(index) = s.file_mgr.find_open(&place.path) else { return false };
    if s.file_mgr.files[index].version != number(&params["version"]) {
        return false;
    }
    let Some(editor) = s.editor_view.editor_widget(index) else { return false };
    let mut data = Vec::new();
    for line in params["lines"].as_array().map_or(&[][..], |a| &a[..]) {
        let line = line.as_array().map_or(&[][..], |a| &a[..]);
        data.push(line.len() as u32 / 2);
        data.extend(line[..line.len() / 2 * 2].iter().map(number));
    }
    editor.set_line_colors(number(&params["first"]), number(&params["gone"]), &data);
    true
}

/// Answers a request of the host, unless it was started again meanwhile.
fn answer(id: &Value, result: Value) {
    if let Some(host) = app().assist.servers.of(Kind::Extensions) {
        host.client.answer(id.clone(), result);
        host.flush();
    }
}

pub fn asked(id: Value, method: &str, params: &Value) {
    let s = app();
    match method {
        "window/showMessageRequest" => {
            let titles: Vec<String> = params["actions"]
                .as_array()
                .map_or(&[][..], |a| &a[..])
                .iter()
                .map(|a| String::from(text(&a["title"])))
                .collect();
            // Texts of anyOS Studio itself come with their values.
            let own = params["values"].as_array();
            let names: Vec<&str> = titles.iter().map(|n| if own.is_some() { t(n) } else { n.as_str() }).collect();
            let message = match own.and_then(|v| v.first()) {
                Some(value) => tf(text(&params["message"]), &[&text(value)]),
                None => String::from(text(&params["message"])),
            };
            let titles = titles.clone();
            notice::show(
                "",
                level(params),
                text(&params["source"]),
                &message,
                &names,
                move |choice| {
                    let title = choice.and_then(|i| titles.get(i));
                    let result = title.map_or(Value::Null, |t| lsp::object(&[("title", t.as_str().into())]));
                    answer(&id, result);
                },
            );
        }
        // An extension starts a debugger by itself.
        "anycode/debugWanted" => {
            let result = if s.debug.active() || s.build_process.is_some() {
                Value::Null
            } else {
                let run = debugging::begin_remote("", false);
                lsp::object(&[
                    ("run", run.into()),
                    ("breakpoints", Remote::breakpoints(LINUX, &s.debug.breakpoints)),
                    ("functions", Remote::functions(&s.debug.breakpoints)),
                    ("watches", Value::Array(s.debug.watches.iter().map(|w| w.as_str().into()).collect())),
                ])
            };
            answer(&id, result);
        }
        "anycode/colors" => {
            let taken = color_lines(params);
            answer(&id, Value::Bool(taken));
        }
        "anycode/pick" => {
            let rows = params["items"]
                .as_array()
                .map_or(&[][..], |a| &a[..])
                .iter()
                .map(|i| crate::ui::pick_dialog::Row {
                    label: String::from(text(&i["label"])),
                    detail: String::from(text(&i["detail"])),
                    picked: i["picked"].as_bool() == Some(true),
                })
                .collect();
            let many = params["many"].as_bool() == Some(true);
            let title = match text(&params["title"]) {
                "theme" => t("Colour Theme"),
                other => other,
            };
            crate::ui::pick_dialog::show(title, rows, many, move |chosen| {
                let result = chosen.map_or(Value::Null, |list| {
                    Value::Array(list.iter().map(|i| (*i as u32).into()).collect())
                });
                answer(&id, result);
            });
        }
        "anycode/input" => crate::ui::input_dialog::ask(
            crate::ui::input_dialog::Text {
                title: text(&params["title"]),
                label: text(&params["prompt"]),
                value: text(&params["value"]),
                accept: t("OK"),
            },
            params["password"].as_bool() == Some(true),
            move |value| answer(&id, value.map_or(Value::Null, |v| v.into())),
        ),
        "anycode/clipboard" => {
            let result = match params["text"].as_str() {
                Some(new) => {
                    anyui::clipboard_set(new);
                    Value::Null
                }
                None => {
                    let mut buf = alloc::vec![0u8; 64 * 1024];
                    let n = (anyui::clipboard_get(&mut buf) as usize).min(buf.len());
                    String::from_utf8_lossy(&buf[..n]).into_owned().into()
                }
            };
            answer(&id, result);
        }
        "anycode/save" => {
            let place = s.assist.servers.of(Kind::Extensions).and_then(|h| h.client.place(params));
            let saved = place.is_some_and(|p| commands::save_path(&p.path));
            answer(&id, Value::Bool(saved));
        }
        "window/showDocument" => {
            show_document(params);
            answer(&id, lsp::object(&[("success", Value::Bool(true))]));
        }
        _ => answer(&id, Value::Null),
    }
}

fn show_document(params: &Value) {
    let uri = text(&params["uri"]);
    if params["external"].as_bool() == Some(true) {
        open_page(uri);
        return;
    }
    let s = app();
    if let Some(place) = s.assist.servers.of(Kind::Extensions).and_then(|h| h.client.place(params)) {
        if params["selection"].is_null() {
            commands::open_file(&place.path);
        } else {
            assist::open_at(&place.path, place.range.start);
        }
    }
}

/// Only pages, never files or programs.
pub fn open_page(address: &str) {
    let web = address.starts_with("https://") || address.starts_with("http://");
    if web && address.len() < 240 && !address.contains(|c: char| c.is_whitespace() || c.is_control()) {
        // The answer may take a while, nobody waits for it.
        anyos_std::process::launch_app_async("/Applications/Surf.app", &format!("Surf {address}"));
    }
}

pub fn open_catalog_page(id: &str) {
    if let Some((publisher, name)) = id.split_once('.') {
        open_page(&format!("{CATALOG}/{publisher}/{name}"));
    }
}

/// A command from the palette.
pub fn run(index: usize) {
    let s = app();
    let Some(command) = s.extensions.commands.get(index) else {
        return;
    };
    if let Some(host) = s.assist.servers.of(Kind::Extensions) {
        host.client.execute(command);
        host.flush();
        assist::hurry();
    }
}

/// An entry of the status bar.
pub fn clicked(id: &str) {
    if let Some(host) = app().assist.servers.of(Kind::Extensions) {
        host.client.tell("anycode/statusClicked", lsp::object(&[("id", id.into())]));
        host.flush();
        assist::hurry();
    }
}

fn output(params: &Value) {
    let s = app();
    let channel = text(&params["channel"]);
    let state = &mut s.extensions;
    let index = state.logs.iter().position(|l| l.0 == channel).unwrap_or_else(|| {
        state.logs.push((String::from(channel), String::new()));
        state.logs.len() - 1
    });
    let log = &mut state.logs[index].1;
    if params["clear"].as_bool() == Some(true) {
        log.clear();
    }
    let new = text(&params["text"]);
    log.push_str(new);
    if log.len() > LOG {
        let mut cut = log.len() - LOG / 2;
        while !log.is_char_boundary(cut) {
            cut += 1;
        }
        log.drain(..cut);
    }
    if params["show"].as_bool() == Some(true) {
        show_log(channel);
    } else if state.shown == channel && !new.is_empty() {
        s.output.append(new);
    }
}

/// Shows what an extension has written, and from now on what follows.
pub fn show_log(channel: &str) {
    let s = app();
    s.output.clear();
    s.extensions.shown = String::from(channel);
    if let Some((_, log)) = s.extensions.logs.iter().find(|l| l.0 == channel) {
        s.output.append(log);
    }
    s.output.show_output();
}

pub fn choose_log() {
    let names: Vec<String> = state().logs.iter().map(|l| l.0.clone()).collect();
    if names.is_empty() {
        app().status.set_analysis_status(t("No extension has written anything yet"));
        return;
    }
    let items: Vec<&str> = names.iter().map(String::as_str).collect();
    let all = names.clone();
    crate::ui::choice_dialog::show(t("Extension Output"), t("Extension"), &items, t("Show"), move |i| {
        if let Some(name) = all.get(i) {
            show_log(name);
        }
    });
}

pub fn choose_theme() {
    match app().assist.servers.of(Kind::Extensions) {
        Some(host) if host.client.ready() => {
            host.client.execute("workbench.action.selectTheme");
            host.flush();
            assist::hurry();
        }
        _ => {
            commands::switch_sidebar_view(6);
            app().extensions_panel.search("theme");
        }
    }
}

/// Opens the file with the settings of the user.
pub fn open_settings() {
    let file = format!("{}/settings.json", native_home());
    if !path::exists(&file) {
        make_folder(&native_home());
        let _ = fs::write_bytes(&file, b"{\n}\n");
    }
    commands::open_file(&file);
    commands::update_status();
}
