//! A file in which a merge could not decide: both versions side by side, and
//! below them the result, which can be edited.
use alloc::{string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::editor_view;
use crate::app;
use crate::logic::conflicts::{self, Choice, Side};
use crate::logic::{assist, source_control};
use crate::util::path;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 620;
const HEAD: u32 = 40;

struct Window {
    id: u32,
    /// Of the file in the main editor. This window is modal, so it stays.
    index: usize,
    before: String,
    /// What both versions had at every place in the beginning.
    places: Vec<[String; 2]>,
    sides: [Side; 2],
    views: [ui::TextEditor; 2],
    result: ui::TextEditor,
    /// The place that the buttons change, among those that are left.
    chosen: usize,
    label: ui::Label,
    /// Only of use while something is left.
    choices: Vec<ui::Control>,
    accept: ui::Button,
}

static mut WINDOW: Option<Window> = None;

fn this() -> Option<&'static mut Window> {
    unsafe { (*core::ptr::addr_of_mut!(WINDOW)).as_mut() }
}

/// Shows the file with this place in the list of tabs. `line` is where the
/// user looks at it.
pub fn show(index: usize, line: usize) {
    if let Some(w) = this() {
        return ui::Control::from_id(w.id).focus();
    }
    let s = app();
    let Some(before) = assist::editor_text(index) else { return };
    let found = conflicts::find(&before);
    let (Some(chosen), Some(file)) = (conflicts::at(&found, line), s.file_mgr.files.get(index)) else { return };
    let file = file.path.clone();
    let tc = ui::theme::colors();
    let win = ui::Window::new(&tf("Merge {}", &[&path::basename(&file)]), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&s.main_window());
    let id = win.id();

    let bar = |dock, height| {
        let bar = ui::View::new();
        bar.set_dock(dock);
        bar.set_size(WIDTH, height);
        bar.set_color(tc.window_bg);
        bar
    };
    let button = |parent: &ui::View, text: &str, width, color| {
        let button = ui::Button::new(text);
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(width, 28);
        button.set_margin(0, 6, 8, 6);
        button.set_color(color);
        parent.add(&button);
        button
    };
    let title = |parent: &ui::View, text: &str| {
        let label = ui::Label::new(text);
        label.set_dock(ui::DOCK_FILL);
        label.set_margin(14, 12, 8, 0);
        label.set_text_color(tc.text);
        parent.add(&label);
        label
    };
    let editor = |text: &str, fixed: bool| {
        let editor = ui::TextEditor::new(WIDTH / 2, 200);
        editor.set_dock(ui::DOCK_FILL);
        s.config.apply_to_file(&editor, &file);
        editor.set_read_only(fixed);
        editor.set_text_bytes(text.as_bytes());
        editor_view::color(&editor, &file, &s.config.syntax_dir);
        editor
    };

    let foot = bar(ui::DOCK_BOTTOM, 48);
    win.add(&foot);
    let accept = button(&foot, t("Mark as Resolved"), 160, tc.accent);
    let cancel = button(&foot, t("Cancel"), 110, tc.control_bg);
    for button in [&accept, &cancel] {
        button.set_size(button.get_size().0, 30);
        button.set_margin(0, 9, 10, 9);
    }

    let split = ui::SplitView::new();
    split.set_dock(ui::DOCK_FILL);
    split.set_orientation(ui::ORIENTATION_VERTICAL);
    split.set_split_ratio(48);
    win.add(&split);
    let above = ui::SplitView::new();
    above.set_dock(ui::DOCK_FILL);
    above.set_split_ratio(50);
    split.add(&above);

    let mut choices: Vec<ui::Control> = Vec::new();
    let names = conflicts::names(&before, &found[chosen]);
    let sides = [Choice::Ours, Choice::Theirs].map(|choice| conflicts::side(&before, &found, choice));
    let mut pane = |side: usize, title_text: &str, action: &str, choice: Choice| {
        // Git calls the current branch HEAD.
        let name = if names[side] == "HEAD" { &s.git_state.branch[..] } else { names[side] };
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        let head = bar(ui::DOCK_TOP, HEAD);
        panel.add(&head);
        let take = button(&head, action, 124, tc.control_bg);
        take.on_click(move |_| resolve(choice));
        choices.push(ui::Control::from_id(take.id()));
        let text = if name.is_empty() { String::from(title_text) } else { alloc::format!("{title_text}  ·  {name}") };
        title(&head, &text).set_tooltip(&text);
        let view = editor(&sides[side].text, true);
        panel.add(&view);
        above.add(&panel);
        view
    };
    let views = [
        pane(0, t("My Version"), t("Keep Mine"), Choice::Ours),
        pane(1, t("Other Version"), t("Take Theirs"), Choice::Theirs),
    ];

    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    split.add(&panel);
    let head = bar(ui::DOCK_TOP, HEAD);
    panel.add(&head);
    for (icon, tooltip, step) in [("chevron-down", t("Next Conflict"), 1), ("chevron-up", t("Previous Conflict"), -1)] {
        let button = ui::PlainButton::new("");
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(28, 28);
        button.set_margin(0, 6, 6, 6);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text, 17);
        button.set_tooltip(tooltip);
        button.on_click(move |_| go(step));
        head.add(&button);
        choices.push(ui::Control::from_id(button.id()));
    }
    let both = button(&head, t("Keep Both"), 124, tc.control_bg);
    both.on_click(|_| resolve(Choice::Both));
    choices.push(ui::Control::from_id(both.id()));
    let label = title(&head, "");
    let result = editor(&before, false);
    panel.add(&result);

    result.on_text_changed(|_| refresh());
    accept.on_click(|_| finish());
    cancel.on_click(|_| close());
    win.on_close(|_| close());
    win.on_key_down(|e| {
        // Work is not thrown away by one key.
        if e.keycode == ui::KEY_ESCAPE && this().is_some_and(|w| w.text() == w.before) {
            close();
        }
    });
    let places = found.iter().map(|c| conflicts::versions(&before, c)).collect();
    unsafe { WINDOW = Some(Window { id, index, before, places, sides, views, result, chosen, label, choices, accept }) };
    go(0);
}

fn close() {
    if let Some(w) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
        ui::Window::from_id(w.id).destroy();
    }
}

impl Window {
    fn text(&self) -> String {
        self.result.text_bytes().and_then(|text| String::from_utf8(text).ok()).unwrap_or_default()
    }

    /// Colours all places that are left, the chosen one stronger.
    fn mark(&self, text: &str, found: &[conflicts::Conflict]) {
        let accent = ui::theme::colors().accent & 0x00FF_FFFF;
        let color = |chosen: bool| accent | if chosen { 0x4C00_0000 } else { 0x1A00_0000 };
        let left: Vec<_> = found.iter().map(|c| conflicts::versions(text, c)).collect();
        let origins = conflicts::origins(&self.places, &left);
        for (side, view) in self.sides.iter().zip(&self.views) {
            view.clear_highlights();
            for (i, place) in origins.iter().enumerate().filter_map(|(i, o)| Some((i, side.places.get((*o)?)?))) {
                (place.0..place.0 + place.1).for_each(|line| view.highlight_line(line as u32, color(i == self.chosen)));
                if i == self.chosen {
                    view.set_cursor(place.0 as u32, 0);
                    reveal(view, place.0, place.0 + place.1);
                }
            }
        }
        self.result.clear_highlights();
        for (i, place) in found.iter().enumerate() {
            (place.start..=place.end).for_each(|line| self.result.highlight_line(line as u32, color(i == self.chosen)));
        }
    }
}

/// Shows these lines in the middle. The control centres a line that is out of
/// sight, so the view starts from the top.
fn reveal(view: &ui::TextEditor, first: usize, last: usize) {
    for line in [0, (first + last) / 2, last] {
        view.ensure_line_visible(line as u32);
    }
}

/// The result has changed.
fn refresh() {
    let Some(w) = this() else { return };
    let text = w.text();
    let found = conflicts::find(&text);
    w.chosen = w.chosen.min(found.len().saturating_sub(1));
    w.mark(&text, &found);
    w.choices.iter().for_each(|control| control.set_enabled(!found.is_empty()));
    w.accept.set_text(t(if found.is_empty() { "Mark as Resolved" } else { "Apply" }));
    w.label.set_text(&if found.is_empty() {
        alloc::format!("{}  ·  {}", t("Result"), t("All conflicts are solved"))
    } else {
        alloc::format!("{}  ·  {}", t("Result"), tf("Conflict {} of {}", &[&(w.chosen + 1), &found.len()]))
    });
}

fn go(step: i32) {
    let Some(w) = this() else { return };
    let found = conflicts::find(&w.text());
    if !found.is_empty() {
        w.chosen = (w.chosen.min(found.len() - 1) as i32 + step).rem_euclid(found.len() as i32) as usize;
        let line = found[w.chosen].start as u32;
        w.result.set_cursor(line, 0);
        reveal(&w.result, found[w.chosen].start, found[w.chosen].end + 1);
    }
    refresh();
    w.result.focus();
}

fn resolve(choice: Choice) {
    let Some(w) = this() else { return };
    let text = w.text();
    let Some(place) = conflicts::find(&text).get(w.chosen).copied() else { return };
    let new = conflicts::resolve(&text, &place, choice);
    w.result.replace_range((place.start as u32, 0), (place.end as u32 + 1, 0), &new);
    go(0);
}

/// The file gets the result. Git learns about it once nothing is left.
fn finish() {
    let Some(w) = this() else { return };
    let (index, text) = (w.index, w.text());
    close();
    if app().editor_view.editor_widget(index).is_some_and(|editor| editor.follow_text(text.as_bytes())) {
        assist::changed(index);
    }
    if conflicts::find(&text).is_empty() {
        source_control::finish_conflicts();
    } else {
        source_control::go_to_conflict(0);
    }
}
