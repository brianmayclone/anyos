//! The terminal: a window with tabs, each divided into panes with a shell.
//! This file builds the window and connects its events with the modules.
#![no_std]
#![no_main]

use anyos_std::{String, Vec, format, fs, ipc};
use libanyui_client::Widget;
use libanyui_client as anyui;

mod appearance;
mod builtins;
mod closing;
mod completion;
mod console;
mod context_menu;
mod foreground;
mod keys;
mod panes;
mod pointer;
mod profile;
mod recovery;
mod render;
mod search;
mod selection;
mod session;
mod settings;
mod shell;
mod shortcuts;
mod startup;
mod state;
mod style;
mod substitution;
mod tab_labels;

use crate::foreground::poll_fg_processes;
use crate::panes::{PaneNode, SessionDefaults, Tab, rebuild_pane_tree};
use crate::profile::{find_default_profile, load_profiles, save_profiles};
use crate::recovery::{SavedTab, load_recovery, save_recovery};
use crate::render::{render_to_canvas, set_pointer_inside};
use crate::search::{
    ReverseSearchState, SearchState,
};
use crate::session::{Session, cell_dims_for_font};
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
        a.active_profile.win_h = anyui::Control::from_id(a.win_id).get_size().1;
    }
    a.update_pane_sizes();
    let (new_cols, new_rows) = a.content_cols_rows();
    anyos_std::env::set("COLUMNS", &format!("{}", new_cols));
    anyos_std::env::set("LINES", &format!("{}", new_rows));
    render_to_canvas(a, &canvas);
}

fn open_tab() {
    let a = app();
    a.new_tab();
    a.update_pane_sizes();
    update_tab_labels();
    redraw();
    get_canvas().focus();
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
    let mut active_profile = find_default_profile(&profiles);
    // Keep room for 40 columns and eight rows at the default font size.
    // Apply the same lower bound to saved sizes before creating the canvas.
    let (cw, ch) = cell_dims_for_font(style::DEFAULT_FONT_SIZE);
    let pad = TEXT_PAD as u32 * 2;
    let min_w = 40 * cw as u32 + pad + SCROLLBAR_WIDTH;
    let min_h = 8 * ch as u32 + pad + TAB_STRIP_HEIGHT;
    active_profile.win_w = active_profile.win_w.max(min_w);
    active_profile.win_h = active_profile.win_h.max(min_h);
    let init_w = active_profile.win_w;
    let init_h = active_profile.win_h;
    let init_defaults = SessionDefaults {
        font_size: active_profile.font_size,
        color_prompt: active_profile.color_prompt,
        color_fg: active_profile.color_fg,
        scrollback: active_profile.scrollback,
    };

    let win = anyui::Window::new("Terminal", -1, -1, init_w, init_h);
    win.set_min_size(min_w, min_h);

    let tab_bar = anyui::TabBar::new("Tab 1");
    tab_bar.set_dock(anyui::DOCK_TOP);
    tab_bar.set_size(init_w, TAB_STRIP_HEIGHT);
    tab_bar.set_visible(false);
    win.add(&tab_bar);

    // Canvas (DOCK_FILL) for terminal rendering
    let canvas_h = init_h;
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
    let rows = (canvas_h.saturating_sub(TEXT_PAD as u32 * 2) / init_ch as u32).max(1) as usize;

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
    let ctx_menu = anyui::ContextMenu::new(anyos_std::i18n::t(context_menu::ITEMS));
    canvas.set_context_menu(&ctx_menu);
    ctx_menu.on_item_click(context_menu::chosen);

    if !own_console {
        const NEW_TAB: u32 = 1;
        let add = anyui::TitleAction::new(NEW_TAB, "plus", anyos_std::i18n::t("New Tab"));
        if win.set_title_actions(&[add]) {
            win.on_title_action(|id| {
                if id == NEW_TAB {
                    open_tab();
                }
            });
        } else {
            // Previous AnyUI versions still offer the menu and keyboard shortcut.
            tab_bar.on_new_tab(open_tab);
        }
    }

    canvas.on_mouse_down(pointer::pressed);

    canvas.on_mouse_enter(|_| set_pointer_inside(true));
    canvas.on_mouse_leave(|_| set_pointer_inside(false));

    canvas.on_mouse_move(pointer::moved);

    canvas.on_mouse_up(pointer::released);

    win.on_key_down(shortcuts::pressed);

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

    anyui::set_timer(TICK_MS, tick);

    anyui::run();

    if let Some(window) = unsafe { (*core::ptr::addr_of_mut!(WINDOW)).take() } {
        window.destroy();
    }
    for tab in &mut app().tabs {
        tab.root.for_each_session_mut(closing::begin);
    }
    closing::finish();
}

const TICK_MS: u32 = 50;

/// Reads the output of all programs, lets the cursor blink and saves the text.
fn tick() {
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
}
