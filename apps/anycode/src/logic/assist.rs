//! Code assistance with language servers: suggestions, problems, hints,
//! navigation and changes across files.
use alloc::{format, string::String, vec, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as anyui;

use super::language_server::{Kind, Servers};
use super::lsp::{self, Completion, Context, Event, FileEdit, Position, Range, Request};
use super::{commands, diagnostics, file_manager, line_diff, search, side_editor, suggest};
use crate::app;
use crate::util::path;

const SUGGESTIONS: usize = 100;

/// What the list at the caret offers.
pub enum Offer {
    Nothing,
    Words(Vec<Completion>),
    Actions(Context, Vec<(Kind, lsp::Action)>),
}

pub struct Assist {
    pub servers: Servers,
    pub offer: Offer,
    timer: u32,
    calm: u32,
    /// Everything servers reported, for quick fixes.
    problems: Vec<(Kind, String, Vec<lsp::Problem>)>,
    /// Suggestions for one place. Several servers may add to them.
    found: Option<(Context, Vec<(Kind, Vec<Completion>)>)>,
    hovered: Option<(u32, u32)>,
    hover_asked: bool,
    /// Someone types. The hint stays away until the pointer moves.
    hover_closed: bool,
    /// How often the functions of files are used, by path and version.
    uses: Vec<(Context, Vec<lsp::uses::Use>)>,
    progress: Vec<(Kind, String)>,
    /// When a server last reported progress, in milliseconds.
    progress_at: u32,
    /// This file was saved and gets its form now.
    pub formats: Option<String>,
    /// The user knows that this project has no rules for its form.
    pub asked_rules: Option<String>,
}

impl Assist {
    pub fn new() -> Self {
        Self {
            servers: Servers::default(),
            offer: Offer::Nothing,
            timer: 0,
            calm: 0,
            problems: Vec::new(),
            uses: Vec::new(),
            found: None,
            hovered: None,
            hover_asked: false,
            hover_closed: false,
            progress: Vec::new(),
            progress_at: 0,
            formats: None,
            asked_rules: None,
        }
    }
}

/// Text of an open tab. None for designers, pictures and invalid UTF-8.
pub fn editor_text(index: usize) -> Option<String> {
    let s = app();
    if !s.editor_view.is_text_editor(index) {
        return None;
    }
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = s.editor_view.get_editor_text(index, &mut buf) as usize;
        if n < buf.len() {
            buf.truncate(n);
            return String::from_utf8(buf).ok();
        }
        buf.try_reserve_exact(buf.len()).ok()?;
        buf.resize(buf.len() * 2, 0);
    }
}

const PROGRESS_LIMIT: u32 = 20_000;

/// Called when a file was opened, changed or its tab selected. Returns whether
/// a language server takes care of it.
pub fn attend(index: usize) -> bool {
    let s = app();
    let (Some(file), Some(project)) = (s.file_mgr.files.get(index), s.current_project.as_ref())
    else {
        return false;
    };
    if file.is_untitled || super::installer::installing() {
        return false;
    }
    let own = s.assist.servers.ensure(&project.root, &file.path);
    let more = s.assist.servers.ensure_extensions(&project.root);
    if own || more {
        s.assist.calm = 0;
        start_timer(30);
    }
    own
}

/// Extensions work for the project, also without an open file.
pub fn attend_project() {
    let s = app();
    let Some(project) = s.current_project.as_ref().filter(|_| !super::installer::installing()) else {
        return;
    };
    if s.assist.servers.ensure_extensions(&project.root) {
        s.assist.calm = 0;
        start_timer(30);
    }
}

/// Extensions were installed or removed, or the user wants a new start.
pub fn restart_extensions() {
    if super::webviews::hold_restart() {
        return;
    }
    let s = app();
    s.assist.servers.end(Kind::Extensions);
    forget(Kind::Extensions);
    super::extensions::ended();
    commands::refresh_problem_views();
    attend_project();
}

/// Drops everything a server has reported.
fn forget(kind: Kind) {
    let s = app();
    s.assist.progress.retain(|p| p.0 != kind);
    s.assist.problems.retain(|p| p.0 != kind);
    s.diagnostics.remove_source(kind.name());
}

/// An answer is expected soon.
pub fn hurry() {
    app().assist.calm = 0;
    start_timer(30);
}

fn start_timer(interval: u32) {
    let assist = &mut app().assist;
    if assist.timer != 0 {
        anyui::kill_timer(assist.timer);
    }
    assist.timer = anyui::set_timer(interval, tick);
}

pub fn stop() {
    let s = app();
    s.assist.servers.stop();
    if s.assist.timer != 0 {
        anyui::kill_timer(s.assist.timer);
        s.assist.timer = 0;
    }
    for kind in [Kind::Clangd, Kind::RustAnalyzer, Kind::Python, Kind::CSharp, Kind::Go, Kind::Java, Kind::TypeScript, Kind::Pages, Kind::Extensions] {
        s.diagnostics.remove_source(kind.name());
    }
    super::extensions::ended();
    s.assist.problems.clear();
    s.assist.progress.clear();
    hide_offer();
}

pub fn restart() {
    let active = app().file_mgr.active;
    stop();
    app().assist.servers.restart();
    if !attend(active) {
        app()
            .status
            .set_analysis_status(t("No language server for this file"));
    }
}

/// The user built or ran the project. From now on the Rust server may also
/// run its build scripts and macros, which it needs for complete results.
/// Extensions may do the same.
pub fn allow_project_code() {
    let s = app();
    if s.current_project.as_ref().is_some_and(|p| s.assist.servers.allow(&p.root)) {
        let active = s.file_mgr.active;
        attend(active);
    }
}

/// Servers check a saved file more thoroughly than while typing.
pub fn saved(index: usize) {
    synchronize();
    let s = app();
    let path = s.file_mgr.files[index].path.clone();
    if super::java::describes_build(&path) {
        if let Some(server) = s.assist.servers.of(Kind::Java) {
            server.client.changed(&path);
            server.flush();
            start_timer(30);
        }
    }
    for server in s.assist.servers.each().filter(|x| x.kind.reads(&path)) {
        server.client.saved(&path);
        server.flush();
        start_timer(30);
    }
}

/// Hints within the text come and go at once.
pub fn show_hints(wanted: bool) {
    let s = app();
    for server in s.assist.servers.each() {
        server.client.show_hints(wanted);
    }
    for (files, view) in [(&s.file_mgr, &s.editor_view), (&s.side_file_mgr, &s.side_editor_view)] {
        for editor in (0..files.count()).filter(|_| !wanted).filter_map(|i| view.editor_widget(i)) {
            editor.set_hints(&[]);
        }
    }
}

/// Counts for the files the user sees.
fn count_uses() {
    let s = app();
    if !s.config.show_uses {
        return;
    }
    let beside = s.side_file_mgr.active_file().filter(|_| s.split_visible).map(|f| f.path.clone());
    let main = s.file_mgr.active_file().map(|f| f.path.clone());
    for path in main.into_iter().chain(beside) {
        for server in s.assist.servers.each().filter(|x| x.kind != Kind::Extensions && x.kind.reads(&path)) {
            server.client.count_uses(&path);
            server.flush();
        }
    }
}

/// What stands behind the functions of a file. None if its text is another one
/// by now.
pub fn uses_of(path: &str, version: u32) -> Option<Vec<(u32, String)>> {
    let s = app();
    if !s.config.show_uses {
        return Some(Vec::new());
    }
    let Some((context, list)) = s.assist.uses.iter().find(|u| u.0.path == path) else { return Some(Vec::new()) };
    let text = |count: u32| if count == 1 { String::from(t("1 use")) } else { tf("{} uses", &[&count]) };
    // Without any the server may just not know who calls it.
    let used = list.iter().filter(|u| u.count > 0).map(|u| (u.at.line, text(u.count))).collect();
    (context.version == version).then_some(used)
}

/// Lists the places where the function of a line is used.
pub fn show_uses(path: &str, line: u32) {
    let s = app();
    let known = s.assist.uses.iter().find(|u| u.0.path == path);
    let Some(at) = known.and_then(|u| u.1.iter().find(|u| u.at.line == line)).map(|u| u.at) else { return };
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        editor.set_cursor(at.line, at.column);
        editor.focus();
        request(Request::References);
    }
}

/// Sends changed texts to the servers.
fn synchronize() {
    let s = app();
    for index in 0..s.file_mgr.files.len() {
        let (file_path, version) = {
            let f = &s.file_mgr.files[index];
            (f.path.clone(), f.version)
        };
        let stale = s.assist.servers.each().any(|server| {
            server.kind.reads(&file_path)
                && server.client.ready()
                && server.client.version(&file_path) != Some(version)
        });
        if stale {
            let Some(text) = editor_text(index) else {
                continue;
            };
            for server in s.assist.servers.each().filter(|x| x.kind.reads(&file_path)) {
                server.client.sync(&file_path, version, &text);
            }
        }
    }
    if let Some(host) = s.assist.servers.of(Kind::Extensions) {
        if let Some(file) = s.file_mgr.active_file() {
            let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
            host.client.look(&file.path, Position { line, column });
        }
    }
    for server in s.assist.servers.each() {
        server
            .client
            .retain(|open| s.file_mgr.files.iter().any(|f| f.path == open));
        server.flush();
    }
}

fn tick() {
    let s = app();
    let (events, ended) = s.assist.servers.poll();
    let busy = !events.is_empty() || s.assist.servers.waiting();
    for (kind, event) in events {
        handle(kind, event);
    }
    for kind in ended {
        forget(kind);
        if kind == Kind::Extensions {
            super::extensions::ended();
        }
        if kind == Kind::Java {
            super::java_debug::server_ended();
        }
        s.status
            .set_analysis_status(&tf("{} stopped unexpectedly", &[&kind.name()]));
        let active = s.file_mgr.active;
        attend(active);
    }
    // rust-analyzer drops a running check without a word when it reloads.
    let age = anyos_std::sys::uptime_ms().wrapping_sub(s.assist.progress_at);
    if !s.assist.progress.is_empty() && age > PROGRESS_LIMIT {
        s.assist.progress.clear();
        s.status.set_analysis_status("");
    }
    synchronize();
    super::parameters::follow();
    quick_info();
    if !s.assist.servers.active() {
        if s.assist.timer != 0 {
            anyui::kill_timer(s.assist.timer);
            s.assist.timer = 0;
        }
        return;
    }
    // Look often while something happens, then let the processor rest.
    s.assist.calm = if busy { 0 } else { s.assist.calm + 1 };
    match s.assist.calm {
        0 => {}
        // About a second after the last change.
        30 => count_uses(),
        60 => start_timer(150),
        _ => {}
    }
}

/// Some servers know little until they may load the project, which the first
/// build allows. True if that is still missing.
fn ask_to_build() -> bool {
    let s = app();
    let missing = !s.current_project.as_ref().is_some_and(|p| s.assist.servers.allows(&p.root));
    if missing {
        s.status.set_analysis_status(t("Build for full code assistance"));
    }
    missing
}

fn handle(kind: Kind, event: Event) {
    let s = app();
    match event {
        Event::Ready if matches!(kind, Kind::Extensions | Kind::Java) => {}
        Event::Settled => {
            if !ask_to_build() {
                s.status.set_analysis_status(&tf("{} is ready", &[&kind.name()]));
            }
            super::java_debug::settled();
        }
        Event::Library(address, position) => {
            if let Some(server) = s.assist.servers.of(kind) {
                server.client.library(&address, position);
                server.flush();
            }
        }
        Event::Answered(context, result) if context.path.starts_with("jdt:") => {
            let text = result.ok().and_then(|r| r.as_str().map(String::from)).filter(|t| !t.is_empty());
            match text.and_then(|text| super::java_library::store(&context.path, &text)) {
                Some(file) => open_at(&file, context.position),
                None => s.status.set_analysis_status(t("Nothing found")),
            }
        }
        Event::Answered(context, result) => {
            if !super::relations::answered(&context.path, context.version, context.position.line, &result) {
                super::java_debug::answered(&context.path, result);
            }
        }
        Event::Ready if kind == Kind::CSharp && ask_to_build() => {}
        Event::Ready => s
            .status
            .set_analysis_status(&tf("{} is ready", &[&kind.name()])),
        Event::Progress(text) => {
            s.assist.progress.retain(|p| p.0 != kind);
            if text.is_empty() {
                if kind != Kind::CSharp || !ask_to_build() {
                    s.status.set_analysis_status("");
                }
            } else {
                let text = match text.rsplit_once(' ').filter(|p| p.1.ends_with('%')) {
                    Some((title, percent)) => alloc::format!("{} {percent}", t(title)),
                    None => String::from(t(&text)),
                };
                s.status.set_analysis_status(&text);
                s.assist.progress.push((kind, text));
                s.assist.progress_at = anyos_std::sys::uptime_ms();
            }
        }
        Event::Problems { path, problems } => show_problems(kind, path, problems),
        Event::Names(context, names) => {
            for (files, view) in [(&s.file_mgr, &s.editor_view), (&s.side_file_mgr, &s.side_editor_view)] {
                let open = files.find_open(&context.path).filter(|i| files.files[*i].version == context.version);
                if let Some(editor) = open.and_then(|i| view.editor_widget(i)) {
                    editor.set_names(&names);
                }
            }
        }
        Event::Hints(context, hints) => {
            for (files, view) in [(&s.file_mgr, &s.editor_view), (&s.side_file_mgr, &s.side_editor_view)] {
                let open = files.find_open(&context.path).filter(|i| files.files[*i].version == context.version);
                if let Some(editor) = open.and_then(|i| view.editor_widget(i)) {
                    editor.set_hints(&hints);
                }
            }
        }
        Event::Uses(context, list) => {
            s.assist.uses.retain(|u| u.0.path != context.path && s.file_mgr.find_open(&u.0.path).is_some());
            s.assist.uses.push((context, list));
            super::debugging::refresh_marks();
        }
        Event::Completions(context, list) => show_words(kind, context, list),
        Event::Hover(context, text) => {
            // The pointer may have moved on to another word.
            let at = (context.position.line, context.position.column);
            if let Some(editor) = current(&context).filter(|e| !s.assist.hover_closed && e.hovered() == Some(at)) {
                editor.set_tooltip(&text);
            }
        }
        Event::Signature(context, list, active) => {
            if current(&context).is_some() {
                super::parameters::arrived(&context, list, active);
            }
        }
        Event::Locations(Request::Definition, context, list)
            if super::peek::answered(&context.path, context.position, list.first()) => {}
        Event::Locations(request, _, list) => match (request, &list[..]) {
            (_, []) => s.status.set_analysis_status(t("Nothing found")),
            (Request::Definition, [first, ..]) | (Request::Implementation, [first]) => {
                open_at(&first.path, first.range.start)
            }
            _ => show_references(&list),
        },
        Event::Edits(_, context, files) => {
            // An action that ran a command has made its changes itself.
            if files.iter().all(|f| f.edits.is_empty()) {
                super::tidy::gave_up();
                return;
            }
            // Edits refer to the text the server knew.
            let changed = s
                .file_mgr
                .files
                .iter()
                .any(|f| f.path == context.path && f.version != context.version);
            if changed {
                // Someone who writes on has not asked for this.
                if !super::tidy::gave_up() {
                    s.status.set_analysis_status(t("The file changed meanwhile. Please try again."));
                }
            } else if apply(&files) {
                super::tidy::formatted(&context.path);
            }
        }
        Event::Apply { id, edits, current } => {
            let mut known = |path: &str| s.assist.servers.of(kind).and_then(|x| x.client.version(path));
            let current = current
                && edits.iter().all(|e| {
                    let open = s.file_mgr.files.iter().find(|f| f.path == e.path);
                    open.map_or(true, |f| known(&e.path).map_or(true, |v| v == f.version))
                });
            let applied = current && apply(&edits);
            if !current {
                s.status
                    .set_analysis_status(t("The file changed meanwhile. Please try again."));
            }
            // The next change of the server builds on the new text.
            synchronize();
            if let Some(server) = s.assist.servers.of(kind) {
                let mut result = anyos_std::json::Value::new_object();
                result.set("applied", anyos_std::json::Value::Bool(applied));
                server.client.answer(id, result);
                server.flush();
            }
        }
        Event::Asked { id, method, params } => super::extensions::asked(id, &method, &params),
        Event::Told { method, params } => super::extensions::told(&method, &params),
        Event::Actions(context, list) => {
            if current(&context).is_none() {
                return;
            }
            let mut list: Vec<_> = list.into_iter().map(|a| (kind, a)).collect();
            if let Offer::Actions(_, more) = core::mem::replace(&mut s.assist.offer, Offer::Nothing) {
                // Another server has answered for the same place.
                list.extend(more.into_iter().filter(|a| a.0 != kind));
            }
            if list.is_empty() {
                s.status.set_analysis_status(t("No quick actions here"));
                return;
            }
            let tint = anyui::theme::colors().warning;
            let rows: Vec<_> = list
                .iter()
                .map(|a| ("bulb", tint, a.1.title.as_str()))
                .collect();
            s.editor_view.show_completions(s.file_mgr.active, &rows, "");
            s.assist.offer = Offer::Actions(context, list);
        }
        Event::Imports(context, list) => {
            let Some(server) = s.assist.servers.of(kind).filter(|_| current(&context).is_some()) else { return };
            let edits = super::tidy::imports_arrived(&mut server.client, &context, list);
            server.flush();
            apply(&edits);
        }
        Event::Symbols(list) => s.command_palette.set_symbols(kind, list),
        Event::Failed(request, message) => {
            // Servers refuse questions while a text is still changing.
            let unasked = request == Request::Format && super::tidy::gave_up();
            if !unasked && !matches!(
                request,
                Request::Completion | Request::Hover | Request::Signature
            ) {
                s.status.set_analysis_status(&message);
            }
        }
    }
}

/// The active editor, if it still shows what the answer is about.
fn current(context: &Context) -> Option<&'static anyui::TextEditor> {
    let s = app();
    let file = s.file_mgr.active_file()?;
    if file.path != context.path || file.version != context.version {
        return None;
    }
    s.editor_view.editor_widget(s.file_mgr.active)
}

fn show_problems(kind: Kind, file: String, problems: Vec<lsp::Problem>) {
    let s = app();
    if kind != Kind::Extensions && s.file_mgr.files.iter().any(|f| f.path == file) {
        s.diagnostics.replace_file(&file);
    } else {
        s.diagnostics.remove_source_for_file(kind.name(), &file);
    }
    s.assist.problems.retain(|x| x.0 != kind || x.1 != file);
    if !problems.is_empty() {
        s.assist.problems.push((kind, file.clone(), problems));
    }
    // Replacing took away what the extensions had found.
    let shown = s.assist.problems.iter().filter(|x| {
        x.1 == file && (x.0 == kind || kind != Kind::Extensions && x.0 == Kind::Extensions)
    });
    for (kind, p) in shown.flat_map(|x| x.2.iter().map(|p| (x.0, p))) {
        s.diagnostics.diagnostics.push(diagnostics::Diagnostic {
            severity: match p.severity {
                1 => diagnostics::Severity::Error,
                2 => diagnostics::Severity::Warning,
                3 => diagnostics::Severity::Info,
                _ => diagnostics::Severity::Hint,
            },
            file_path: file.clone(),
            line: p.range.start.line + 1,
            column: p.range.start.column + 1,
            end_line: p.range.end.line + 1,
            end_column: p.range.end.column + 1,
            message: p.message.clone(),
            code: (!p.code.is_empty()).then(|| p.code.clone()),
            source: String::from(kind.name()),
        });
    }
    commands::refresh_problem_views();
}

/// Asks about the caret, the best server or everyone who knows the file. False
/// when there is none.
pub(super) fn ask(everyone: bool, mut run: impl FnMut(&mut lsp::Client, &str, Position) -> bool) -> bool {
    side_editor::lead();
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else {
        return false;
    };
    synchronize();
    // What the last question brought.
    s.status.set_analysis_status("");
    let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
    let at = Position { line, column };
    let mut asked = false;
    if everyone {
        for server in s.assist.servers.each() {
            asked |= run(&mut server.client, &file, at);
            server.flush();
        }
    } else if let Some(server) = s.assist.servers.ready(&file) {
        asked = run(&mut server.client, &file, at);
        server.flush();
    }
    if asked {
        hurry();
    }
    asked
}

pub fn request(what: Request) -> bool {
    ask(what == Request::Completion, |client, file, at| client.request(what, file, at))
}

/// Asks for the symbols of the project with this name. False without a server.
pub fn find_symbols(name: &str) -> bool {
    let mut asked = false;
    for server in app().assist.servers.each().filter(|s| s.kind != Kind::Extensions) {
        asked |= server.client.find_symbols(name);
        server.flush();
    }
    asked
}

/// Lets the user jump to a symbol by its name.
pub fn show_symbols() {
    let s = app();
    let ready = s.assist.servers.each().any(|x| x.kind != Kind::Extensions && x.client.ready());
    let root = s.current_project.as_ref().map_or("", |p| p.root.as_str());
    s.command_palette.show_symbols(root, ready);
}

/// Quick fixes and refactorings for the caret.
pub fn request_actions() {
    hide_offer();
    let asked = ask(true, |client, file, at| {
        let here: Vec<lsp::Problem> = app()
            .assist
            .problems
            .iter()
            .filter(|p| p.1 == file)
            .flat_map(|p| p.2.iter())
            .filter(|p| p.range.start.line <= at.line && at.line <= p.range.end.line)
            .cloned()
            .collect();
        // The first problem of the line, so that the caret need not be exact.
        let range = here
            .iter()
            .find(|p| p.range.start <= at && at <= p.range.end)
            .or(here.first())
            .map_or(Range { start: at, end: at }, |p| p.range);
        client.actions(file, range, &here)
    });
    if !asked {
        no_server();
    }
}

pub fn request_rename() {
    side_editor::lead();
    let s = app();
    let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
    let Some(text) = editor_text(s.file_mgr.active) else {
        return;
    };
    let row = text.split('\n').nth(line as usize).unwrap_or("");
    let start = suggest::word_start(row, column as usize);
    let word: String = row[start..]
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    let known = s
        .file_mgr
        .active_file()
        .map(|f| f.path.clone())
        .is_some_and(|f| s.assist.servers.ready(&f).is_some());
    if !known || word.is_empty() {
        no_server();
        return;
    }
    crate::ui::rename_dialog::show(&word, |name| {
        if !ask(false, |client, file, at| client.rename(file, at, name)) {
            no_server();
        }
    });
}

pub fn no_server() {
    app()
        .status
        .set_analysis_status(t("No language server for this place"));
}

fn line_before_caret() -> Option<(String, usize)> {
    let s = app();
    let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
    let text = editor_text(s.file_mgr.active)?;
    Some((
        String::from(text.split('\n').nth(line as usize)?),
        column as usize,
    ))
}

/// After typing. Returns whether a server answers.
pub fn typed() -> bool {
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else {
        return false;
    };
    if s.assist.servers.ready(&file).is_none() {
        return false;
    }
    let Some((line, column)) = line_before_caret() else {
        return true;
    };
    let comment = super::language::language_for_filename(path::basename(&file)).id.line_comment();
    if comment.is_some_and(|mark| line.get(..column).is_some_and(|head| suggest::in_comment(head, mark))) {
        hide_offer();
    } else if suggest::triggers(&line, column) || Kind::for_file(&file) == Some(Kind::Pages) && suggest::page_triggers(&line, column) {
        request(Request::Completion);
    } else {
        hide_offer();
        if line.get(..column).is_some_and(|l| l.trim_end_matches(' ').ends_with(['(', ','])) {
            super::parameters::ask();
        }
    }
    true
}

fn show_words(kind: Kind, context: Context, list: Vec<Completion>) {
    let s = app();
    if current(&context).is_none()
        || s.editor_view.get_cursor(s.file_mgr.active)
            != (context.position.line, context.position.column)
    {
        return;
    }
    let Some((line, column)) = line_before_caret() else {
        return;
    };
    let context_line = context.position.line;
    let mut all = match s.assist.found.take() {
        Some((place, all)) if place == context => all,
        _ => Vec::new(),
    };
    all.retain(|f| f.0 != kind);
    all.push((kind, list));
    let mut list: Vec<Completion> = all.iter().flat_map(|f| f.1.iter().cloned()).collect();
    s.assist.found = Some((context, all));
    let word = &line[suggest::word_start(&line, column)..column];
    // The names of pages have hyphens, there the server knows where one begins.
    let page = s.file_mgr.active_file().is_some_and(|f| Kind::for_file(&f.path) == Some(Kind::Pages));
    let typed = |c: &Completion| {
        let start = c.range.filter(|r| page && r.start.line == context_line).map(|r| r.start.column as usize);
        start.and_then(|start| line.get(start..column)).unwrap_or(word)
    };
    // Behind a dot only members make sense.
    let start = suggest::word_start(&line, column);
    if start < column && !line[..start].ends_with(['.', ':', '>']) {
        add_snippets(word, &mut list);
    }
    let words = suggest::select(typed, list, SUGGESTIONS);
    if words.is_empty() || (words.len() == 1 && words[0].insert == word) {
        hide_offer();
        return;
    }
    let rows: Vec<_> = words
        .iter()
        .map(|w| {
            let (icon, tint) = suggest::icon(w.kind);
            (icon, tint, w.label.as_str())
        })
        .collect();
    s.editor_view
        .show_completions(s.file_mgr.active, &rows, &words[0].detail);
    s.assist.offer = Offer::Words(words);
}

pub fn hide_offer() {
    let s = app();
    s.assist.offer = Offer::Nothing;
    s.editor_view.hide_completions();
}

/// Detail of a suggestion that is marked but not taken yet.
pub fn detail(index: usize) -> Option<String> {
    match &app().assist.offer {
        Offer::Words(list) => list.get(index).map(|w| w.detail.clone()),
        _ => None,
    }
}

/// Tells whether an entry of the list is what already stands at the caret.
pub fn is_typed(index: usize) -> bool {
    let Offer::Words(list) = &app().assist.offer else { return false };
    let Some((line, column)) = line_before_caret() else { return false };
    let word = &line[suggest::word_start(&line, column)..column];
    list.get(index).is_some_and(|c| c.insert == word && !c.snippet && c.extra.is_empty())
}

/// Takes an entry of the open list. False when it is not from a server.
pub fn accept(index: usize) -> bool {
    let s = app();
    let offer = core::mem::replace(&mut s.assist.offer, Offer::Nothing);
    let active = s.file_mgr.active;
    match offer {
        Offer::Nothing => return false,
        Offer::Words(mut list) => {
            if index < list.len() {
                insert(active, list.swap_remove(index));
            }
        }
        Offer::Actions(context, mut list) => {
            if index < list.len() && current(&context).is_some() {
                let (kind, action) = list.swap_remove(index);
                if let Some(server) = s.assist.servers.of(kind) {
                    let edits = server.client.choose(&context, action);
                    server.flush();
                    apply(&edits);
                    s.assist.calm = 0;
                    start_timer(30);
                }
            }
        }
    }
    s.editor_view.hide_completions();
    if let Some(editor) = s.editor_view.editor_widget(active) {
        editor.focus();
    }
    true
}

fn insert(active: usize, word: Completion) {
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(active) else {
        return;
    };
    let (mut row, column) = editor.cursor();
    let start = match word.range {
        Some(r) if r.start.line == row => r.start.column,
        _ => line_before_caret().map_or(column, |(l, c)| suggest::word_start(&l, c) as u32),
    };
    let start = start.min(column);
    // Imports go above the caret and move it down.
    let mut extra = word.extra;
    extra.sort_by(|a, b| b.range.start.cmp(&a.range.start));
    let import = |mut row: u32| {
        for edit in &extra {
            let (from, to) = (edit.range.start, edit.range.end);
            editor.replace_range((from.line, from.column), (to.line, to.column), &edit.text);
            if from.line < row {
                let added = edit.text.matches('\n').count() as u32;
                row = (row + added).saturating_sub(to.line - from.line);
            }
        }
        row
    };
    if word.snippet {
        // Tab only knows its way as long as nothing else changes.
        row = import(row);
        let opened = insert_snippet(active, (row, start), (row, column), &word.insert);
        changed(active);
        if opened {
            super::parameters::ask();
        }
        return;
    }
    editor.replace_range((row, start), (row, column), &word.insert);
    let (row, column) = editor.cursor();
    let row = import(row);
    editor.set_cursor(row, column);
    changed(active);
    if line_before_caret().is_some_and(|(line, column)| line.get(..column).is_some_and(|l| l.ends_with('('))) {
        super::parameters::ask();
    }
}

/// Inserts a text with places to fill in. Tells whether the first one is an
/// argument of a function.
pub fn insert_snippet(active: usize, start: (u32, u32), end: (u32, u32), body: &str) -> bool {
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(active) else { return false };
    let path = s.file_mgr.files[active].path.clone();
    let text = editor_text(active).unwrap_or_default();
    let line = text.split('\n').nth(start.0 as usize).unwrap_or("");
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let rules = super::editorconfig::of_file(&path);
    let tabs = rules.tabs.unwrap_or_else(|| {
        let first = text.lines().find(|l| l.starts_with('\t') || l.starts_with("  "));
        first.is_some_and(|l| l.starts_with('\t'))
    });
    let tab = if tabs { String::from("\t") } else { " ".repeat(rules.width(s.config.tab_width) as usize) };
    let selected = editor.selected_text();
    let known = |name: &str| {
        let file = path::basename(&path);
        let now = || anyos_std::timezone::now();
        Some(match name {
            "TM_FILENAME" => String::from(file),
            "TM_FILENAME_BASE" => String::from(file.rsplit_once('.').map_or(file, |f| f.0)),
            "TM_FILEPATH" => path.clone(),
            "TM_DIRECTORY" => String::from(path::parent(&path)),
            "TM_SELECTED_TEXT" => Some(selected.clone()).filter(|t| !t.is_empty())?,
            "TM_CURRENT_LINE" => String::from(line),
            "CLIPBOARD" => {
                let mut buf = vec![0u8; 64 * 1024];
                let n = (anyui::clipboard_get(&mut buf) as usize).min(buf.len());
                String::from_utf8_lossy(&buf[..n]).into_owned()
            },
            "CURRENT_YEAR" => format!("{:04}", now().year),
            "CURRENT_MONTH" => format!("{:02}", now().month),
            "CURRENT_DATE" => format!("{:02}", now().day),
            "CURRENT_HOUR" => format!("{:02}", now().hour),
            "CURRENT_MINUTE" => format!("{:02}", now().minute),
            _ => return None,
        })
    };
    let filled = super::snippets::fill(body, indent, &tab, &known);
    editor.insert_with_stops(start, end, &filled.text, &filled.stops);
    filled.stops.first().is_some_and(|s| filled.text[..s[0].0].ends_with('('))
}

/// Adds the user's own snippets and those of Studio.
fn add_snippets(typed: &str, known: &mut Vec<Completion>) {
    let s = app();
    let Some(file) = s.file_mgr.active_file() else { return };
    let info = super::language::language_for_filename(path::basename(&file.path));
    // In comments and texts servers know nothing, there Studio is quiet too.
    let usual = if known.is_empty() { &[] } else { info.snippets };
    super::snippets::offer(&s.config.snippets, usual, info.id.display_name(), known);
    // Their words are short, letters in between fit too often.
    let begins = |c: &Completion| c.filter.get(..typed.len()).is_some_and(|b| b.eq_ignore_ascii_case(typed));
    known.retain(|c| c.kind != 15 || begins(c))
}

/// Changes made by us do not raise the text event of the editor.
pub fn changed(index: usize) {
    let s = app();
    s.file_mgr.mark_modified(index);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    commands::schedule_live_check(index);
    side_editor::follow(&app().file_mgr.files[index].path.clone());
}

/// Open files change in their editor and can be undone there. Others are
/// written directly. Every new text is computed before the first write.
pub fn apply(files: &[FileEdit]) -> bool {
    let s = app();
    // The list belongs to the text before.
    if !files.is_empty() {
        hide_offer();
    }
    let mut texts = Vec::new();
    for file in files.iter().filter(|f| !f.edits.is_empty()) {
        let open = s.file_mgr.find_open(&file.path);
        let old = match open {
            Some(index) => editor_text(index),
            None => file_manager::read_file(&file.path).and_then(|d| String::from_utf8(d).ok()),
        };
        let Some(old) = old else {
            s.status
                .set_analysis_status(&tf("{} cannot be changed", &[&path::basename(&file.path)]));
            return false;
        };
        texts.push((open, &file.path, file.apply(&old), old));
    }
    let count = texts.len();
    for (open, file, new, old) in texts {
        if let Some(index) = open {
            if let Some(editor) = s.editor_view.editor_widget(index) {
                let (row, column) = editor.cursor();
                let last = old.rsplit('\n').next().unwrap_or("").len() as u32;
                let rows = old.matches('\n').count() as u32;
                editor.replace_range((0, 0), (rows, last), &new);
                let (was, is) = (line_diff::lines(&old), line_diff::lines(&new));
                let changes = line_diff::compare(&was, &is);
                let to = |line: u32| line_diff::follow(&was, &is, &changes, line as usize) as u32;
                super::debugging::text_replaced(index, &to);
                editor.set_cursor(to(row), column);
                changed(index);
            }
        } else if !file_manager::write_file(file, new.as_bytes()) {
            s.status
                .set_analysis_status(&tf("{} cannot be changed", &[&path::basename(file)]));
            return false;
        }
    }
    match count {
        0 => {}
        1 => s.status.set_analysis_status(t("One file changed")),
        _ => s.status.set_analysis_status(&tf("{} files changed", &[&count])),
    }
    true
}

pub fn open_at(file: &str, at: Position) {
    commands::note_place();
    commands::open_file(file);
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        // Centers a line outside the view, which moving the cursor does not.
        editor.ensure_line_visible(at.line);
        editor.set_cursor(at.line, at.column);
        editor.focus();
    }
    commands::note_place();
    commands::update_status();
}

pub fn go_to_line() {
    side_editor::lead();
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else { return };
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else { return };
    let last = editor.line_count().max(1);
    crate::ui::input_dialog::show(
        crate::ui::input_dialog::Text {
            title: anyos_std::i18n::t("Go to Line"),
            label: &anyos_std::i18n::tf("Line, 1 to {}", &[&last]),
            value: &alloc::format!("{}", editor.cursor().0 + 1),
            accept: anyos_std::i18n::t("Go"),
        },
        move |text| {
            if let Ok(line) = text.parse::<u32>() {
                open_at(&file, Position { line: line.clamp(1, last) - 1, column: 0 });
            }
        },
    );
}

fn show_references(list: &[lsp::Location]) {
    let s = app();
    let mut results = Vec::new();
    let mut last: Option<(&str, String)> = None;
    let mut sorted: Vec<&lsp::Location> = list.iter().collect();
    sorted.sort_by(|a, b| (&a.path, a.range.start).cmp(&(&b.path, b.range.start)));
    for place in sorted {
        if last.as_ref().map(|l| l.0) != Some(place.path.as_str()) {
            let text = match s.file_mgr.find_open(&place.path) {
                Some(index) => editor_text(index),
                None => file_manager::read_file(&place.path)
                    .map(|d| String::from_utf8_lossy(&d).into_owned()),
            };
            last = Some((&place.path, text.unwrap_or_default()));
        }
        let line = place.range.start.line;
        let text = last
            .as_ref()
            .and_then(|l| l.1.split('\n').nth(line as usize))
            .unwrap_or("");
        results.push(search::SearchResult {
            file_path: place.path.clone(),
            line_number: line + 1,
            column: place.range.start.column,
            line_text: String::from(text.trim_start()),
        });
    }
    super::find_in_files::stop();
    let status = tf("{} places use it", &[&results.len()]);
    s.search_panel.show_results(&results, &status);
    commands::switch_sidebar_view(2);
}

/// Explains the word under a resting pointer as the tooltip of the editor.
fn quick_info() {
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else {
        return;
    };
    let Some((row, column)) = editor.hovered() else {
        if s.assist.hovered.take().is_some() {
            editor.set_tooltip("");
        }
        return;
    };
    if s.assist.hovered != Some((row, column)) {
        s.assist.hovered = Some((row, column));
        s.assist.hover_asked = false;
        s.assist.hover_closed = false;
        editor.set_tooltip("");
        return;
    }
    if s.assist.hover_asked {
        return;
    }
    s.assist.hover_asked = true;
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else {
        return;
    };
    // A problem explains more than the type of the word.
    let at = Position { line: row, column };
    let problem = s
        .assist
        .problems
        .iter()
        .filter(|p| p.1 == file)
        .flat_map(|p| p.2.iter())
        .find(|p| p.range.start <= at && at < p.range.end);
    if let Some(p) = problem {
        editor.set_tooltip(&p.message);
        return;
    }
    if s.debug.stopped() {
        let text = editor_text(s.file_mgr.active).unwrap_or_default();
        if text.split('\n').nth(row as usize).is_some_and(|l| super::debugging::peek(l, column)) {
            return;
        }
    }
    describe(&file, at);
}

fn describe(file: &str, at: Position) {
    if let Some(server) = app().assist.servers.ready(file) {
        server.client.request(Request::Hover, file, at);
        server.flush();
    }
}

/// The value under a resting pointer is no longer true.
pub fn forget_value() {
    let s = app();
    if s.assist.hovered.take().is_some() {
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            editor.set_tooltip("");
        }
    }
}

/// The hint over a resting pointer would cover what is being typed.
pub fn close_hint() {
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else { return };
    s.assist.hovered = editor.hovered();
    s.assist.hover_asked = true;
    s.assist.hover_closed = true;
    editor.set_tooltip("");
}

/// The debugger has looked at the word under the pointer.
pub fn show_value(name: &str, value: Option<String>) {
    const MOST: usize = 400;
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else { return };
    let Some(at) = s.assist.hovered.filter(|at| !s.assist.hover_closed && editor.hovered() == Some(*at)) else { return };
    match value {
        Some(value) => {
            let short: String = value.chars().take(MOST).collect();
            let more = if short.len() < value.len() { "..." } else { "" };
            editor.set_tooltip(&alloc::format!("{name} = {short}{more}"));
        }
        // A type or a function. The language server knows more about it.
        None => {
            if let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) {
                describe(&file, Position { line: at.0, column: at.1 });
            }
        }
    }
}

