//! Status bar with state, CPU, memory, and uptime info.

use libanyui_client as ui;

/// Status bar panel.
pub struct StatusBar {
    pub view: ui::View,
    pub lbl_state: ui::Label,
    pub lbl_cpu: ui::Label,
    pub lbl_memory: ui::Label,
    pub lbl_uptime: ui::Label,
}

impl StatusBar {
    /// Create the status bar.
    pub fn new(win: &ui::Window) -> Self {
        let view = ui::bars::status_bar(win);
        let text = |width: u32, text: &str| {
            let label = ui::bars::status_text(&view, ui::DOCK_LEFT, width, ui::TEXT_ALIGN_LEFT);
            label.set_text(text);
            label
        };
        let lbl_state = text(250, anyos_std::i18n::t("Detached"));
        let lbl_cpu = text(120, anyos_std::i18n::t("CPU: -"));
        let lbl_memory = text(150, anyos_std::i18n::t("Memory: -"));
        let lbl_uptime = text(150, anyos_std::i18n::t("Uptime: -"));

        Self {
            view,
            lbl_state,
            lbl_cpu,
            lbl_memory,
            lbl_uptime,
        }
    }

    /// Update the state label.
    pub fn set_state(&self, text: &str) {
        self.lbl_state.set_text(text);
    }

    /// Update the uptime display.
    pub fn update_uptime(&self) {
        let ms = anyos_std::sys::uptime_ms();
        let secs = ms / 1000;
        let mins = secs / 60;
        let hours = mins / 60;
        let text = anyos_std::i18n::tf(
            "Uptime: {}:{}:{}",
            &[
                &alloc::format!("{:02}", hours),
                &alloc::format!("{:02}", mins % 60),
                &alloc::format!("{:02}", secs % 60),
            ],
        );
        self.lbl_uptime.set_text(&text);
    }
}
