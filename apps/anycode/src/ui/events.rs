use alloc::format;
use alloc::string::String;
use libanyui_client as anyui;
use libanyui_client::{CaretCommand, LineCommand};

use crate::ui::file_actions;
use crate::app;
use crate::logic::lsp::{relatives::Direction, Request};
use crate::logic::{ai, assist, commands, debugging, design, git, relations, side_editor, tabs, tasks};
use crate::ui::run_panel::{DebugMenus, Node};
use crate::ui::sidebar::SidebarContextKind;
use crate::util::path;

// ════════════════════════════════════════════════════════════════
//  Event wiring — connects UI widgets to command functions
// ════════════════════════════════════════════════════════════════

// ── Keyboard shortcuts (Window-level) ──────────────────────────

pub fn wire_keyboard(win: &anyui::Window) {
    win.on_key_down(|e| {
        let s = app();
        if s.terminals.took_key() {
            return;
        }

        // A chosen file has a use of its own for these two.
        let of_files = s.sidebar.focused && matches!(e.keycode, anyui::KEY_F2 | anyui::KEY_DELETE) && e.modifiers == 0;
        if !of_files && crate::ui::shortcuts_window::pressed(e, execute_palette_command) {
            return;
        }

        // Printable shortcuts follow the translated character (including layouts
        // such as QWERTZ). Function and navigation keys use keycode instead.
        let key = if e.char_code < 128 {
            (e.char_code as u8).to_ascii_uppercase() as u32
        } else {
            e.char_code
        };

        // Quick Open: Ctrl+P
        if e.ctrl() && !e.shift() && key == b'P' as u32 {
            quick_open();
            return;
        }

        // Command palette: Ctrl+Shift+P
        if e.ctrl() && e.shift() && key == b'P' as u32 {
            s.command_palette.show_commands();
            return;
        }

        if e.ctrl() && !e.shift() && key == b'G' as u32 {
            assist::go_to_line();
            return;
        }

        if design::has_keys() && form_key(e) {
            return;
        }

        // Split editor: Ctrl+\
        if e.ctrl() && key == b'\\' as u32 {
            commands::toggle_editor_split();
            return;
        }

        // The desktop chooses windows with these keys, they still arrive here.
        if e.ctrl() && !e.shift() && (anyui::KEY_F1..=anyui::KEY_F12).contains(&e.keycode) {
            return;
        }

        if s.command_palette.visible && matches!(e.keycode, anyui::KEY_UP | anyui::KEY_DOWN) {
            s.command_palette.step(e.keycode == anyui::KEY_DOWN);
            return;
        }

        // Close command palette on Escape
        if e.keycode == anyui::KEY_ESCAPE && s.command_palette.visible {
            s.command_palette.hide();
            if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
                editor.focus();
            }
            return;
        }

        if e.keycode == anyui::KEY_ESCAPE && crate::logic::peek::is_open() {
            crate::logic::peek::hide();
            return;
        }

        if e.keycode == anyui::KEY_ESCAPE && crate::logic::parameters::is_open() {
            crate::logic::parameters::hide();
            return;
        }

        let view = match e.keycode {
            _ if e.ctrl() && e.shift() && key == b'T' as u32 => Some(266),
            _ if e.ctrl() && !e.alt() && matches!(e.char_code as u8, b'+' | b'=') => Some(270),
            _ if e.ctrl() && !e.alt() && e.char_code == b'-' as u32 => Some(271),
            _ if e.ctrl() && !e.alt() && e.char_code == b'0' as u32 => Some(272),
            anyui::KEY_RIGHT if e.alt() && e.shift() => Some(273),
            anyui::KEY_LEFT if e.alt() && e.shift() => Some(274),
            anyui::KEY_F3 if e.alt() => Some(if e.shift() { 276 } else { 275 }),
            anyui::KEY_F11 if e.alt() => Some(278),
            _ => None,
        };
        if let Some(command) = view {
            crate::logic::text_view::run(command);
            return;
        }

        // Go to Symbol: Ctrl+T
        if e.ctrl() && !e.shift() && key == b'T' as u32 {
            assist::show_symbols();
            return;
        }

        // Find and replace: Ctrl+F, Ctrl+H, F3
        if s.editor_view.find_bar.handle_key(e) {
            return;
        }

        // Save: Ctrl+S
        if e.ctrl() && !e.shift() && key == b'S' as u32 {
            commands::save();
            return;
        }

        // Save All: Ctrl+Shift+S
        if e.ctrl() && e.shift() && key == b'S' as u32 {
            commands::save_all();
            return;
        }

        // Find in Files: Ctrl+Shift+F
        if e.ctrl() && e.shift() && key == b'F' as u32 {
            show_project_search();
            return;
        }

        // AI Assistant: Ctrl+Shift+A
        if e.ctrl() && e.shift() && key == b'A' as u32 {
            commands::switch_sidebar_view(5);
            return;
        }

        if s.sidebar.focused && matches!(e.keycode, anyui::KEY_F2 | anyui::KEY_DELETE) {
            if e.keycode == anyui::KEY_F2 {
                file_actions::rename();
            } else {
                file_actions::delete();
            }
            return;
        }

        if s.file_mgr.count() > 0 && !s.command_palette.visible {
            let handled = match e.keycode {
                anyui::KEY_SPACE if e.ctrl() && super::notebook_view::active().is_some() => {
                    if let Some(view) = super::notebook_view::active() {
                        view.complete();
                    }
                    true
                }
                anyui::KEY_SPACE if e.ctrl() && e.shift() => {
                    if !crate::logic::parameters::ask() {
                        assist::no_server();
                    }
                    true
                }
                anyui::KEY_SPACE if e.ctrl() => {
                    commands::show_completion_list();
                    true
                }
                anyui::KEY_LEFT | anyui::KEY_RIGHT if e.alt() && !e.ctrl() && !e.shift() => {
                    commands::go_back(e.keycode == anyui::KEY_LEFT);
                    true
                }
                anyui::KEY_F12 if e.alt() && e.shift() => {
                    relations::show(Direction::Callers);
                    true
                }
                anyui::KEY_F12 if e.alt() => {
                    commands::go_to_implementation();
                    true
                }
                anyui::KEY_F12 if e.shift() => {
                    find_references();
                    true
                }
                anyui::KEY_F12 => {
                    commands::go_to_definition_at_cursor();
                    true
                }
                anyui::KEY_F2 if e.alt() && e.shift() => {
                    crate::logic::bookmarks::go(true);
                    return;
                }
                anyui::KEY_F2 if e.alt() => {
                    crate::logic::bookmarks::toggle();
                    return;
                }
                anyui::KEY_F2 if e.shift() => {
                    crate::logic::bookmarks::go(false);
                    return;
                }
                anyui::KEY_F2 => {
                    assist::request_rename();
                    true
                }
                _ if e.ctrl() && key == b'.' as u32 => {
                    assist::request_actions();
                    true
                }
                _ if e.ctrl() && key == b'M' as u32 => {
                    commands::fold_block_at_cursor();
                    true
                }
                _ => false,
            };
            if handled {
                return;
            }
        }

        // Build: F7
        if e.keycode == anyui::KEY_F7 {
            commands::build();
            return;
        }

        // Debug or go on: F5. Run without the debugger: Alt+F5
        if !e.shift() && e.keycode == anyui::KEY_F5 {
            if e.alt() || !(debugging::possible() || s.debug.active()) {
                commands::run();
            } else {
                debugging::start(debugging::Begin::Debug);
            }
            return;
        }
        if e.keycode == anyui::KEY_F10 {
            if e.shift() {
                debugging::run_to_cursor();
            } else {
                debugging::step_over();
            }
            return;
        }
        if e.keycode == anyui::KEY_F11 {
            if e.shift() {
                debugging::step_out();
            } else {
                debugging::step_into();
            }
            return;
        }

        // Stop: Shift+F5. Restart: Ctrl+Shift+F5
        if e.shift() && e.keycode == anyui::KEY_F5 {
            if e.ctrl() {
                debugging::restart();
            } else {
                commands::stop();
            }
            return;
        }

        // Toggle breakpoint: F9
        if e.keycode == anyui::KEY_F9 {
            debugging::toggle_breakpoint_at_cursor();
            return;
        }

        // Delete selected storyboard segue.
        if e.keycode == anyui::KEY_DELETE && commands::delete_selected_storyboard_segue() {
            return;
        }
        if e.ctrl() && key == b'O' as u32 {
            commands::open_folder();
            return;
        }
        // New File: Ctrl+N
        if e.ctrl() && key == b'N' as u32 {
            commands::new_text_file();
            return;
        }

        // Close Tab: Ctrl+W
        if e.ctrl() && key == b'W' as u32 {
            let s = app();
            if s.file_mgr.count() > 0 {
                commands::close_tab(s.file_mgr.active);
            }
            return;
        }

        // Toggle Terminal: Ctrl+` (backtick = 0x60)
        if e.ctrl() && key == 0x60 {
            app().output.show_terminal();
            return;
        }
    });
}

/// Opens the commit chosen in the timeline.
fn show_commit() {
    let s = app();
    let entry = s.git_state.timeline.get(s.git_panel.timeline_tree.selected() as usize);
    if let Some(commit) = entry.and_then(|e| crate::logic::commits::in_graph(&e.line)) {
        crate::ui::commits_window::show(commit);
    }
}

fn quick_open() {
    let s = app();
    let root = s.current_project.as_ref().map(|p| p.root.as_str());
    s.command_palette.show_files(root);
}

fn complete_word() {
    match super::notebook_view::active() {
        Some(view) => view.complete(),
        None => commands::show_completion_list(),
    }
}

fn find_references() {
    if !assist::request(Request::References) {
        assist::no_server();
    }
}

fn format_document() {
    crate::logic::tidy::format();
}

/// Keys of the design surface. Anything else goes on to the usual shortcuts.
fn form_key(e: &anyui::KeyEvent) -> bool {
    let step = if e.shift() { 8 } else { 1 };
    match e.keycode {
        anyui::KEY_LEFT => design::nudge(-step, 0, e.ctrl()),
        anyui::KEY_RIGHT => design::nudge(step, 0, e.ctrl()),
        anyui::KEY_UP => design::nudge(0, -step, e.ctrl()),
        anyui::KEY_DOWN => design::nudge(0, step, e.ctrl()),
        anyui::KEY_DELETE => design::delete_selected(),
        anyui::KEY_ESCAPE if !app().command_palette.visible => design::escape(),
        _ if e.ctrl() && !e.alt() => match (e.char_code as u8).to_ascii_uppercase() {
            b'Z' if e.shift() => design::redo(),
            b'Z' => design::undo(),
            b'Y' => design::redo(),
            b'C' => {
                design::copy();
            }
            b'X' => design::cut(),
            b'V' => design::paste(),
            b'D' => design::duplicate(),
            b'A' => design::select_all(),
            _ => return false,
        },
        _ => return false,
    }
    true
}

// ── Activity bar ───────────────────────────────────────────────

pub fn wire_activity_bar() {
    for (view, button) in app().activity_bar.buttons.iter().enumerate() {
        button.on_click(move |_| {
            match view {
                4 => commands::refresh_symbols(),
                5 => {
                    let s = app();
                    let config = s.ai_client.config();
                    s.ai_panel.set_provider(config.provider, config.is_configured());
                }
                _ => {}
            }
            commands::switch_sidebar_view(view as u32);
        });
    }
}

// ── Run target ─────────────────────────────────────────────────

pub fn wire_run_target() {
    let status = &app().status;
    status
        .run_config
        .on_selection_changed(|e| commands::select_run_config(e.index as usize));
    status
        .btn_run_config
        .on_click(|_| debugging::choose_target(None));
    status.debug_profile.on_selection_changed(|e| {
        use crate::logic::project::BuildConfiguration::{Debug, Release};
        commands::set_build_configuration(if e.index == 1 { Release } else { Debug });
    });
}

pub fn wire_inspector() {
    app()
        .inspector_panel
        .property_grid
        .on_selection_changed(|_| app().inspector_panel.property_chosen());
    let panel = &app().inspector_panel;
    panel.property_grid.on_submit(|_| commands::apply_property_from_grid());
    panel.event_grid.on_submit(|_| commands::apply_event_from_grid());
    panel.btn_pick_color.on_click(|_| commands::open_designer_color_picker());
    panel.btn_delete.on_click(|_| commands::delete_selected_element());
}

// ── Menu bar ───────────────────────────────────────────────────

pub fn wire_menu(menu: &anyui::MenuBar) {
    menu.on_item(|e| match e.item_id {
        1 => commands::new_file(),
        2 => commands::open_folder(),
        8 => commands::open_manifest(),
        296 => crate::ui::clone_dialog::show(),
        90 => commands::show_recent_projects(),
        3 => commands::save(),
        4 => commands::save_all(),
        9 => commands::save_as(),
        5 => commands::quit(),
        6 => commands::show_new_project_dialog(),
        7 => commands::show_new_storyboard_dialog(),
        18 => commands::editor_undo(false),
        19 => commands::editor_undo(true),
        10 => commands::editor_cut(),
        11 => commands::editor_copy(),
        12 => commands::editor_paste(),
        13 => commands::editor_select_all(),
        14 => show_project_search(),
        16 => app().editor_view.find_bar.open(false),
        17 => app().editor_view.find_bar.open(true),
        15 => commands::show_new_ui_form_dialog(),
        20 => commands::switch_sidebar_view(0),
        21 => commands::switch_sidebar_view(1),
        22 => commands::switch_sidebar_view(2),
        23 => commands::switch_sidebar_view(3),
        24 => commands::switch_sidebar_view(4),
        25 => commands::switch_sidebar_view(6),
        26 => app().output.show_output(),
        105 => commands::toggle_editor_split(),
        258 => commands::toggle_blanks(),
        259 => commands::toggle_word_wrap(),
        281 => commands::toggle_block_headings(),
        286 => commands::toggle_inline_hints(),
        289 => commands::toggle_uses(),
        290 => crate::ui::shortcuts_window::show(),
        287 => crate::ui::snippets_window::show(None),
        288 => commands::snippet_from_selection(),
        282 => {
            tabs::others().map(tabs::close);
        }
        283 => tabs::close(tabs::Which::Saved),
        284 => tabs::close(tabs::Which::All),
        285 => tabs::toggle_pin(app().file_mgr.active),
        260 => crate::logic::bookmarks::toggle(),
        261 => crate::logic::bookmarks::go(false),
        262 => crate::logic::bookmarks::go(true),
        263 => crate::logic::bookmarks::remove_all(),
        264 => show_open_tasks(),
        265 => crate::logic::peek::ask(),
        id @ 266..=280 => crate::logic::text_view::run(id),
        297 => crate::logic::stage_lines::toggle(),
        27 => app().output.show_problems(),
        28 => app().output.show_terminal(),
        29 => commands::toggle_inspector(),
        30 => commands::build(),
        31 => commands::run(),
        32 => commands::test(),
        33 => commands::check(),
        34 => commands::stop(),
        35 => commands::clean(),
        36 => debugging::choose_target(None),
        37 => commands::manage_crates(),
        38 => commands::show_project_properties(),
        40 => commands::about(),
        42 => crate::ui::shortcuts_window::show(),
        41 => app().command_palette.show_commands(),
        50 => commands::switch_sidebar_view(5),
        51 => commands::ai_action(ai::CodeAction::Explain),
        52 => commands::ai_action(ai::CodeAction::Refactor),
        53 => commands::ai_action(ai::CodeAction::Fix),
        54 => commands::ai_action(ai::CodeAction::Generate),
        55 => commands::ai_action(ai::CodeAction::Test),
        56 => commands::ai_action(ai::CodeAction::Review),
        60 => commands::show_completion_list(),
        61 => assist::request_actions(),
        62 => commands::go_to_definition_at_cursor(),
        87 => commands::go_to_implementation(),
        88 => commands::go_back(true),
        89 => commands::go_back(false),
        91 => commands::add_carets(CaretCommand::Above),
        92 => commands::add_carets(CaretCommand::Below),
        93 => commands::add_carets(CaretCommand::Next),
        94 => commands::add_carets(CaretCommand::All),
        44 => commands::edit_lines(LineCommand::Comment),
        45 => commands::edit_lines(LineCommand::Up),
        46 => commands::edit_lines(LineCommand::Down),
        47 => commands::edit_lines(LineCommand::Duplicate),
        48 => commands::edit_lines(LineCommand::Delete),
        63 => find_references(),
        108 => relations::show(Direction::Callers),
        109 => relations::show(Direction::Derived),
        64 => assist::request_rename(),
        65 => format_document(),
        66 => crate::ui::workloads_dialog::show(),
        67 => crate::ui::drivers_dialog::show(),
        68 => crate::logic::app_install::request(),
        70 => debugging::start(debugging::Begin::Debug),
        71 => debugging::pause(),
        72 => debugging::restart(),
        73 => debugging::step_over(),
        74 => debugging::step_into(),
        75 => debugging::step_out(),
        76 => debugging::run_to_cursor(),
        77 => debugging::toggle_breakpoint_at_cursor(),
        78 => debugging::remove_all_breakpoints(),
        98 => debugging::edit_breakpoint_at_cursor(),
        79 => debugging::choose_target(None),
        80 => debugging::attach(),
        82 => debugging::start(debugging::Begin::Record),
        86 => debugging::start(debugging::Begin::RecordMemory),
        84 => crate::logic::profiling::load(),
        85 => debugging::examine_last_crash(),
        81 => assist::go_to_line(),
        83 => assist::show_symbols(),
        57 => commands::ai_settings(),
        _ => {}
    });
}

// ── Sidebar (file explorer) ────────────────────────────────────

pub fn wire_sidebar() {
    app().sidebar.tree.on_drag_start(|_| {
        app().sidebar.begin_drag_from_selection();
    });

    app().sidebar.tree.on_drop(|_| {
        let s = app();
        if let Some((old, new)) = s.sidebar.move_drag_payload_to_hovered_dir() {
            commands::path_renamed(&old, &new);
            commands::refresh_explorer();
            commands::update_status();
        }
    });

    // Explicit action nodes open dialogs only on a click, not during selection changes.
    app().sidebar.tree.on_node_clicked(|_| {
        let s = app();
        let hovered = s.sidebar.tree.hovered();
        let selected = s.sidebar.tree.selected();
        let idx = if hovered != u32::MAX {
            hovered
        } else {
            selected
        };
        if idx != u32::MAX && s.sidebar.is_manage_crates_node(idx) {
            commands::manage_crates();
        } else if idx != u32::MAX && s.sidebar.is_connected_services_node(idx) {
            commands::manage_connected_services();
        }
    });

    // File tree selection opens files only. Dialog actions are handled above.
    app().sidebar.tree.on_selection_changed(|e| {
        let s = app();
        let selected = s.sidebar.tree.selected();
        let file_idx = if selected != u32::MAX {
            selected
        } else {
            e.index
        };
        if file_idx != u32::MAX && s.sidebar.is_file_node(file_idx) {
            if let Some(p) = s.sidebar.path_for_node(file_idx) {
                let owned = String::from(p);
                crate::logic::webviews::open_file(&owned);
                commands::update_status();
                // The next key belongs to the list. Enter goes on to the text.
                s.sidebar.tree.focus();
            }
        }
    });

    // Search field: live filter as user types
    app().sidebar.search.on_text_changed(|_| {
        let s = app();
        let mut buf = [0u8; 128];
        let len = s.sidebar.search.get_text(&mut buf);
        if len == 0 {
            // Empty filter → refresh full tree
            if let Some(ref proj) = s.current_project {
                s.sidebar.populate_project(proj, &s.task_mgr);
            }
        } else if let Ok(filter) = core::str::from_utf8(&buf[..len as usize]) {
            s.sidebar.filter_tree(filter);
        }
    });

    // Context menu
    app().sidebar.tree.on_context_menu(|_| {
        app().sidebar.prepare_context_menu();
    });

    app().sidebar.context_menu.on_item_click(|e| {
        let s = app();
        match s.sidebar.context_kind {
            SidebarContextKind::File => match e.index {
                0 => open_selected_sidebar_file(),
                1 => {
                    if let Some(file) = s.sidebar.path_for_node(s.sidebar.tree.selected()).map(String::from) {
                        crate::logic::webviews::choose_editor(&file);
                    }
                }
                3 => file_actions::rename(),
                4 => file_actions::delete(),
                _ => {}
            },
            SidebarContextKind::Directory => match e.index {
                0 => file_actions::new_file(),
                1 => commands::show_new_ui_form_dialog(),
                2 => commands::show_new_storyboard_dialog(),
                3 => file_actions::new_folder(),
                5 => file_actions::rename(),
                6 => file_actions::delete(),
                _ => {}
            },
            SidebarContextKind::Project => match e.index {
                0 => commands::show_project_properties(),
                2 => commands::show_new_ui_form_dialog(),
                3 => commands::show_new_storyboard_dialog(),
                5 => commands::manage_crates(),
                6 => commands::manage_connected_services(),
                _ => {}
            },
            SidebarContextKind::Crates => match e.index {
                0 => commands::manage_crates(),
                1 => commands::refresh_explorer(),
                _ => {}
            },
            SidebarContextKind::ConnectedServices => match e.index {
                0 | 1 => commands::manage_connected_services(),
                _ => {}
            },
            SidebarContextKind::BuildRun => match e.index {
                0 => debugging::choose_target(None),
                2 => commands::build(),
                3 => commands::run(),
                4 => commands::test(),
                _ => {}
            },
            SidebarContextKind::Configurations => match e.index {
                0 => commands::show_project_properties(),
                1 => debugging::choose_target(None),
                _ => {}
            },
            SidebarContextKind::Solution => match e.index {
                0 => commands::show_project_properties(),
                2 => commands::show_new_project_dialog(),
                _ => {}
            },
            SidebarContextKind::Virtual => match e.index {
                0 => commands::show_project_properties(),
                1 => commands::refresh_explorer(),
                _ => {}
            },
            SidebarContextKind::Empty => match e.index {
                0 => commands::show_new_project_dialog(),
                1 => commands::open_folder(),
                _ => {}
            },
        }
    });

    app()
        .sidebar
        .tree
        .on_enter(|_| open_selected_sidebar_file());
    app().sidebar.tree.on_focus_raw(explorer_focus, 1);
    app().sidebar.tree.on_blur_raw(explorer_focus, 0);
}

extern "C" fn explorer_focus(_: u32, _: u32, focused: u64) {
    app().sidebar.focused = focused != 0;
}

fn open_selected_sidebar_file() {
    let s = app();
    let sel = s.sidebar.tree.selected();
    if sel == u32::MAX {
        return;
    }
    if let Some(p) = s.sidebar.path_for_node(sel) {
        let owned = String::from(p);
        crate::logic::webviews::open_file(&owned);
        commands::update_status();
    }
}

// ── Search panel ───────────────────────────────────────────────

pub fn wire_search_panel() {
    use crate::logic::find_in_files;
    let panel = &app().search_panel;
    panel.btn_search.on_click(|_| find_in_files::start());
    panel.search_field.on_submit(|_| find_in_files::start());
    panel.btn_replace_all.on_click(|_| find_in_files::replace_all());
    panel.btn_case.on_click(|_| toggle_search_option(anyui::FIND_CASE));
    panel.btn_word.on_click(|_| toggle_search_option(anyui::FIND_WORD));
    panel.btn_pattern.on_click(|_| toggle_search_option(anyui::FIND_PATTERN));
    panel.results_tree.on_node_clicked(|_| open_search_result());
    panel.results_tree.on_enter(|_| open_search_result());
}

/// Opens the search with the selected text of the editor.
fn show_project_search() {
    commands::switch_sidebar_view(2);
    let s = app();
    let selected = side_editor::active_text().map_or(String::new(), |e| e.selected_text());
    if !selected.is_empty() && !selected.contains('\n') {
        s.search_panel.search_field.set_text(&selected);
    }
    s.search_panel.search_field.focus();
    s.search_panel.search_field.select_all();
}

/// Finds the notes that programmers leave in comments.
fn show_open_tasks() {
    commands::switch_sidebar_view(2);
    let panel = &app().search_panel;
    let wanted = anyui::FIND_CASE | anyui::FIND_WORD | anyui::FIND_PATTERN;
    panel.toggle(panel.flags() ^ wanted);
    panel.search_field.set_text("TODO|FIXME|HACK|XXX");
    crate::logic::find_in_files::start();
}

fn toggle_search_option(flag: u32) {
    app().search_panel.toggle(flag);
    if !app().search_panel.get_query().is_empty() {
        crate::logic::find_in_files::start();
    }
}

fn open_search_result() {
    let s = app();
    let node = s.search_panel.results_tree.selected();
    if let Some((file, line, column)) = s.search_panel.place_of(node) {
        assist::open_at(&file, crate::logic::lsp::Position { line, column });
    }
}

// ── Run panel ──────────────────────────────────────────────────

pub fn wire_run_panel() {
    app().run_panel.btn_run.on_click(|_| commands::run());
    app().run_panel.btn_debug.on_click(|_| debugging::start(debugging::Begin::Debug));
    app().run_panel.btn_target.on_click(|_| debugging::choose_target(None));
    wire_debug_tree();
    app().run_panel.btn_build.on_click(|_| commands::build());
    app().run_panel.btn_test.on_click(|_| commands::test());
    app().run_panel.btn_stop.on_click(|_| commands::stop());

    app().run_panel.tree.on_selection_changed(|e| {
        let s = app();
        let Some(index) = s.run_panel.task_index_for_node(e.index) else { return };
        let chosen = match s.task_mgr.tasks.get(index).map(|task| task.category) {
            Some(tasks::TaskCategory::Run) => &mut s.task_mgr.selected_run_task,
            Some(tasks::TaskCategory::Build) => &mut s.task_mgr.selected_build_task,
            _ => return,
        };
        if core::mem::replace(chosen, index) != index {
            s.run_panel.update(&s.task_mgr);
            // The list was filled again, with the same rows.
            s.run_panel.tree.set_selected(e.index);
            commands::refresh_run_config_selector();
        }
    });
    app().run_panel.tree.on_enter(|_| run_chosen_task());
    app().run_panel.tree.on_double_click(|_| run_chosen_task());
}

fn run_chosen_task() {
    let s = app();
    let Some(index) = s.run_panel.task_index_for_node(s.run_panel.tree.selected()) else { return };
    if s.task_mgr.tasks.get(index).is_some_and(|task| task.category == tasks::TaskCategory::Run) {
        // The same as the button, with a build before it.
        s.task_mgr.selected_run_task = index;
        commands::run_project();
    } else {
        commands::execute_task(index);
    }
}

fn wire_debug_tree() {
    let s = app();
    s.run_panel.debug_tree.on_selection_changed(|_| {
        if app().run_panel.toggled() {
            return;
        }
        match app().run_panel.chosen() {
            Some(Node::Frame(level)) => debugging::show_frame(level),
            Some(Node::Thread(id)) => debugging::show_thread(id),
            Some(Node::Breakpoint(index)) => debugging::show_breakpoint(index),
            Some(Node::Exceptions) => debugging::toggle_exceptions(),
            _ => {}
        }
    });
    s.run_panel.debug_tree.on_enter(|_| {
        if let Some(node) = app().run_panel.chosen() {
            variable_menu(0, node);
        }
    });
    // Every kind of row has its own commands.
    let menu = |entries: &str, act: fn(u32, Node)| {
        let menu = anyui::ContextMenu::new(anyos_std::i18n::t(entries));
        app().run_panel.panel.add(&menu);
        menu.on_item_click(move |e| {
            if let Some(node) = app().run_panel.chosen() {
                act(e.index, node);
            }
        });
        menu
    };
    let variable = menu("Change Value...|Copy Value|Add to Watch", variable_menu);
    let watch = menu("Change Value...|Copy Value|Remove", variable_menu);
    let changing_variable = menu("Change Value...|Copy Value|Add to Watch|Stop When It Changes", variable_menu);
    let changing_watch = menu("Change Value...|Copy Value|Remove|Stop When It Changes", variable_menu);
    let change = menu("Remove", |_, node| {
        if let Node::Change(id) = node {
            debugging::forget_change(id);
        }
    });
    let place = menu("Go to Source", |_, node| match node {
        Node::Frame(level) => debugging::show_frame(level),
        Node::Thread(id) => debugging::show_thread(id),
        _ => {}
    });
    let breakpoint = menu(BREAKPOINT_MENU, |entry, node| {
        if let Node::Breakpoint(index) = node {
            breakpoint_menu(entry, index);
        }
    });
    let breakpoints = menu("Remove All Breakpoints", |_, _| debugging::remove_all_breakpoints());
    s.run_panel.debug_tree.on_context_menu(|_| {
        let tree = &app().run_panel.debug_tree;
        if tree.hovered() != u32::MAX {
            tree.set_selected(tree.hovered());
        }
    });
    s.run_panel.menus = Some(DebugMenus { variable, watch, changing_variable, changing_watch, change, place, breakpoint, breakpoints });

    s.run_panel
        .breakpoints
        .on_selection_changed(|e| match e.index as usize {
            index if index == app().debug.breakpoints.len() && debugging::knows_exceptions() => debugging::toggle_exceptions(),
            index => debugging::show_breakpoint(index),
        });
    let menu = anyui::ContextMenu::new(anyos_std::i18n::t(BREAKPOINT_MENU));
    s.run_panel.breakpoints.set_context_menu(&menu);
    s.run_panel.panel.add(&menu);
    s.run_panel.breakpoints.on_context_menu(|_| {
        let tree = &app().run_panel.breakpoints;
        if tree.hovered() != u32::MAX {
            tree.set_selected(tree.hovered());
        }
    });
    menu.on_item_click(|e| {
        let index = app().run_panel.breakpoints.selected() as usize;
        breakpoint_menu(e.index, index);
    });

    s.run_panel.watch_input.on_submit(|_| {
        let mut buf = [0u8; 200];
        let field = &app().run_panel.watch_input;
        let n = field.get_text(&mut buf) as usize;
        let text = String::from_utf8_lossy(&buf[..n.min(buf.len())]).into_owned();
        field.set_text("");
        debugging::add_watch(&text);
    });
    s.output.debug_input.on_submit(|_| {
        let mut buf = [0u8; 256];
        let field = &app().output.debug_input;
        let n = field.get_text(&mut buf) as usize;
        let text = String::from_utf8_lossy(&buf[..n.min(buf.len())]).into_owned();
        field.set_text("");
        debugging::command(&text);
    });
    wire_performance_panel();
    s.machine_panel.address.on_submit(|_| {
        let mut buf = [0u8; 200];
        let n = app().machine_panel.address.get_text(&mut buf) as usize;
        debugging::show_memory(&String::from_utf8_lossy(&buf[..n.min(buf.len())]));
    });
}

const BREAKPOINT_MENU: &str = "Edit...|Enable or Disable|Remove|-|Remove All Breakpoints";

fn variable_menu(entry: u32, node: Node) {
    match (entry, node) {
        (0, Node::Variable { path, name, value } | Node::Watch { path, name, value }) => {
            debugging::change_value(&path, &name, &value)
        }
        (1, Node::Variable { value, .. } | Node::Watch { value, .. }) => {
            anyui::clipboard_set(&value);
        }
        (2, Node::Variable { path, .. }) => debugging::watch_variable(&path),
        (2, Node::Watch { name, .. }) => debugging::remove_watch(&name),
        (3, Node::Variable { path, .. } | Node::Watch { path, .. }) => debugging::stop_on_change(&path),
        _ => {}
    }
}

fn breakpoint_menu(entry: u32, index: usize) {
    match entry {
        0 => debugging::edit_breakpoint(index),
        1 => debugging::enable_breakpoint(index),
        2 => debugging::remove_breakpoint(index),
        4 => debugging::remove_all_breakpoints(),
        _ => {}
    }
}

// ── Symbols panel ──────────────────────────────────────────────

pub fn wire_symbols_panel() {
    app().symbols_panel.tree.on_selection_changed(|e| {
        let s = app();
        if let Some(line) = s.symbols_panel.line_for_node(e.index) {
            // Navigate editor to the symbol's line
            if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
                editor.set_cursor(line, 0);
                editor.ensure_line_visible(line);
            }
        }
    });
}

// ── AI panel ───────────────────────────────────────────────────

pub fn wire_ai_panel() {
    app().ai_panel.btn_send.on_click(|_| commands::ai_chat());
    app()
        .ai_panel
        .input_field
        .on_submit(|_| commands::ai_chat());

    app()
        .ai_panel
        .btn_explain
        .on_click(|_| commands::ai_action(ai::CodeAction::Explain));
    app()
        .ai_panel
        .btn_refactor
        .on_click(|_| commands::ai_action(ai::CodeAction::Refactor));
    app()
        .ai_panel
        .btn_fix
        .on_click(|_| commands::ai_action(ai::CodeAction::Fix));
    app()
        .ai_panel
        .btn_generate
        .on_click(|_| commands::ai_action(ai::CodeAction::Generate));
    app()
        .ai_panel
        .btn_test
        .on_click(|_| commands::ai_action(ai::CodeAction::Test));
    app()
        .ai_panel
        .btn_review
        .on_click(|_| commands::ai_action(ai::CodeAction::Review));

    app().ai_panel.btn_clear.on_click(|_| {
        let s = app();
        s.ai_client.clear_history();
        s.ai_panel.clear_chat();
    });

    app()
        .ai_panel
        .btn_settings
        .on_click(|_| commands::ai_settings());
    app().ai_panel.btn_setup.on_click(|_| commands::ai_settings());
}

// ── Extensions panel ───────────────────────────────────────────

pub fn wire_extensions_panel() {
    app().extensions_panel.wire();
}

// ── Problems panel ─────────────────────────────────────────────

pub fn wire_problems_panel() {
    app()
        .problems_panel
        .btn_all
        .on_click(|_| commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::All));
    app().problems_panel.btn_errors.on_click(|_| {
        commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::Errors)
    });
    app().problems_panel.btn_warnings.on_click(|_| {
        commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::Warnings)
    });
    app().problems_panel.btn_current_file.on_click(|_| {
        commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::CurrentFile)
    });

    app().problems_panel.tree.on_selection_changed(|e| {
        let s = app();
        if let Some((file_path, line, column)) = s.problems_panel.location_for_node(e.index) {
            let owned = String::from(file_path);
            if !owned.is_empty() {
                let full = if owned.starts_with('/') {
                    owned
                } else if let Some(ref proj) = s.current_project {
                    path::join(&proj.root, &owned)
                } else {
                    owned
                };
                commands::open_file(&full);
                // Navigate to the error line
                if line > 0 {
                    let s = app();
                    if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
                        editor.set_cursor(line.saturating_sub(1), column.saturating_sub(1));
                        editor.ensure_line_visible(line.saturating_sub(1));
                    }
                }
                commands::update_status();
            }
        }
    });
}

// ── Git panel ──────────────────────────────────────────────────

pub fn wire_git_panel() {
    use crate::logic::source_control;
    let panel = &app().git_panel;
    panel.tree.on_selection_changed(|_| {
        app().git_panel.show_actions();
        source_control::open();
    });
    panel.btn_refresh.on_click(|_| crate::when_git_is_free(crate::trigger_git_refresh));
    panel.btn_branch.on_click(|_| source_control::branches());
    panel.btn_commits.on_click(|_| crate::ui::commits_window::show(""));
    panel.timeline_tree.on_enter(|_| show_commit());
    panel.timeline_tree.on_double_click(|_| show_commit());
    panel.btn_abort.on_click(|_| crate::logic::joins::ask_to_abort());
    panel.btn_more.on_click(|_| source_control::more());
    panel.btn_compare.on_click(|_| source_control::compare());
    panel.btn_stage.on_click(|_| source_control::stage());
    panel.btn_discard.on_click(|_| source_control::discard());
    for menu in [&panel.changed_menu, &panel.staged_menu, &panel.conflict_menu] {
        menu.on_item_click(|e| match e.index {
            0 => source_control::open(),
            1 => source_control::compare(),
            3 => source_control::stage(),
            4 => source_control::discard(),
            _ => {}
        });
    }
    panel.btn_init.on_click(|_| crate::when_git_is_free(init_repository));
    panel.btn_clone.on_click(|_| crate::ui::clone_dialog::show());
    panel.btn_install.on_click(|_| crate::ui::workloads_dialog::offer(crate::logic::workloads::GIT));
    panel.btn_stage_all.on_click(|_| {
        crate::when_git_is_free(|| {
            crate::run_git(git::GitOp::Add, "add -A");
        })
    });
    panel.commit_field.on_submit(|_| crate::when_git_is_free(commit));
    panel.btn_commit.on_click(|_| crate::when_git_is_free(commit));
    panel.btn_push.on_click(|_| crate::when_git_is_free(push));
    panel.btn_pull.on_click(|_| crate::when_git_is_free(pull));
}

fn init_repository() {
    let s = app();
    if let Some(project) = s.current_project.as_ref().filter(|_| !s.git_state.is_repo) {
        let process = git::GitProcess::run(&s.config.git_path, &project.root, "init -q");
        crate::start_git(git::GitOp::Init, process);
    }
}

fn push() {
    // A new branch gets one of the same name in the other repository.
    let state = &app().git_state;
    let config = git::common_folder(&state.root)
        .and_then(|git| anyos_std::fs::read_to_string(&path::join(&git, "config")).ok())
        .unwrap_or_default();
    match crate::logic::branches::unpublished(&config, &state.branch).filter(|_| git::handles_files(&state.root)) {
        Some(remote) => exchange(git::GitOp::Push, &anyos_std::format!("push -u {remote} HEAD")),
        None => exchange(git::GitOp::Push, "push"),
    }
}

fn pull() {
    // Without these, Git asks how to join both histories.
    let joins = git::handles_files(&app().git_state.root);
    exchange(git::GitOp::Pull, if joins { "pull --no-rebase --no-edit" } else { "pull" });
}

fn exchange(op: git::GitOp, command: &str) {
    if crate::logic::git_sign_in::run(op, command) {
        app().output.clear();
        app().output.append_line(&anyos_std::format!("$ git {command}"));
    }
}

/// Git needs a name for a commit, also for that of a merge. It is asked for
/// once, then the command runs again.
pub fn ask_for_author(op: git::GitOp) {
    let again: fn() = match op {
        git::GitOp::Pull => pull,
        git::GitOp::Amend => crate::logic::source_control::amend,
        git::GitOp::SetAside => crate::logic::source_control::set_aside_now,
        git::GitOp::Join => crate::logic::joins::again,
        _ => commit,
    };
    let s = app();
    let (name, email) = (s.config.git_name.clone(), s.config.git_email.clone());
    if !name.is_empty() && !email.is_empty() && git::set_author(&s.git_state.root, &name, &email) {
        return crate::when_git_is_free(again);
    }
    super::author_dialog::show(&name, &email, move |name, email| {
        let s = app();
        if git::set_author(&s.git_state.root, name, email) {
            s.config.git_name = String::from(name);
            s.config.git_email = String::from(email);
            s.config.save();
            crate::when_git_is_free(again);
        } else {
            s.status.set_analysis_status(anyos_std::i18n::t("The settings of the repository cannot be changed"));
        }
    });
}

fn commit() {
    let s = app();
    let mut text = [0u8; 512];
    let len = s.git_panel.commit_field.get_text(&mut text) as usize;
    let message = core::str::from_utf8(&text[..len]).unwrap_or("").trim();
    if !s.git_state.is_repo {
        return;
    }
    let merging = crate::logic::source_control::merging();
    if merging && s.git_state.changed_files.iter().any(|f| f.status == git::FileStatus::Conflicted) {
        s.status.set_analysis_status(anyos_std::i18n::t("Some files have conflicts to solve"));
        return;
    }
    if message.is_empty() && !merging {
        s.status.set_analysis_status(anyos_std::i18n::t("Describe the change first"));
        s.git_panel.commit_field.focus();
        return;
    }
    if s.git_state.staged_count() == 0 && !merging {
        s.status.set_analysis_status(anyos_std::i18n::t("Stage the changes first"));
        return;
    }
    let process = git::GitProcess::commit(&s.config.git_path, &s.git_state.root, message);
    crate::start_git(git::GitOp::Commit, process);
}

// ── Editor tab bar + modification tracking ─────────────────────

pub fn wire_editor() {
    app().editor_view.tab_bar.on_active_changed(|e| {
        let s = app();
        let idx = e.index as usize;
        if idx < s.file_mgr.count() {
            commands::activate_tab(idx);
        }
    });

    app().editor_view.tab_bar.on_tab_close(|e| {
        tabs::end_button(e.index as usize);
    });
    app().editor_view.tab_bar.set_context_menu(&app().editor_view.tab_menus[0]);
    for menu in &app().editor_view.tab_menus {
        menu.on_item_click(|e| tabs::menu(e.index));
    }

    app()
        .editor_view
        .context_menu
        .on_item_click(|e| match e.index {
            0 => commands::show_completion_list(),
            1 => commands::go_to_definition_at_cursor(),
            2 => crate::logic::peek::ask(),
            3 => commands::fold_block_at_cursor(),
            4 => commands::editor_cut(),
            5 => commands::editor_copy(),
            6 => commands::editor_paste(),
            7 => commands::editor_select_all(),
            8 => commands::ai_action(ai::CodeAction::Explain),
            _ => {}
        });

    app().editor_view.completion_list.on_node_clicked(|_| {
        let index = app().editor_view.completion_list.selected();
        if index != u32::MAX {
            commands::accept_completion(index as usize);
        }
    });

    app().side_editor_view.tab_bar.on_active_changed(|e| {
        let s = app();
        let idx = e.index as usize;
        if idx < s.side_file_mgr.count() {
            commands::activate_side_tab(idx);
        }
    });

    app().side_editor_view.tab_bar.on_tab_close(|e| {
        commands::close_side_tab(e.index as usize);
    });
}

extern "C" fn editor_focused(_id: u32, _event: u32, beside: u64) {
    app().side_active = beside != 0;
}

/// The same for the editor beside. Suggestions only come up in the main one.
pub fn wire_side_editor(index: usize) {
    let s = app();
    let Some(editor) = s.side_editor_view.editor_widget(index) else { return };
    let id = anyui::Widget::id(editor);
    editor.on_focus_raw(editor_focused, 1);
    editor.on_text_changed(move |_| side_editor::edited(id));
    editor.on_mark_clicked(move |line| {
        let s = app();
        let index = s.side_editor_view.index_of(id);
        if let Some(file) = index.and_then(|i| s.side_file_mgr.files.get(i)).filter(|f| !f.is_untitled) {
            debugging::toggle_breakpoint(&file.path.clone(), line);
        }
    });
}

/// Wire text-changed event on a newly created editor (called from editor_view).
/// This enables file-modified tracking and live symbol updates.
pub fn wire_editor_text_changed(editor_index: usize) {
    let s = app();
    if let Some(editor) = s.editor_view.editor_widget(editor_index) {
        // Tab indices shift as other tabs close. Resolve the widget at dispatch
        // time so edits always mark (and auto-save) the corresponding file.
        let editor_id = anyui::Widget::id(editor);
        editor.on_focus_raw(editor_focused, 0);
        editor.on_key_down(move |e| {
            if app().editor_view.index_of(editor_id) != Some(app().file_mgr.active) {
                return;
            }
            let view = &app().editor_view;
            if view.completion_count() == 0 {
                return;
            }
            let marked = view.completion_list.selected();
            match e.keycode {
                anyui::KEY_ESCAPE => assist::hide_offer(),
                anyui::KEY_UP | anyui::KEY_DOWN => {
                    let next = if e.keycode == anyui::KEY_UP {
                        marked.saturating_sub(1)
                    } else {
                        marked + 1
                    };
                    if next < view.completion_count() {
                        view.completion_list.set_selected(next);
                        commands::update_completion_detail(next as usize);
                    }
                }
                // Nothing to add to the word: on to the next place to fill in.
                anyui::KEY_TAB if assist::is_typed(marked as usize) && view.editor_widget(app().file_mgr.active).is_some_and(|e| e.next_stop()) => {
                    assist::hide_offer()
                }
                anyui::KEY_ENTER | anyui::KEY_TAB => commands::accept_completion(marked as usize),
                // The text is no longer the one the list was made for.
                anyui::KEY_LEFT | anyui::KEY_RIGHT | anyui::KEY_HOME | anyui::KEY_END => {
                    assist::hide_offer()
                }
                _ => {}
            }
        });
        editor.on_mouse_enter(move |_| {
            if app().editor_view.index_of(editor_id) == Some(app().file_mgr.active)
                && !app().assist.servers.active()
            {
                commands::update_editor_hover();
            }
        });
        editor.on_line_clicked(move |line, note| {
            let s = app();
            let index = s.editor_view.index_of(editor_id);
            if let Some(file) = index.and_then(|i| s.file_mgr.files.get(i)).filter(|f| !f.is_untitled) {
                if note {
                    return assist::show_uses(&file.path.clone(), line);
                }
                debugging::toggle_breakpoint(&file.path.clone(), line);
            }
        });
        editor.on_text_changed(move |_| {
            let Some(index) = text_edited(editor_id) else { return };
            // Pasting, undoing or moving lines is no typing.
            let key = anyui::get_key_info();
            if key.ctrl() || key.alt() {
                assist::hide_offer();
            } else {
                commands::maybe_show_auto_completion(index);
            }
        });
    }
}

/// Follows up on a change of the text. Returns the index of the tab.
pub fn text_edited(editor_id: u32) -> Option<usize> {
    let s = app();
    let Some(editor_index) = s.editor_view.index_of(editor_id) else {
        return None;
    };
    let Some(file) = s.file_mgr.files.get(editor_index) else {
        return None;
    };
    let first_edit = !file.modified;
    s.file_mgr.mark_modified(editor_index);
    assist::close_hint();
    debugging::text_changed(editor_index);
    crate::logic::testing::edited(editor_index);
    if first_edit {
        s.editor_view
            .update_tab_labels(&s.file_mgr.tab_labels(), s.file_mgr.active);
    }
    if editor_index == s.file_mgr.active && s.activity_bar.shows_outline() {
        commands::refresh_symbols();
    }
    if s.config.auto_save {
        commands::autosave_editor(editor_index);
    }
    commands::schedule_live_check(editor_index);
    if !s.assist.servers.active() {
        s.editor_view.hide_completions();
    }
    if editor_index == s.file_mgr.active {
        s.editor_view.find_bar.refresh();
    }
    side_editor::follow(&app().file_mgr.files[editor_index].path.clone());
    Some(editor_index)
}

pub fn wire_find_bar() {
    app().editor_view.find_bar.on_replaced(|| {
        let s = app();
        if let Some(editor) = s.editor_view.editor_widget(s.file_mgr.active) {
            text_edited(anyui::Widget::id(editor));
        }
    });
}

// ── Command palette ────────────────────────────────────────────

pub fn wire_command_palette() {
    // Live filter as user types
    app().command_palette.input_field.on_text_changed(|_| {
        let s = app();
        let filter = s.command_palette.get_filter();
        if s.command_palette.is_symbol_mode() {
            match filter.trim() {
                "" => s.command_palette.clear_symbols(),
                name => drop(assist::find_symbols(name)),
            }
            return;
        }
        s.command_palette.update_list(&filter);
    });

    app().command_palette.input_field.on_submit(|_| run_palette_choice());
    app().command_palette.list.on_enter(|_| run_palette_choice());
    app().command_palette.list.on_node_clicked(|_| run_palette_choice());
}

/// Opens or runs what is selected in the palette.
fn run_palette_choice() {
    let s = app();
    if s.command_palette.is_file_mode() {
        if let Some(path) = s.command_palette.selected_file_path() {
            let owned = String::from(path);
            s.command_palette.hide();
            commands::open_file(&owned);
            commands::update_status();
        }
    } else if s.command_palette.is_project_mode() {
        if let Some(path) = s.command_palette.selected_project_path() {
            let owned = String::from(path);
            s.command_palette.hide();
            commands::open_workspace(&owned, true);
        }
    } else if s.command_palette.is_symbol_mode() {
        if let Some(place) = s.command_palette.selected_symbol().cloned() {
            s.command_palette.hide();
            assist::open_at(&place.path, place.range.start);
        }
    } else if let Some(cmd_id) = s.command_palette.selected_command_id() {
        s.command_palette.hide();
        execute_palette_command(cmd_id);
    }
}

fn execute_palette_command(cmd_id: u32) {
    use crate::logic::extensions;
    match cmd_id {
        crate::ui::command_palette::EXTENSIONS.. => {
            extensions::run((cmd_id - crate::ui::command_palette::EXTENSIONS) as usize)
        }
        201 => extensions::open_settings(),
        202 => extensions::choose_log(),
        203 => extensions::install_file(),
        204 => assist::restart_extensions(),
        205 => extensions::choose_theme(),
        214 => commands::save_as(),
        213 => {
            if let Some(file) = crate::logic::webviews::current_file() {
                crate::logic::webviews::choose_editor(&file);
            }
        }
        206 => debugging::choose_profile(debugging::Begin::Debug, true),
        100 => commands::new_file(),
        99 => commands::new_text_file(),
        101 => commands::open_folder(),
        108 => commands::show_new_project_dialog(),
        109 => commands::show_new_storyboard_dialog(),
        102 => commands::save(),
        103 => commands::save_all(),
        104 => {
            let s = app();
            if s.file_mgr.count() > 0 {
                commands::close_tab(s.file_mgr.active);
            }
        }
        105 => commands::toggle_editor_split(),
        258 => commands::toggle_blanks(),
        259 => commands::toggle_word_wrap(),
        281 => commands::toggle_block_headings(),
        286 => commands::toggle_inline_hints(),
        289 => commands::toggle_uses(),
        290 => crate::ui::shortcuts_window::show(),
        287 => crate::ui::snippets_window::show(None),
        288 => commands::snippet_from_selection(),
        282 => {
            tabs::others().map(tabs::close);
        }
        283 => tabs::close(tabs::Which::Saved),
        284 => tabs::close(tabs::Which::All),
        285 => tabs::toggle_pin(app().file_mgr.active),
        260 => crate::logic::bookmarks::toggle(),
        261 => crate::logic::bookmarks::go(false),
        262 => crate::logic::bookmarks::go(true),
        263 => crate::logic::bookmarks::remove_all(),
        264 => show_open_tasks(),
        265 => crate::logic::peek::ask(),
        id @ 266..=280 => crate::logic::text_view::run(id),
        297 => crate::logic::stage_lines::toggle(),
        106 => commands::open_active_file_to_side(),
        107 => commands::show_recent_projects(),
        110 => commands::build(),
        111 => commands::run(),
        112 => commands::test(),
        113 => commands::check(),
        114 => commands::clean(),
        115 => commands::stop(),
        150 => commands::manage_crates(),
        170 => assist::request_actions(),
        296 => crate::ui::clone_dialog::show(),
        295 => crate::logic::worktrees::choose(),
        294 => crate::ui::commits_window::show(""),
        246 => crate::logic::source_control::branches(),
        171 => commands::go_to_definition_at_cursor(),
        238 => commands::go_to_implementation(),
        239 => commands::go_back(true),
        240 => commands::go_back(false),
        247 => commands::add_carets(CaretCommand::Above),
        248 => commands::add_carets(CaretCommand::Below),
        249 => commands::add_carets(CaretCommand::Next),
        250 => commands::add_carets(CaretCommand::All),
        251 => crate::logic::line_history::open_commit(),
        252 => crate::logic::source_control::ask_last_commit(),
        253 => crate::logic::source_control::set_aside(),
        254 => crate::logic::source_control::ask_aside(),
        255 => {
            if !crate::logic::parameters::ask() {
                assist::no_server();
            }
        }
        241 => commands::edit_lines(LineCommand::Comment),
        242 => commands::edit_lines(LineCommand::Up),
        243 => commands::edit_lines(LineCommand::Down),
        244 => commands::edit_lines(LineCommand::Duplicate),
        245 => commands::edit_lines(LineCommand::Delete),
        172 => find_references(),
        256 => relations::show(Direction::Callers),
        257 => relations::show(Direction::Derived),
        173 => assist::request_rename(),
        174 => format_document(),
        189 => crate::logic::commands::design_current_file(),
        175 => assist::restart(),
        141 => commands::set_build_configuration(crate::logic::project::BuildConfiguration::Debug),
        142 => {
            commands::set_build_configuration(crate::logic::project::BuildConfiguration::Release)
        }
        144 => debugging::start(debugging::Begin::Debug),
        145 => debugging::toggle_breakpoint_at_cursor(),
        146 => debugging::resume(),
        147 => debugging::pause(),
        148 => debugging::step_over(),
        180 => debugging::step_into(),
        181 => debugging::step_out(),
        182 => debugging::run_to_cursor(),
        183 => debugging::edit_breakpoint_at_cursor(),
        184 => debugging::remove_all_breakpoints(),
        185 => debugging::choose_target(None),
        187 => debugging::attach(),
        188 => debugging::start(debugging::Begin::Record),
        237 => debugging::start(debugging::Begin::RecordMemory),
        218 => crate::logic::profiling::load(),
        219 => debugging::examine_last_crash(),
        207 => assist::go_to_line(),
        186 => debugging::restart(),
        116 => commands::analyze_active_file(),
        117 => commands::restart_live_analysis(),
        118 => commands::clear_problems(),
        119 => commands::next_problem(),
        120 => commands::switch_sidebar_view(0),
        121 => commands::switch_sidebar_view(1),
        122 => show_project_search(),
        123 => commands::switch_sidebar_view(3),
        124 => commands::switch_sidebar_view(4),
        125 => commands::switch_sidebar_view(6),
        126 => commands::switch_sidebar_view(5),
        127 => app().output.show_output(),
        128 => app().output.show_problems(),
        129 => app().output.show_terminal(),
        209 => commands::switch_sidebar_view(crate::logic::testing::VIEW),
        210 => crate::logic::testing::run_failed(),
        211 => crate::logic::testing::run_all(crate::logic::testing::How::Coverage),
        212 => crate::logic::testing::forget_coverage(),
        208 => {
            app().output.reveal_terminal();
            super::terminals::ask_new();
        }
        149 => app().output.show_debug_console(),
        130 => commands::ai_action(ai::CodeAction::Explain),
        131 => commands::ai_action(ai::CodeAction::Refactor),
        132 => commands::ai_action(ai::CodeAction::Fix),
        133 => commands::ai_action(ai::CodeAction::Generate),
        134 => commands::ai_action(ai::CodeAction::Test),
        135 => commands::ai_action(ai::CodeAction::Review),
        136 => commands::previous_problem(),
        137 => commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::All),
        138 => commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::Errors),
        139 => commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::Warnings),
        140 => commands::set_problem_filter(crate::ui::problems_panel::ProblemFilter::CurrentFile),
        143 => commands::rebuild_symbol_index(),
        160 => commands::open_settings(),
        161 => commands::ai_settings(),
        217 => assist::show_symbols(),
        215 => app().editor_view.find_bar.open(false),
        216 => app().editor_view.find_bar.open(true),
        176 => crate::ui::workloads_dialog::show(),
        177 => crate::ui::drivers_dialog::show(),
        178 => crate::logic::app_install::request(),
        291 => quick_open(),
        292 => complete_word(),
        293 => app().command_palette.show_commands(),
        199 => commands::about(),
        _ => {}
    }
}

// ── Timers ─────────────────────────────────────────────────────

pub fn wire_timers() {
    // Cursor position update (500ms)
    anyui::set_timer(500, || {
        let s = app();
        if s.file_mgr.count() > 0 {
            let (row, col) = side_editor::active_text().map_or((0, 0), |e| e.cursor());
            s.status.set_cursor(row, col);
            commands::note_place();
            crate::logic::line_history::follow();
            crate::logic::line_changes::follow();
        }
    });

    // Output of the terminals
    anyui::set_timer(40, || app().terminals.poll());
    anyui::set_timer(2000, commands::watch_explorer);
    anyui::set_timer(2000, crate::logic::rescue::follow);
}

fn wire_performance_panel() {
    use crate::logic::profiling;
    let panel = &app().performance_panel;
    panel.start.on_click(|_| debugging::start(debugging::Begin::Record));
    panel.start_memory.on_click(|_| debugging::start(debugging::Begin::RecordMemory));
    panel.again.on_click(|_| profiling::again());
    panel.open_other.on_click(|_| profiling::load());
    panel.load.on_click(|_| profiling::load());
    panel.save.on_click(|_| profiling::save());
    panel.views.on_active_changed(|e| {
        let panel = &app().performance_panel;
        // Another part may have been chosen on the time axis.
        if panel.is_stale() {
            profiling::show();
        }
        panel.select(e.index);
    });
    panel.timeline.on_shown_changed(|part| app().performance_panel.moved(part));
    panel.timeline.on_pointed(|| app().performance_panel.explain());
    panel.timeline.on_selected(|| app().performance_panel.explain());
    panel.functions.on_submit(|e| profiling::open(e.index as usize));
    panel.tree.on_selection_changed(|_| app().performance_panel.toggle());
    panel.tree.on_submit(|e| {
        if let Some((file, line)) = app().performance_panel.tree_place(e.index as usize) {
            profiling::go_to(&file, line);
        }
    });
    panel.events.on_submit(|e| {
        if let Some((file, line)) = app().performance_panel.event_place(e.index as usize) {
            profiling::go_to(&file, line);
        }
    });
    panel.sites.on_submit(|e| {
        if let Some((file, line)) = app().performance_panel.site_place(e.index as usize) {
            profiling::go_to(&file, line);
        }
    });
    panel.chart.on_mouse_down(|x, _, _| app().performance_panel.mark_from(x));
    panel.chart.on_mouse_up(|x, _, _| {
        app().performance_panel.mark_to(x);
        profiling::show();
    });
    panel.only.on_click(|_| {
        let panel = &app().performance_panel;
        panel.set_only_driver(!panel.only_driver());
        profiling::show();
    });
    panel.everything.on_click(|_| {
        app().performance_panel.unmark();
        profiling::show();
    });
}
