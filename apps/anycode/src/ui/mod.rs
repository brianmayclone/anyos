pub mod activity_bar;
pub mod ai_panel;
pub mod ai_settings_dialog;
pub mod choice_dialog;
pub mod command_palette;
pub mod connected_services_dialog;
pub mod crate_manager_dialog;
pub mod designer_surface;
pub mod designer_toolbox;
pub mod editor_view;
pub mod events;
pub mod file_actions;
pub mod extension_settings;
pub mod extensions_panel;
pub mod git_panel;
pub mod inspector_panel;
pub mod new_item_dialog;
pub mod new_project_dialog;
pub mod node_package_manager_dialog;
pub mod notice;
pub mod pick_dialog;
pub mod output_panel;
pub mod problems_panel;
pub mod project_properties_dialog;
pub mod rename_dialog;
pub mod run_config_dialog;
pub mod run_panel;
pub mod testing_panel;
pub mod search_panel;
pub mod settings_dialog;
pub mod sidebar;
pub mod status_bar;
pub mod storyboard_event_dialog;
pub mod storyboard_surface;
pub mod symbols_panel;
pub mod terminals;
pub mod toolbar;
pub mod toolchain;
pub mod unsaved_dialog;
pub mod views_panel;
pub mod web_page;
pub mod welcome_tab;
pub mod drivers_dialog;
pub mod workloads_dialog;
pub mod debug_target_dialog;
pub mod author_dialog;
pub mod confirm_dialog;
pub mod conflict_bar;
pub mod input_dialog;
pub mod machine_panel;
pub mod performance_panel;

/// Name of a key combination in the user's language.
pub fn keys(combination: &str) -> anyos_std::String {
    let parts: anyos_std::Vec<&str> = combination.split('+').map(anyos_std::i18n::t).collect();
    parts.join("+")
}
