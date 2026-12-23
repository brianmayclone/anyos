use alloc::format;
use alloc::string::String;
use libanyui_client as ui;
use ui::Widget;

use crate::app;
use crate::logic::storyboard;

const DLG_W: u32 = 820;
const DLG_H: u32 = 560;

pub fn show() {
    let t = anyos_std::i18n::t;
    let tc = ui::theme::colors();
    let Some(project) = app().current_project.as_ref() else {
        return;
    };

    let win = ui::Window::new(t("Project Properties"), -1, -1, DLG_W, DLG_H);
    win.set_modal(&crate::app().main_window());
    let win_id = win.id();

    let header = ui::View::new();
    header.set_dock(ui::DOCK_TOP);
    header.set_size(DLG_W, 64);
    header.set_color(tc.sidebar_bg);
    win.add(&header);

    let title = ui::Label::new(anyos_std::i18n::t("Project Properties"));
    title.set_position(22, 12);
    title.set_size(420, 24);
    title.set_font_size(18);
    title.set_text_color(tc.text);
    header.add(&title);

    let subtitle = ui::Label::new(&format!("{} - {}", project.name, project.root));
    subtitle.set_position(22, 38);
    subtitle.set_size(740, 18);
    subtitle.set_font_size(11);
    subtitle.set_text_color(tc.text_secondary);
    header.add(&subtitle);

    let tabs = ui::TabBar::new(
        anyos_std::i18n::t("Application|Build|Run|Debug|Dependencies|Connected Services|Designer/UI|AI/Codex"),
    );
    tabs.set_dock(ui::DOCK_TOP);
    tabs.set_size(DLG_W, 34);
    tabs.set_color(tc.toolbar_bg);
    tabs.set_style(ui::STYLE_ACTIVE_BG, tc.editor_bg);
    tabs.set_style(ui::STYLE_ACTIVE_TEXT, tc.text);
    tabs.set_style(ui::STYLE_INACTIVE_BG, tc.toolbar_bg);
    tabs.set_style(ui::STYLE_INACTIVE_TEXT, tc.text_secondary);
    tabs.set_style(ui::STYLE_HOVER_BG, tc.sidebar_bg);
    tabs.set_style(ui::STYLE_ACCENT, tc.accent);
    tabs.set_style(ui::STYLE_RADIUS, 6);
    win.add(&tabs);

    let pages = [
        application_page(),
        page("Build", build_text()),
        page("Run", run_text()),
        page("Debug", debug_text()),
        page("Dependencies", dependencies_text()),
        page("Connected Services", connected_services_text()),
        page("Designer/UI", designer_text()),
        page("AI/Codex", ai_text()),
    ];
    for page in &pages {
        win.add(page);
    }
    tabs.connect_panels(&[
        &pages[0], &pages[1], &pages[2], &pages[3], &pages[4], &pages[5], &pages[6], &pages[7],
    ]);

    let footer = ui::View::new();
    footer.set_dock(ui::DOCK_BOTTOM);
    footer.set_size(DLG_W, 52);
    footer.set_color(tc.sidebar_bg);
    win.add(&footer);

    let btn_close = ui::Button::new(anyos_std::i18n::t("Close"));
    btn_close.set_position((DLG_W as i32) - 112, 11);
    btn_close.set_size(90, 30);
    btn_close.set_color(tc.control_bg);
    footer.add(&btn_close);
    btn_close.on_click(move |_| {
        ui::Window::from_id(win_id).destroy();
    });
}

fn application_page() -> ui::View {
    let tc = ui::theme::colors();
    let page = ui::View::new();
    page.set_dock(ui::DOCK_FILL);
    page.set_color(tc.editor_bg);

    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        return page;
    };
    let startup_project = s
        .solution
        .as_ref()
        .map(|solution| solution.startup_project.as_str())
        .unwrap_or(project.name.as_str());
    let startup_form = s
        .solution
        .as_ref()
        .map(|solution| solution.startup_form.as_str())
        .unwrap_or("");
    let startup_storyboard = s
        .solution
        .as_ref()
        .map(|solution| solution.startup_storyboard.as_str())
        .unwrap_or("");
    let project_count = s
        .solution
        .as_ref()
        .map(|solution| solution.project_count(project))
        .unwrap_or(1);
    let storyboards = storyboard::discover_storyboards(&project.root);
    let storyboard_items = storyboard_dropdown_items(&project.root, &storyboards);

    let label = ui::Label::new(anyos_std::i18n::t("Application"));
    label.set_position(24, 18);
    label.set_size(360, 22);
    label.set_font_size(15);
    label.set_text_color(tc.text);
    page.add(&label);

    let editor = ui::TextEditor::new(740, 170);
    editor.set_position(24, 54);
    editor.set_text(&anyos_std::i18n::tf("Name: {}\nRoot: {}\nType: {}\nWorkspace: {}\nProjects: {}\nStartup project: {}\nStartup form: {}\nStartup storyboard: {}\nMetadata: .anycode-workspace\n", &[&(project.name), &(project.root), &(project.project_type.display_name()), &(if project.is_workspace { "yes" } else { "no" }), &(project_count), &(startup_project), &(if startup_form.is_empty() {
            "not set"
        } else {
            startup_form
        }), &(if startup_storyboard.is_empty() {
            "not set"
        } else {
            startup_storyboard
        })]));
    page.add(&editor);

    let lbl_storyboard = ui::Label::new(anyos_std::i18n::t("Startup Storyboard"));
    lbl_storyboard.set_position(24, 250);
    lbl_storyboard.set_size(150, 18);
    lbl_storyboard.set_font_size(11);
    lbl_storyboard.set_text_color(tc.text_secondary);
    page.add(&lbl_storyboard);

    let dropdown = ui::DropDown::new(&storyboard_items);
    dropdown.set_position(190, 244);
    dropdown.set_size(380, 28);
    dropdown.set_selected_index(selected_storyboard_index(&storyboards, startup_storyboard));
    page.add(&dropdown);

    let btn_save = ui::Button::new(anyos_std::i18n::t("Set Startup"));
    btn_save.set_position(584, 244);
    btn_save.set_size(120, 28);
    btn_save.set_color(tc.accent);
    page.add(&btn_save);

    let hint = ui::Label::new(
        anyos_std::i18n::t("Generates src/main.rs only if it does not exist. Existing entry points are preserved."),
    );
    hint.set_position(190, 282);
    hint.set_size(560, 18);
    hint.set_font_size(10);
    hint.set_text_color(tc.text_secondary);
    page.add(&hint);

    btn_save.on_click(move |_| {
        let idx = dropdown.selected_index();
        let path = if idx == 0 {
            String::new()
        } else {
            storyboards
                .get((idx - 1) as usize)
                .cloned()
                .unwrap_or_default()
        };
        crate::logic::commands::set_startup_storyboard(path);
    });

    page
}

fn page(title: &str, body: String) -> ui::View {
    let tc = ui::theme::colors();
    let page = ui::View::new();
    page.set_dock(ui::DOCK_FILL);
    page.set_color(tc.editor_bg);

    let label = ui::Label::new(title);
    label.set_position(24, 18);
    label.set_size(360, 22);
    label.set_font_size(15);
    label.set_text_color(tc.text);
    page.add(&label);

    let editor = ui::TextEditor::new(740, 330);
    editor.set_position(24, 54);
    editor.set_text(&body);
    page.add(&editor);
    page
}

fn build_text() -> String {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        return String::new();
    };
    let build_order = s
        .solution
        .as_ref()
        .map(|solution| solution.build_order.join(" -> "))
        .unwrap_or_else(|| project.name.clone());
    format!(
        "Configuration: {}\nTargets: {}\nBuild order: {}\nToolchain: ccargo/crust/anyrc from confd settings\n",
        project.active_configuration.display_name(),
        project.target_count(),
        build_order
    )
}

fn run_text() -> String {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        return String::new();
    };
    let startup_run_config = s
        .solution
        .as_ref()
        .map(|solution| solution.startup_run_config.as_str())
        .unwrap_or("");
    format!(
        "Run configurations: {}\nStartup run config: {}\nToolbar selected run config is reflected from Project metadata.\n",
        project.run_configs.len()
            + project
                .cargo_projects
                .iter()
                .map(|p| p.run_configs.len())
                .sum::<usize>(),
        if startup_run_config.is_empty() {
            "not set"
        } else {
            startup_run_config
        }
    )
}

fn debug_text() -> String {
    let s = app();
    let program = s.task_mgr.selected_run().and_then(|task| task.program.as_deref());
    format!(
        "Breakpoints: {}\nProgram: {}\nArguments: {}\n",
        s.debug.breakpoints.len(),
        program.unwrap_or("The built program"),
        program.map_or("", |p| s.debug.arguments(p)),
    )
}

fn dependencies_text() -> String {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        return String::new();
    };
    let deps = crate::logic::crates::dependencies_for_project(project);
    format!(
        "Crates: {}\nInstalled/Browse/Updates dialog: available\nSecurity/license checks: pending registry metadata backend\nWorkspace consolidation: pending\n",
        deps.len()
    )
}

fn connected_services_text() -> String {
    let s = app();
    let Some(project) = s.current_project.as_ref() else {
        return String::new();
    };
    let services = crate::logic::connected_services::services_for_project(project);
    let mut out = format!("Connected services: {}\n", services.len());
    for service in &services {
        let preview = crate::logic::connected_services::preview_service(project, service);
        out.push_str(&format!(
            "\n{} ({})\n{}\nFiles:\n",
            service.name,
            service.kind.display_name(),
            preview.summary
        ));
        for file in &preview.files {
            out.push_str(&format!("  {}\n", file));
        }
        out.push_str("Operations:\n");
        for operation in &preview.operations {
            out.push_str(&format!(
                "  {} {} -> {}\n",
                operation.method, operation.path, operation.name
            ));
        }
    }
    out
}

fn designer_text() -> String {
    String::from(
        "Designer metadata: .Designer files\nProperty grid: typed layout properties in progress\nEvents: double-click handler generation active\nUndo/Redo, alignment and resources: pending\n",
    )
}

fn ai_text() -> String {
    String::from(
        "Codex provider: configured through AI settings/confd\nPatch preview: required for mutating agent tasks\nConnected Services can later expose AI-assisted client generation and review.\n",
    )
}

fn storyboard_dropdown_items(project_root: &str, storyboards: &[String]) -> String {
    let mut items = String::from("None");
    for path in storyboards {
        items.push('|');
        items.push_str(&relative_label(project_root, path));
    }
    items
}

fn selected_storyboard_index(storyboards: &[String], startup_storyboard: &str) -> u32 {
    if startup_storyboard.is_empty() {
        return 0;
    }
    for (idx, path) in storyboards.iter().enumerate() {
        if path == startup_storyboard {
            return (idx + 1) as u32;
        }
    }
    0
}

fn relative_label(project_root: &str, path: &str) -> String {
    let prefix = format!("{}/", project_root);
    if let Some(rel) = path.strip_prefix(&prefix) {
        String::from(rel)
    } else {
        String::from(path)
    }
}
