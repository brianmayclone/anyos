//! Above a file in which a merge could not decide.
use alloc::string::String;
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::{IconType, Widget};

use crate::logic::conflicts::Choice;
use crate::logic::source_control;

pub struct ConflictBar {
    pub panel: ui::View,
    label: ui::Label,
    /// For open conflicts.
    choices: ui::View,
    done: ui::Button,
}

impl ConflictBar {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_TOP);
        panel.set_size(600, 40);
        panel.set_color(tc.sidebar_bg);
        panel.set_visible(false);

        let button = |text: &str, width, color, action: fn()| {
            let button = ui::Button::new(text);
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(width, 28);
            button.set_margin(0, 6, 8, 6);
            button.set_color(color);
            button.on_click(move |_| action());
            button
        };
        let done = button(t("Mark as Resolved"), 150, tc.accent, source_control::finish_conflicts);
        panel.add(&done);

        let choices = ui::View::new();
        choices.set_dock(ui::DOCK_RIGHT);
        choices.set_size(464, 40);
        choices.set_color(tc.sidebar_bg);
        panel.add(&choices);
        let icon_button = |icon: &str, tooltip: &str, action: fn()| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 6, 4, 6);
            button.set_system_icon(icon, IconType::Outline, tc.text, 17);
            button.set_tooltip(tooltip);
            button.on_click(move |_| action());
            choices.add(&button);
        };
        // The first one is at the right end.
        icon_button("columns", t("Compare Side by Side"), source_control::compare_conflicts);
        icon_button("chevron-down", t("Next Conflict"), || source_control::go_to_conflict(1));
        icon_button("chevron-up", t("Previous Conflict"), || source_control::go_to_conflict(-1));
        choices.add(&button(t("Keep Both"), 108, tc.control_bg, || source_control::resolve(Choice::Both)));
        choices.add(&button(t("Take Theirs"), 116, tc.control_bg, || source_control::resolve(Choice::Theirs)));
        choices.add(&button(t("Keep Mine"), 108, tc.control_bg, || source_control::resolve(Choice::Ours)));

        let label = ui::Label::new("");
        label.set_dock(ui::DOCK_FILL);
        label.set_margin(16, 12, 8, 0);
        label.set_text_color(tc.text);
        panel.add(&label);
        Self { panel, label, choices, done }
    }

    /// `places` is the chosen conflict and their number, None hides the bar.
    pub fn show(&self, places: Option<(Option<usize>, usize)>) {
        self.panel.set_visible(places.is_some());
        let Some((chosen, count)) = places else { return };
        self.choices.set_visible(count > 0);
        self.done.set_visible(count == 0);
        self.label.set_text(&match chosen {
            Some(i) => tf("Conflict {} of {}", &[&(i + 1), &count]),
            None => String::from(t("All conflicts are solved")),
        });
    }
}
