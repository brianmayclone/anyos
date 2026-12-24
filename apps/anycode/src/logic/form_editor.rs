//! Working on a form: selecting, dragging, keys, properties and undo.

use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;

use super::commands::{jump_to_text_in_active_editor, open_file, save_tab};
use super::designer::{self, windows_forms, DesignerControl, DesignerDocument, Toolkit};
use super::storyboard;
use super::designer_arrange::{align, free_place, snap, Align, Edges, Guide, Rect};
use crate::app;
use crate::ui::designer_surface::{DesignerSurface, Hit};

/// What the user does on the design surface, in the form's coordinates.
pub enum Event {
    Down { x: i32, y: i32, more: bool, drag: bool },
    Move { x: i32, y: i32 },
    Up { x: i32, y: i32 },
    DoubleClick { x: i32, y: i32 },
    Drop { x: i32, y: i32, kind: String },
    Add { kind: String },
    /// Something is dragged over the sheet, or no longer.
    Hover(Option<(i32, i32)>),
    Zoom(i32),
    Measure,
}

struct Step {
    label: &'static str,
    file: String,
    before: (DesignerDocument, Vec<String>),
    after: (DesignerDocument, Vec<String>),
}

/// Old and new name if a step renamed a control.
fn renamed(before: &DesignerDocument, after: &DesignerDocument) -> Option<(String, String)> {
    if before.controls.len() != after.controls.len() {
        return None;
    }
    let mut pairs = before.controls.iter().zip(&after.controls);
    let same = |(a, b): &(&DesignerControl, &DesignerControl)| {
        a.name != b.name && a.kind == b.kind && after.control(&a.name).is_none() && before.control(&b.name).is_none()
    };
    pairs.find(same).map(|(a, b)| (a.name.clone(), b.name.clone()))
}

/// Storyboards know controls by name.
fn follow_name(file: &str, before: &DesignerDocument, after: &DesignerDocument) {
    let Some((old, new)) = renamed(before, after) else { return };
    if after.toolkit == Toolkit::WindowsForms {
        let path = designer::events_file_for_designer(file);
        let code = anyos_std::fs::read_to_string(&path).ok();
        if let Some(code) = code.and_then(|code| windows_forms::rename_in_code(&code, &after.form_name, &old, &new)) {
            if anyos_std::fs::write_bytes(&path, code.as_bytes()).is_err() {
                say(t("Could not write file"));
            }
        }
        return;
    }
    let s = app();
    let Some(project) = s.current_project.as_ref() else { return };
    let mut changed = false;
    for path in storyboard::discover_storyboards(&project.root) {
        let Some(mut doc) = storyboard::load_storyboard(&path) else { continue };
        let of_control = |segue: &&mut storyboard::StoryboardSegue| {
            segue.from_form == before.form_name && segue.from_control == old
        };
        let mut found = false;
        doc.segues.iter_mut().filter(of_control).for_each(|segue| {
            segue.from_control = new.clone();
            found = true;
        });
        changed |= found && storyboard::save_storyboard(&path, &doc).is_ok();
    }
    if changed {
        s.editor_view.refresh_storyboards();
    }
}

enum Grip {
    /// The controls, and what a click without moving does to the selection.
    Controls { names: Vec<String>, only: Option<String> },
    Edge(String, Edges),
    Form(Edges),
    Band(Vec<String>),
}

struct Drag {
    file: String,
    from: (i32, i32),
    start: DesignerDocument,
    selected: Vec<String>,
    grip: Grip,
    moved: bool,
}

#[derive(Default)]
pub struct FormEditor {
    pub file: String,
    pub selected: Vec<String>,
    drag: Option<Drag>,
    done: Vec<Step>,
    undone: Vec<Step>,
    clipboard: Vec<DesignerControl>,
    pasted: i32,
    events: Vec<(String, Event)>,
    timer: u32,
    measure_timer: u32,
}

impl FormEditor {
    /// The one control whose details are shown.
    pub fn single(&self) -> Option<&str> {
        match &self.selected[..] {
            [name] => Some(name),
            _ => None,
        }
    }

    pub fn leave(&mut self) {
        self.file.clear();
        self.selected.clear();
        self.drag = None;
    }
}

fn state() -> &'static mut FormEditor {
    &mut app().form_editor
}

fn say(text: &str) {
    app().status.set_analysis_status(text);
}

fn surface(file: &str) -> Option<&'static mut DesignerSurface> {
    app().editor_view.designer_surface(file)
}

// ── Events ──────────────────────────────────────────────────────

/// Callbacks of the surface may not change the surface; that happens after.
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

/// Containers place their content with the next frame.
pub fn measure_soon(file: &str) {
    let file = String::from(file);
    let state = state();
    if state.measure_timer != 0 {
        ui::kill_timer(state.measure_timer);
    }
    state.measure_timer = ui::set_timer(40, move || {
        ui::kill_timer(core::mem::take(&mut self::state().measure_timer));
        queue(&file, Event::Measure);
    });
}

fn run_events() {
    let state = state();
    ui::kill_timer(core::mem::take(&mut state.timer));
    for (file, event) in core::mem::take(&mut state.events) {
        match event {
            Event::Down { x, y, more, drag } => down(&file, x, y, more, drag),
            Event::Move { x, y } => moved(&file, x, y),
            Event::Up { x, y } => up(&file, x, y),
            Event::DoubleClick { x, y } => double_click(&file, x, y),
            Event::Drop { x, y, kind } => drop_control(&file, &kind, x, y),
            Event::Add { kind } => {
                let Some(surface) = surface(&file) else { continue };
                // Into the selected container, or beside the selected control.
                let doc = surface.document();
                let selected = match app().form_editor.selected.as_slice() {
                    [one] if app().form_editor.file == file => doc.control(one),
                    _ => None,
                };
                let container = selected.and_then(|c| {
                    if designer::holds_controls(&c.kind) { Some(c.name.clone()) } else { c.parent_name().map(String::from) }
                });
                add_control(&file, &kind, container, None);
            }
            Event::Hover(_) => {}
            Event::Zoom(delta) => {
                if let Some(surface) = surface(&file) {
                    surface.zoom_by(delta);
                }
            }
            Event::Measure => {
                if let Some(surface) = surface(&file) {
                    surface.measure();
                }
            }
        }
    }
}

// ── Selection ───────────────────────────────────────────────────

/// Show the document and the selection everywhere.
fn show(file: &str, doc: DesignerDocument, selected: Vec<String>) {
    let s = app();
    s.selected_storyboard_file.clear();
    s.selected_storyboard_segue.clear();
    let selected: Vec<String> = selected.into_iter().filter(|name| doc.control(name).is_some()).collect();
    if let Some(surface) = surface(file) {
        surface.show(doc.clone(), &selected);
    }
    s.form_editor.file = String::from(file);
    s.form_editor.selected = selected;
    s.inspector_panel.show_form(&doc, &s.form_editor.selected);
    s.editor_view.refresh_storyboards_for_designer(file);
}

fn select(file: &str, names: Vec<String>) {
    let Some(surface) = surface(file) else { return };
    let doc = surface.document().clone();
    show(file, doc, names);
}

/// A form's tab came to the front, or its file was opened.
pub fn enter(file: &str) {
    let Some(surface) = surface(file) else { return };
    let keep = if state().file == file { state().selected.clone() } else { Vec::new() };
    state().drag = None;
    let doc = surface.document().clone();
    show(file, doc, keep);
    surface.focus();
}

/// Chosen in the list of elements; `None` is the form.
pub fn select_element(name: Option<&str>) {
    let file = state().file.clone();
    select(&file, name.map(String::from).into_iter().collect());
    if let Some((surface, name)) = surface(&file).zip(name) {
        surface.reveal(name);
    }
}

pub fn is_active() -> bool {
    let s = app();
    !s.form_editor.file.is_empty()
        && s.file_mgr.active_file().is_some_and(|file| file.path == s.form_editor.file)
}

/// The keys belong to the form and not to a field beside it.
pub fn has_keys() -> bool {
    is_active() && surface(&state().file).is_some_and(|surface| surface.has_focus())
}

pub fn select_all() {
    let file = state().file.clone();
    let Some(surface) = surface(&file) else { return };
    // The neighbours of what is selected.
    let doc = surface.document();
    let container = state().selected.last().and_then(|name| doc.control(name)).and_then(|c| doc.container_of(c));
    let names = doc.children(container.map(|c| c.name.as_str()));
    select(&file, names.into_iter().filter(|name| surface.bounds(name).is_some()).collect());
}

/// Escape: stop dragging, else select the container, at last the form.
pub fn escape() {
    let state = state();
    let file = state.file.clone();
    let Some(surface) = surface(&file) else { return };
    surface.clear_tool();
    if let Some(drag) = state.drag.take() {
        return show(&file, drag.start, drag.selected);
    }
    let doc = surface.document();
    let outer = state.selected.last().and_then(|name| doc.control(name)).and_then(|c| doc.container_of(c));
    let outer = outer.map(|c| c.name.clone());
    select(&file, outer.into_iter().collect());
}

// ── Mouse ───────────────────────────────────────────────────────

fn down(file: &str, x: i32, y: i32, more: bool, drag: bool) {
    let Some(surface) = surface(file) else { return };
    let start = surface.document().clone();
    let mut selected = if state().file == file { state().selected.clone() } else { Vec::new() };
    let grip = match surface.hit(x, y) {
        Hit::ControlEdge(name, edges) => Grip::Edge(name, edges),
        Hit::FormEdge(edges) => Grip::Form(edges),
        Hit::Control(name) => {
            let was = selected.iter().position(|n| *n == name);
            let mut only = None;
            match (was, more) {
                (Some(index), true) if drag => {
                    selected.remove(index);
                    return select(file, selected);
                }
                (None, true) => selected.push(name),
                (None, false) => selected = alloc::vec![name],
                (Some(index), _) => {
                    if selected.len() == 1 && drag && turn_page(file, &start, &name, x) {
                        return;
                    }
                    // The clicked one is the model when lining up.
                    let name = selected.remove(index);
                    selected.push(name.clone());
                    only = Some(name);
                }
            }
            Grip::Controls { names: start.outermost(&selected), only }
        }
        Hit::Form | Hit::Nothing => {
            if !more {
                selected.clear();
            }
            Grip::Band(selected.clone())
        }
    };
    show(file, start.clone(), selected.clone());
    state().drag = drag.then(|| Drag { file: String::from(file), from: (x, y), start, selected, grip, moved: false });
}

/// A click on another tab of the selected bar shows that page.
fn turn_page(file: &str, doc: &DesignerDocument, name: &str, x: i32) -> bool {
    let Some(control) = doc.control(name).filter(|c| designer::is_paged_kind(&c.kind)) else { return false };
    let Some(bounds) = surface(file).and_then(|surface| surface.bounds(name)) else { return false };
    let page = alloc::format!("{}", designer::page_index_for_control(control, x - bounds.x));
    if control.property_value("ActivePage") == page {
        return false;
    }
    let mut next = doc.clone();
    if next.update_control_property(name, "ActivePage", &page).is_ok() {
        commit("Edit Control Property", file, next, alloc::vec![String::from(name)]);
    }
    true
}

/// What dragging to this place makes of the document.
fn dragged(drag: &Drag, x: i32, y: i32) -> (Option<DesignerDocument>, Vec<Guide>, Option<Rect>) {
    let (dx, dy) = (x - drag.from.0, y - drag.from.1);
    let Some(surface) = surface(&drag.file) else { return (None, Vec::new(), None) };
    let mut doc = drag.start.clone();
    let shifted = |guides: Vec<Guide>, at: (i32, i32)| {
        let shift = |g: Guide| {
            let (across, along) = if g.upright { at } else { (at.1, at.0) };
            Guide { at: g.at + across, from: g.from + along, to: g.to + along, ..g }
        };
        guides.into_iter().map(shift).collect::<Vec<_>>()
    };
    match &drag.grip {
        Grip::Band(_) => (None, Vec::new(), Some(Rect::between(drag.from, (x, y)))),
        Grip::Form(edges) => {
            let width = doc.width as i32 + if edges.right { dx } else { 0 };
            let height = doc.height as i32 + if edges.bottom { dy } else { 0 };
            let tidy = |v: i32| ((v + 4).div_euclid(8) * 8).clamp(160, 4096) as u32;
            let width = if edges.right { tidy(width) } else { doc.width };
            let height = if edges.bottom { tidy(height) } else { doc.height };
            doc.resize_form(width, height);
            (Some(doc), Vec::new(), None)
        }
        Grip::Edge(name, edges) => {
            let Some(control) = drag.start.control(name) else { return (None, Vec::new(), None) };
            let container = drag.start.container_of(control).map(|c| c.name.clone());
            let room = surface.inside(container.as_deref());
            let mut r = control.rect();
            let pull = |r: &mut Rect, dx: i32, dy: i32| {
                if edges.left {
                    let d = dx.min(r.w - 1);
                    r.x += d;
                    r.w -= d;
                }
                if edges.right {
                    r.w = (r.w + dx).max(1);
                }
                if edges.top {
                    let d = dy.min(r.h - 1);
                    r.y += d;
                    r.h -= d;
                }
                if edges.bottom {
                    r.h = (r.h + dy).max(1);
                }
            };
            pull(&mut r, dx, dy);
            let others = neighbours(&drag.start, container.as_deref(), core::slice::from_ref(name));
            let (sx, sy, guides) = snap(r, &others, (room.w, room.h), *edges);
            pull(&mut r, sx, sy);
            let _ = doc.set_control_bounds(name, r.x, r.y, r.w as u32, r.h as u32);
            (Some(doc), shifted(guides, (room.x, room.y)), None)
        }
        Grip::Controls { names, .. } => {
            let free: Vec<String> = names.iter().filter(|name| drag.start.is_free(name)).cloned().collect();
            let Some(first) = free.last().and_then(|name| drag.start.control(name)) else {
                return (None, Vec::new(), None);
            };
            let old = drag.start.container_of(first).map(|c| c.name.clone());
            // Only controls of one container can go into another one.
            let together = free.iter().all(|name| {
                let container = drag.start.control(name).and_then(|c| drag.start.container_of(c));
                container.map(|c| &c.name) == old.as_ref()
            });
            let from = surface.inside(old.as_deref());
            let new = if together { surface.container_at(x, y, &free) } else { old.clone() };
            let to = surface.inside(new.as_deref());
            let rects: Vec<Rect> = free.iter().filter_map(|name| drag.start.control(name)).map(|c| c.rect()).collect();
            let Some(mut whole) = Rect::around(&rects) else { return (None, Vec::new(), None) };
            let (ox, oy) = if new == old { (0, 0) } else { (from.x - to.x, from.y - to.y) };
            whole.x += dx + ox;
            whole.y += dy + oy;
            let others = neighbours(&drag.start, new.as_deref(), &free);
            let (sx, sy, guides) = snap(whole, &others, (to.w, to.h), Edges::ALL);
            let page = new.as_ref().and_then(|name| doc.control(name)).filter(|c| designer::is_paged_kind(&c.kind));
            let page = page.map(|c| c.property_value("ActivePage").parse().unwrap_or(0));
            // Together they stop at the edge and keep their distances.
            let keep = |at: i32, len: i32, room: i32| at.min(room - len).max(0) - at;
            let (px, py) = if together {
                (sx + keep(whole.x + sx, whole.w, to.w), sy + keep(whole.y + sy, whole.h, to.h))
            } else {
                (sx, sy)
            };
            for (name, r) in free.iter().zip(&rects) {
                let at = (r.x + dx + ox + px, r.y + dy + oy + py);
                if new == old {
                    let _ = doc.set_control_bounds(name, at.0, at.1, r.w as u32, r.h as u32);
                } else {
                    doc.move_into(name, new.as_deref(), page, at);
                }
            }
            let guides = if (px, py) == (sx, sy) { guides } else { Vec::new() };
            (Some(doc), shifted(guides, (to.x, to.y)), None)
        }
    }
}

/// Places of the other controls in a container that are shown.
fn neighbours(doc: &DesignerDocument, container: Option<&str>, without: &[String]) -> Vec<Rect> {
    let page = container.and_then(|name| doc.control(name)).map(|c| c.property_value("ActivePage"));
    let page = page.and_then(|page| page.parse::<u32>().ok());
    let names = doc.children(container).into_iter().filter(|name| !without.contains(name));
    let controls = names.filter_map(|name| doc.control(&name).cloned());
    controls.filter(|c| page.is_none_or(|page| c.page_index() == page)).map(|c| c.rect()).collect()
}

fn moved(file: &str, x: i32, y: i32) {
    let Some(mut drag) = state().drag.take().filter(|drag| drag.file == file) else { return };
    if !drag.moved && (x - drag.from.0).abs() <= 2 && (y - drag.from.1).abs() <= 2 {
        state().drag = Some(drag);
        return;
    }
    drag.moved = true;
    let (doc, guides, band) = dragged(&drag, x, y);
    if let Some(surface) = surface(file) {
        surface.show_drag(doc, guides, band);
    }
    state().drag = Some(drag);
}

fn up(file: &str, x: i32, y: i32) {
    let Some(drag) = state().drag.take().filter(|drag| drag.file == file) else { return };
    if !drag.moved {
        // A click on one of several selected controls means that one.
        if let Grip::Controls { only: Some(name), .. } = drag.grip {
            select(file, alloc::vec![name]);
        }
        return;
    }
    let (doc, _, band) = dragged(&drag, x, y);
    if let (Grip::Band(before), Some(band)) = (&drag.grip, band) {
        let mut names = before.clone();
        let caught = surface(file).map_or(Vec::new(), |surface| surface.in_band(band));
        names.extend(caught.into_iter().filter(|name| !before.contains(name)));
        return show(file, drag.start, names);
    }
    match doc {
        Some(doc) => commit_from("Move/Resize Control", file, drag.start, doc, drag.selected),
        None => {
            show(file, drag.start, drag.selected);
            say(t("Its container decides where this control is"));
        }
    }
}

fn double_click(file: &str, x: i32, y: i32) {
    state().drag = None;
    let Some(surface) = surface(file) else { return };
    let (Hit::Control(name) | Hit::ControlEdge(name, _)) = surface.hit(x, y) else { return };
    let doc = surface.document().clone();
    let Some(control) = doc.control(&name) else { return };
    let Some(event) = doc.main_event(control) else {
        return say(t("This control has no events"));
    };
    let handler = doc.handler_for(Some(control), event);
    open_event(file, doc, &name, event, &handler);
}

fn drop_control(file: &str, kind: &str, x: i32, y: i32) {
    let Some(surface) = surface(file) else { return };
    let container = surface.container_at(x, y, &[]);
    let area = surface.inside(container.as_deref());
    add_control(file, kind, container, Some((x - area.x, y - area.y)));
}

/// Without a place in the container it gets a free one.
fn add_control(file: &str, kind: &str, container: Option<String>, place: Option<(i32, i32)>) {
    let Some(surface) = surface(file) else { return };
    let mut doc = surface.document().clone();
    let page = container.as_ref().and_then(|name| doc.control(name)).filter(|c| designer::is_paged_kind(&c.kind));
    let page = page.map(|c| c.property_value("ActivePage").parse().unwrap_or(0));
    let tidy = |v: i32| (v.max(0) + 4) / 8 * 8;
    let (x, y) = place.unwrap_or_else(|| {
        let area = surface.inside(container.as_deref());
        let beside = |c: &&designer::DesignerControl| {
            c.parent_name() == container.as_deref() && page.is_none_or(|page| c.page_index() == page)
        };
        let taken: Vec<_> = doc.controls.iter().filter(beside).map(|c| c.rect()).collect();
        let (w, h) = designer::default_control_size(&designer::DesignerControlKind::from_str(kind));
        free_place((area.w, area.h), &taken, (w as i32, h as i32))
    });
    match doc.add_control(kind, tidy(x), tidy(y), container.as_deref(), page) {
        Ok(name) => {
            doc.settle();
            commit("Add Control", file, doc, alloc::vec![name]);
            surface.focus();
        }
        Err(err) => say(t(err)),
    }
}

// ── Saving and undo ─────────────────────────────────────────────

/// Writes the form and its code. What the user typed there is saved first, as
/// new functions are added to that file.
pub fn save(file: &str, doc: &mut DesignerDocument) -> Result<(), &'static str> {
    save_events_file(file);
    if doc.toolkit == Toolkit::WindowsForms {
        let text = windows_forms::write(doc)?;
        anyos_std::fs::write_bytes(file, text.as_bytes()).map_err(|_| "Could not write file")?;
        doc.source = text;
        return Ok(());
    }
    let result = designer::save_designer(file, doc);
    super::source_control::reload_changed_files();
    result
}

/// The undo steps of a file no longer fit it.
pub fn forget(file: &str) {
    let state = state();
    state.done.retain(|step| step.file != file);
    state.undone.retain(|step| step.file != file);
    if state.file == file {
        state.leave();
    }
}

/// A form in C# is text that others change, too. If that happened, it is read
/// again. Tells whether the form shown is still the one in the file.
pub fn is_current(file: &str) -> bool {
    let Some(surface) = surface(file) else { return true };
    let known = surface.document();
    if known.toolkit != Toolkit::WindowsForms
        || anyos_std::fs::read_to_string(file).is_ok_and(|text| text == known.source) {
        return true;
    }
    let selected = state().selected.clone();
    let front = state().file == file;
    forget(file);
    match designer::load_designer(file) {
        Some(doc) if front => show(file, doc, selected),
        Some(doc) => surface.show(doc, &[]),
        None if front => super::design::show_text_soon(file),
        None => {}
    }
    false
}

fn changed_elsewhere() {
    say(t("The file was changed elsewhere and was read again"));
}

fn commit(label: &'static str, file: &str, doc: DesignerDocument, selected: Vec<String>) {
    let Some(before) = surface(file).map(|surface| surface.document().clone()) else { return };
    commit_from(label, file, before, doc, selected);
}

fn commit_from(
    label: &'static str,
    file: &str,
    before: DesignerDocument,
    mut doc: DesignerDocument,
    selected: Vec<String>,
) {
    if !is_current(file) {
        return changed_elsewhere();
    }
    if before.to_designer_metadata() == doc.to_designer_metadata() {
        return show(file, doc, selected);
    }
    if let Err(err) = save(file, &mut doc) {
        say(t(err));
        let selected = state().selected.clone();
        return show(file, before, selected);
    }
    follow_name(file, &before, &doc);
    let state = state();
    let old = if state.file == file { state.selected.clone() } else { Vec::new() };
    state.undone.retain(|step| step.file != file);
    state.done.push(Step {
        label,
        file: String::from(file),
        before: (before, old),
        after: (doc.clone(), selected.clone()),
    });
    if state.done.len() > 100 {
        state.done.remove(0);
    }
    show(file, doc, selected);
    super::source_control::reload_changed_files();
    say("");
}

pub fn undo() {
    let state = state();
    let Some(index) = state.done.iter().rposition(|step| step.file == state.file) else { return };
    if !is_current(&state.file) {
        return changed_elsewhere();
    }
    let step = state.done.remove(index);
    let (mut doc, selected) = step.before.clone();
    if save(&step.file, &mut doc).is_err() {
        state.done.insert(index, step);
        return say(t("Could not undo designer action"));
    }
    follow_name(&step.file, &step.after.0, &doc);
    show(&step.file, doc, selected);
    super::source_control::reload_changed_files();
    say(&tf("Undid {}", &[&t(step.label)]));
    state.undone.push(step);
}

pub fn redo() {
    let state = state();
    let Some(index) = state.undone.iter().rposition(|step| step.file == state.file) else { return };
    if !is_current(&state.file) {
        return changed_elsewhere();
    }
    let step = state.undone.remove(index);
    let (mut doc, selected) = step.after.clone();
    if save(&step.file, &mut doc).is_err() {
        state.undone.insert(index, step);
        return say(t("Could not redo designer action"));
    }
    follow_name(&step.file, &step.before.0, &doc);
    show(&step.file, doc, selected);
    super::source_control::reload_changed_files();
    say(&tf("Redid {}", &[&t(step.label)]));
    state.done.push(step);
}

// ── Actions ─────────────────────────────────────────────────────

/// The shown form and its selection, if there is one.
fn current() -> Option<(String, DesignerDocument, Vec<String>)> {
    let state = state();
    let doc = surface(&state.file)?.document().clone();
    Some((state.file.clone(), doc, state.selected.clone()))
}

pub fn delete_selected() {
    let Some((file, mut doc, selected)) = current().filter(|(_, _, selected)| !selected.is_empty()) else { return };
    doc.remove_controls(&selected);
    commit("Delete Control", &file, doc, Vec::new());
}

pub fn copy() -> bool {
    let Some((_, doc, selected)) = current().filter(|(_, _, selected)| !selected.is_empty()) else { return false };
    state().clipboard = doc.copies(&selected);
    state().pasted = 0;
    true
}

pub fn cut() {
    if copy() {
        delete_selected();
    }
}

pub fn paste() {
    let Some((file, mut doc, _)) = current() else { return };
    if state().clipboard.is_empty() {
        return;
    }
    // Several times in a row do not lie on top of each other.
    state().pasted += 1;
    let names = doc.paste(&state().clipboard, 16 * state().pasted);
    commit("Paste Control", &file, doc, names);
}

pub fn duplicate() {
    let Some((file, mut doc, selected)) = current().filter(|(_, _, selected)| !selected.is_empty()) else { return };
    let copies = doc.copies(&selected);
    let names = doc.paste(&copies, 16);
    commit("Paste Control", &file, doc, names);
}

pub fn reorder_selected(to_front: bool) {
    let Some((file, mut doc, selected)) = current() else { return };
    doc.reorder(&selected, to_front);
    commit("Change Order", &file, doc, selected);
}

pub fn align_selected(how: Align) {
    let Some((file, mut doc, selected)) = current() else { return };
    let names: Vec<String> = doc.outermost(&selected).into_iter().filter(|name| doc.is_free(name)).collect();
    // On the form, as they can be in different containers.
    let Some(surface) = surface(&file) else { return };
    let before: Vec<Rect> = names.iter().filter_map(|name| surface.bounds(name)).collect();
    if before.len() != names.len() || names.len() < 2 {
        return;
    }
    let mut after = before.clone();
    align(&mut after, how);
    for ((name, old), new) in names.iter().zip(&before).zip(&after) {
        let Some(own) = doc.control(name).map(|c| c.rect()) else { continue };
        let (x, y) = (own.x + new.x - old.x, own.y + new.y - old.y);
        let _ = doc.set_control_bounds(name, x, y, new.w as u32, new.h as u32);
    }
    commit("Move/Resize Control", &file, doc, selected);
}

/// Arrow keys move by a pixel, with Shift by eight; with Ctrl they resize.
pub fn nudge(dx: i32, dy: i32, resize: bool) {
    let Some((file, mut doc, selected)) = current() else { return };
    for name in doc.outermost(&selected).iter().filter(|name| doc.is_free(name)).cloned().collect::<Vec<_>>() {
        let Some(r) = doc.control(&name).map(|c| c.rect()) else { continue };
        let _ = if resize {
            doc.set_control_bounds(&name, r.x, r.y, (r.w + dx).max(1) as u32, (r.h + dy).max(1) as u32)
        } else {
            doc.set_control_bounds(&name, r.x + dx, r.y + dy, r.w as u32, r.h as u32)
        };
    }
    commit("Move/Resize Control", &file, doc, selected);
}

// ── Properties ──────────────────────────────────────────────────

/// Set a property of everything selected, or of the form.
pub fn set_property(property: &str, value: &str) {
    let Some((file, mut doc, selected)) = current() else { return };
    let result = if selected.is_empty() {
        doc.update_form_property(property, value)
    } else {
        selected.iter().try_for_each(|name| doc.update_control_property(name, property, value))
    };
    match result {
        Ok(()) => {
            // The control is known by its new name from now on.
            let renamed = property == "Name" && selected.len() == 1;
            let selected = if renamed { alloc::vec![String::from(value)] } else { selected };
            let label = if selected.is_empty() { "Edit Form Property" } else { "Edit Control Property" };
            commit(label, &file, doc, selected);
        }
        Err(err) => {
            say(t(err));
            // The field shows the valid value again.
            select(&file, selected);
        }
    }
}

/// A row of the events page: name the function and open it.
pub fn set_event(event: &str, handler: &str) {
    let Some((file, doc, selected)) = current() else { return };
    if selected.is_empty() {
        let usual = doc.handler_for(None, "OnLoad");
        let name = if handler.is_empty() { &usual } else { handler };
        let mut next = doc;
        next.on_load = String::from(name);
        let opened = ensure_handler(&file, &next, None, "OnLoad", name);
        return finish_event(&file, next, Vec::new(), name, opened);
    }
    let Some(control) = state().single().and_then(|name| doc.control(name)) else { return };
    let usual = doc.handler_for(Some(control), event);
    let name = control.name.clone();
    open_event(&file, doc.clone(), &name, event, if handler.is_empty() { &usual } else { handler });
}

/// Connects the control's event to its function and opens the function.
fn open_event(file: &str, mut doc: DesignerDocument, name: &str, event: &str, handler: &str) {
    let Some(control) = doc.control(name) else { return };
    if !doc.event_rows(control).iter().any(|(known, _)| *known == event) {
        return say(t("This control does not have this event"));
    }
    if let Err(err) = doc.update_control_property(name, event, handler) {
        return say(t(err));
    }
    save_events_file(file);
    let opened = ensure_handler(file, &doc, Some(name), event, handler);
    finish_event(file, doc, alloc::vec![String::from(name)], handler, opened);
}

/// Adds the function to the code of the form if it is not there. Returns the
/// path of that file.
fn ensure_handler(
    file: &str,
    doc: &DesignerDocument,
    control: Option<&str>,
    event: &str,
    handler: &str,
) -> Result<String, &'static str> {
    if doc.toolkit != Toolkit::WindowsForms {
        return designer::ensure_named_event_handler(file, handler);
    }
    let path = designer::events_file_for_designer(file);
    let code = anyos_std::fs::read_to_string(&path).map_err(|_| "The file with the code of the form is missing")?;
    let data = windows_forms::event_data(control.and_then(|name| doc.control(name)), event);
    if let Some(code) = windows_forms::ensure_handler(&code, &doc.form_name, handler, data)? {
        anyos_std::fs::write_bytes(&path, code.as_bytes()).map_err(|_| "Could not update event handler")?;
    }
    Ok(path)
}

fn save_events_file(file: &str) {
    let s = app();
    if let Some(index) = s.file_mgr.find_open(&designer::events_file_for_designer(file)) {
        if s.file_mgr.files[index].modified {
            save_tab(index);
        }
    }
}

fn finish_event(
    file: &str,
    doc: DesignerDocument,
    selected: Vec<String>,
    handler: &str,
    opened: Result<String, &'static str>,
) {
    match opened {
        Ok(path) => {
            commit("Edit Control Property", file, doc, selected);
            open_file(&path);
            jump_to_text_in_active_editor(&designer::handler_signature(file, handler));
        }
        Err(err) => say(t(err)),
    }
}
