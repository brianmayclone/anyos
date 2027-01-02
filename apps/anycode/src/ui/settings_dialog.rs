use alloc::format;
use alloc::string::String;
use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::{IconType, Widget};

use super::ai_settings_dialog::{self, text, AiForm};
use crate::logic::ai::AiConfig;
use crate::logic::config::Config;

const DLG_W: u32 = 700;
const DLG_H: u32 = 440;
const NAV_W: u32 = 184;
const LABEL_X: i32 = 24;
const FIELD_X: i32 = 176;
const FIELD_W: u32 = DLG_W - NAV_W - FIELD_X as u32 - 24;

const PAGES: [(&str, &str); 4] = [
    ("edit", "Text Editor"),
    ("sparkles", "AI Assistant"),
    ("tools", "Toolchains"),
    ("layout-sidebar", "Workbench"),
];

pub fn show() {
    open(0);
}

pub fn show_toolchains() {
    open(2);
}

/// Rows of one page, each with its name at the left and its field in the middle.
struct Rows {
    page: ui::View,
    y: i32,
    step: i32,
}

impl Rows {
    fn new(parent: &ui::View, step: i32) -> Self {
        let page = ui::View::new();
        page.set_dock(ui::DOCK_FILL);
        page.set_color(ui::theme::colors().window_bg);
        page.set_visible(false);
        parent.add(&page);
        Self { page, y: 20, step }
    }

    fn name(&mut self, name: &str) -> i32 {
        let label = ui::Label::new(t(name));
        label.set_position(LABEL_X, self.y + 5);
        label.set_font_size(13);
        label.set_text_color(ui::theme::colors().text);
        self.page.add(&label);
        self.y += self.step;
        self.y - self.step
    }

    fn field(&mut self, name: &str, width: u32) -> ui::TextField {
        let y = self.name(name);
        let field = ui::TextField::new();
        field.set_position(FIELD_X, y);
        field.set_size(width, 30);
        field.set_font_size(13);
        self.page.add(&field);
        field
    }

    fn switch(&mut self, name: &str) -> ui::Toggle {
        let y = self.name(name);
        let switch = ui::Toggle::new(false);
        switch.set_position(FIELD_X, y + 2);
        switch.set_size(50, 26);
        self.page.add(&switch);
        switch
    }
}

/// All fields of the window.
#[derive(Clone, Copy)]
struct Form {
    font_size: ui::TextField,
    tab_width: ui::TextField,
    line_height: ui::TextField,
    line_numbers: ui::Toggle,
    auto_save: ui::Toggle,
    format_on_save: ui::Toggle,
    ai: AiForm,
    tools: [ui::TextField; 8],
    sidebar_width: ui::TextField,
    output_height: ui::TextField,
    terminal_font_size: ui::TextField,
    reopen: ui::Toggle,
}

impl Form {
    fn fill(&self, config: &Config, ai: &AiConfig) {
        for (field, value) in [
            (self.font_size, config.font_size),
            (self.tab_width, config.tab_width),
            (self.line_height, config.line_height),
            (self.sidebar_width, config.sidebar_width),
            (self.output_height, config.output_height),
            (self.terminal_font_size, config.terminal_font_size),
        ] {
            field.set_text(&format!("{}", value));
        }
        self.line_numbers.set_state(config.show_line_numbers as u32);
        self.auto_save.set_state(config.auto_save as u32);
        self.format_on_save.set_state(config.format_on_save as u32);
        self.reopen.set_state(config.reopen_last_project as u32);
        for (field, path) in self.tools.iter().zip([
            &config.rustc_path,
            &config.cargo_path,
            &config.make_path,
            &config.cc_path,
            &config.cxx_path,
            &config.node_path,
            &config.npm_path,
            &config.eslint_path,
        ]) {
            field.set_text(path);
        }
        self.ai.fill(ai);
    }

    /// The settings in use with what stands in the fields.
    fn read(&self) -> Config {
        let mut config = crate::app().config.clone();
        for (field, value) in [
            (self.font_size, &mut config.font_size),
            (self.tab_width, &mut config.tab_width),
            (self.line_height, &mut config.line_height),
            (self.sidebar_width, &mut config.sidebar_width),
            (self.output_height, &mut config.output_height),
            (self.terminal_font_size, &mut config.terminal_font_size),
        ] {
            *value = text(&field).parse().unwrap_or(*value);
        }
        config.show_line_numbers = self.line_numbers.get_state() != 0;
        config.auto_save = self.auto_save.get_state() != 0;
        config.format_on_save = self.format_on_save.get_state() != 0;
        config.reopen_last_project = self.reopen.get_state() != 0;
        for (field, path) in self.tools.iter().zip([
            &mut config.rustc_path,
            &mut config.cargo_path,
            &mut config.make_path,
            &mut config.cc_path,
            &mut config.cxx_path,
            &mut config.node_path,
            &mut config.npm_path,
            &mut config.eslint_path,
        ]) {
            *path = text(field);
        }
        config.git_path = String::from("/System/bin/git");
        config.normalize();
        config.auto_discover();
        config
    }
}

fn open(initial: usize) {
    let tc = ui::theme::colors();
    let win = ui::Window::new(t("Settings"), -1, -1, DLG_W, DLG_H);
    win.set_modal(&crate::app().main_window());
    let window = win.id();
    win.on_key_down(move |e| {
        if e.keycode == ui::KEY_ESCAPE {
            ui::Window::from_id(window).destroy();
        }
    });

    let nav = ui::View::new();
    nav.set_dock(ui::DOCK_LEFT);
    nav.set_size(NAV_W, DLG_H);
    nav.set_color(tc.sidebar_bg);
    win.add(&nav);

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_BOTTOM);
    bar.set_size(DLG_W - NAV_W, 52);
    bar.set_color(tc.window_bg);
    win.add(&bar);
    let button = |text: &str, x: i32| {
        let button = ui::Button::new(text);
        button.set_position(x, 8);
        button.set_size(96, 32);
        bar.add(&button);
        button
    };
    let right = (DLG_W - NAV_W) as i32 - 24 - 96;
    let btn_reset = button(t("Reset"), LABEL_X);
    let btn_cancel = button(t("Cancel"), right - 8 - 96);
    let btn_save = button(t("Save"), right);
    btn_save.set_color(tc.accent);

    let content = ui::View::new();
    content.set_dock(ui::DOCK_FILL);
    content.set_color(tc.window_bg);
    win.add(&content);

    let mut editor = Rows::new(&content, 42);
    let assistant = Rows::new(&content, 42);
    let mut tools = Rows::new(&content, 38);
    let mut workbench = Rows::new(&content, 42);
    let form = Form {
        font_size: editor.field("Font Size", 80),
        tab_width: editor.field("Tab Width", 80),
        line_height: editor.field("Line Height", 80),
        line_numbers: editor.switch("Line Numbers"),
        auto_save: editor.switch("Auto Save"),
        format_on_save: editor.switch("Format on Save"),
        ai: AiForm::new(&assistant.page, LABEL_X, FIELD_X, FIELD_W, assistant.y),
        tools: [
            "Rust Compiler (LXE)",
            "Cargo (LXE)",
            "Make",
            "C Compiler",
            "C++ Compiler",
            "Node.js Runtime",
            "NPM",
            "ESLint / NPX",
        ]
        .map(|name| {
            let field = tools.field(name, FIELD_W);
            field.set_placeholder(t("Found automatically"));
            field
        }),
        sidebar_width: workbench.field("Sidebar Width %", 80),
        output_height: workbench.field("Output Height %", 80),
        terminal_font_size: workbench.field("Terminal Font Size", 80),
        reopen: workbench.switch("Reopen Last Project"),
    };
    form.fill(&crate::app().config, &AiConfig::load());

    let pages = [editor.page, assistant.page, tools.page, workbench.page];
    let mut index = 0;
    let rows = PAGES.map(|(icon, name)| {
        let row = ui::View::new();
        row.set_dock(ui::DOCK_TOP);
        row.set_size(NAV_W - 16, 32);
        row.set_margin(8, if index == 0 { 12 } else { 1 }, 8, 1);
        row.set_style(ui::STYLE_RADIUS, 8);
        nav.add(&row);
        let symbol = ui::PlainButton::new("");
        symbol.set_position(6, 2);
        symbol.set_size(28, 28);
        symbol.set_system_icon(icon, IconType::Outline, tc.accent, 18);
        row.add(&symbol);
        let label = ui::Label::new(t(name));
        label.set_position(40, 8);
        label.set_size(NAV_W - 60, 18);
        label.set_font_size(13);
        label.set_text_color(tc.text);
        row.add(&label);
        let hit = ui::PlainButton::new("");
        hit.set_size(NAV_W - 16, 32);
        row.add(&hit);
        index += 1;
        (row, hit)
    });
    let choose = move |chosen: usize| {
        for (i, (page, (row, _))) in pages.iter().zip(rows).enumerate() {
            page.set_visible(i == chosen);
            row.set_color(if i == chosen { ui::theme::colors().control_bg } else { 0 });
        }
    };
    for (i, (_, hit)) in rows.iter().enumerate() {
        hit.on_click(move |_| choose(i));
    }
    choose(initial);

    btn_reset.on_click(move |_| form.fill(&Config::defaults(), &AiConfig::defaults()));
    btn_cancel.on_click(move |_| ui::Window::from_id(window).destroy());
    btn_save.on_click(move |_| {
        apply(form.read());
        ai_settings_dialog::apply(&form.ai.read());
        ui::Window::from_id(window).destroy();
    });
}

/// Takes the settings over into the running program.
fn apply(config: Config) {
    config.save();
    let s = crate::app();
    s.config = config;
    s.sidebar_split.set_split_ratio(s.config.sidebar_width);
    crate::logic::commands::apply_editor_config();
    s.fit_workspace();
    s.output.apply_config(&s.config);
    if let Some(ref project) = s.current_project {
        s.task_mgr.detect_from_project(project, &s.config);
        s.run_panel.update(&s.task_mgr);
        s.sidebar.populate_project(project, &s.task_mgr);
        crate::logic::commands::refresh_run_config_selector();
    }
}
