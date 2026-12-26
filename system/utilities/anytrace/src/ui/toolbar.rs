//! Debug toolbar with attach, suspend, resume, step, and snapshot buttons.

use libanyui_client as ui;

/// Debug toolbar button handles.
pub struct DebugToolbar {
    pub toolbar: ui::Toolbar,
    pub btn_attach: ui::IconButton,
    pub btn_detach: ui::IconButton,
    pub btn_suspend: ui::IconButton,
    pub btn_resume: ui::IconButton,
    pub btn_step_into: ui::IconButton,
    pub btn_step_over: ui::IconButton,
    pub btn_step_out: ui::IconButton,
    pub btn_snapshot: ui::IconButton,
}

impl DebugToolbar {
    /// Create the toolbar and add it to the parent window.
    pub fn new(win: &ui::Window) -> Self {
        let toolbar = ui::bars::toolbar(win);
        let btn_attach = toolbar.add_tool("plug", anyos_std::i18n::t("Attach to Process"));

        let btn_detach = toolbar.add_tool("plug-off", anyos_std::i18n::t("Detach"));
        btn_detach.set_enabled(false);

        toolbar.add_separator();

        let btn_suspend = toolbar.add_tool("player-pause", anyos_std::i18n::t("Suspend"));
        btn_suspend.set_enabled(false);

        let btn_resume = toolbar.add_tool("player-play", anyos_std::i18n::t("Resume"));
        btn_resume.set_enabled(false);

        let btn_step_into = toolbar.add_tool("arrow-down", anyos_std::i18n::t("Step Into (F11)"));
        btn_step_into.set_enabled(false);

        let btn_step_over = toolbar.add_tool("arrow-right", anyos_std::i18n::t("Step Over (F10)"));
        btn_step_over.set_enabled(false);

        let btn_step_out = toolbar.add_tool("arrow-up", anyos_std::i18n::t("Step Out (Shift+F11)"));
        btn_step_out.set_enabled(false);

        toolbar.add_separator();

        let btn_snapshot = toolbar.add_tool("camera", anyos_std::i18n::t("Take Snapshot"));
        btn_snapshot.set_enabled(false);

        Self {
            toolbar,
            btn_attach,
            btn_detach,
            btn_suspend,
            btn_resume,
            btn_step_into,
            btn_step_over,
            btn_step_out,
            btn_snapshot,
        }
    }

    /// Update button enabled states based on debug session state.
    pub fn update_state(&self, attached: bool, suspended: bool) {
        self.btn_attach.set_enabled(!attached);
        self.btn_detach.set_enabled(attached);
        self.btn_suspend.set_enabled(attached && !suspended);
        self.btn_resume.set_enabled(attached && suspended);
        self.btn_step_into.set_enabled(attached && suspended);
        self.btn_step_over.set_enabled(attached && suspended);
        self.btn_step_out.set_enabled(attached && suspended);
        self.btn_snapshot.set_enabled(attached && suspended);
    }
}
