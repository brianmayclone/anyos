//! Code assistance with language servers: suggestions, problems, hints,
//! navigation and changes across files.
use alloc::{string::String, vec, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as anyui;

use super::language_server::{Kind, Servers};
use super::lsp::{self, Completion, Context, Event, FileEdit, Position, Range, Request};
use super::{commands, diagnostics, file_manager, search, suggest};
use crate::app;
use crate::util::path;

const SUGGESTIONS: usize = 100;

/// What the list at the caret offers.
pub enum Offer {
    Nothing,
    Words(Vec<Completion>),
    Actions(Context, Vec<lsp::Action>),
}

pub struct Assist {
    pub servers: Servers,
    pub offer: Offer,
    timer: u32,
    calm: u32,
    /// Everything servers reported, for quick fixes.
    problems: Vec<(Kind, String, Vec<lsp::Problem>)>,
    hovered: Option<(u32, u32)>,
    hover_asked: bool,
    progress: Vec<(Kind, String)>,
    /// When a server last reported progress, in milliseconds.
    progress_at: u32,
}

impl Assist {
    pub fn new() -> Self {
        Self {
            servers: Servers::default(),
            offer: Offer::Nothing,
            timer: 0,
            calm: 0,
            problems: Vec::new(),
            hovered: None,
            hover_asked: false,
            progress: Vec::new(),
            progress_at: 0,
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
    if file.is_untitled
        || super::installer::installing()
        || !s.assist.servers.ensure(&project.root, &file.path)
    {
        return false;
    }
    s.assist.calm = 0;
    start_timer(30);
    true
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
    for kind in [Kind::Clangd, Kind::RustAnalyzer, Kind::Python] {
        s.diagnostics.remove_source(kind.name());
    }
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
pub fn allow_project_code() {
    let s = app();
    let cargo = s
        .current_project
        .as_ref()
        .filter(|p| p.project_type == super::project::ProjectType::Cargo);
    if cargo.is_some_and(|p| s.assist.servers.allow(&p.root)) {
        let active = s.file_mgr.active;
        attend(active);
    }
}

/// Servers check a saved file more thoroughly than while typing.
pub fn saved(index: usize) {
    synchronize();
    let s = app();
    let path = s.file_mgr.files[index].path.clone();
    if let Some(server) = s.assist.servers.ready(&path) {
        server.client.saved(&path);
        server.flush();
        start_timer(30);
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
        let Some(kind) = Kind::for_file(&file_path) else {
            continue;
        };
        let stale = s.assist.servers.each().any(|server| {
            server.kind == kind
                && server.client.ready()
                && server.client.version(&file_path) != Some(version)
        });
        if stale {
            let Some(text) = editor_text(index) else {
                continue;
            };
            for server in s.assist.servers.each().filter(|x| x.kind == kind) {
                server.client.sync(&file_path, version, &text);
            }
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
        s.assist.progress.retain(|p| p.0 != kind);
        s.assist.problems.retain(|p| p.0 != kind);
        s.diagnostics.remove_source(kind.name());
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
        60 => start_timer(150),
        _ => {}
    }
}

fn handle(kind: Kind, event: Event) {
    let s = app();
    match event {
        Event::Ready => s
            .status
            .set_analysis_status(&tf("{} is ready", &[&kind.name()])),
        Event::Progress(text) => {
            s.assist.progress.retain(|p| p.0 != kind);
            if text.is_empty() {
                s.status.set_analysis_status("");
            } else {
                s.status.set_analysis_status(&text);
                s.assist.progress.push((kind, text));
                s.assist.progress_at = anyos_std::sys::uptime_ms();
            }
        }
        Event::Problems { path, problems } => show_problems(kind, path, problems),
        Event::Completions(context, list) => show_words(context, list),
        Event::Hover(context, text) => {
            // The pointer may have moved on to another word.
            let at = (context.position.line, context.position.column);
            if let Some(editor) = current(&context).filter(|e| e.hovered() == Some(at)) {
                editor.set_tooltip(&text);
            }
        }
        Event::Signature(context, text) => {
            if !text.is_empty() && current(&context).is_some() {
                s.status.set_analysis_status(&text);
            }
        }
        Event::Locations(request, _, list) => match (request, &list[..]) {
            (_, []) => s.status.set_analysis_status(t("Nothing found")),
            (Request::Definition, [first, ..]) => open_at(&first.path, first.range.start),
            _ => show_references(&list),
        },
        Event::Edits(_, context, files) => {
            // Edits refer to the text the server knew.
            let changed = s
                .file_mgr
                .files
                .iter()
                .any(|f| f.path == context.path && f.version != context.version);
            if changed {
                s.status
                    .set_analysis_status(t("The file changed meanwhile. Please try again."));
            } else {
                apply(&files);
            }
        }
        Event::Actions(context, list) => {
            if current(&context).is_none() {
                return;
            }
            if list.is_empty() {
                s.status.set_analysis_status(t("No quick actions here"));
                return;
            }
            let tint = anyui::theme::colors().warning;
            let rows: Vec<_> = list
                .iter()
                .map(|a| ("bulb", tint, a.title.as_str()))
                .collect();
            s.editor_view.show_completions(s.file_mgr.active, &rows, "");
            s.assist.offer = Offer::Actions(context, list);
        }
        Event::Symbols(_) => {}
        Event::Failed(request, message) => {
            // Servers refuse questions while a text is still changing.
            if !matches!(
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
    if s.file_mgr.files.iter().any(|f| f.path == file) {
        s.diagnostics.replace_file(&file);
    } else {
        s.diagnostics.remove_source_for_file(kind.name(), &file);
    }
    for p in &problems {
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
    s.assist.problems.retain(|x| x.0 != kind || x.1 != file);
    if !problems.is_empty() {
        s.assist.problems.push((kind, file, problems));
    }
    commands::refresh_problem_views();
}

/// Asks the server about the caret. False when none looks after the file.
fn ask(run: impl FnOnce(&mut lsp::Client, &str, Position) -> bool) -> bool {
    let s = app();
    let Some(file) = s.file_mgr.active_file().map(|f| f.path.clone()) else {
        return false;
    };
    synchronize();
    let (line, column) = s.editor_view.get_cursor(s.file_mgr.active);
    let Some(server) = s.assist.servers.ready(&file) else {
        return false;
    };
    let asked = run(&mut server.client, &file, Position { line, column });
    server.flush();
    if asked {
        s.assist.calm = 0;
        start_timer(30);
    }
    asked
}

pub fn request(what: Request) -> bool {
    ask(|client, file, at| client.request(what, file, at))
}

/// Quick fixes and refactorings for the caret.
pub fn request_actions() {
    let asked = ask(|client, file, at| {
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
        if !ask(|client, file, at| client.rename(file, at, name)) {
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
    if suggest::triggers(&line, column) {
        request(Request::Completion);
    } else {
        hide_offer();
        if line
            .get(..column)
            .is_some_and(|l| l.ends_with(['(', ',']))
        {
            request(Request::Signature);
        }
    }
    true
}

fn show_words(context: Context, list: Vec<Completion>) {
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
    let word = &line[suggest::word_start(&line, column)..column];
    let words = suggest::select(word, list, SUGGESTIONS);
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
                let action = list.swap_remove(index);
                if let Some(server) = s.assist.servers.ready(&context.path) {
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
    let (row, column) = editor.cursor();
    let start = match word.range {
        Some(r) if r.start.line == row => r.start.column,
        _ => line_before_caret().map_or(column, |(l, c)| suggest::word_start(&l, c) as u32),
    };
    editor.replace_range((row, start.min(column)), (row, column), &word.insert);
    // Imports go above the caret and move it down.
    let (mut row, column) = editor.cursor();
    let mut extra = word.extra;
    extra.sort_by(|a, b| b.range.start.cmp(&a.range.start));
    for edit in &extra {
        let (from, to) = (edit.range.start, edit.range.end);
        editor.replace_range((from.line, from.column), (to.line, to.column), &edit.text);
        if from.line < row {
            let added = edit.text.matches('\n').count() as u32;
            row = (row + added).saturating_sub(to.line - from.line);
        }
    }
    editor.set_cursor(row, column);
    changed(active);
}

/// Changes made by us do not raise the text event of the editor.
pub fn changed(index: usize) {
    let s = app();
    s.file_mgr.mark_modified(index);
    s.editor_view
        .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    commands::schedule_live_check(index);
}

/// Open files change in their editor and can be undone there. Others are
/// written directly. Every new text is computed before the first write.
fn apply(files: &[FileEdit]) {
    let s = app();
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
            return;
        };
        texts.push((open, &file.path, lsp::apply(&old, &file.edits), old));
    }
    let count = texts.len();
    for (open, file, new, old) in texts {
        if let Some(index) = open {
            if let Some(editor) = s.editor_view.editor_widget(index) {
                let (row, column) = editor.cursor();
                let last = old.rsplit('\n').next().unwrap_or("").len() as u32;
                let rows = old.matches('\n').count() as u32;
                editor.replace_range((0, 0), (rows, last), &new);
                editor.set_cursor(row, column);
                changed(index);
            }
        } else if !file_manager::write_file(file, new.as_bytes()) {
            s.status
                .set_analysis_status(&tf("{} cannot be changed", &[&path::basename(file)]));
            return;
        }
    }
    if count > 0 {
        s.status
            .set_analysis_status(&tf("{} files changed", &[&count]));
    }
}

pub fn open_at(file: &str, at: Position) {
    commands::open_file(file);
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
        // Centers a line outside the view, which moving the cursor does not.
        editor.ensure_line_visible(at.line);
        editor.set_cursor(at.line, at.column);
        editor.focus();
    }
    commands::update_status();
}

pub fn go_to_line() {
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
            line_text: String::from(text),
        });
    }
    s.search_panel.show_results(&results, "");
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

/// The debugger has looked at the word under the pointer.
pub fn show_value(name: &str, value: Option<String>) {
    const MOST: usize = 400;
    let s = app();
    let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) else { return };
    let Some(at) = s.assist.hovered.filter(|at| editor.hovered() == Some(*at)) else { return };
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

