//! Which program to debug, and its arguments.
use alloc::{rc::Rc, string::String, vec::Vec};
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::Widget;

use crate::logic::debugging::Begin;


pub fn show(
    root: &str,
    programs: Vec<String>,
    old: Option<String>,
    start: Option<Begin>,
    accept: impl Fn(String, String) + 'static,
) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Program and Arguments"), -1, -1, 460, 236);
    win.set_modal(&crate::app().main_window());
    let id = win.id();
    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);

    let label = |text: &str, y| {
        let label = ui::Label::new(text);
        label.set_position(20, y);
        label.set_size(420, 18);
        label.set_text_color(tc.text_secondary);
        content.add(&label);
    };
    label(t("Program"), 18);
    let names: Vec<&str> = programs
        .iter()
        .map(|p| p.strip_prefix(root).unwrap_or(p).trim_start_matches('/'))
        .collect();
    let list = ui::DropDown::new(&names.join("|"));
    list.set_position(20, 40);
    list.set_size(420, 32);
    let marked = old.and_then(|old| programs.iter().position(|p| *p == old)).unwrap_or(0);
    list.set_selected_index(marked as u32);
    content.add(&list);

    label(t("Arguments"), 88);
    let field = ui::TextField::new();
    field.set_position(20, 110);
    field.set_size(420, 32);
    field.set_placeholder(t("None"));
    if let Some(program) = programs.get(marked) {
        field.set_text(crate::app().debug.arguments(program));
    }
    content.add(&field);
    // Each program has its own arguments.
    let (input, known) = (field.id(), programs.clone());
    list.on_selection_changed(move |e| {
        if let Some(program) = known.get(e.index as usize) {
            ui::Control::from_id(input).set_text(crate::app().debug.arguments(program));
        }
    });

    let button = |text: &str, x, w, color| {
        let button = ui::Button::new(text);
        button.set_position(x, 180);
        button.set_size(w, 32);
        button.set_color(color);
        content.add(&button);
        button
    };
    let cancel = button(t("Cancel"), 206, 98, tc.control_bg);
    let text = match start {
        Some(begin) if begin.records() => t("Record"),
        Some(_) => t("Debug"),
        None => t("Apply"),
    };
    let ok = button(text, 314, 126, tc.accent);

    let (list, input) = (list.id(), field.id());
    let run = Rc::new(move || {
        let index = ui::Control::from_id(list).get_state() as usize;
        let mut buf = [0u8; 200];
        let n = ui::Control::from_id(input).get_text(&mut buf) as usize;
        let arguments = String::from_utf8_lossy(&buf[..n.min(buf.len())]).into_owned();
        ui::Window::from_id(id).destroy();
        if let Some(program) = programs.get(index) {
            accept(program.clone(), arguments);
        }
    });
    let submit = run.clone();
    field.on_submit(move |_| submit());
    ok.on_click(move |_| run());
    cancel.on_click(move |_| ui::Window::from_id(id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(id).destroy();
        }
    });
}
