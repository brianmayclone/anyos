//! The terminal: a window with tabs, each divided into panes with a shell.
//! This file builds the window and connects its events with the modules.
#![no_std]
#![no_main]

use anyos_std::{format, fs, ipc, process, String, Vec};
use libanyui_client::{
    self as anyui, Widget, KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_TAB,
    MOD_ALT, MOD_CTRL, MOD_SHIFT,
};

mod appearance;
mod builtins;
mod closing;
mod completion;
mod console;
mod foreground;
mod keys;
mod panes;
mod pattern;
mod profile;
mod recovery;
mod render;
mod search;
mod selection;
mod session;
mod settings;
mod shell;
mod startup;
mod state;
mod style;
mod substitution;
mod tab_labels;

use crate::completion::redraw_input_line;
use crate::foreground::{paste, poll_fg_processes};
use crate::keys::handle_session_key;
use crate::panes::{PaneNode, SessionDefaults, Tab, rebuild_pane_tree};
use crate::profile::{find_default_profile, load_profiles, save_profiles};
use crate::recovery::{SavedTab, load_recovery, save_recovery};
use crate::render::{find_url_at, render_to_canvas, set_pointer_inside};
use crate::search::{
    ReverseSearchState, SearchState, do_reverse_search_in_active_session,
    do_search_in_active_session,
};
use crate::selection::{Selection, extract_selected_text, pixel_to_cell_in_rect, word_at_cell};
use crate::session::{Session, cell_dims_for_font};
use crate::settings::open_settings_dialog;
use crate::shell::start_folder;
use crate::startup::{load_dotenv, run_startup_command, startup_command};
use crate::state::TerminalApp;
use crate::style::{SCROLLBAR_WIDTH, TEXT_PAD};
use crate::tab_labels::{show_rename_tab_dialog, update_tab_labels};

anyos_std::entry!(main);

anyos_std::global_app_state!(TerminalApp);
static mut CANVAS: Option<anyui::Canvas> = None;
static mut WINDOW: Option<anyui::Window> = None;
const TAB_STRIP_HEIGHT: u32 = 36;
static mut TAB_BAR: Option<anyui::TabBar> = None;

fn get_canvas() -> anyui::Canvas {
    unsafe { CANVAS.unwrap() }
}

fn get_tab_bar() -> anyui::TabBar {
    unsafe { TAB_BAR.unwrap() }
}

fn redraw() {
    let a = app();
    let canvas = get_canvas();
    render_to_canvas(a, &canvas);
}

/// Fits the text into the current size of the window.
fn apply_window_size() {
    let a = app();
    let canvas = get_canvas();
    let (w, h) = canvas.get_size();
    if w > 0 && h > 0 {
        a.canvas_w = w;
        a.canvas_h = h;
        a.active_profile.win_w = w;
        a.active_profile.win_h = h + TAB_STRIP_HEIGHT;
    }
    a.update_pane_sizes();
    let (new_cols, new_rows) = a.content_cols_rows();
    anyos_std::env::set("COLUMNS", &format!("{}", new_cols));
    anyos_std::env::set("LINES", &format!("{}", new_rows));
    render_to_canvas(a, &canvas);
}

fn main() {
    if !anyui::init() {
        anyos_std::println!("terminal: failed to init anyui");
        return;
    }
    anyos_std::i18n::init();
    substitution::init();

    // Create a well-known keyboard pipe that pager programs (more, less) can
    // open by name to receive user keypresses even when their stdin is a pipe.
    // Name is scoped to this terminal's PID so multiple terminals don't collide.
    let term_pid = anyos_std::process::getpid();
    let kbd_pipe_name = format!("term:kbd:{}", term_pid);
    let term_kbd_pipe = ipc::pipe_create(&kbd_pipe_name);
    anyos_std::env::set("TERM_KBD_PIPE", &kbd_pipe_name);

    // Load profiles and determine default
    let profiles = load_profiles();
    let active_profile = find_default_profile(&profiles);
    let init_w = active_profile.win_w;
    let init_h = active_profile.win_h;
    let init_font_size = active_profile.font_size;
    let init_defaults = SessionDefaults {
        font_size: active_profile.font_size,
        color_prompt: active_profile.color_prompt,
        color_fg: active_profile.color_fg,
        scrollback: active_profile.scrollback,
    };

    let win = anyui::Window::new("Terminal", -1, -1, init_w, init_h);

    let tab_bar = anyui::TabBar::new("Tab 1");
    tab_bar.set_dock(anyui::DOCK_TOP);
    tab_bar.set_size(init_w, TAB_STRIP_HEIGHT);
    win.add(&tab_bar);

    // Canvas (DOCK_FILL) for terminal rendering
    let canvas_h = init_h.saturating_sub(TAB_STRIP_HEIGHT);
    let canvas = anyui::Canvas::new(init_w, canvas_h);
    canvas.set_dock(anyui::DOCK_FILL);
    canvas.set_interactive(true);
    win.add(&canvas);

    // Store widgets for global access
    unsafe {
        CANVAS = Some(canvas);
        WINDOW = Some(win);
        TAB_BAR = Some(tab_bar);
    }

    // Load environment
    let aliases = load_dotenv();
    let folder = start_folder();
    anyos_std::env::set("PWD", &folder);
    fs::chdir(&folder);

    // Compute initial grid size from canvas (using profile font size)
    let (init_cw, init_ch) = cell_dims_for_font(active_profile.font_size);
    let cols = (init_w.saturating_sub(TEXT_PAD as u32 * 2 + SCROLLBAR_WIDTH) / init_cw as u32)
        .max(1) as usize;
    let rows = (canvas_h.saturating_sub(TEXT_PAD as u32 * 2) / init_ch as u32) as usize;

    anyos_std::env::set("COLUMNS", &format!("{}", cols));
    anyos_std::env::set("LINES", &format!("{}", rows));

    // Initialize app state (needed before show_prompt which calls app())
    let mut term_app = TerminalApp {
        win_id: win.id(),
        window_title: String::from("Terminal"),
        canvas_w: init_w,
        canvas_h: canvas_h,
        tabs: Vec::new(),
        active_tab: 0,
        next_pane_id: 2,
        profiles,
        active_profile,
        search: SearchState::new(),
        reverse_search: ReverseSearchState::new(),
        bg_alpha: 255,
        theme_name: String::from("Default"),
        cursor_blink_on: true,
        cursor_blink_elapsed: 0,
        autosave_counter: 0,
        term_kbd_pipe,
        focused: true,
        console: console::Request::from_args(),
    };

    // Apply profile theme/opacity settings (font_size is per-session, applied via Session::new)
    term_app.bg_alpha = term_app.active_profile.bg_alpha;
    term_app.theme_name = term_app.active_profile.theme_name.clone();
    if term_app.bg_alpha < 255 {
        let alpha = term_app.bg_alpha as u32;
        let bg = term_app.active_profile.color_bg;
        term_app.active_profile.color_bg = (alpha << 24) | (bg & 0x00FFFFFF);
    }

    // Try recovery file first (crash recovery with scrollback per pane),
    // then profile saved tabs, then create fresh session.
    let own_console = term_app.console.is_some();
    let recovery_tabs = if own_console { None } else { load_recovery() };
    let has_saved_tabs =
        !own_console && (recovery_tabs.is_some() || !term_app.active_profile.saved_tabs.is_empty());

    let restore_tabs = if let Some(ref tabs) = recovery_tabs {
        tabs
    } else if has_saved_tabs {
        &term_app.active_profile.saved_tabs
    } else {
        &[] as &[SavedTab]
    };

    if !restore_tabs.is_empty() {
        let alias_pairs: Vec<(String, String)> = aliases;
        for st in restore_tabs {
            let mut next_id = term_app.next_pane_id;
            let root = rebuild_pane_tree(
                &st.layout,
                &mut next_id,
                cols.max(1),
                rows.max(1),
                &alias_pairs,
                &init_defaults,
            );
            term_app.next_pane_id = next_id;
            let active_pane = root.first_pane_id();
            term_app.tabs.push(Tab {
                root,
                active_pane_id: active_pane,
                title: st.title.clone(),
                manual_title: st.manual_title,
                displayed: String::new(),
            });
        }
    } else {
        // Create default first session
        let mut first_session = Session::new(
            cols.max(1),
            rows.max(1),
            aliases,
            init_defaults.font_size,
            init_defaults.color_prompt,
            init_defaults.color_fg,
        );
        first_session.buf.max_scrollback = init_defaults.scrollback;
        let first_tab = Tab {
            root: PaneNode::Leaf {
                id: 1,
                session: first_session,
            },
            active_pane_id: 1,
            title: String::from("Tab 1"),
            manual_title: false,
            displayed: String::new(),
        };
        term_app.tabs.push(first_tab);
    }

    unsafe {
        APP = Some(term_app);
    }

    // Write welcome message (only for fresh sessions without recovery/saved tabs)
    {
        let a = app();
        let color_title = a.active_profile.color_title;
        let color_dim = a.active_profile.color_dim;
        if own_console {
            let tab = &mut a.tabs[0];
            if let (Some(console), Some(sess)) = (&a.console, tab.root.find_session_mut(tab.active_pane_id)) {
                console.attach(sess);
            }
        } else if !has_saved_tabs {
            if let Some(sess) = a.active_session_mut() {
                sess.buf.current_fg = color_title;
                sess.buf.write_str(".anyOS Terminal v");
                sess.buf.write_str(env!("ANYOS_VERSION"));
                sess.buf.write_str("\n");
                sess.buf.current_fg = color_dim;
                sess.buf
                    .write_str(anyos_std::i18n::t("Type 'help' for available commands.\n\n"));
                sess.show_prompt();
            }
        }
    }

    // Update tab bar labels if tabs were restored
    if has_saved_tabs {
        update_tab_labels();
    }

    // Initial render
    let startup_cmd = startup_command();
    run_startup_command(&startup_cmd);

    render_to_canvas(app(), &canvas);

    tab_bar.on_active_changed(|e| {
        let a = app();
        let idx = e.index as usize;
        if idx < a.tabs.len() {
            a.active_tab = idx;
            redraw();
            get_canvas().focus();
        }
    });

    // Double-click on tab bar to rename
    {
        let win_id = win.id();
        tab_bar.on_double_click(move |_| {
            show_rename_tab_dialog(win_id);
        });
    }

    tab_bar.on_tab_close(|e| {
        let a = app();
        let idx = e.index as usize;
        if a.tabs.len() > 1 && idx < a.tabs.len() {
            a.close_tab(idx);
            a.update_pane_sizes();
            update_tab_labels();
            redraw();
            get_canvas().focus();
        }
    });

    // Right-click context menu on canvas
    let ctx_menu = anyui::ContextMenu::new(anyos_std::i18n::t("Copy|Paste|-|Split horizontally|Split vertically|Close pane|-|New Tab|Close Tab|Rename Tab|-|Find|Larger text|Smaller text|-|Settings"));
    canvas.set_context_menu(&ctx_menu);
    ctx_menu.on_item_click(|e| {
        let a = app();
        match e.index {
            0 => {
                // Kopieren
                if let Some(sess) = a.active_session_mut() {
                    if let Some(ref sel) = sess.selection {
                        let text = extract_selected_text(&sess.buf, sel);
                        if !text.is_empty() {
                            anyui::clipboard_set(&text);
                        }
                    }
                }
            }
            1 => {
                // Einfuegen
                if let Some(sess) = a.active_session_mut() {
                    paste(sess);
                }
                redraw();
            }
            3 => {
                // Split horizontal
                a.split_horizontal();
                a.update_pane_sizes();
                redraw();
            }
            4 => {
                // Split vertical
                a.split_vertical();
                a.update_pane_sizes();
                redraw();
            }
            5 => {
                // Close pane
                let pane_id = a.tabs[a.active_tab].active_pane_id;
                if !a.close_pane(pane_id) {
                    if a.tabs.len() > 1 {
                        a.close_tab(a.active_tab);
                        update_tab_labels();
                    } else {
                        anyui::quit();
                        return;
                    }
                }
                a.update_pane_sizes();
                redraw();
            }
            7 => {
                // New tab
                a.new_tab();
                a.update_pane_sizes();
                update_tab_labels();
                redraw();
                get_canvas().focus();
            }
            8 => {
                // Close tab
                if a.tabs.len() > 1 {
                    a.close_tab(a.active_tab);
                    a.update_pane_sizes();
                    update_tab_labels();
                    redraw();
                    get_canvas().focus();
                } else {
                    anyui::quit();
                }
            }
            9 => {
                // Rename tab
                show_rename_tab_dialog(a.win_id);
            }
            11 => {
                // Search
                a.search.active = true;
                a.search.query.clear();
                a.search.matches.clear();
                redraw();
            }
            12 => {
                // Font +
                let new_size = a.active_font_size() + 1;
                a.set_font_size(new_size);
                redraw();
            }
            13 => {
                // Font -
                let new_size = a.active_font_size().saturating_sub(1);
                a.set_font_size(new_size);
                redraw();
            }
            15 => {
                // Einstellungen
                open_settings_dialog(a.win_id);
            }
            _ => {}
        }
    });

    // "+" button to create new tab
    tab_bar.on_new_tab(|| {
        let a = app();
        a.new_tab();
        a.update_pane_sizes();
        update_tab_labels();
        redraw();
        get_canvas().focus();
    });
    tab_bar.show_plus(!own_console);

    canvas.on_mouse_down(|x, y, button| {
        // Clicking the canvas always reclaims keyboard focus.
        get_canvas().focus();
        let a = app();
        let mods = anyui::get_modifiers();

        // Forward mouse events to child process if mouse tracking is enabled
        if let Some(sess) = a.active_session_mut() {
            if sess.buf.mouse_mode > 0 {
                if let Some(ref fp) = sess.fg_proc {
                    if fp.stdin_pipe != 0 {
                        let cell_x = ((x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                        let cell_y = ((y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                        let btn = button.saturating_sub(1); // 0=left, 1=mid, 2=right
                        if sess.buf.mouse_sgr {
                            let seq = format!("\x1b[<{};{};{}M", btn, cell_x, cell_y);
                            ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                        } else {
                            let seq = [
                                0x1b,
                                b'[',
                                b'M',
                                btn as u8 + 32,
                                cell_x as u8 + 32,
                                cell_y as u8 + 32,
                            ];
                            ipc::pipe_write(fp.stdin_pipe, &seq);
                        }
                        return;
                    }
                }
            }
        }

        if button == 1 && (mods & MOD_ALT) != 0 {
            // Alt+click: open file under cursor with 'open' command
            let area = a.content_area();
            let tab = &a.tabs[a.active_tab];
            let active_pane = tab.active_pane_id;
            let layout = tab.root.layout(area);
            let pane_rect = layout
                .iter()
                .find(|(id, _)| *id == active_pane)
                .map(|(_, r)| *r)
                .unwrap_or(area);
            if let Some(sess) = tab.root.find_session(active_pane) {
                let pos = pixel_to_cell_in_rect(
                    x as u32,
                    y as u32,
                    &sess.buf,
                    pane_rect,
                    sess.cell_w,
                    sess.cell_h,
                );
                let word = word_at_cell(&sess.buf, pos.row, pos.col);
                if !word.is_empty() {
                    // Resolve path relative to cwd
                    let filepath = if word.starts_with('/') {
                        word
                    } else if sess.shell.cwd == "/" {
                        format!("/{}", word)
                    } else {
                        format!("{}/{}", sess.shell.cwd, word)
                    };
                    let args = format!("open {}", filepath);
                    process::spawn("/System/bin/open", &args);
                }
            }
            return;
        }
        // Ctrl+click: open URL under cursor
        if button == 1 && (mods & MOD_CTRL) != 0 {
            let area = a.content_area();
            let tab = &a.tabs[a.active_tab];
            let active_pane = tab.active_pane_id;
            let layout = tab.root.layout(area);
            let pane_rect = layout
                .iter()
                .find(|(id, _)| *id == active_pane)
                .map(|(_, r)| *r)
                .unwrap_or(area);
            if let Some(sess) = tab.root.find_session(active_pane) {
                let pos = pixel_to_cell_in_rect(
                    x as u32,
                    y as u32,
                    &sess.buf,
                    pane_rect,
                    sess.cell_w,
                    sess.cell_h,
                );
                if pos.row < sess.buf.lines.len() {
                    let line = &sess.buf.lines[pos.row];
                    // Check OSC 8 hyperlink first
                    let mut opened = false;
                    if pos.col < line.len() && line[pos.col].link_id != 0 {
                        if let Some(url) = sess.buf.get_hyperlink(line[pos.col].link_id) {
                            let args = format!("Surf {}", url);
                            process::launch_app_async("/Applications/Surf.app", &args);
                            opened = true;
                        }
                    }
                    if !opened {
                        if let Some((start, end)) = find_url_at(line, pos.col) {
                            let url: String = line[start..end].iter().map(|c| c.ch).collect();
                            let args = format!("Surf {}", url);
                            process::launch_app_async("/Applications/Surf.app", &args);
                        }
                    }
                }
            }
            return;
        }
        if button == 1 {
            // Left click
            // Change active pane if needed
            let area = a.content_area();
            let tab = &mut a.tabs[a.active_tab];
            if let Some(clicked_pane) = tab.root.pane_at_point(area, x as u16, y as u16) {
                tab.active_pane_id = clicked_pane;
                let layout = tab.root.layout(area);
                let pane_rect = layout
                    .iter()
                    .find(|(id, _)| *id == clicked_pane)
                    .map(|(_, r)| *r)
                    .unwrap_or(area);

                // Check if click is on scrollbar track
                let scrollbar_x =
                    (pane_rect.x + pane_rect.w).saturating_sub(SCROLLBAR_WIDTH as u16);
                if (x as u16) >= scrollbar_x {
                    // Click on scrollbar — scroll to position
                    if let Some(sess) = tab.root.find_session_mut(clicked_pane) {
                        let total = sess.buf.lines.len();
                        if total > sess.buf.visible_rows {
                            let rel_y = (y as u16).saturating_sub(pane_rect.y) as u32;
                            let track_h = pane_rect.h as u32;
                            let scrollable = total - sess.buf.visible_rows;
                            sess.buf.scroll_offset =
                                ((rel_y as usize * scrollable) / track_h as usize).min(scrollable);
                            sess.scrollbar_dragging = true;
                            sess.dirty = true;
                        }
                    }
                } else {
                    // Start text selection
                    if let Some(sess) = tab.root.find_session_mut(clicked_pane) {
                        sess.scrollbar_dragging = false;
                        let pos = pixel_to_cell_in_rect(
                            x as u32,
                            y as u32,
                            &sess.buf,
                            pane_rect,
                            sess.cell_w,
                            sess.cell_h,
                        );
                        sess.selection = Some(Selection {
                            dragging: true,
                            anchor: pos,
                            active: pos,
                        });
                        sess.dirty = true;
                    }
                }
            }
            redraw();
        } else if button == 2 {
            // Scroll up (button 2 = scroll up in anyui)
            if (mods & MOD_SHIFT) != 0 {
                // Shift+Scroll Up = increase font size
                let new_size = a.active_font_size() + 1;
                a.set_font_size(new_size);
                redraw();
            } else {
                if let Some(sess) = a.active_session_mut() {
                    sess.buf.scroll_up(3);
                    sess.dirty = true;
                }
                redraw();
            }
        } else if button == 3 {
            // Scroll down (button 3 = scroll down in anyui)
            if (mods & MOD_SHIFT) != 0 {
                // Shift+Scroll Down = decrease font size
                let new_size = a.active_font_size().saturating_sub(1);
                a.set_font_size(new_size);
                redraw();
            } else {
                if let Some(sess) = a.active_session_mut() {
                    sess.buf.scroll_down(3);
                    sess.dirty = true;
                }
                redraw();
            }
        } else if button == 4 {
            // Middle click paste
            if let Some(sess) = a.active_session_mut() {
                paste(sess);
            }
            redraw();
        }
    });

    canvas.on_mouse_enter(|_| set_pointer_inside(true));
    canvas.on_mouse_leave(|_| set_pointer_inside(false));

    canvas.on_mouse_move(|x, y| {
        let a = app();
        // Forward mouse move to child process if tracking button/any events
        if let Some(sess) = a.active_session_mut() {
            if sess.buf.mouse_mode >= 1002 {
                if let Some(ref fp) = sess.fg_proc {
                    if fp.stdin_pipe != 0 {
                        let cell_x = ((x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                        let cell_y = ((y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                        if sess.buf.mouse_sgr {
                            let seq = format!("\x1b[<35;{};{}M", cell_x, cell_y);
                            ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                        } else {
                            let seq = [
                                0x1b,
                                b'[',
                                b'M',
                                32 + 32,
                                cell_x as u8 + 32,
                                cell_y as u8 + 32,
                            ];
                            ipc::pipe_write(fp.stdin_pipe, &seq);
                        }
                        return;
                    }
                }
            }
        }
        let active_pane = a.tabs[a.active_tab].active_pane_id;
        let area = a.content_area();
        let tab = &mut a.tabs[a.active_tab];
        let layout = tab.root.layout(area);
        let pane_rect = layout
            .iter()
            .find(|(id, _)| *id == active_pane)
            .map(|(_, r)| *r)
            .unwrap_or(area);
        if let Some(sess) = tab.root.find_session_mut(active_pane) {
            // Scrollbar drag
            if sess.scrollbar_dragging {
                let total = sess.buf.lines.len();
                if total > sess.buf.visible_rows {
                    let rel_y = (y as u16).saturating_sub(pane_rect.y) as u32;
                    let track_h = pane_rect.h as u32;
                    let scrollable = total - sess.buf.visible_rows;
                    sess.buf.scroll_offset =
                        ((rel_y as usize * scrollable) / track_h as usize).min(scrollable);
                    sess.dirty = true;
                    let canvas = get_canvas();
                    render_to_canvas(app(), &canvas);
                }
                return;
            }
            // Text selection drag
            if let Some(ref mut sel) = sess.selection {
                if sel.dragging {
                    sel.active = pixel_to_cell_in_rect(
                        x as u32,
                        y as u32,
                        &sess.buf,
                        pane_rect,
                        sess.cell_w,
                        sess.cell_h,
                    );
                    sess.dirty = true;
                    let canvas = get_canvas();
                    render_to_canvas(app(), &canvas);
                }
            }
        }
    });

    canvas.on_mouse_up(|_x, _y, _button| {
        let a = app();
        // Forward mouse up to child process if mouse tracking enabled
        if let Some(sess) = a.active_session_mut() {
            if sess.buf.mouse_mode > 0 {
                if let Some(ref fp) = sess.fg_proc {
                    if fp.stdin_pipe != 0 {
                        let cell_x =
                            ((_x as u16).saturating_sub(TEXT_PAD) / sess.cell_w) as u32 + 1;
                        let cell_y =
                            ((_y as u16).saturating_sub(TEXT_PAD) / sess.cell_h) as u32 + 1;
                        if sess.buf.mouse_sgr {
                            let btn = _button.saturating_sub(1);
                            let seq = format!("\x1b[<{};{};{}m", btn, cell_x, cell_y);
                            ipc::pipe_write(fp.stdin_pipe, seq.as_bytes());
                        } else {
                            let seq = [
                                0x1b,
                                b'[',
                                b'M',
                                3 + 32,
                                cell_x as u8 + 32,
                                cell_y as u8 + 32,
                            ];
                            ipc::pipe_write(fp.stdin_pipe, &seq);
                        }
                        return;
                    }
                }
            }
        }
        if let Some(sess) = a.active_session_mut() {
            sess.scrollbar_dragging = false;
            if let Some(ref mut sel) = sess.selection {
                sel.dragging = false;
                let (s, e) = sel.ordered();
                if s.row == e.row && s.col == e.col {
                    sess.selection = None;
                } else {
                    let text = extract_selected_text(&sess.buf, sel);
                    if !text.is_empty() {
                        anyui::clipboard_set(&text);
                    }
                }
                sess.dirty = true;
            }
        }
        redraw();
    });

    win.on_key_down(|ke| {
        let a = app();
        let key_code = ke.keycode;
        let char_val = ke.char_code;
        let mods = ke.modifiers;

        // Global shortcuts (Ctrl+Shift combos)
        let ctrl_shift = ke.ctrl() && ke.shift();

        if a.search.active {
            match key_code {
                KEY_ESCAPE => {
                    a.search.active = false;
                    a.search.query.clear();
                    a.search.matches.clear();
                    redraw();
                    return;
                }
                KEY_ENTER => {
                    a.search.next_match();
                    // Scroll to current match
                    if !a.search.matches.is_empty() {
                        let (line, _, _) = a.search.matches[a.search.current_match];
                        if let Some(sess) = a.active_session_mut() {
                            if line < sess.buf.scroll_offset
                                || line >= sess.buf.scroll_offset + sess.buf.visible_rows
                            {
                                sess.buf.scroll_offset =
                                    line.saturating_sub(sess.buf.visible_rows / 2);
                            }
                        }
                    }
                    redraw();
                    return;
                }
                KEY_BACKSPACE => {
                    a.search.query.pop();
                    do_search_in_active_session();
                    redraw();
                    return;
                }
                _ => {
                    if char_val > 0 && char_val < 128 && (mods & MOD_CTRL) == 0 {
                        let c = char_val as u8 as char;
                        if c >= ' ' {
                            a.search.query.push(c);
                            do_search_in_active_session();
                            // Scroll to first match
                            let a = app();
                            if !a.search.matches.is_empty() {
                                let (line, _, _) = a.search.matches[a.search.current_match];
                                if let Some(sess) = a.active_session_mut() {
                                    if line < sess.buf.scroll_offset
                                        || line >= sess.buf.scroll_offset + sess.buf.visible_rows
                                    {
                                        sess.buf.scroll_offset =
                                            line.saturating_sub(sess.buf.visible_rows / 2);
                                    }
                                }
                            }
                        }
                    }
                    // Shift+Enter = previous match
                    if key_code == KEY_ENTER && ke.shift() {
                        let a = app();
                        a.search.prev_match();
                    }
                    redraw();
                    return;
                }
            }
        }

        if a.reverse_search.active {
            match key_code {
                KEY_ESCAPE => {
                    a.reverse_search.active = false;
                    a.reverse_search.query.clear();
                    a.reverse_search.result = None;
                    redraw();
                    return;
                }
                KEY_ENTER => {
                    // Accept the result
                    if let Some(result) = a.reverse_search.result.take() {
                        a.reverse_search.active = false;
                        a.reverse_search.query.clear();
                        if let Some(sess) = a.active_session_mut() {
                            sess.shell.line.text = result;
                            sess.shell.line.cursor = sess.shell.char_count();
                            redraw_input_line(&mut sess.buf, &sess.shell);
                            sess.dirty = true;
                        }
                    } else {
                        a.reverse_search.active = false;
                        a.reverse_search.query.clear();
                    }
                    redraw();
                    return;
                }
                KEY_BACKSPACE => {
                    a.reverse_search.query.pop();
                    do_reverse_search_in_active_session();
                    redraw();
                    return;
                }
                _ => {
                    if char_val > 0 && char_val < 128 && (mods & MOD_CTRL) == 0 {
                        let c = char_val as u8 as char;
                        if c >= ' ' {
                            a.reverse_search.query.push(c);
                            do_reverse_search_in_active_session();
                        }
                    }
                    redraw();
                    return;
                }
            }
        }

        if ctrl_shift {
            match key_code {
                0x11 => {
                    // Ctrl+Shift+W: Close tab
                    if a.tabs.len() > 1 {
                        a.close_tab(a.active_tab);
                        a.update_pane_sizes();
                        update_tab_labels();
                        redraw();
                    } else {
                        anyui::quit();
                    }
                    return;
                }
                0x18 => {
                    // Ctrl+Shift+O: Split horizontal
                    a.split_horizontal();
                    a.update_pane_sizes();
                    redraw();
                    return;
                }
                0x12 => {
                    // Ctrl+Shift+E: Split vertical
                    a.split_vertical();
                    a.update_pane_sizes();
                    redraw();
                    return;
                }
                0x2D => {
                    // Ctrl+Shift+X: Close pane
                    let pane_id = a.tabs[a.active_tab].active_pane_id;
                    if !a.close_pane(pane_id) {
                        if a.tabs.len() > 1 {
                            a.close_tab(a.active_tab);
                            update_tab_labels();
                        } else {
                            anyui::quit();
                            return;
                        }
                    }
                    a.update_pane_sizes();
                    redraw();
                    return;
                }
                0x13 => {
                    // Ctrl+Shift+R: Rename tab
                    show_rename_tab_dialog(a.win_id);
                    return;
                }
                0x21 => {
                    // Ctrl+Shift+F: Search
                    a.search.active = true;
                    a.search.query.clear();
                    a.search.matches.clear();
                    a.search.current_match = 0;
                    redraw();
                    return;
                }
                _ => {}
            }
        }

        // Ctrl+R: Reverse search in history
        if ke.ctrl() && !ke.shift() && char_val == 'r' as u32 {
            a.reverse_search.active = true;
            a.reverse_search.query.clear();
            a.reverse_search.result = None;
            redraw();
            return;
        }

        // Ctrl+,: Settings dialog
        if ke.ctrl() && !ke.shift() && char_val == ',' as u32 {
            open_settings_dialog(a.win_id);
            return;
        }

        // Ctrl+Plus / Ctrl+Minus: Font zoom (per pane)
        if ke.ctrl() && !ke.shift() {
            // Plus key (= on most keyboards, scancode 0x0D)
            if char_val == '+' as u32 || char_val == '=' as u32 || key_code == 0x0D {
                let new_size = a.active_font_size() + 1;
                a.set_font_size(new_size);
                redraw();
                return;
            }
            // Minus key (scancode 0x0C)
            if char_val == '-' as u32 || key_code == 0x0C {
                let new_size = a.active_font_size().saturating_sub(1);
                a.set_font_size(new_size);
                redraw();
                return;
            }
            // Ctrl+0: Reset font size
            if char_val == '0' as u32 {
                a.set_font_size(a.active_profile.font_size);
                redraw();
                return;
            }
        }

        // PageUp/PageDown: scroll in scrollback
        // Shift+PageUp/Down always scrolls (even with fg process), like xterm/GNOME Terminal.
        // Plain PageUp/Down scrolls only when no fg process is running.
        if key_code == KEY_PAGE_UP && !ke.ctrl() {
            if let Some(sess) = a.active_session_mut() {
                if ke.shift() || sess.fg_proc.is_none() {
                    let scroll_amount = sess.buf.visible_rows.saturating_sub(1).max(1);
                    sess.buf.scroll_up(scroll_amount);
                    sess.dirty = true;
                    redraw();
                    return;
                }
            }
        }
        if key_code == KEY_PAGE_DOWN && !ke.ctrl() {
            if let Some(sess) = a.active_session_mut() {
                if ke.shift() || sess.fg_proc.is_none() {
                    let scroll_amount = sess.buf.visible_rows.saturating_sub(1).max(1);
                    sess.buf.scroll_down(scroll_amount);
                    sess.dirty = true;
                    redraw();
                    return;
                }
            }
        }

        // Ctrl+Tab / Ctrl+Shift+Tab: switch tabs
        if ke.ctrl() && key_code == anyui::KEY_TAB {
            if ke.shift() {
                if a.active_tab > 0 {
                    a.active_tab -= 1;
                } else {
                    a.active_tab = a.tabs.len() - 1;
                }
            } else {
                a.active_tab = (a.active_tab + 1) % a.tabs.len();
            }
            let tab_bar = get_tab_bar();
            tab_bar.set_state(a.active_tab as u32);
            redraw();
            get_canvas().focus();
            return;
        }

        // Alt+Arrow: switch pane focus
        if ke.alt() {
            match key_code {
                anyui::KEY_LEFT | anyui::KEY_RIGHT | anyui::KEY_UP | anyui::KEY_DOWN => {
                    let tab = &mut a.tabs[a.active_tab];
                    let mut ids = Vec::new();
                    tab.root.collect_pane_ids(&mut ids);
                    if ids.len() > 1 {
                        let current_idx = ids
                            .iter()
                            .position(|&id| id == tab.active_pane_id)
                            .unwrap_or(0);
                        let new_idx = match key_code {
                            anyui::KEY_RIGHT | anyui::KEY_DOWN => (current_idx + 1) % ids.len(),
                            _ => {
                                if current_idx > 0 {
                                    current_idx - 1
                                } else {
                                    ids.len() - 1
                                }
                            }
                        };
                        tab.active_pane_id = ids[new_idx];
                        redraw();
                    }
                    return;
                }
                _ => {}
            }
        }

        // A modifier alone must leave the selection intact for Ctrl+C.
        if matches!(key_code, 0x1D | 0x2A | 0x36 | 0x38) && char_val == 0 {
            return;
        }
        if ke.ctrl() && matches!(char_val, 0x43 | 0x63) {
            if let Some(sess) = a.active_session_mut() {
                if let Some(sel) = &sess.selection {
                    let text = extract_selected_text(&sess.buf, sel);
                    if !text.is_empty() {
                        anyui::clipboard_set(&text);
                        return;
                    }
                }
            }
            // Ctrl+Shift+C is copy only. Plain Ctrl+C interrupts below.
            if ke.shift() {
                return;
            }
        }

        // Clear selection on keyboard input
        if let Some(sess) = a.active_session_mut() {
            if sess.selection.is_some() {
                sess.selection = None;
                sess.dirty = true;
            }
        }

        // Reset cursor blink on keypress so cursor is always visible while typing
        a.cursor_blink_on = true;
        a.cursor_blink_elapsed = 0;

        // Forward to active session
        let pane_id = a.tabs[a.active_tab].active_pane_id;
        let should_continue =
            if let Some(sess) = a.tabs[a.active_tab].root.find_session_mut(pane_id) {
                handle_session_key(sess, key_code, char_val, mods)
            } else {
                true
            };

        if !should_continue {
            let pane_id = a.tabs[a.active_tab].active_pane_id;
            if !a.close_pane(pane_id) {
                if a.tabs.len() > 1 {
                    a.close_tab(a.active_tab);
                    update_tab_labels();
                } else {
                    anyui::quit();
                    return;
                }
            }
            a.update_pane_sizes();
        }
        if key_code == KEY_TAB && !ke.ctrl() {
            get_canvas().focus();
        }
        redraw();
    });

    win.on_resize(|_| apply_window_size());

    win.on_close(|_| {
        let a = app();
        if a.console.is_some() {
            anyui::quit();
            return;
        }
        save_recovery(a);
        // Persist active profile (window size, etc.) back to profiles list
        for p in a.profiles.iter_mut() {
            if p.name == a.active_profile.name {
                p.win_w = a.active_profile.win_w;
                p.win_h = a.active_profile.win_h;
                break;
            }
        }
        save_profiles(&a.profiles);
        anyui::quit();
    });

    win.on_focus(|_| {
        app().focused = true;
    });
    win.on_blur(|_| {
        app().focused = false;
    });

    anyui::set_timer(50, || {
        let a = app();

        // A size set for a program arrives without an event.
        if get_canvas().get_size() != (a.canvas_w, a.canvas_h) {
            apply_window_size();
        }

        // Poll foreground processes
        poll_fg_processes(a);
        closing::poll();

        // Cursor blink: toggle phase when elapsed time exceeds interval
        let blink_ms = a.active_profile.cursor_blink_ms;
        let mut blink_toggled = false;
        if blink_ms > 0 {
            a.cursor_blink_elapsed += 50;
            if a.cursor_blink_elapsed >= blink_ms {
                a.cursor_blink_elapsed = 0;
                a.cursor_blink_on = !a.cursor_blink_on;
                blink_toggled = true;
            }
        } else {
            // Blink disabled — cursor always visible
            if !a.cursor_blink_on {
                a.cursor_blink_on = true;
                blink_toggled = true;
            }
        }

        // Check if any session is dirty
        let tab = &a.tabs[a.active_tab];
        let mut ids = Vec::new();
        tab.root.collect_pane_ids(&mut ids);
        let mut any_dirty = false;
        for pane_id in &ids {
            if let Some(sess) = tab.root.find_session(*pane_id) {
                if sess.dirty {
                    any_dirty = true;
                    break;
                }
            }
        }

        if any_dirty || blink_toggled {
            // Mark clean
            let tab = &mut app().tabs[app().active_tab];
            let mut ids2 = Vec::new();
            tab.root.collect_pane_ids(&mut ids2);
            for pane_id in ids2 {
                if let Some(sess) = tab.root.find_session_mut(pane_id) {
                    sess.dirty = false;
                }
            }
            redraw();
        }

        // Auto-save scrollback every 30 seconds (600 ticks * 50ms)
        let a = app();
        a.autosave_counter += 1;
        if a.autosave_counter >= 600 && a.console.is_none() {
            a.autosave_counter = 0;
            save_recovery(a);
        }
    });

    anyui::run();

    if let Some(window) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
        window.destroy();
    }
    for tab in &mut app().tabs {
        tab.root.for_each_session_mut(closing::begin);
    }
    closing::finish();
}
