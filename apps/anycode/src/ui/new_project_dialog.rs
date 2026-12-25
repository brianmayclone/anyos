use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use libanyui_client as ui;
use liblxecore::{config::LxeConfig, daemon, readiness};
use ui::Widget;

use crate::app;
use crate::logic::{workloads, workspace::{LINUX, WINDOWS}};

const DLG_W: u32 = 528;
const DLG_H: u32 = 308;

// Position in the list of templates
const APP: u32 = 0;
const NODE: u32 = 1;
const C: u32 = 2;
const CPP: u32 = 3;
const RUST: u32 = 4;
const CSHARP: u32 = 5;
const PYTHON: u32 = 6;
const PYTHON_WEB: u32 = 7;
const PYTHON_TOOLS: u32 = 8;
const PYTHON_DATA: u32 = 9;
const PYTHON_LEARNING: u32 = 10;
const C_WINDOW: u32 = 11;
const CPP_WINDOW: u32 = 12;
const RUST_WINDOW: u32 = 13;
const WINDOWS_FORM: u32 = 14;
const DRIVER: u32 = 15;
const KERNEL: u32 = 16;
const TEMPLATES: [&str; 17] = [
    "anyOS App", "Node.js UI App", "C Program", "C++ Program", "Rust Program", "C# Program",
    "Python Program", "Python Web Service", "MCP Server", "Data Analysis", "Machine Learning",
    "C Desktop Program", "C++ Desktop Program", "Rust Desktop Program", "C# Windows Program", "anyOS Driver", "anyOS Kernel",
];

pub fn show() {
    let t = anyos_std::i18n::t;
    let tc = ui::theme::colors();
    let default_name = next_default_name(APP);
    let default_path = default_project_path(&default_name, APP);

    let win = ui::Window::new(t("New Project"), -1, -1, DLG_W, DLG_H);
    win.set_modal(&crate::app().main_window());
    let win_id = win.id();

    let header = ui::View::new();
    header.set_dock(ui::DOCK_TOP);
    header.set_size(DLG_W, 62);
    header.set_color(tc.sidebar_bg);
    win.add(&header);

    let title = ui::Label::new(t("App Project"));
    title.set_position(22, 14);
    title.set_size(400, 22);
    title.set_font_size(17);
    title.set_text_color(tc.text);
    header.add(&title);

    let subtitle = ui::Label::new(t(
        "Start with a window and a form that you can design.",
    ));
    subtitle.set_position(22, 39);
    subtitle.set_size(500, 18);
    subtitle.set_font_size(12);
    subtitle.set_text_color(tc.text_secondary);
    header.add(&subtitle);

    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.editor_bg);

    let lbl_name = ui::Label::new(t("Project name"));
    lbl_name.set_position(24, 28);
    lbl_name.set_size(130, 18);
    lbl_name.set_text_color(tc.text);
    content.add(&lbl_name);

    let name_field = ui::TextField::new();
    name_field.set_position(150, 22);
    name_field.set_size(360, 30);
    name_field.set_color(tc.control_bg);
    name_field.set_text_color(tc.text);
    name_field.set_text(&default_name);
    name_field.select_all();
    content.add(&name_field);

    let lbl_path = ui::Label::new(t("Location"));
    lbl_path.set_position(24, 76);
    lbl_path.set_size(130, 18);
    lbl_path.set_text_color(tc.text);
    content.add(&lbl_path);

    let path_field = ui::TextField::new();
    path_field.set_position(150, 70);
    path_field.set_size(360, 30);
    path_field.set_color(tc.control_bg);
    path_field.set_text_color(tc.text);
    path_field.set_text(&default_path);
    content.add(&path_field);

    let lbl_template = ui::Label::new(t("Template"));
    lbl_template.set_position(24, 124);
    lbl_template.set_size(130, 18);
    lbl_template.set_text_color(tc.text);
    content.add(&lbl_template);

    let template_combo = ui::DropDown::new(&TEMPLATES.map(t).join("|"));
    template_combo.set_position(150, 118);
    template_combo.set_size(360, 30);
    content.add(&template_combo);

    let error = ui::Label::new("");
    error.set_position(24, 160);
    error.set_size(DLG_W - 48, 24);
    error.set_font_size(12);
    error.set_text_color(tc.text);
    error.set_mark(ui::Mark::Error);
    content.add(&error);

    let footer = ui::View::new();
    footer.set_dock(ui::DOCK_BOTTOM);
    footer.set_size(DLG_W, 54);
    footer.set_color(tc.sidebar_bg);
    win.add(&footer);

    let btn_create = ui::Button::new(t("Create"));
    btn_create.set_size(100, 30);
    btn_create.set_position((DLG_W as i32) - 120, 12);
    btn_create.set_color(tc.accent);
    footer.add(&btn_create);

    let btn_cancel = ui::Button::new(t("Cancel"));
    btn_cancel.set_size(88, 30);
    btn_cancel.set_position((DLG_W as i32) - 220, 12);
    btn_cancel.set_color(tc.control_bg);
    footer.add(&btn_cancel);
    win.add(&content);

    let name_id = name_field.id();
    let path_id = path_field.id();
    let template_id = template_combo.id();
    // Keep the suggestions in sync until something else is entered.
    let suggested = Rc::new(RefCell::new((default_name, default_path)));
    let (follow, offered) = (suggested.clone(), suggested.clone());
    name_field.on_text_changed(move |_| {
        let path = &mut follow.borrow_mut().1;
        if read_string(path_id) == *path {
            let template = ui::Control::from_id(template_id).get_state();
            *path = default_project_path(&read_string(name_id), template);
            ui::Control::from_id(path_id).set_text(path);
        }
    });
    let (title_id, subtitle_id) = (title.id(), subtitle.id());
    template_combo.on_selection_changed(move |e| {
        let (title, subtitle) = describe(e.index);
        ui::Control::from_id(title_id).set_text(t(title));
        ui::Control::from_id(subtitle_id).set_text(t(subtitle));
        let (old_name, old_path) = suggested.borrow().clone();
        let (name, path) = (read_string(name_id), read_string(path_id));
        let name = if name == old_name { next_default_name(e.index) } else { name };
        let default = default_project_path(&name, e.index);
        *suggested.borrow_mut() = (name.clone(), default.clone());
        ui::Control::from_id(name_id).set_text(&name);
        if path == old_path {
            ui::Control::from_id(path_id).set_text(&default);
        }
    });
    let error_id = error.id();
    let create = move || {
        let template = ui::Control::from_id(template_id).get_state();
        if let Some(tools) = tools_for(template).filter(|_| !crate::logic::linux_base::ready()) {
            ui::Control::from_id(error_id).set_text(t("Install the tools for this project first."));
            return super::workloads_dialog::offer(tools);
        }
        let name = read_string(name_id);
        // The own folder may only exist since the tools were installed.
        let suggestion = &mut offered.borrow_mut().1;
        if read_string(path_id) == *suggestion {
            *suggestion = default_project_path(&name, template);
            ui::Control::from_id(path_id).set_text(suggestion);
        }
        let location = read_string(path_id);
        use crate::logic::{commands, program_project::Language};
        let created = match template {
            DRIVER => commands::create_driver_project_named(name, location),
            KERNEL => commands::create_kernel_project_named(name, location),
            C => commands::create_program_project_named(Language::C, name, location),
            CPP => commands::create_program_project_named(Language::Cpp, name, location),
            RUST => commands::create_program_project_named(Language::Rust, name, location),
            PYTHON => commands::create_python_project_named(commands::PythonKind::Program, name, location),
            PYTHON_WEB => commands::create_python_project_named(commands::PythonKind::Web, name, location),
            PYTHON_TOOLS => commands::create_python_project_named(commands::PythonKind::Tools, name, location),
            PYTHON_DATA => commands::create_python_project_named(commands::PythonKind::Data, name, location),
            PYTHON_LEARNING => commands::create_python_project_named(commands::PythonKind::Learning, name, location),
            CSHARP => commands::create_dotnet_project_named(name, location),
            C_WINDOW => commands::create_window_project_named(Language::C, name, location),
            CPP_WINDOW => commands::create_window_project_named(Language::Cpp, name, location),
            RUST_WINDOW => commands::create_window_project_named(Language::Rust, name, location),
            WINDOWS_FORM => commands::create_windows_project_named(name, location),
            NODE => commands::create_node_ui_project_named(name, location),
            _ => commands::create_rust_ui_project_named(name, location),
        };
        if created {
            ui::Window::from_id(win_id).destroy();
        } else {
            ui::Control::from_id(error_id).set_text(t(&app().status.analysis_status()));
        }
    };
    let (by_button, by_name) = (create.clone(), create.clone());
    btn_create.on_click(move |_| by_button());
    name_field.on_submit(move |_| by_name());
    path_field.on_submit(move |_| create());
    btn_cancel.on_click(move |_| ui::Window::from_id(win_id).destroy());
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(win_id).destroy();
        }
    });
    name_field.focus();
}

/// The tools for a template that lives in the Linux environment.
fn tools_for(template: u32) -> Option<usize> {
    Some(match template {
        NODE | WINDOWS_FORM => return None,
        DRIVER => workloads::DRIVERS,
        KERNEL => workloads::KERNEL,
        C | CPP => workloads::C_TOOLS,
        RUST => workloads::RUST_TOOLS,
        CSHARP => workloads::DOTNET,
        PYTHON | PYTHON_WEB | PYTHON_TOOLS => workloads::PYTHON,
        PYTHON_DATA => workloads::DATA,
        PYTHON_LEARNING => workloads::LEARNING,
        C_WINDOW | CPP_WINDOW | RUST_WINDOW => workloads::WINDOWS,
        _ => workloads::APPS,
    })
}

/// Title and explanation for a template.
fn describe(template: u32) -> (&'static str, &'static str) {
    match template {
        DRIVER => ("Driver Project", "Start with a driver in C that can be loaded and unloaded."),
        KERNEL => ("Kernel Project", "Change the kernel of this anyOS and try it in a virtual machine."),
        C | CPP | RUST => ("Program", "Start with a small program for the Linux environment and a test for it."),
        PYTHON => ("Program", "Start with a small Python program and a test for it."),
        PYTHON_TOOLS => ("MCP Server", "Offer your own functions to AI assistants as tools."),
        PYTHON_DATA => ("Data Analysis", "Start with a notebook that reads a table, adds it up and draws it."),
        PYTHON_LEARNING => ("Machine Learning", "Start with a notebook that trains a model and a program that uses it."),
        PYTHON_WEB => ("Web Service", "Start with a small website in Python and a test for it."),
        CSHARP => ("Program", "Start with a small C# program for the Linux environment."),
        C_WINDOW | CPP_WINDOW | RUST_WINDOW => ("Desktop Program", "Start with a window for the Linux environment that you can design."),
        WINDOWS_FORM => ("Windows Program", "Design a form for Windows. It can be built here but not started yet."),
        _ => ("App Project", "Start with a window and a form that you can design."),
    }
}

fn next_default_name(template: u32) -> String {
    let base = match template {
        DRIVER => "MyDriver",
        KERNEL => "MyKernel",
        C | CPP | RUST | CSHARP | PYTHON => "MyProgram",
        PYTHON_WEB => "MyService",
        PYTHON_TOOLS => "MyTools",
        PYTHON_DATA => "MyAnalysis",
        PYTHON_LEARNING => "MyModel",
        _ => "MyApp",
    };
    let mut idx = 1u32;
    loop {
        let name = if idx == 1 {
            String::from(base)
        } else {
            format!("{}{}", base, idx)
        };
        let path = default_project_path(&name, template);
        if !crate::util::path::exists(&path) {
            return name;
        }
        idx += 1;
    }
}

fn default_project_path(name: &str, template: u32) -> String {
    if template == WINDOWS_FORM {
        return format!("{WINDOWS}/Projects/{name}");
    }
    let base = app()
        .current_project
        .as_ref()
        .map(|project| String::from(crate::util::path::parent(&project.root)))
        .filter(|path| !path.is_empty() && !path.starts_with(WINDOWS) && (template == NODE || path.starts_with(LINUX)))
        .unwrap_or_else(|| match template {
            NODE => String::from("/Users/Shared"),
            _ => projects_folder(),
        });
    format!("{}/{}", base, name)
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
