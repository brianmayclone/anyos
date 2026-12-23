// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Pages that extensions show, in tabs and in the side bar. The other end is
//! `extension-host/webviews.js`.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use anyos_std::json::Value;
use libanyui_client as ui;

use super::file_manager::FileManager;
use super::{commands, extensions, lsp, page_files, page_worker};
use crate::app;
use crate::ui::editor_view::EditorView;
use crate::ui::web_page::{WebPage, Wish};

/// Before the name in the path of a tab.
const TAB: &str = "page:";
const MOST: usize = 32;
/// Name of the log for what pages report.
const LOG: &str = "Pages";

struct Entry {
    number: u32,
    page: Box<WebPage>,
    /// View of the side bar. Empty for a tab.
    view: String,
    state: String,
    shown: bool,
    /// The file that it edits. Empty for other pages.
    file: String,
}

/// An editor of an extension for certain files.
struct Editor {
    id: String,
    name: String,
    by: String,
    patterns: Vec<String>,
    /// Files that it opens unless the user wants another.
    chosen: Vec<String>,
}

#[derive(Default)]
pub struct WebViews {
    all: Vec<Entry>,
    timer: u32,
    pace: u32,
    ready: bool,
    /// Colours of the theme that an extension brings.
    theme: Vec<(String, String)>,
    light: bool,
    editors: Vec<Editor>,
    /// Goes on when all pages are saved.
    after: Option<Box<dyn Fn()>>,
    /// The extensions start again when nothing is unsaved.
    restart: bool,
}

fn state() -> &'static mut WebViews {
    &mut app().webviews
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or("")
}

fn number(id: &str) -> Option<u32> {
    id.strip_prefix("page")?.parse().ok()
}

pub fn by_number(number: u32) -> Option<&'static mut WebPage> {
    state().all.iter_mut().find(|e| e.number == number).map(|e| &mut *e.page)
}

/// The page that a tab shows, from the path of the tab.
fn of_tab(path: &str) -> Option<&str> {
    path.strip_prefix(TAB)?.split_once('/').map(|x| x.0)
}

/// What stands in the tab of a page. None for files.
pub fn title(path: &str) -> Option<&str> {
    path.strip_prefix(TAB)?.split_once('/').map(|x| x.1)
}

fn tab_path(id: &str, title: &str) -> String {
    // A bar would divide the tab.
    let title = title.replace(['/', '|'], " ");
    let title = if title.trim().is_empty() { t("Page") } else { title.trim() };
    format!("{TAB}{id}/{title}")
}

fn tell(name: &'static str, id: &str, more: &[(&str, Value)]) {
    let mut all = alloc::vec![("id", Value::from(id))];
    all.extend(more.iter().cloned());
    extensions::send(alloc::vec![(name, lsp::object(&all))]);
}

fn log(line: &str) {
    extensions::told("anycode/output", &lsp::object(&[("channel", LOG.into()), ("text", format!("{line}\n").as_str().into())]));
}

pub fn told(method: &str, params: &Value) {
    if method == "anycode/editors" {
        let words = |v: &Value| v.as_array().map_or(Vec::new(), |a| a.iter().map(|x| String::from(text(x))).collect());
        state().editors = params["editors"].as_array().map_or(Vec::new(), |a| {
            a.iter()
                .map(|e| Editor {
                    id: text(&e["id"]).into(),
                    name: text(&e["name"]).into(),
                    by: text(&e["by"]).into(),
                    patterns: words(&e["patterns"]),
                    chosen: words(&e["chosen"]),
                })
                .collect()
        });
        return;
    }
    let id = text(&params["id"]);
    let Some(number) = number(id) else { return };
    if method == "anycode/pageOpen" {
        return open(id, number, params);
    }
    let Some(at) = state().all.iter().position(|e| e.number == number) else { return };
    match method {
        "anycode/pageLoad" => {
            let roots = params["roots"].as_array().map_or(&[][..], |a| &a[..]);
            page_worker::open_folders(id, Some(roots.iter().map(|r| String::from(text(r))).collect()));
            let colors = colors(!state().all[at].view.is_empty());
            let entry = &mut state().all[at];
            entry.page.load(text(&params["html"]), params["scripts"].as_bool() == Some(true), &colors, &entry.state);
        }
        "anycode/pagePost" => state().all[at].page.post(params["message"].to_json_string()),
        "anycode/pageTitle" => {
            if let Some((side, tab)) = tab_of(id) {
                let (files, view) = group(side);
                files.files[tab].path = tab_path(id, text(&params["title"]));
                view.update_tab_labels(&files.tab_labels(), files.active);
                if side {
                    commands::activate_side_tab(files.active);
                }
                commands::update_status();
            }
        }
        "anycode/pageDirty" => {
            if let Some((side, tab)) = tab_of(id) {
                let (files, view) = group(side);
                let file = &mut files.files[tab];
                file.modified = params["dirty"].as_bool() == Some(true);
                file.version = file.version.wrapping_add(1);
                view.update_tab_labels(&files.tab_labels(), files.active);
                clean();
            }
        }
        "anycode/pageSaved" => {
            if params["done"].as_bool() != Some(true) {
                state().after = None;
                app().status.set_analysis_status("Unable to save file");
            } else if !unsaved() {
                if let Some(go_on) = state().after.take() {
                    go_on();
                }
            }
        }
        "anycode/pageReveal" => match tab_of(id) {
            Some((true, tab)) => commands::show_side_tab(tab),
            Some((false, tab)) => commands::activate_tab(tab),
            None => app().views_panel.show_page(Some(&state().all[at].page.holder)),
        },
        "anycode/pageClose" => match tab_of(id) {
            Some((side, tab)) => {
                forget(id);
                commands::close_page_tab(side, tab);
            }
            None => forget(id),
        },
        _ => {}
    }
    hurry();
}

/// The files and tabs of the main editor or of the one beside it.
fn group(side: bool) -> (&'static mut FileManager, &'static mut EditorView) {
    let s = app();
    match side {
        true => (&mut s.side_file_mgr, &mut s.side_editor_view),
        false => (&mut s.file_mgr, &mut s.editor_view),
    }
}

/// The tab of a page, and whether it is in the editor beside.
fn tab_of(id: &str) -> Option<(bool, usize)> {
    [false, true].into_iter().find_map(|side| {
        let tab = group(side).0.files.iter().position(|f| of_tab(&f.path) == Some(id))?;
        Some((side, tab))
    })
}

fn open(id: &str, number: u32, params: &Value) {
    let s = app();
    if !state().ready {
        state().ready = true;
        state().light = ui::theme::is_light();
        libsvg_client::init();
    }
    if state().all.len() >= MOST || by_number(number).is_some() {
        return tell("anycode/pageClosed", id, &[]);
    }
    let mut page = WebPage::new(id, number);
    let view = String::from(text(&params["view"]));
    let file = extensions::path_of(text(&params["file"])).unwrap_or_default();
    page.edits = !file.is_empty();
    let holder = page.holder.clone();
    state().all.push(Entry { number, page, view: view.clone(), state: String::new(), shown: true, file });
    // Beside nothing there is no place.
    let beside = params["beside"].as_bool() == Some(true) && s.file_mgr.count() > 0;
    if view.is_empty() && beside {
        let index = s.side_file_mgr.add_page(&tab_path(id, text(&params["title"])));
        s.side_editor_view.add_page(&holder);
        s.side_editor_view.update_tab_labels(&s.side_file_mgr.tab_labels(), index);
        commands::show_side_tab(index);
    } else if view.is_empty() {
        s.welcome.hide();
        let before = s.file_mgr.active;
        let had = s.file_mgr.count() > 0;
        let index = s.file_mgr.add_page(&tab_path(id, text(&params["title"])));
        s.editor_view.add_page(&holder);
        s.editor_view.update_tab_labels(&s.file_mgr.tab_labels(), index);
        let focus = params["focus"].as_bool() != Some(false) || !had;
        commands::activate_tab(if focus { index } else { before });
    } else {
        s.views_panel.add_page(&holder);
        s.views_panel.show_page((s.views_panel.shown == view).then_some(&holder));
    }
    hurry();
}

/// Drops a page. What the extension knows is not changed.
fn forget(id: &str) {
    if let Some(at) = state().all.iter().position(|e| e.page.id == id) {
        let entry = state().all.remove(at);
        if !entry.view.is_empty() && app().views_panel.shown == entry.view {
            app().views_panel.show_page(None);
        }
    }
}

/// The user has closed a tab.
pub fn tab_closed(path: &str) {
    if let Some(id) = of_tab(path) {
        if state().all.iter().any(|e| e.page.id == id) {
            forget(id);
            tell("anycode/pageClosed", id, &[]);
            clean();
        }
    }
}

// ── Editors of extensions ──

/// Changes in a page would be lost with the extension. True if it has to wait.
pub fn hold_restart() -> bool {
    let wait = unsaved();
    state().restart = wait;
    if wait {
        app().status.set_analysis_status(t("Extensions restart when all changes are saved"));
    }
    wait
}

fn clean() {
    if state().restart && !unsaved() {
        super::assist::restart_extensions();
    }
}

fn unsaved() -> bool {
    app().file_mgr.files.iter().any(|f| f.modified && of_tab(&f.path).is_some())
}

/// The number that tells a page from others.
pub fn identity(path: &str) -> Option<u32> {
    number(of_tab(path)?)
}

/// The extension saves on its own and tells when it is done.
pub fn save(path: &str) {
    if let Some(id) = of_tab(path) {
        if state().all.iter().any(|e| e.page.id == id && !e.file.is_empty()) {
            tell("anycode/pageSave", id, &[]);
        }
    }
}

/// Saves a page with a file under another name. False if it has no file.
pub fn save_as(path: &str) -> bool {
    let Some(id) = of_tab(path) else { return false };
    let Some(file) = state().all.iter().find(|e| e.page.id == id && !e.file.is_empty()).map(|e| e.file.clone()) else {
        return false;
    };
    let id = String::from(id);
    commands::ask_new_path(&file, move |to| {
        if let Some(uri) = extensions::uri_of(to) {
            tell("anycode/pageSaveAs", &id, &[("to", uri.as_str().into())]);
        }
    });
    true
}

/// Calls `go_on` once the pages are saved. False if none is being saved.
pub fn when_saved(go_on: impl Fn() + 'static) -> bool {
    let waits = unsaved();
    if waits {
        state().after = Some(Box::new(go_on));
    }
    waits
}

fn edit(path: &str, editor: &str) {
    if let Some(uri) = extensions::uri_of(path) {
        extensions::send(alloc::vec![(
            "anycode/editorOpen",
            lsp::object(&[("uri", uri.as_str().into()), ("editor", editor.into())]),
        )]);
    }
}

/// Opens a file the way the user chose it, as text or in another editor.
pub fn open_file(path: &str) {
    let chosen = state().editors.iter().find(|e| e.chosen.iter().any(|p| page_files::meant(p, path)));
    match chosen.filter(|_| extensions::uri_of(path).is_some()) {
        Some(editor) => edit(path, &editor.id),
        None => commands::open_file(path),
    }
}

/// Asks which editor a file is opened with.
pub fn choose_editor(path: &str) {
    let fitting = |e: &&Editor| e.patterns.iter().any(|p| page_files::meant(p, path));
    let editors: Vec<&Editor> = match extensions::uri_of(path) {
        Some(_) => state().editors.iter().filter(fitting).collect(),
        None => Vec::new(),
    };
    let row = |label: &str, detail: &str| crate::ui::pick_dialog::Row { label: label.into(), detail: detail.into(), picked: false };
    let mut rows = alloc::vec![row(t("Text Editor"), "")];
    rows.extend(editors.iter().map(|e| row(&e.name, if e.by == e.name { "" } else { &e.by })));
    let ids: Vec<String> = editors.iter().map(|e| e.id.clone()).collect();
    let path = String::from(path);
    crate::ui::pick_dialog::show(t("Open With"), rows, false, move |picked| {
        match picked.as_deref() {
            Some([0]) => {
                commands::open_file(&path);
                commands::update_status();
            }
            Some([n, ..]) => edit(&path, &ids[n - 1]),
            _ => {}
        }
    });
}

/// The file of the tab in front, also when an extension shows it.
pub fn current_file() -> Option<String> {
    let file = app().file_mgr.active_file()?;
    match of_tab(&file.path) {
        Some(id) => state().all.iter().find(|e| e.page.id == id).map(|e| e.file.clone()).filter(|f| !f.is_empty()),
        None => (!file.is_untitled).then(|| file.path.clone()),
    }
}

/// The view of the side bar that the user looks at, if it is a page.
pub fn look_at(view: &str) {
    let found = state().all.iter().find(|e| !e.view.is_empty() && e.view == view);
    app().views_panel.show_page(found.map(|e| &e.page.holder));
    hurry();
}

/// The extensions have ended, and with them whoever fills the pages.
pub fn ended() {
    state().editors.clear();
    state().after = None;
    while let Some(entry) = state().all.last() {
        let id = entry.page.id.clone();
        let tab = tab_of(&id);
        forget(&id);
        if let Some((side, tab)) = tab {
            commands::close_page_tab(side, tab);
        }
    }
}

// ── Colours ──

fn css(color: u32) -> String {
    match color >> 24 {
        0xFF => format!("#{:06x}", color & 0xFF_FFFF),
        alpha => format!("#{:06x}{alpha:02x}", color & 0xFF_FFFF),
    }
}

/// The colours that pages know by name: ours, then those of the theme.
fn colors(side: bool) -> Vec<(String, String)> {
    let tc = ui::theme::colors();
    let light = ui::theme::is_light();
    let on_accent = 0xFFFF_FFFF;
    let back = if side { tc.sidebar_bg } else { tc.editor_bg };
    let list: &[(&str, u32)] = &[
        ("foreground", tc.text),
        ("disabledForeground", tc.text_disabled),
        ("descriptionForeground", tc.text_secondary),
        ("errorForeground", tc.destructive),
        ("icon-foreground", tc.text_secondary),
        ("focusBorder", tc.input_focus),
        ("contrastBorder", 0),
        ("widget-shadow", 0x4000_0000),
        ("widget-border", tc.card_border),
        ("selection-background", tc.selection),
        ("textLink-foreground", tc.accent),
        ("textLink-activeForeground", tc.accent_hover),
        ("textBlockQuote-background", tc.card_bg),
        ("textBlockQuote-border", tc.accent),
        ("textCodeBlock-background", tc.card_bg),
        ("textPreformat-foreground", tc.text),
        ("textPreformat-background", tc.card_bg),
        ("textSeparator-foreground", tc.separator),
        ("button-background", tc.accent),
        ("button-foreground", on_accent),
        ("button-hoverBackground", tc.accent_hover),
        ("button-border", 0),
        ("button-secondaryBackground", tc.control_bg),
        ("button-secondaryForeground", tc.text),
        ("button-secondaryHoverBackground", tc.control_hover),
        ("checkbox-background", tc.input_bg),
        ("checkbox-foreground", tc.text),
        ("checkbox-border", tc.input_border),
        ("dropdown-background", tc.input_bg),
        ("dropdown-listBackground", tc.input_bg),
        ("dropdown-foreground", tc.text),
        ("dropdown-border", tc.input_border),
        ("input-background", tc.input_bg),
        ("input-foreground", tc.text),
        ("input-border", tc.input_border),
        ("input-placeholderForeground", tc.text_disabled),
        ("inputOption-activeBackground", tc.selection),
        ("inputOption-activeBorder", tc.accent),
        ("inputOption-activeForeground", tc.text),
        ("inputValidation-errorBackground", tc.card_bg),
        ("inputValidation-errorBorder", tc.destructive),
        ("inputValidation-warningBackground", tc.card_bg),
        ("inputValidation-warningBorder", tc.warning),
        ("inputValidation-infoBackground", tc.card_bg),
        ("inputValidation-infoBorder", tc.accent),
        ("badge-background", tc.accent),
        ("badge-foreground", on_accent),
        ("progressBar-background", tc.accent),
        ("scrollbar-shadow", 0),
        ("scrollbarSlider-background", tc.scrollbar),
        ("scrollbarSlider-hoverBackground", tc.scrollbar),
        ("scrollbarSlider-activeBackground", tc.scrollbar),
        ("editor-background", tc.editor_bg),
        ("editor-foreground", tc.text),
        ("editor-selectionBackground", tc.editor_selection),
        ("editor-inactiveSelectionBackground", tc.editor_selection),
        ("editor-lineHighlightBackground", tc.editor_line_hl),
        ("editor-findMatchBackground", tc.selection),
        ("editor-findMatchHighlightBackground", tc.selection),
        ("editorCursor-foreground", tc.text),
        ("editorLineNumber-foreground", tc.text_disabled),
        ("editorLineNumber-activeForeground", tc.text_secondary),
        ("editorWidget-background", tc.card_bg),
        ("editorWidget-foreground", tc.text),
        ("editorWidget-border", tc.card_border),
        ("editorHoverWidget-background", tc.card_bg),
        ("editorHoverWidget-foreground", tc.text),
        ("editorHoverWidget-border", tc.card_border),
        ("editorGroup-border", tc.separator),
        ("editorGroupHeader-tabsBackground", tc.toolbar_bg),
        ("editorError-foreground", tc.destructive),
        ("editorWarning-foreground", tc.warning),
        ("editorInfo-foreground", tc.accent),
        ("sideBar-background", tc.sidebar_bg),
        ("sideBar-foreground", tc.text),
        ("sideBar-border", tc.separator),
        ("sideBarTitle-foreground", tc.text_secondary),
        ("sideBarSectionHeader-background", tc.sidebar_bg),
        ("sideBarSectionHeader-foreground", tc.text),
        ("sideBarSectionHeader-border", tc.separator),
        ("panel-background", tc.editor_bg),
        ("panel-border", tc.separator),
        ("panelTitle-activeForeground", tc.text),
        ("panelTitle-inactiveForeground", tc.text_secondary),
        ("tab-activeBackground", tc.editor_bg),
        ("tab-activeForeground", tc.text),
        ("tab-inactiveBackground", tc.tab_inactive_bg),
        ("tab-inactiveForeground", tc.text_secondary),
        ("tab-border", tc.separator),
        ("list-hoverBackground", tc.control_hover),
        ("list-hoverForeground", tc.text),
        ("list-activeSelectionBackground", tc.selection),
        ("list-activeSelectionForeground", tc.text),
        ("list-inactiveSelectionBackground", tc.control_bg),
        ("list-inactiveSelectionForeground", tc.text),
        ("list-focusBackground", tc.selection),
        ("list-highlightForeground", tc.accent),
        ("menu-background", tc.card_bg),
        ("menu-foreground", tc.text),
        ("menu-selectionBackground", tc.selection),
        ("menu-selectionForeground", tc.text),
        ("menu-border", tc.card_border),
        ("quickInput-background", tc.card_bg),
        ("quickInput-foreground", tc.text),
        ("notifications-background", tc.card_bg),
        ("notifications-foreground", tc.text),
        ("statusBar-background", tc.toolbar_bg),
        ("statusBar-foreground", tc.text_secondary),
        ("titleBar-activeBackground", tc.toolbar_bg),
        ("titleBar-activeForeground", tc.text),
        ("toolbar-hoverBackground", tc.control_hover),
        ("keybindingLabel-background", tc.control_bg),
        ("keybindingLabel-foreground", tc.text),
        ("keybindingLabel-border", tc.card_border),
        ("charts-foreground", tc.text),
        ("charts-lines", tc.text_disabled),
        ("charts-red", tc.destructive),
        ("charts-blue", tc.accent),
        ("charts-yellow", tc.warning),
        ("charts-orange", if light { 0xFFA8_5910 } else { 0xFFFF_B269 }),
        ("charts-green", tc.success),
        ("charts-purple", if light { 0xFF76_41AB } else { 0xFFBE_96F7 }),
        ("gitDecoration-addedResourceForeground", tc.success),
        ("gitDecoration-modifiedResourceForeground", tc.warning),
        ("gitDecoration-deletedResourceForeground", tc.destructive),
        ("gitDecoration-untrackedResourceForeground", tc.success),
        ("diffEditor-insertedTextBackground", tc.success & 0xFF_FFFF | 0x3300_0000),
        ("diffEditor-removedTextBackground", tc.destructive & 0xFF_FFFF | 0x3300_0000),
    ];
    let mut all: Vec<(String, String)> = list
        .iter()
        .filter(|(_, c)| *c != 0)
        .map(|(name, c)| (format!("--vscode-{name}"), css(*c)))
        .collect();
    let size = format!("{}px", app().config.font_size);
    for (name, value) in [
        ("font-family", "sans-serif"),
        ("font-size", "13px"),
        ("font-weight", "normal"),
        ("editor-font-family", "monospace"),
        ("editor-font-size", size.as_str()),
        ("editor-font-weight", "normal"),
    ] {
        all.push((format!("--vscode-{name}"), String::from(value)));
    }
    all.push((String::from("--anycode-page-background"), css(back)));
    for (name, value) in &state().theme {
        match all.iter_mut().find(|(n, _)| n == name) {
            Some(known) => known.1.clone_from(value),
            None => all.push((name.clone(), value.clone())),
        }
    }
    let place = if side { "--vscode-sideBar-background" } else { "--vscode-editor-background" };
    if let Some((_, value)) = state().theme.iter().find(|(n, _)| n == place) {
        let value = value.clone();
        all.iter_mut().filter(|(n, _)| n == "--anycode-page-background").for_each(|x| x.1.clone_from(&value));
    }
    all
}

/// Another theme was chosen.
pub fn set_theme(params: &Value) {
    let good = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
    state().theme = params["colors"]
        .as_object()
        .into_iter()
        .flat_map(|o| o.iter())
        .filter(|(name, value)| {
            let value = text(value);
            name.chars().all(good) && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
        })
        .map(|(name, value)| (format!("--vscode-{}", name.replace('.', "-")), String::from(text(value))))
        .collect();
    dress();
}

fn dress() {
    for i in 0..state().all.len() {
        let colors = colors(!state().all[i].view.is_empty());
        state().all[i].page.dress(&colors);
    }
    hurry();
}

// ── The clock ──

extern "C" fn stop(timer: u64) {
    ui::kill_timer(timer as u32);
}

extern "C" fn tick(_: u32, _: u32, _: u64) {
    turn();
}

/// A page was scrolled. Its fixed parts would jump until the next turn.
pub fn scrolled(number: u32) {
    if let Some(page) = by_number(number) {
        page.scrolled();
    }
    hurry();
}

/// Something is due now.
pub fn hurry() {
    if !state().all.is_empty() {
        pace(16);
    }
}

fn pace(ms: u32) {
    let s = state();
    if s.timer != 0 && s.pace == ms {
        return;
    }
    if s.timer != 0 {
        // Not from inside its own call.
        ui::marshal_dispatch(stop, s.timer as u64);
        s.timer = 0;
    }
    s.pace = ms;
    if ms != 0 {
        s.timer = ui::set_timer_raw(ms, tick, 0);
    }
}

pub fn turn() {
    let s = app();
    for (page, kind, body) in page_worker::letters() {
        let Some(entry) = state().all.iter_mut().find(|e| e.page.id == page) else { continue };
        match kind.as_str() {
            "state" => entry.state = String::from_utf8(body).unwrap_or_default(),
            "message" => {
                if let Some(message) = core::str::from_utf8(&body).ok().and_then(|b| Value::parse(b).ok()) {
                    tell("anycode/pageMessage", &page, &[("message", message)]);
                }
            }
            _ => {}
        }
    }
    let light = ui::theme::is_light();
    if state().light != light && !state().all.is_empty() {
        state().light = light;
        dress();
    }
    let front = |files: &FileManager| files.active_file().and_then(|f| of_tab(&f.path)).map(String::from);
    let tab = front(&s.file_mgr);
    let side_tab = front(&s.side_file_mgr).filter(|_| s.split_visible);
    // Pages that are looked at can be resized and scrolled at any time.
    let mut next = u32::MAX;
    for i in 0..state().all.len() {
        let Some(entry) = state().all.get_mut(i) else { break };
        let shown = if entry.view.is_empty() {
            let id = Some(entry.page.id.as_str());
            tab.as_deref() == id || side_tab.as_deref() == id
        } else {
            s.sidebar_view == 7 && s.views_panel.shown == entry.view
        };
        if shown != entry.shown {
            entry.shown = shown;
            // Views of the side bar are told by the panel.
            if entry.view.is_empty() {
                let active = tab.as_deref() == Some(entry.page.id.as_str());
                let look = [("visible", Value::Bool(shown)), ("active", Value::Bool(active))];
                tell("anycode/pageLook", &entry.page.id.clone(), &look);
            }
        }
        next = next.min(entry.page.turn(shown)).min(if shown { 50 } else { u32::MAX });
        let id = entry.page.id.clone();
        for wish in entry.page.wishes() {
            match wish {
                Wish::Link(address) => tell("anycode/pageLink", &id, &[("address", address.as_str().into())]),
                Wish::Log(line) => log(&line),
                Wish::Undo { redo } => tell("anycode/pageUndo", &id, &[("redo", redo.into())]),
            }
        }
    }
    page_worker::tidy();
    pace(match next {
        // A tab can be chosen in many ways, all are noticed here.
        u32::MAX if state().all.is_empty() => 0,
        0..=16 => 16,
        17..=50 => 50,
        _ => 250,
    });
}
