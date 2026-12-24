//! Working on a GTK window: selecting, dragging, keys, properties and undo.

use alloc::string::String;
use alloc::vec::Vec;
use alloc::format;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use super::commands::{open_file, reopen_active, save_tab};
use super::form_editor::Event;
use super::gtk::code::{self, Source};
use super::gtk::document::{Document, Path};
use super::gtk::edit::{self, Spot};
use super::gtk::xml::Element;
use super::gtk::{catalog, layout};
use super::{file_manager, workloads};
use crate::app;
use crate::ui::window_surface::{Hit, WindowSurface};

struct Step {
    label: &'static str,
    file: String,
    before: (Document, Path),
    after: (Document, Path),
}

enum Grip {
    Widget(Path),
    Edge(bool, bool),
}

struct Drag {
    from: (i32, i32),
    start: Document,
    grip: Grip,
    moved: bool,
}

#[derive(Default)]
pub struct WindowEditor {
    file: String,
    drag: Option<Drag>,
    done: Vec<Step>,
    undone: Vec<Step>,
    clipboard: Option<Element>,
    events: Vec<(String, Event)>,
    timer: u32,
    /// Files the user wants to see as text.
    as_text: Vec<String>,
}

fn state() -> &'static mut WindowEditor {
    &mut app().window_editor
}

fn say(text: &str) {
    app().status.set_analysis_status(text);
}

fn surface(file: &str) -> Option<&'static mut WindowSurface> {
    app().editor_view.window_surface(file)
}

/// The window in this file, unless its text is wanted. Files of older GTK
/// and of other toolkits are text.
pub fn load(file: &str) -> Option<Document> {
    if !file.ends_with(".ui") || state().as_text.iter().any(|f| f == file) {
        return None;
    }
    let doc = Document::read(&String::from_utf8(file_manager::read_file(file)?).ok()?)?;
    (!doc.tops().is_empty()).then_some(doc)
}

/// Shows the file in front as text. The surface is gone afterwards, so this
/// waits for the end of the callback.
pub fn show_text_soon(file: &str) {
    let file = String::from(file);
    let timer = alloc::rc::Rc::new(core::cell::Cell::new(0));
    let own = timer.clone();
    timer.set(ui::set_timer(1, move || {
        ui::kill_timer(own.get());
        state().as_text.push(file.clone());
        leave(&file);
        reopen_active();
    }));
}

/// Back from the text to the window. Tells whether the file has one.
pub fn show_window(file: &str) -> bool {
    state().as_text.retain(|f| f != file);
    if load(file).is_none() {
        return false;
    }
    reopen_active();
    true
}

/// Changed text may no longer fit what undo knows.
fn leave(file: &str) {
    let state = state();
    state.done.retain(|step| step.file != file);
    state.undone.retain(|step| step.file != file);
    state.file.clear();
    state.drag = None;
}

pub fn queue(file: &str, event: Event) {
    let state = state();
    if let (Event::Move { .. }, Some((_, last @ Event::Move { .. }))) = (&event, state.events.last_mut()) {
        *last = event;
        return;
    }
    if matches!(event, Event::Move { .. }) && state.drag.is_none() && state.events.is_empty() {
        return;
    }
    state.events.push((String::from(file), event));
    if state.timer == 0 {
        state.timer = ui::set_timer(1, run_events);
    }
}

fn run_events() {
    let state = state();
    ui::kill_timer(core::mem::take(&mut state.timer));
    for (file, event) in core::mem::take(&mut state.events) {
        let Some(surface) = surface(&file) else { continue };
        match event {
            Event::Down { x, y, drag, .. } => down(&file, x, y, drag),
            Event::Move { x, y } => moved(&file, x, y),
            Event::Up { x, y } => up(&file, x, y),
            Event::DoubleClick { x, y } => double_click(&file, x, y),
            Event::Drop { x, y, kind } => {
                let spot = edit::spot(surface.document(), surface.places(), x, y, None);
                add(&file, &kind, spot);
            }
            Event::Add { kind } => {
                let spot = edit::spot_beside(surface.document(), surface.selected());
                add(&file, &kind, spot);
            }
            Event::Hover(at) => {
                let spot = at.and_then(|(x, y)| edit::spot(surface.document(), surface.places(), x, y, None));
                surface.show_mark(spot.map(|spot| spot.mark));
            }
            Event::Zoom(delta) => surface.zoom_by(delta),
            Event::Measure => {}
        }
    }
}

// ── Selection ───────────────────────────────────────────────────

fn show(file: &str, doc: Document, selected: Path) {
    let Some(surface) = surface(file) else { return };
    // What was selected may be gone; its container is still there.
    let mut selected = selected;
    while selected.len() > 1 && doc.widget(&selected).is_none() {
        selected.pop();
    }
    if doc.widget(&selected).is_none() {
        selected = edit::first_window(&doc);
    }
    let s = app();
    s.form_editor.leave();
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    s.inspector_panel.show_details(crate::ui::window_details::of(&doc, &selected));
    surface.show(doc, selected);
    state().file = String::from(file);
}

fn select(file: &str, path: Path) {
    let Some(surface) = surface(file) else { return };
    show(file, surface.document().clone(), path);
}

/// The window's tab came to the front, or its file was opened.
pub fn enter(file: &str) {
    let Some(surface) = surface(file) else { return };
    state().drag = None;
    let mut doc = surface.document().clone();
    // Git or another program may have changed the file.
    let text = file_manager::read_file(file).and_then(|data| String::from_utf8(data).ok());
    if let Some(new) = text.filter(|text| *text != doc.write()).and_then(|text| Document::read(&text)) {
        leave(file);
        doc = new;
    }
    show(file, doc, surface.selected().clone());
    surface.focus();
}

pub fn select_element(name: Option<&str>) {
    let Some(path) = name.and_then(read_path) else { return };
    let file = state().file.clone();
    select(&file, path.clone());
    if let Some(surface) = surface(&file) {
        surface.reveal(&path);
    }
}

/// The list of elements knows a widget as `0.1.2`.
pub fn write_path(path: &[usize]) -> String {
    path.iter().map(|i| format!("{i}")).collect::<Vec<_>>().join(".")
}

fn read_path(name: &str) -> Option<Path> {
    name.split('.').map(|i| i.parse().ok()).collect()
}

pub fn is_active() -> bool {
    let s = app();
    !s.window_editor.file.is_empty()
        && s.file_mgr.active_file().is_some_and(|file| file.path == s.window_editor.file)
        && surface(&s.window_editor.file).is_some()
}

pub fn has_keys() -> bool {
    is_active() && surface(&state().file).is_some_and(|surface| surface.has_focus())
}

/// One widget at a time is selected; all of them is the window.
pub fn select_all() {
    if let Some((file, _, selected)) = current() {
        select(&file, selected[..1].to_vec());
    }
}

/// Escape: stop dragging, else select the container.
pub fn escape() {
    let Some((file, doc, mut selected)) = current() else { return };
    if let Some(surface) = surface(&file) {
        surface.clear_tool();
        surface.show_mark(None);
    }
    if let Some(drag) = state().drag.take() {
        return show(&file, drag.start, selected);
    }
    if selected.len() > 1 {
        selected.pop();
    }
    show(&file, doc, selected);
}

// ── Mouse ───────────────────────────────────────────────────────

fn down(file: &str, x: i32, y: i32, drag: bool) {
    let Some(surface) = surface(file) else { return };
    let start = surface.document().clone();
    let grip = match surface.hit(x, y) {
        Hit::Edge(right, below) => Some(Grip::Edge(right, below)),
        Hit::Widget(path) => {
            select(file, path.clone());
            Some(Grip::Widget(path)).filter(|_| !matches!(surface.selected().len(), 0 | 1))
        }
        Hit::Nothing => {
            select(file, surface.selected()[..1].to_vec());
            None
        }
    };
    state().file = String::from(file);
    state().drag = grip.filter(|_| drag).map(|grip| Drag { from: (x, y), start, grip, moved: false });
}

fn resized(drag: &Drag, top: &[usize], x: i32, y: i32) -> Option<Document> {
    let Grip::Edge(right, below) = drag.grip else { return None };
    let (w, h) = layout::window_size(&drag.start, top);
    let mut doc = drag.start.clone();
    let mut set = |name: &str, size: i32| {
        let size = ((size + 4).div_euclid(8) * 8).clamp(80, 4096);
        doc.set_property(top, name, Some(&format!("{size}")));
    };
    if right {
        set("default-width", w + x - drag.from.0);
    }
    if below {
        set("default-height", h + y - drag.from.1);
    }
    Some(doc)
}

fn moved(file: &str, x: i32, y: i32) {
    let Some(surface) = surface(file).filter(|_| state().file == file) else { return };
    let Some(drag) = state().drag.as_mut() else { return };
    if !drag.moved && (x - drag.from.0).abs() <= 3 && (y - drag.from.1).abs() <= 3 {
        return;
    }
    drag.moved = true;
    match &drag.grip {
        Grip::Widget(path) => {
            let spot = edit::spot(surface.document(), surface.places(), x, y, Some(path));
            surface.show_mark(spot.map(|spot| spot.mark));
        }
        Grip::Edge(..) => {
            let top = surface.selected().clone();
            if let Some(doc) = resized(drag, &top, x, y) {
                surface.show(doc, top);
            }
        }
    }
}

fn up(file: &str, x: i32, y: i32) {
    let Some(surface) = surface(file).filter(|_| state().file == file) else { return };
    let Some(drag) = state().drag.take().filter(|drag| drag.moved) else { return };
    surface.show_mark(None);
    let selected = surface.selected().clone();
    if let Some(doc) = resized(&drag, &selected, x, y) {
        return commit_from("Move/Resize Control", file, (drag.start, selected.clone()), doc, selected);
    }
    let Grip::Widget(path) = &drag.grip else { return };
    let Some(spot) = edit::spot(&drag.start, surface.places(), x, y, Some(path)) else { return };
    let mut doc = drag.start;
    if let Some(path) = edit::move_to(&mut doc, path, &spot) {
        commit("Move/Resize Control", file, doc, path);
    }
}

fn double_click(file: &str, x: i32, y: i32) {
    state().drag = None;
    let Some(surface) = surface(file) else { return };
    let Hit::Widget(path) = surface.hit(x, y) else { return };
    let doc = surface.document().clone();
    let all = edit::signals(&doc, &path);
    // One that is connected already, else the most important one.
    let Some((signal, handler)) = all.iter().find(|(_, handler)| !handler.is_empty()).or(all.first()) else {
        return say(t("This control has no events"));
    };
    open_handler(file, doc, path, signal, handler);
}

fn add(file: &str, kind: &str, spot: Option<Spot>) {
    let (Some(surface), Some(class)) = (surface(file), catalog::find(kind)) else { return };
    let mut doc = surface.document().clone();
    match spot.and_then(|spot| edit::add_new(&mut doc, &spot, class)) {
        Some(path) => {
            commit("Add Control", file, doc, path);
            surface.focus();
        }
        None => say(t("There is no room here. Add a box or a grid first.")),
    }
}

// ── Saving and undo ─────────────────────────────────────────────

fn save(file: &str, doc: &Document) -> bool {
    let done = file_manager::write_file(file, doc.write().as_bytes());
    super::source_control::reload_changed_files();
    done
}

fn commit(label: &'static str, file: &str, doc: Document, selected: Path) {
    let Some(surface) = surface(file) else { return };
    commit_from(label, file, (surface.document().clone(), surface.selected().clone()), doc, selected);
}

fn commit_from(label: &'static str, file: &str, before: (Document, Path), doc: Document, selected: Path) {
    if before.0 == doc {
        return show(file, doc, selected);
    }
    if !save(file, &doc) {
        say(t("The file could not be saved"));
        return show(file, before.0, before.1);
    }
    let state = state();
    state.undone.retain(|step| step.file != file);
    state.done.push(Step { label, file: String::from(file), before, after: (doc.clone(), selected.clone()) });
    if state.done.len() > 100 {
        state.done.remove(0);
    }
    show(file, doc, selected);
    say("");
}

pub fn undo() {
    let state = state();
    let Some(index) = state.done.iter().rposition(|step| step.file == state.file) else { return };
    let step = state.done.remove(index);
    let (doc, selected) = step.before.clone();
    if !save(&step.file, &doc) {
        state.done.insert(index, step);
        return say(t("Could not undo designer action"));
    }
    show(&step.file, doc, selected);
    say(&tf("Undid {}", &[&t(step.label)]));
    state.undone.push(step);
}

pub fn redo() {
    let state = state();
    let Some(index) = state.undone.iter().rposition(|step| step.file == state.file) else { return };
    let step = state.undone.remove(index);
    let (doc, selected) = step.after.clone();
    if !save(&step.file, &doc) {
        state.undone.insert(index, step);
        return say(t("Could not redo designer action"));
    }
    show(&step.file, doc, selected);
    say(&tf("Redid {}", &[&t(step.label)]));
    state.done.push(step);
}

// ── Actions ─────────────────────────────────────────────────────

fn current() -> Option<(String, Document, Path)> {
    let file = state().file.clone();
    let surface = surface(&file)?;
    Some((file, surface.document().clone(), surface.selected().clone()))
}

pub fn delete_selected() {
    let Some((file, mut doc, mut selected)) = current() else { return };
    if doc.remove(&selected).is_some() {
        selected.pop();
        commit("Delete Control", &file, doc, selected);
    }
}

pub fn copy() -> bool {
    let Some((_, doc, selected)) = current().filter(|(_, _, selected)| selected.len() > 1) else { return false };
    state().clipboard = doc.widget(&selected).cloned();
    true
}

pub fn cut() {
    if copy() {
        delete_selected();
    }
}

fn insert(widget: &Element, beside: Option<&[usize]>) {
    let Some((file, mut doc, selected)) = current() else { return };
    let spot = edit::spot_beside(&doc, beside.unwrap_or(&selected));
    match spot.and_then(|spot| edit::add_copy(&mut doc, &spot, widget)) {
        Some(path) => commit("Paste Control", &file, doc, path),
        None => say(t("There is no room here. Add a box or a grid first.")),
    }
}

pub fn paste() {
    if let Some(widget) = state().clipboard.clone() {
        insert(&widget, None);
    }
}

pub fn duplicate() {
    let Some((_, doc, selected)) = current().filter(|(_, _, selected)| selected.len() > 1) else { return };
    let Some(widget) = doc.widget(&selected).cloned() else { return };
    let (index, parent) = selected.split_last().expect("checked above");
    // Beside it, not into it.
    let mut spot = edit::spot_beside(&doc, parent);
    if let Some(spot) = spot.as_mut().filter(|spot| spot.parent == parent && spot.cell.is_none()) {
        spot.index = index + 1;
    }
    let (Some(spot), file) = (spot, state().file.clone()) else { return };
    let mut doc = doc;
    if let Some(path) = edit::add_copy(&mut doc, &spot, &widget) {
        commit("Paste Control", &file, doc, path);
    }
}

pub fn nudge(dx: i32, dy: i32, _resize: bool) {
    let Some((file, mut doc, selected)) = current() else { return };
    if let Some(path) = edit::nudge(&mut doc, &selected, dx.signum(), dy.signum()) {
        commit("Move/Resize Control", &file, doc, path);
    }
}

// ── Properties ──────────────────────────────────────────────────

/// Column and row belong to the place in the grid.
pub const CELL: [&str; 4] = ["column", "row", "column-span", "row-span"];

pub fn set_property(name: &str, value: &str) {
    let Some((file, mut doc, path)) = current() else { return };
    let class = doc.class(&path);
    let result = if name == "id" {
        doc.set_id(&path, value)
    } else if CELL.contains(&name) {
        let least = i32::from(name.ends_with("span"));
        match value.parse::<i32>().ok().filter(|v| (least..256).contains(v)) {
            Some(value) => Ok(doc.set_layout(&path, name, value)),
            None => Err("This value does not fit"),
        }
    } else {
        match catalog::properties(&class).find(|p| p.0 == name) {
            Some(property) if catalog::accepts(property, value) => {
                // What GTK does anyway need not be in the file. Expanding is
                // different: saying no there overrules what is inside.
                let usual = value.is_empty() || value == property.2;
                let says_no = matches!(name, "hexpand" | "vexpand") && !value.is_empty();
                let absent = doc.property(&path, name).is_none();
                if !(usual && absent) {
                    doc.set_property(&path, name, Some(value).filter(|_| !usual || says_no));
                }
                Ok(())
            }
            _ => Err("This value does not fit"),
        }
    };
    if let Err(err) = result {
        say(t(err));
        // The field shows the valid value again.
        return select(&file, path);
    }
    commit("Edit Control Property", &file, doc, path);
}

/// A row of the events page: name the function and open it.
pub fn set_event(signal: &str, handler: &str) {
    let Some((file, mut doc, path)) = current() else { return };
    let bound = doc.signals(&path).into_iter().any(|(name, _)| name == signal);
    if handler.is_empty() && bound {
        // The function stays, it may be in use elsewhere.
        doc.set_signal(&path, signal, "", false);
        return commit("Edit Control Property", &file, doc, path);
    }
    open_handler(&file, doc, path, signal, handler);
}

/// The file with the functions: beside the window and named like it, or one
/// that has the function already.
fn source_file(file: &str, handler: &str) -> Option<(String, Source)> {
    let stem = file.strip_suffix(".ui")?;
    let folder = crate::util::path::parent(file);
    let mut all: Vec<(String, Source)> = Vec::new();
    for entry in anyos_std::fs::read_dir(folder).ok()? {
        let ending = entry.name.rsplit('.').next().unwrap_or("");
        if let Some((_, source)) = code::SOURCES.iter().find(|(e, _)| *e == ending) {
            all.push((crate::util::path::join(folder, &entry.name), *source));
        }
    }
    let own = all.iter().find(|(path, _)| path.rsplit_once('.').is_some_and(|(p, _)| p == stem)).cloned();
    let has = |path: &str, source: Source| {
        let text = file_manager::read_file(path).and_then(|data| String::from_utf8(data).ok());
        text.is_some_and(|text| code::find(source, &text, handler).is_some())
    };
    let known = all.into_iter().find(|(path, source)| has(path, *source));
    known.or(own)
}

/// Connects the signal to its function, writes the function if there is none
/// and opens it.
fn open_handler(file: &str, mut doc: Document, path: Path, signal: &str, handler: &str) {
    let class = doc.class(&path);
    let usual = code::handler_name(&doc.id(&path).unwrap_or_default().to_ascii_lowercase(), signal);
    let handler = if handler.is_empty() { &usual } else { handler };
    if !code::is_function_name(handler) {
        return say(t("Names consist of letters, digits and underscores."));
    }
    let Some((source_path, source)) = source_file(file, handler) else {
        return say(t("There is no source file for this window beside it"));
    };
    // What was typed there is saved first.
    let s = app();
    if let Some(index) = s.file_mgr.find_open(&source_path).filter(|index| s.file_mgr.files[*index].modified) {
        save_tab(index);
    }
    let text = file_manager::read_file(&source_path).and_then(|data| String::from_utf8(data).ok());
    let Some(mut text) = text else { return say(t("Could not read the selected file")) };
    if code::find(source, &text, handler).is_none() {
        let window = edit::window_class(&doc, &path[..1]);
        let Some(new) = code::add(source, &text, handler, &class, signal, window.as_deref()) else {
            return say(t("The source file has no block for functions of the window"));
        };
        if !file_manager::write_file(&source_path, new.as_bytes()) {
            return say(t("The file could not be saved"));
        }
        text = new;
    }
    doc.set_signal(&path, signal, handler, source == Source::Rust);
    commit("Edit Control Property", file, doc, path);
    open_file(&source_path);
    super::source_control::reload_changed_files();
    // Into the function, ready to type.
    let line = code::find(source, &text, handler).unwrap_or(0);
    let inside = text.lines().skip(line).position(|l| l.trim_end().ends_with('{')).map_or(line, |i| line + i + 1);
    let column = text.lines().nth(inside).map_or(0, str::len);
    super::assist::open_at(&source_path, super::lsp::Position { line: inside as u32, column: column as u32 });
}

// ── Trying out ──────────────────────────────────────────────────

/// GTK itself shows the window, with its own look and behaviour.
pub fn try_out(file: &str) {
    const TOOL: &str = "/usr/bin/gtk4-builder-tool";
    const COPY: &str = "/tmp/studio-window.ui";
    let Some(surface) = surface(file) else { return };
    let linux = super::workspace::LINUX;
    if file_manager::stamp(&format!("{linux}{TOOL}")).is_none() {
        return crate::ui::workloads_dialog::offer(workloads::WINDOWS);
    }
    let doc = surface.document();
    if !file_manager::write_file(&format!("{linux}{COPY}"), doc.for_preview().as_bytes()) {
        return say(t("The file could not be saved"));
    }
    let id = doc.id(&surface.selected()[..1]).map(|id| format!(" --id={id}")).unwrap_or_default();
    let program = "/System/bin/lxegui";
    let child = anyos_std::process::spawn(program, &format!("{program} {TOOL} preview{id} {COPY}"));
    if child == u32::MAX {
        return say(t("The window could not be opened"));
    }
    anyos_std::process::detach(child);
    say(t("GTK opens the window"));
}
