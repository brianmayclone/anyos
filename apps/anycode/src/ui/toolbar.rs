use anyos_std::i18n::t;
use libanyui_client as ui;
use ui::IconType;

pub struct AppToolbar {
    pub toolbar: ui::View,
    pub btn_new: ui::PlainButton,
    pub btn_open: ui::PlainButton,
    pub btn_save: ui::PlainButton,
    pub btn_save_all: ui::PlainButton,
    pub btn_build: ui::PlainButton,
    pub run_config: ui::DropDown,
    pub btn_run_config: ui::PlainButton,
    pub btn_run: ui::PlainButton,
    pub debug_profile: ui::DropDown,
    pub btn_debug: ui::PlainButton,
    pub btn_debug_continue: ui::PlainButton,
    pub btn_debug_pause: ui::PlainButton,
    pub btn_step_over: ui::PlainButton,
    pub btn_step_into: ui::PlainButton,
    pub btn_step_out: ui::PlainButton,
    pub btn_restart: ui::PlainButton,
    pub btn_stop: ui::PlainButton,
    pub btn_settings: ui::PlainButton,
    pub btn_inspector: ui::PlainButton,
    pub btn_output: ui::PlainButton,
    pub btn_commands: ui::PlainButton,
    pub btn_split: ui::PlainButton,
    shortcuts: ui::Label,
    quick_open: ui::View,
    separator: ui::View,
}

impl AppToolbar {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let toolbar = ui::View::new();
        toolbar.set_dock(ui::DOCK_TOP);
        toolbar.set_size(1024, 44);
        toolbar.set_color(tc.toolbar_bg);
        let line = ui::View::new();
        line.set_dock(ui::DOCK_BOTTOM);
        line.set_size(1024, 1);
        line.set_color(tc.separator);
        toolbar.add(&line);
        toolbar.set_padding(7, 0, 7, 0);

        let button = |icon: &str, label: &str, color, dock| {
            let b = ui::PlainButton::new("");
            b.set_dock(dock);
            b.set_size(32, 32);
            b.set_margin(1, 5, 1, 6);
            b.set_system_icon(icon, IconType::Outline, color, 19);
            b.set_tooltip(label);
            toolbar.add(&b);
            b
        };
        let left = |icon: &str, label: &str, color| button(icon, label, color, ui::DOCK_LEFT);
        let right = |icon: &str, label: &str| button(icon, label, tc.text, ui::DOCK_RIGHT);
        let btn_new = left("file-plus", t("New..."), tc.text);
        let btn_open = left("folder-open", t("Open Folder"), tc.text);
        let btn_save = left("device-floppy", t("Save"), tc.text);
        let btn_save_all = left("files", t("Save All"), tc.text);
        let separator = ui::View::new();
        separator.set_dock(ui::DOCK_LEFT);
        separator.set_size(1, 20);
        separator.set_margin(8, 12, 8, 11);
        separator.set_color(tc.separator);
        toolbar.add(&separator);

        let dropdown = |text: &str, w, tooltip: &str| {
            let list = ui::DropDown::new(text);
            list.set_dock(ui::DOCK_LEFT);
            list.set_size(w, 28);
            list.set_margin(5, 7, 5, 8);
            list.set_tooltip(tooltip);
            toolbar.add(&list);
            list
        };
        let btn_build = left("hammer", t("Build"), tc.accent);
        let run_config = dropdown(t("No run target"), 216, t("Active run configuration"));
        let btn_run_config = left(
            "adjustments",
            t("Program and Arguments"),
            tc.text_secondary,
        );
        let debug_profile = dropdown("Debug|Release", 98, t("Build profile for debugging"));
        let btn_run = left("player-play", t("Run"), tc.success);
        let btn_debug = left("bug", t("Start Debugging (F5)"), tc.warning);
        let btn_debug_continue = left("player-play", t("Continue (F5)"), tc.success);
        let btn_debug_pause = left("player-pause", t("Pause"), tc.text);
        let btn_stop = left("player-stop", t("Stop (Shift+F5)"), tc.badge_red);
        let btn_restart = left("rotate-clockwise", t("Restart"), tc.text);
        let btn_step_over = left("arrow-bounce", t("Step Over (F10)"), tc.text);
        let btn_step_into = left("step-into", t("Step Into (F11)"), tc.text);
        let btn_step_out = left("step-out", t("Step Out (Shift+F11)"), tc.text);

        let quick_open = ui::View::new();
        quick_open.set_dock(ui::DOCK_LEFT);
        quick_open.set_size(172, 30);
        quick_open.set_margin(4, 6, 0, 7);
        if let Some(icon) = ui::Icon::system("search", IconType::Outline, tc.text, 17) {
            let search = icon.into_image_view(17, 17);
            search.set_dock(ui::DOCK_LEFT);
            search.set_margin(6, 7, 9, 6);
            quick_open.add(&search);
        }
        let label = ui::Label::new(t("Quick Open"));
        label.set_dock(ui::DOCK_LEFT);
        label.set_margin(0, 7, 6, 0);
        label.set_size(74, 20);
        label.set_font_size(13);
        label.set_text_color(tc.text);
        quick_open.add(&label);
        let hint = ui::Label::new(&super::keys("Ctrl+P"));
        hint.set_dock(ui::DOCK_FILL);
        hint.set_margin(0, 8, 0, 0);
        hint.set_font_size(12);
        hint.set_text_color(tc.text_secondary);
        quick_open.add(&hint);
        quick_open.on_click_raw(open_files, 0);
        quick_open.on_mouse_enter(|id| {
            ui::Control::from_id(id).set_color(ui::theme::colors().control_bg)
        });
        quick_open.on_mouse_leave(|id| ui::Control::from_id(id).set_color(0));
        toolbar.add(&quick_open);
        let btn_settings = right("settings", t("Settings"));
        let btn_inspector = right("layout-sidebar-right", t("Properties"));
        let btn_output = right("layout-bottombar", t("Output"));
        let btn_split = right("layout-columns", t("Split Editor Right"));
        let btn_commands = right("command", t("Command Palette"));

        let shortcuts = ui::Label::new(&super::keys("Ctrl+Shift+P"));
        shortcuts.set_dock(ui::DOCK_RIGHT);
        shortcuts.set_size(116, 26);
        shortcuts.set_margin(0, 10, 4, 7);
        shortcuts.set_font_size(12);
        shortcuts.set_text_color(tc.text_secondary);
        shortcuts.set_text_align(ui::TEXT_ALIGN_RIGHT);
        shortcuts.on_click_raw(open_commands, 0);
        toolbar.add(&shortcuts);
        Self {
            toolbar,
            btn_new,
            btn_open,
            btn_save,
            btn_save_all,
            btn_build,
            run_config,
            btn_run_config,
            btn_run,
            debug_profile,
            btn_debug,
            btn_debug_continue,
            btn_debug_pause,
            btn_step_over,
            btn_step_into,
            btn_step_out,
            btn_restart,
            btn_stop,
            btn_settings,
            btn_inspector,
            btn_output,
            btn_commands,
            btn_split,
            shortcuts,
            quick_open,
            separator,
        }
    }

    /// While debugging the steps take the place of building and starting.
    pub fn fit(
        &self,
        width: u32,
        workspace: bool,
        dotnet: bool,
        project: bool,
        running: bool,
        debugging: Option<bool>,
    ) {
        let open = project || dotnet;
        let project = open && debugging.is_none();
        let dotnet = dotnet && project;
        self.btn_save.set_visible(workspace);
        self.btn_save_all.set_visible(workspace && width >= 660);
        self.separator.set_visible(workspace);
        self.quick_open
            .set_visible(workspace && !open && !running && width >= 580);
        self.btn_build.set_visible(project);
        self.btn_run.set_visible(project);
        let s = crate::app();
        let supported = crate::logic::debugging::possible();
        self.btn_debug.set_visible(project && supported && !running);
        self.run_config
            .set_visible(dotnet || (project && width >= if running { 874 } else { 734 }));
        // A Makefile or a script decides by itself, except for those of our templates.
        let has_profiles = s.current_project.as_ref().is_some_and(|p| {
            use crate::logic::project::ProjectType::{Make, NodeJS};
            p.kernel || p.app.is_some() || p.driver.is_some() || !matches!(p.project_type, Make | NodeJS)
        });
        self.debug_profile
            .set_visible(project && has_profiles && !dotnet && width >= if running { 980 } else { 850 });
        self.btn_run_config
            .set_visible(project && !dotnet && (!running || width >= 640));
        self.btn_stop.set_visible(running);
        // Continue and pause share one place.
        self.btn_debug_continue.set_visible(debugging == Some(true));
        self.btn_debug_pause.set_visible(debugging == Some(false));
        for button in [
            &self.btn_restart,
            &self.btn_step_over,
            &self.btn_step_into,
            &self.btn_step_out,
        ] {
            button.set_visible(debugging.is_some());
        }
        self.btn_split.set_visible(workspace && width >= 680);
        self.btn_inspector.set_visible(workspace);
        self.btn_output.set_visible(workspace);
        self.shortcuts.set_visible(
            !workspace
                || (!open && !running && width >= 685)
                || width >= if running { 1080 } else { 944 },
        );
    }
}
extern "C" fn open_commands(_: u32, _: u32, _: u64) {
    crate::app().command_palette.show_commands();
}

extern "C" fn open_files(_: u32, _: u32, _: u64) {
    let s = crate::app();
    s.command_palette
        .show_files(s.current_project.as_ref().map(|p| p.root.as_str()));
}
