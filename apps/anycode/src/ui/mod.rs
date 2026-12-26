pub mod activity_bar;
pub mod ai_panel;
pub mod ai_settings_dialog;
pub mod choice_dialog;
pub mod clone_dialog;
pub mod command_palette;
pub mod connected_services_dialog;
pub mod packages_dialog;
pub mod definition_card;
pub mod parameter_hint;
pub mod design_sheet;
pub mod designer_surface;
pub mod designer_toolbox;
pub mod form_preview;
pub mod editor_view;
pub mod events;
pub mod file_actions;
pub mod extension_settings;
pub mod extensions_panel;
pub mod git_panel;
pub mod inspector_panel;
pub mod license_dialog;
pub mod new_item_dialog;
pub mod new_project_dialog;
pub mod notice;
pub mod pick_dialog;
pub mod output_panel;
pub mod problems_panel;
pub mod menu;
pub mod merge_window;
pub mod project_properties_dialog;
pub mod rename_dialog;
pub mod run_panel;
pub mod testing_panel;
pub mod relations_panel;
pub mod search_panel;
pub mod settings_dialog;
pub mod sidebar;
pub mod shortcuts_window;
pub mod sign_in_dialog;
pub mod commits_window;
pub mod snippets_window;
pub mod status_bar;
pub mod storyboard_event_dialog;
pub mod storyboard_surface;
pub mod symbols_panel;
pub mod terminals;
pub mod title_bar;
pub mod toolchain;
pub mod unsaved_dialog;
pub mod views_panel;
pub mod web_page;
pub mod welcome_tab;
pub mod drivers_dialog;
pub mod window_details;
pub mod window_preview;
pub mod window_surface;
pub mod workloads_dialog;
pub mod debug_target_dialog;
pub mod author_dialog;
pub mod confirm_dialog;
pub mod conflict_bar;
pub mod breakpoint_dialog;
pub mod input_dialog;
pub mod machine_panel;
pub mod mcp_window;
pub mod database_view;
pub mod notebook_view;
pub mod performance_panel;

/// Name of a key combination in the user's language.
pub fn keys(combination: &str) -> anyos_std::String {
    // As a word of its own this is a folder.
    let name = |part| anyos_std::i18n::t(if part == "Home" { "Home Key" } else { part });
    let parts: anyos_std::Vec<&str> = combination.split('+').map(name).collect();
    parts.join("+")
}

use libanyui_client as ui;

// The Finder is the model for bars, lists and symbols.

/// The colour of a text area that stands on its panel without a field.
pub const NO_FIELD: u32 = 0x0000_0001;

/// The name of a view at its upper edge. The place for its buttons is right
/// of it.
pub fn title(text: &str) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(200, 24);
    label.set_margin(14, 10, 8, 6);
    label.set_font(1);
    label.set_font_size(14);
    label.set_text_color(ui::theme::colors().text);
    label
}

/// Names a group within a view.
pub fn section(text: &str) -> ui::Label {
    let label = ui::Label::new(text);
    label.set_dock(ui::DOCK_TOP);
    label.set_size(200, 22);
    label.set_padding(0, 3, 0, 0);
    label.set_margin(14, 8, 8, 2);
    label.set_font_size(12);
    label.set_text_color(ui::theme::colors().text_secondary);
    label
}
