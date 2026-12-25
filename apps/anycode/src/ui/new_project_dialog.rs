//! Choose what a new project starts with, its name and its place.
use alloc::{format, rc::Rc, string::String, vec::Vec};
use anyos_std::i18n::t;
use core::cell::RefCell;
use libanyui_client as ui;
use liblxecore::{config::LxeConfig, daemon, readiness};
use ui::Widget;

use crate::app;
use crate::logic::{
    commands::{self, PythonKind},
    java,
    program_project::Language,
    templates::{Kind, Template, GROUPS},
    workspace::{LINUX, WINDOWS},
};

const WIDTH: u32 = 720;
const HEIGHT: u32 = 440;
const LIST: u32 = 250;
const FOOTER: u32 = 54;
/// Space beside the fields.
const EDGE: i32 = 26;

/// The suggestions as they were entered, to notice when somebody changes them.
struct Choice {
    template: &'static Template,
    name: String,
    path: String,
}

pub fn show() {
    let tc = ui::theme::colors();
    let first = &GROUPS[0].members[0];
    let name = next_default_name(first);
    let path = default_project_path(&name, first.kind);

    let win = ui::Window::new(t("New Project"), -1, -1, WIDTH, HEIGHT);
    win.set_modal(&app().main_window());
    let win_id = win.id();

    let footer = ui::View::new();
    footer.set_dock(ui::DOCK_BOTTOM);
    footer.set_size(WIDTH, FOOTER);
    footer.set_color(tc.sidebar_bg);
    win.add(&footer);
    let button = |text: &str, x: i32, color: u32| {
        let button = ui::Button::new(text);
        button.set_position(x, 12);
        button.set_size(104, 30);
        button.set_color(color);
        footer.add(&button);
        button
    };
    let cancel = button(t("Cancel"), WIDTH as i32 - 20 - 104 - 10 - 104, tc.control_bg);
    let create = button(t("Create"), WIDTH as i32 - 20 - 104, tc.accent);

    let list = ui::View::new();
    list.set_dock(ui::DOCK_LEFT);
    list.set_size(LIST, HEIGHT - FOOTER);
    list.set_color(tc.sidebar_bg);
    list.set_padding(4, 10, 4, 10);
    win.add(&list);
    let tree = ui::TreeView::new(LIST, HEIGHT - FOOTER);
    tree.set_dock(ui::DOCK_FILL);
    tree.set_color(tc.sidebar_bg);
    tree.set_indent_width(12);
    tree.set_row_height(28);
    list.add(&tree);
    // Which template a row stands for, none for a group.
    let mut rows: Vec<Option<&'static Template>> = Vec::new();
    for (at, group) in GROUPS.iter().enumerate() {
        let root = tree.add_root(t(group.title));
        tree.set_node_style(root, 1);
        rows.push(None);
        for template in group.members {
            let node = tree.add_child(root, t(template.title));
            if let Some(icon) = ui::Icon::system(template.icon, ui::IconType::Outline, tc.accent, 16) {
                tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
            rows.push(Some(template));
        }
        tree.set_expanded(root, at == 0);
    }

    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);
    win.add(&content);
    let wide = WIDTH - LIST - 2 * EDGE as u32;
    let label = |text: &str, y: i32, size: u32, height: u32, color: u32| {
        let label = ui::Label::new(text);
        label.set_position(EDGE, y);
        label.set_size(wide, height);
        label.set_font_size(size);
        label.set_text_color(color);
        content.add(&label);
        label
    };
    let field = |y: i32, text: &str| {
        let field = ui::TextField::new();
        field.set_position(EDGE, y);
        field.set_size(wide, 30);
        field.set_color(tc.control_bg);
        field.set_text_color(tc.text);
        field.set_text(text);
        content.add(&field);
        field
    };
    let title = label(t(first.title), 26, 19, 26, tc.text);
    let detail = label(t(first.detail), 58, 13, 40, tc.text_secondary);
    label(t("Project name"), 122, 13, 18, tc.text);
    let name_field = field(146, &name);
    name_field.select_all();
    label(t("Location"), 196, 13, 18, tc.text);
    let path_field = field(220, &path);
    let error = label("", 268, 12, 40, tc.text);
    error.set_mark(ui::Mark::Error);

    let (name_id, path_id, error_id) = (name_field.id(), path_field.id(), error.id());
    let (title_id, detail_id, create_id) = (title.id(), detail.id(), create.id());
    let choice = Rc::new(RefCell::new(Choice { template: first, name, path }));

    // Keep the suggestions in sync until something else is entered.
    let shared = choice.clone();
    name_field.on_text_changed(move |_| {
        let mut choice = shared.borrow_mut();
        if read_string(path_id) == choice.path {
            choice.path = default_project_path(&read_string(name_id), choice.template.kind);
            ui::Control::from_id(path_id).set_text(&choice.path);
        }
    });
    let shared = choice.clone();
    let mut before = 1;
    tree.on_selection_changed(move |e| {
        // Folding a group tells the same row again.
        if core::mem::replace(&mut before, e.index) == e.index {
            return;
        }
        let chosen = rows.get(e.index as usize).copied().flatten();
        ui::Control::from_id(create_id).set_enabled(chosen.is_some());
        ui::Control::from_id(error_id).set_text("");
        let Some(template) = chosen else {
            ui::TreeView::from_id(e.id).set_expanded(e.index, true);
            let above = rows.iter().take(e.index as usize).filter(|row| row.is_none()).count();
            ui::Control::from_id(title_id).set_text(GROUPS.get(above).map_or("", |group| t(group.title)));
            ui::Control::from_id(detail_id).set_text(t("Choose a template from this group."));
            return;
        };
        ui::Control::from_id(title_id).set_text(t(template.title));
        ui::Control::from_id(detail_id).set_text(t(template.detail));
        let (mut name, path) = (read_string(name_id), read_string(path_id));
        let old = {
            let choice = shared.borrow();
            (choice.name.clone(), choice.path.clone())
        };
        if name == old.0 {
            name = next_default_name(template);
        }
        let default = default_project_path(&name, template.kind);
        // Setting the texts calls the handler of the name, so nothing is borrowed here.
        *shared.borrow_mut() = Choice { template, name: name.clone(), path: default.clone() };
        ui::Control::from_id(name_id).set_text(&name);
        if path == old.1 {
            ui::Control::from_id(path_id).set_text(&default);
        }
    });
    tree.set_selected(1);

    let make = move || {
        let template = choice.borrow().template;
        if let Some(tools) = template.tools.filter(|_| !crate::logic::linux_base::ready()) {
            ui::Control::from_id(error_id).set_text(t("Install the tools for this project first."));
            return super::workloads_dialog::offer(tools);
        }
        let name = read_string(name_id);
        // The own folder may only exist since the tools were installed.
        if read_string(path_id) == choice.borrow().path {
            let path = default_project_path(&name, template.kind);
            ui::Control::from_id(path_id).set_text(&path);
            choice.borrow_mut().path = path;
        }
        if start(template.kind, name, read_string(path_id)) {
            ui::Window::from_id(win_id).destroy();
        } else {
            ui::Control::from_id(error_id).set_text(t(&app().status.analysis_status()));
        }
    };
    let (by_button, by_name) = (make.clone(), make.clone());
    create.on_click(move |_| by_button());
    name_field.on_submit(move |_| by_name());
    path_field.on_submit(move |_| make());
    cancel.on_click(move |_| ui::Window::from_id(win_id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(win_id).destroy();
        }
    });
    name_field.focus();
}

fn start(kind: Kind, name: String, location: String) -> bool {
    match kind {
        Kind::App => commands::create_rust_ui_project_named(name, location),
        Kind::NodeApp => commands::create_node_ui_project_named(name, location),
        Kind::Website => commands::create_web_project_named(false, name, location),
        Kind::NodeWeb => commands::create_web_project_named(true, name, location),
        Kind::Driver => commands::create_driver_project_named(name, location),
        Kind::Kernel => commands::create_kernel_project_named(name, location),
        Kind::C => commands::create_program_project_named(Language::C, name, location),
        Kind::Cpp => commands::create_program_project_named(Language::Cpp, name, location),
        Kind::Rust => commands::create_program_project_named(Language::Rust, name, location),
        Kind::CSharp => commands::create_dotnet_project_named(name, location),
        Kind::Python => commands::create_python_project_named(PythonKind::Program, name, location),
        Kind::Go => commands::create_go_project_named(false, name, location),
        Kind::GoWeb => commands::create_go_project_named(true, name, location),
        Kind::Java => commands::create_java_project_named(false, &java::MAVEN, name, location),
        Kind::JavaGradle => commands::create_java_project_named(false, &java::GRADLE, name, location),
        Kind::JavaWeb => commands::create_java_project_named(true, &java::MAVEN, name, location),
        Kind::Android => commands::create_android_project_named(name, location),
        Kind::PythonWeb => commands::create_python_project_named(PythonKind::Web, name, location),
        Kind::PythonTools => commands::create_python_project_named(PythonKind::Tools, name, location),
        Kind::PythonDatabase => commands::create_python_project_named(PythonKind::Database, name, location),
        Kind::PythonData => commands::create_python_project_named(PythonKind::Data, name, location),
        Kind::PythonLearning => commands::create_python_project_named(PythonKind::Learning, name, location),
        Kind::CWindow => commands::create_window_project_named(Language::C, name, location),
        Kind::CppWindow => commands::create_window_project_named(Language::Cpp, name, location),
        Kind::RustWindow => commands::create_window_project_named(Language::Rust, name, location),
        Kind::WindowsForm => commands::create_windows_project_named(name, location),
    }
}

fn next_default_name(template: &Template) -> String {
    let mut name = String::from(template.name);
    let mut number = 2;
    while crate::util::path::exists(&default_project_path(&name, template.kind)) {
        name = format!("{}{}", template.name, number);
        number += 1;
    }
    name
}

fn default_project_path(name: &str, kind: Kind) -> String {
    if kind == Kind::WindowsForm {
        return format!("{WINDOWS}/Projects/{name}");
    }
    // Pages lie beside the other projects if there is a place for them.
    let node = kind == Kind::NodeApp || kind == Kind::Website && !readiness::ready();
    let base = app()
        .current_project
        .as_ref()
        .map(|project| String::from(crate::util::path::parent(&project.root)))
        .filter(|path| !path.is_empty() && !path.starts_with(WINDOWS) && (node || path.starts_with(LINUX)))
        .unwrap_or_else(|| if node { String::from("/Users/Shared") } else { projects_folder() });
    format!("{base}/{name}")
}

/// Everything but Node.js is built in the Linux environment. Each user has a folder there.
pub fn projects_folder() -> String {
    let own = format!("{LINUX}/home/lxe-{}", anyos_std::process::getuid());
    if !crate::util::path::is_directory(&own) && readiness::ready() {
        // lxed makes it as soon as somebody wants to start a Linux program.
        drop(daemon::acquire_run(&mut LxeConfig::load(), "projects"));
    }
    if crate::util::path::is_directory(&own) {
        own
    } else {
        format!("{LINUX}/home")
    }
}

fn read_string(id: u32) -> String {
    let mut buf = [0u8; 512];
    let len = ui::Control::from_id(id).get_text(&mut buf);
    core::str::from_utf8(&buf[..len as usize])
        .unwrap_or("")
        .trim()
        .into()
}
