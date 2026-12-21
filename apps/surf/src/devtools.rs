// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Surf developer tools. One live widget tree moves between the page split
//! and the standalone window, retaining the current selection and input.

use crate::debugger;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use libanyui_client as ui_lib;
use ui_lib::Widget;

use crate::http::{RequestTiming, Url};

const COLOR_BG: u32 = 0xFF1E1E1E;
const COLOR_PANE: u32 = 0xFF252526;
const COLOR_TEXT: u32 = 0xFFCCCCCC;
const COLOR_DIM: u32 = 0xFF888888;
const COLOR_FILTER_ACTIVE: u32 = 0xFF0E639C;
const COLOR_FILTER_INACTIVE: u32 = 0xFF333333;

const STATUS_OK: u32 = 0xFF6BB36B; // green
const STATUS_CACHE: u32 = 0xFF4EA1D3; // blue
const STATUS_REDIRECT: u32 = 0xFFD7BA7D; // yellow
const STATUS_ERROR: u32 = 0xFFE06C75; // red
const STATUS_PENDING: u32 = 0xFF888888; // dim

/// Status of a network request entry. Includes pending / error states so the
/// row colour can be picked without parsing strings later.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NetStatus {
    Pending,
    Cached,
    Ok(u16),
    Redirect(u16),
    ClientError(u16),
    ServerError(u16),
    Blocked,
}

impl NetStatus {
    pub fn from_http(code: u32) -> Self {
        match code {
            0 => Self::Blocked,
            100..=199 => Self::Ok(code as u16),
            200..=299 => Self::Ok(code as u16),
            300..=399 => Self::Redirect(code as u16),
            400..=499 => Self::ClientError(code as u16),
            500..=599 => Self::ServerError(code as u16),
            _ => Self::Blocked,
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Pending => String::from("…"),
            Self::Cached => String::from("Cache"),
            Self::Ok(c) | Self::Redirect(c) | Self::ClientError(c) | Self::ServerError(c) => {
                format!("{}", c)
            }
            Self::Blocked => String::from("⊘"),
        }
    }
    pub fn color(&self) -> u32 {
        match self {
            Self::Pending => STATUS_PENDING,
            Self::Cached => STATUS_CACHE,
            Self::Ok(_) => STATUS_OK,
            Self::Redirect(_) => STATUS_REDIRECT,
            Self::ClientError(_) | Self::ServerError(_) | Self::Blocked => STATUS_ERROR,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct NetPhases {
    pub queue_ms: u32,
    pub dns_ms: u32,
    pub connect_ms: u32,
    pub tls_ms: u32,
    pub send_ms: u32,
    pub wait_ms: u32,
    pub body_ms: u32,
    pub decode_ms: u32,
    pub enqueue_ms: u32,
    pub ui_ms: u32,
    pub reused_connection: bool,
}

/// One row of the network panel.
pub struct NetEntry {
    pub id: u32,
    pub status: NetStatus,
    pub method: String,
    pub host: String,
    pub file: String, // basename (after last '/')
    pub path: String, // full path (used for matching)
    pub initiator: String,
    pub kind: String,     // "html" | "css" | "js" | "img" | "font" | "xhr" | …
    pub size: u64,        // body length
    pub transferred: u64, // wire bytes (currently == size)
    pub start_ms: u32,
    pub end_ms: u32,
    pub phases: NetPhases,
}

pub struct DevTools {
    win: Option<ui_lib::Window>,
    pub open: bool,

    pub workspace: ui_lib::View,
    page_split: ui_lib::SplitView,
    root: ui_lib::View,
    docked: bool,
    picker: ui_lib::IconButton,
    dock_btn: ui_lib::IconButton,
    pub tab_bar: ui_lib::SegmentedControl,
    panels: [u32; 4],
    sources: ui_lib::TreeView,
    debug_status: ui_lib::Label,
    breakpoint: ui_lib::IconButton,
    step_buttons: [ui_lib::IconButton; 4],
    source_code: ui_lib::TextEditor,
    console_filter: ui_lib::TextField,
    history: Vec<String>,
    history_pos: usize,
    draft: String,
    net_rows: Vec<u32>,
    net_detail: ui_lib::TextArea,

    /// Maps a TreeView index to the libwebview DOM node id.
    pub dom_tree: ui_lib::TreeView,
    pub style_pane: ui_lib::TextArea,
    pub tree_to_dom: Vec<usize>,

    pub console_output: ui_lib::TextArea,
    pub console_input: ui_lib::TextField,

    // ── Netzwerkanalyse ─────────────────────────────────────────────────────
    pub net_grid: ui_lib::DataGrid,
    pub net_search: ui_lib::TextField,
    pub net_filter_kind: String, // "" | html | css | js | xhr | font | img | media | ws | other
    pub net_paused: bool,
    pub net_pause_btn: ui_lib::IconButton,
    pub net_clear_btn: ui_lib::IconButton,
    pub net_filter_btns: Vec<(String, ui_lib::Button)>, // kind id → button
    pub net_status_label: ui_lib::Label,
    pub net_next_request_id: u32,
    pub net_dirty: bool,
    pub net_refresh_timer: u32,

    /// `true` while the user is in element-picker mode — set by the toolbar
    /// button and consumed on the next click in the webview.
    pub picker_active: bool,
}

fn tool(bar: &ui_lib::View, icon: &str, hint: &str, side: u32) -> ui_lib::IconButton {
    let b = ui_lib::IconButton::new("");
    b.set_dock(side);
    b.set_size(30, 26);
    b.set_flat_style(true);
    b.set_margin(3, 0, 3, 0);
    b.set_system_icon(icon, ui_lib::IconType::Outline, COLOR_TEXT, 17);
    b.set_tooltip(hint);
    bar.add(&b);
    b
}

fn split(ratio: u32) -> ui_lib::SplitView {
    let view = ui_lib::SplitView::new();
    view.set_dock(ui_lib::DOCK_FILL);
    view.set_min_split(20);
    view.set_max_split(80);
    view.set_split_ratio(ratio);
    view
}

pub fn build() -> DevTools {
    let workspace = ui_lib::View::new();
    workspace.set_dock(ui_lib::DOCK_FILL);
    let page_split = split(53);
    page_split.set_orientation(ui_lib::ORIENTATION_VERTICAL);
    page_split.set_max_split(67);
    page_split.set_visible(false);
    page_split.on_split_changed(|_| crate::schedule_active_webview_resize(40));
    workspace.add(&page_split);

    let root = ui_lib::View::new();
    root.set_dock(ui_lib::DOCK_FILL);
    root.set_color(COLOR_BG);
    root.set_visible(false);
    workspace.add(&root);
    let bar = ui_lib::View::new();
    bar.set_dock(ui_lib::DOCK_TOP);
    bar.set_size(0, 40);
    bar.set_padding(6, 6, 6, 6);
    bar.set_color(COLOR_BG);
    let picker = tool(
        &bar,
        "pointer",
        "Element auf der Seite auswählen",
        ui_lib::DOCK_LEFT,
    );
    picker.on_click(|_| set_picker_active(!crate::state().devtools.picker_active));
    let refresh = tool(&bar, "refresh", "Ansicht aktualisieren", ui_lib::DOCK_LEFT);
    refresh.on_click(|_| refresh_all());
    let close = tool(&bar, "x", "DevTools schließen (F12)", ui_lib::DOCK_RIGHT);
    close.on_click(|_| toggle());
    let dock_btn = tool(
        &bar,
        "external-link",
        "In eigenem Fenster öffnen",
        ui_lib::DOCK_RIGHT,
    );
    dock_btn.on_click(|_| {
        let tools = &mut crate::state().devtools;
        tools.docked = !tools.docked;
        place();
    });
    let tab_bar = ui_lib::SegmentedControl::new("Elemente|Konsole|Quellen|Netzwerk");
    tab_bar.set_dock(ui_lib::DOCK_FILL);
    tab_bar.set_margin(7, 0, 7, 0);
    bar.add(&tab_bar);
    root.add(&bar);

    // ── Inspector panel ─────────────────────────────────────────────────────
    let insp_panel = ui_lib::View::new();
    insp_panel.set_color(COLOR_BG);

    let inspector = split(52);
    insp_panel.add(&inspector);
    let dom_tree = ui_lib::TreeView::new(450, 460);

    dom_tree.set_size(450, 460);
    dom_tree.set_indent_width(14);
    dom_tree.set_row_height(20);
    inspector.add(&dom_tree);

    let style_pane = ui_lib::TextArea::new();

    style_pane.set_read_only(true);
    style_pane.set_color(COLOR_PANE);
    style_pane.set_text_color(COLOR_TEXT);
    style_pane.set_padding(8, 8, 8, 8);
    style_pane.set_text("(kein Element ausgewählt)");
    inspector.add(&style_pane);

    // ── Console panel ───────────────────────────────────────────────────────
    let console_panel = ui_lib::View::new();
    console_panel.set_color(COLOR_BG);

    let console_bar = ui_lib::View::new();
    console_bar.set_dock(ui_lib::DOCK_TOP);
    console_bar.set_size(0, 32);
    console_bar.set_padding(4, 3, 4, 3);
    console_bar.set_color(COLOR_PANE);
    let clear = tool(&console_bar, "trash", "Konsole leeren", ui_lib::DOCK_LEFT);
    clear.on_click(|_| {
        let st = crate::state();
        if let Some(tab) = st.tabs.get_mut(st.active_tab) {
            tab.webview.clear_js_console();
        }
        refresh_console();
    });
    let console_filter = ui_lib::TextField::new();
    console_filter.set_placeholder("Meldungen filtern");
    console_filter.set_dock(ui_lib::DOCK_FILL);
    console_filter.on_text_changed(|_| refresh_console());
    console_bar.add(&console_filter);
    console_panel.add(&console_bar);

    let input_bar = ui_lib::View::new();
    input_bar.set_dock(ui_lib::DOCK_BOTTOM);
    input_bar.set_size(0, 32);
    input_bar.set_color(COLOR_PANE);
    input_bar.set_padding(4, 4, 4, 4);
    let console_input = ui_lib::TextField::new();
    console_input.set_dock(ui_lib::DOCK_FILL);
    console_input.set_placeholder(">  JavaScript-Ausdruck — Enter zum Auswerten");
    console_input.set_max_length(4095);
    console_input.on_key_down(|e| {
        if e.keycode == ui_lib::KEY_UP || e.keycode == ui_lib::KEY_DOWN {
            recall(e.keycode == ui_lib::KEY_UP);
        }
    });
    let run = tool(
        &input_bar,
        "player-play",
        "Ausführen (Enter)",
        ui_lib::DOCK_RIGHT,
    );
    run.on_click(|_| eval_console_input());
    let next = tool(
        &input_bar,
        "chevron-down",
        "Nächste Eingabe",
        ui_lib::DOCK_RIGHT,
    );
    next.on_click(|_| recall(false));
    let previous = tool(
        &input_bar,
        "chevron-up",
        "Vorherige Eingabe",
        ui_lib::DOCK_RIGHT,
    );
    previous.on_click(|_| recall(true));
    input_bar.add(&console_input);
    console_panel.add(&input_bar);

    let console_output = ui_lib::TextArea::new();
    console_output.set_dock(ui_lib::DOCK_FILL);
    console_output.set_read_only(true);
    console_output.set_color(COLOR_PANE);
    console_output.set_text_color(COLOR_TEXT);
    console_output.set_padding(8, 8, 8, 8);
    console_panel.add(&console_output);

    let source_panel = ui_lib::View::new();
    let controls = ui_lib::View::new();
    controls.set_dock(ui_lib::DOCK_TOP);
    controls.set_color(COLOR_PANE);
    controls.set_size(0, 34);
    controls.set_padding(6, 4, 6, 4);
    let breakpoint = tool(
        &controls,
        "circle-dot",
        "Haltepunkt in aktueller Zeile (F9)",
        ui_lib::DOCK_LEFT,
    );
    breakpoint.on_click(|_| toggle_breakpoint());
    let reload = tool(
        &controls,
        "refresh",
        "Mit Haltepunkten neu laden",
        ui_lib::DOCK_LEFT,
    );
    reload.on_click(|_| crate::tab::reload());
    let step_buttons = [
        ("player-play", "Fortsetzen (F8)", debugger::CONTINUE),
        ("arrow-forward-up", "Überspringen (F10)", debugger::OVER),
        ("arrow-down", "Hineinspringen (F11)", debugger::INTO),
        ("arrow-up", "Herausspringen", debugger::OUT),
    ]
    .map(|(icon, hint, command)| {
        let button = tool(&controls, icon, hint, ui_lib::DOCK_LEFT);
        button.on_click(move |_| resume(command));
        button.set_enabled(false);
        button
    });
    let debug_status = ui_lib::Label::new("");
    debug_status.set_dock(ui_lib::DOCK_FILL);
    debug_status.set_padding(10, 4, 6, 0);
    debug_status.set_font_size(12);
    debug_status.set_text_color(COLOR_TEXT);
    controls.add(&debug_status);
    source_panel.add(&controls);
    let source_split = split(28);
    source_panel.add(&source_split);
    let sources = ui_lib::TreeView::new(220, 320);
    sources.set_row_height(23);
    sources.on_selection_changed(|_| show_source());
    source_split.add(&sources);
    let source_code = ui_lib::TextEditor::new(600, 320);
    source_code.set_show_line_numbers(true);
    source_code.set_read_only(true);
    source_split.add(&source_code);

    // ── Network panel ───────────────────────────────────────────────────────
    let net_panel = ui_lib::View::new();
    net_panel.set_color(COLOR_BG);

    // Toolbar row: clear, pause, search.
    let toolbar = ui_lib::View::new();
    toolbar.set_dock(ui_lib::DOCK_TOP);
    toolbar.set_size(0, 32);
    toolbar.set_color(COLOR_PANE);
    toolbar.set_padding(4, 4, 4, 4);

    let net_clear_btn = ui_lib::IconButton::new("");
    net_clear_btn.set_dock(ui_lib::DOCK_LEFT);
    net_clear_btn.set_size(28, 24);
    net_clear_btn.set_system_icon("trash", ui_lib::IconType::Outline, COLOR_TEXT, 16);
    net_clear_btn.set_tooltip("Liste leeren");
    toolbar.add(&net_clear_btn);

    let net_search = ui_lib::TextField::new();
    net_search.set_dock(ui_lib::DOCK_FILL);
    net_search.set_placeholder("Adressen durchsuchen");

    let net_pause_btn = ui_lib::IconButton::new("");
    net_pause_btn.set_dock(ui_lib::DOCK_LEFT);
    net_pause_btn.set_size(28, 24);
    net_pause_btn.set_system_icon("player-pause", ui_lib::IconType::Outline, COLOR_TEXT, 16);
    net_pause_btn.set_tooltip("Aufzeichnung pausieren");
    toolbar.add(&net_pause_btn);

    toolbar.add(&net_search);
    net_panel.add(&toolbar);

    // Filter row: Alles, HTML, CSS, JS, XHR, Schriften, Grafiken, Medien, WebSockets, Sonstiges.
    let filter_row = ui_lib::View::new();
    filter_row.set_dock(ui_lib::DOCK_TOP);
    filter_row.set_size(0, 30);
    filter_row.set_color(COLOR_PANE);
    filter_row.set_padding(4, 2, 4, 2);

    let mut net_filter_btns: Vec<(String, ui_lib::Button)> = Vec::new();
    let kinds: &[(&str, &str)] = &[
        ("", "Alles"),
        ("html", "HTML"),
        ("css", "CSS"),
        ("js", "JS"),
        ("xhr", "XHR"),
        ("font", "Font"),
        ("img", "Bild"),
        ("media", "Medien"),
        ("ws", "WS"),
        ("other", "Mehr"),
    ];
    for (id, label) in kinds {
        let b = ui_lib::Button::new(label);
        b.set_dock(ui_lib::DOCK_LEFT);
        let w = (label.len() as u32 * 7 + 16).max(38);
        b.set_size(w, 24);
        b.set_text_color(if id.is_empty() { COLOR_TEXT } else { COLOR_DIM });
        b.set_color(if id.is_empty() {
            COLOR_FILTER_ACTIVE
        } else {
            COLOR_FILTER_INACTIVE
        });
        filter_row.add(&b);
        net_filter_btns.push((id.to_string(), b));
    }
    net_panel.add(&filter_row);

    // Status bar at the bottom: "N Anfragen, X übertragen, beendet: Y s".
    let net_status_label = ui_lib::Label::new("");
    net_status_label.set_dock(ui_lib::DOCK_BOTTOM);
    net_status_label.set_size(0, 22);
    net_status_label.set_color(COLOR_PANE);
    net_status_label.set_text_color(COLOR_DIM);
    net_status_label.set_font_size(11);
    net_status_label.set_padding(8, 4, 0, 0);
    net_panel.add(&net_status_label);

    let requests = split(61);
    let net_grid = ui_lib::DataGrid::new(530, 320);
    net_grid.set_columns(&[
        ui_lib::ColumnDef::new("Name").width(176),
        ui_lib::ColumnDef::new("Status").width(68),
        ui_lib::ColumnDef::new("Typ").width(58),
        ui_lib::ColumnDef::new("Größe").width(90),
        ui_lib::ColumnDef::new("Dauer").width(83),
    ]);
    net_grid.on_selection_changed(|_| {
        let st = crate::state();
        let t = &st.devtools;
        st.tabs[st.active_tab].net_selection = t.net_rows.get(t.net_grid.selected_row() as usize).copied();
        show_request();
    });
    requests.add(&net_grid);
    let net_detail = ui_lib::TextArea::new();
    net_detail.set_read_only(true);
    net_detail.set_color(COLOR_PANE);
    net_detail.set_text_color(COLOR_TEXT);
    net_detail.set_padding(10, 8, 10, 8);
    requests.add(&net_detail);
    net_panel.add(&requests);

    let panels = [
        insp_panel.id(),
        console_panel.id(),
        source_panel.id(),
        net_panel.id(),
    ];
    for (i, &id) in panels.iter().enumerate() {
        let panel = ui_lib::Control::from_id(id);
        panel.set_dock(ui_lib::DOCK_FILL);
        panel.set_visible(i == 0);
        root.add(&panel);
    }

    DevTools {
        win: None,
        open: false,
        workspace,
        page_split,
        root,
        picker,
        dock_btn,
        docked: true,
        sources,
        source_code,
        debug_status,
        breakpoint,
        step_buttons,
        console_filter,
        history: Vec::new(),
        history_pos: 0,
        draft: String::new(),
        net_rows: Vec::new(),
        net_detail,
        tab_bar,
        panels,
        dom_tree,
        style_pane,
        tree_to_dom: Vec::new(),
        console_output,
        console_input,
        net_grid,
        net_search,
        net_filter_kind: String::new(),
        net_paused: false,
        net_pause_btn,
        net_clear_btn,
        net_filter_btns,
        net_status_label,
        net_next_request_id: 1,
        net_dirty: false,
        net_refresh_timer: 0,
        picker_active: false,
    }
}

/// Clear every panel — called from `tab::navigate*` so each page load gets a
/// fresh slate, regardless of whether the DevTools window is currently
/// visible. Network recording starts from zero on the new navigation.
pub fn reset_for_navigation() {
    let st = crate::state();
    st.tabs[st.active_tab].net_entries.clear();
    st.tabs[st.active_tab].net_selection = None;
    st.devtools.net_rows.clear();
    st.devtools.net_detail.set_text("");
    st.tabs[st.active_tab].nav_start_ms = anyos_std::sys::uptime_ms();
    st.devtools.net_dirty = false;
    if st.devtools.open {
        st.devtools.net_grid.set_row_count(0);
        st.devtools.net_grid.set_data_raw(&[]);
        st.devtools.net_grid.set_cell_colors(&[]);
        st.tabs[st.active_tab].debugger.detach();
        st.devtools.sources.clear();
        st.devtools.source_code.set_text("");
        st.devtools.dom_tree.clear();
        st.devtools.tree_to_dom.clear();
        st.devtools.style_pane.set_text("(kein Element ausgewählt)");
        st.devtools.console_output.set_text("");
        update_net_status_label();
    }
}

fn place() {
    let st = crate::state();
    let t = &mut st.devtools;
    let dock = t.open && t.docked;
    // add() reparents the entire subtree. remove_child() would destroy it.
    t.root.set_visible(t.open);
    if dock {
        t.page_split.add(&st.content_view);
        t.page_split.add(&t.root);
        t.page_split.set_visible(true);
    } else {
        t.workspace.add(&st.content_view);
        t.page_split.set_visible(false);
        if t.open {
            let win = ui_lib::Window::new("Surf · DevTools", 68, 96, 880, 500);
            win.set_min_size(540, 280);
            win.on_close_request(|_| {
                if crate::state().devtools.open {
                    toggle();
                }
            });
            win.on_key_down(|e| {
                if debug_key(e.keycode) {
                    return;
                }
                if e.keycode == ui_lib::KEY_F12 {
                    toggle();
                }
            });
            win.add(&t.root);
            t.win = Some(win);
        } else {
            t.workspace.add(&t.root);
        }
    }
    if dock || !t.open {
        if let Some(win) = t.win.take() {
            win.destroy();
        }
    }
    t.dock_btn.set_system_icon(
        if dock {
            "external-link"
        } else {
            "layout-bottombar"
        },
        ui_lib::IconType::Outline,
        COLOR_TEXT,
        17,
    );
    t.dock_btn.set_tooltip(if dock {
        "In eigenem Fenster öffnen"
    } else {
        "Unten andocken"
    });
    crate::schedule_active_webview_resize(45);
}

pub fn toggle() {
    let t = &mut crate::state().devtools;
    t.open = !t.open;
    if !t.open {
        set_picker_active(false);
        detach();
    }
    place();
    refresh_all();
}

pub fn open_console() {
    if !crate::state().devtools.open {
        toggle();
    }
    crate::state().devtools.tab_bar.set_state(1);
    switch_panel(1);
    crate::state().devtools.console_input.focus();
}

pub fn refresh_all() {
    let t = &crate::state().devtools;
    if !t.open {
        return;
    }
    match t.tab_bar.get_state() {
        0 => refresh_inspector(),
        1 => refresh_console(),
        2 => refresh_sources(),
        3 => refresh_network(),
        _ => {}
    }
}

/// Rebuild the DOM tree for the active tab.
pub fn refresh_inspector() {
    let st = crate::state();
    if !st.devtools.open || st.devtools.tab_bar.get_state() != 0 {
        return;
    }
    st.devtools.dom_tree.clear();
    st.devtools.tree_to_dom.clear();
    st.devtools
        .style_pane
        .set_text("Element auswählen, um Layout und CSS zu prüfen.");

    if st.active_tab >= st.tabs.len() {
        return;
    }
    let dom = match st.tabs[st.active_tab].webview.dom() {
        Some(d) => d,
        None => return,
    };

    fn walk(
        dom: &libwebview::dom::Dom,
        node_id: usize,
        parent_tree: u32,
        tree: &ui_lib::TreeView,
        map: &mut Vec<usize>,
        depth: u32,
    ) {
        if node_id >= dom.nodes.len() || depth > 64 {
            return;
        }
        let node = &dom.nodes[node_id];
        let label = match &node.node_type {
            libwebview::dom::NodeType::Element { tag, attrs } => {
                let mut s = format!("<{}", tag.tag_name());
                for a in attrs.iter().take(3) {
                    s.push(' ');
                    s.push_str(&a.name);
                    s.push_str("=\"");
                    let val: String = a.value.chars().take(40).collect();
                    s.push_str(&val);
                    s.push('"');
                }
                if attrs.len() > 3 {
                    s.push_str(" …");
                }
                s.push('>');
                s
            }
            libwebview::dom::NodeType::Comment(_) => String::from("#comment"),
            libwebview::dom::NodeType::Text(text) => {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return;
                }
                let preview: String = trimmed.chars().take(60).collect();
                format!("\"{}\"", preview)
            }
        };
        let idx = if parent_tree == u32::MAX {
            tree.add_root(&label)
        } else {
            tree.add_child(parent_tree, &label)
        };
        let color = match &node.node_type {
            libwebview::dom::NodeType::Element { .. } => {
                if ui_lib::theme::is_light() {
                    0xFF175A99
                } else {
                    0xFF9ACBFF
                }
            }
            _ => ui_lib::theme::colors().text_secondary,
        };
        tree.set_node_text_color(idx, color);
        map.push(node_id);
        debug_assert_eq!(map.len() as u32, idx + 1);
        if depth < 3 {
            tree.set_expanded(idx, true);
        }
        for &child in &node.children {
            walk(dom, child, idx, tree, map, depth + 1);
        }
    }

    walk(
        dom,
        0,
        u32::MAX,
        &st.devtools.dom_tree,
        &mut st.devtools.tree_to_dom,
        0,
    );
}

/// Push the active webview's JS console buffer into the console output area.
pub fn refresh_console() {
    let st = crate::state();
    if !st.devtools.open {
        return;
    }
    if st.active_tab >= st.tabs.len() {
        return;
    }
    let lines = st.tabs[st.active_tab].webview.js_console();
    let mut text = String::new();
    let start = if lines.len() > 500 {
        lines.len() - 500
    } else {
        0
    };
    let filter = field_text(&st.devtools.console_filter).to_ascii_lowercase();
    for line in &lines[start..] {
        if !filter.is_empty() && !line.to_ascii_lowercase().contains(&filter) {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    st.devtools.console_output.set_text(&text);
}

/// Repaint the network grid from `net_entries` honouring the active filter.
pub fn refresh_network() {
    let st = crate::state();
    if !st.devtools.open {
        return;
    }
    st.devtools.net_dirty = false;
    let filter_kind = st.devtools.net_filter_kind.clone();
    let mut search = [0u8; 256];
    let n = st.devtools.net_search.get_text(&mut search);
    let search_str = core::str::from_utf8(&search[..n as usize])
        .unwrap_or("")
        .to_ascii_lowercase();
    let search_active = !search_str.is_empty();

    let mut buf: Vec<u8> = Vec::new();
    let mut cell_colors: Vec<u32> = Vec::new();
    let mut shown = 0u32;
    st.devtools.net_rows.clear();

    for e in st.tabs[st.active_tab].net_entries.iter() {
        if !filter_kind.is_empty() && !kind_matches(&filter_kind, &e.kind) {
            continue;
        }
        if search_active {
            let host_l = e.host.to_ascii_lowercase();
            let path_l = e.path.to_ascii_lowercase();
            if !host_l.contains(&search_str) && !path_l.contains(&search_str) {
                continue;
            }
        }
        if shown > 0 {
            buf.push(0x1E);
        }
        let dur_ms = e.end_ms.wrapping_sub(e.start_ms);
        st.devtools.net_rows.push(e.id);
        let cells = [
            e.file.clone(),
            e.status.label(),
            e.kind.clone(),
            humanize_size(e.size),
            if matches!(e.status, NetStatus::Pending) {
                String::from("…")
            } else {
                format!("{} ms", dur_ms)
            },
        ];
        for (j, c) in cells.iter().enumerate() {
            if j > 0 {
                buf.push(0x1F);
            }
            buf.extend(c.bytes().map(|b| if b < 32 { b' ' } else { b }));
        }
        // Per-cell text colours: only the Status cell gets a coloured tint;
        // other cells default to 0 (theme default).
        cell_colors.extend_from_slice(&[0, e.status.color(), 0, 0, 0]);
        shown += 1;
    }
    let selected = st.tabs[st.active_tab].net_selection;
    st.devtools.net_grid.set_row_count(shown);
    st.devtools.net_grid.set_data_raw(&buf);
    st.devtools.net_grid.set_cell_colors(&cell_colors);
    let row = selected.and_then(|id| st.devtools.net_rows.iter().position(|&n| n == id));
    st.tabs[st.active_tab].net_selection = row.map(|r| st.devtools.net_rows[r]);
    st.devtools
        .net_grid
        .set_selected_row(row.map_or(u32::MAX, |r| r as u32));
    show_request();
    update_net_status_label();
}

fn schedule_network_refresh() {
    let st = crate::state();
    st.devtools.net_dirty = true;
    if !st.devtools.open
        || st.devtools.tab_bar.get_state() != 3
        || st.devtools.net_refresh_timer != 0
    {
        return;
    }
    st.devtools.net_refresh_timer = ui_lib::set_timer(100, || {
        flush_deferred_network_refresh();
    });
}

fn flush_deferred_network_refresh() {
    let st = crate::state();
    if st.devtools.net_dirty && st.devtools.open && st.devtools.tab_bar.get_state() == 3 {
        refresh_network();
    }
    if st.devtools.net_refresh_timer != 0 {
        let timer_id = st.devtools.net_refresh_timer;
        st.devtools.net_refresh_timer = 0;
        crate::defer_kill_timer(timer_id);
    }
}

fn kind_matches(filter: &str, kind: &str) -> bool {
    if filter == kind {
        return true;
    }
    // Group "media" → audio/video/image; "img" → img only; "other" → anything
    // not matching one of the well-known groups.
    match filter {
        "media" => matches!(kind, "audio" | "video" | "media"),
        "other" => !matches!(
            kind,
            "html" | "css" | "js" | "xhr" | "font" | "img" | "audio" | "video" | "media" | "ws"
        ),
        _ => false,
    }
}

fn update_net_status_label() {
    let st = crate::state();
    let total = st.tabs[st.active_tab].net_entries.len();
    let mut total_bytes: u64 = 0;
    let mut last_end_ms = st.tabs[st.active_tab].nav_start_ms;
    for e in &st.tabs[st.active_tab].net_entries {
        total_bytes += e.transferred;
        if matches!(e.status, NetStatus::Pending) {
            continue;
        }
        if e.end_ms.wrapping_sub(st.tabs[st.active_tab].nav_start_ms)
            > last_end_ms.wrapping_sub(st.tabs[st.active_tab].nav_start_ms)
        {
            last_end_ms = e.end_ms;
        }
    }
    let elapsed = last_end_ms.wrapping_sub(st.tabs[st.active_tab].nav_start_ms);
    let txt = format!(
        "{} Anfragen   {} übertragen   Beendet: {} ms",
        total,
        humanize_size(total_bytes),
        elapsed,
    );
    st.devtools.net_status_label.set_text(&txt);
}

fn humanize_size(bytes: u64) -> String {
    if bytes == 0 {
        return String::from("—");
    }
    if bytes < 1024 {
        return format!("{} B", bytes);
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} kB", bytes as f64 / 1024.0);
    }
    format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn phase_label(ms: u32) -> String {
    if ms == 0 {
        String::from("—")
    } else {
        format!("{}", ms)
    }
}

fn last_segment(path: &str) -> String {
    let p = path.split('?').next().unwrap_or(path);
    let trimmed = p.trim_end_matches('/');
    let seg = trimmed.rsplit('/').next().unwrap_or(p);
    if seg.is_empty() {
        String::from("/")
    } else {
        // Truncate huge query strings.
        let s: String = seg.chars().take(120).collect();
        s
    }
}

/// Hook called from net_worker when a request is submitted.
pub fn record_request_started(tab_index: usize, method: &str, kind: &str, url: &Url) -> u32 {
    let st = crate::state();
    if tab_index >= st.tabs.len() || st.devtools.net_paused {
        return 0;
    }
    let now = anyos_std::sys::uptime_ms();
    let id = st.devtools.net_next_request_id;
    st.devtools.net_next_request_id = st.devtools.net_next_request_id.wrapping_add(1).max(1);
    let initiator = current_initiator(tab_index);
    let file = last_segment(&url.path);
    st.tabs[tab_index].net_entries.push(NetEntry {
        id,
        status: NetStatus::Pending,
        method: method.to_string(),
        host: url.host.clone(),
        file,
        path: url.path.clone(),
        initiator,
        kind: kind.to_string(),
        size: 0,
        transferred: 0,
        start_ms: now,
        end_ms: now,
        phases: NetPhases::default(),
    });
    if st.tabs[tab_index].net_entries.len() > 1000 {
        let drop = st.tabs[tab_index].net_entries.len() - 1000;
        st.tabs[tab_index].net_entries.drain(0..drop);
    }
    if st.active_tab == tab_index { schedule_network_refresh(); }
    id
}

/// Compute an initiator label — the URL of the page that drove the request.
fn current_initiator(tab_index: usize) -> String {
    let st = crate::state();
    if tab_index >= st.tabs.len() {
        return String::new();
    }
    let tab = &st.tabs[tab_index];
    if let Some(url) = &tab.current_url {
        return format!("{}{}", url.host, url.path);
    }
    String::new()
}

/// Hook called when a request completes — matches by host+path of the most
/// recent entry without an end time.
pub fn record_request_done(tab_index: usize, host: &str, path: &str, status: u32, size: u64) {
    record_request_finished_inner(tab_index, host, path, NetStatus::from_http(status), size, size, None);
}

pub fn record_request_done_with_timing(
    tab_index: usize,
    host: &str,
    path: &str,
    status: u32,
    size: u64,
    timing: RequestTiming,
) {
    record_request_finished_inner(
        tab_index,
        host,
        path,
        NetStatus::from_http(status),
        size,
        size,
        Some(timing),
    );
}

pub fn record_request_cached_with_timing(tab_index: usize, host: &str, path: &str, size: u64, timing: RequestTiming) {
    record_request_finished_inner(tab_index, host, path, NetStatus::Cached, size, 0, Some(timing));
}

fn record_request_finished_inner(
    tab_index: usize,
    host: &str,
    path: &str,
    status: NetStatus,
    size: u64,
    transferred: u64,
    timing: Option<RequestTiming>,
) {
    let st = crate::state();
    let now = anyos_std::sys::uptime_ms();
    if tab_index >= st.tabs.len() { return; }
    let mut updated = false;
    for e in st.tabs[tab_index].net_entries.iter_mut().rev() {
        let id_matches = timing
            .as_ref()
            .map(|t| t.request_id != 0 && e.id == t.request_id)
            .unwrap_or(false);
        // An old response for the same URL must not finish a new navigation.
        let url_matches = timing.as_ref().map_or(true, |t| t.request_id == 0)
            && e.host == host && e.path == path;
        if matches!(e.status, NetStatus::Pending) && (id_matches || url_matches) {
            e.status = status;
            e.size = size;
            e.transferred = transferred;
            e.end_ms = now;
            if let Some(mut t) = timing {
                t.ui_done_ms = now;
                let submitted_ms = if t.submitted_ms != 0 {
                    t.submitted_ms
                } else {
                    e.start_ms
                };
                let dequeued_ms = if t.dequeued_ms != 0 {
                    t.dequeued_ms
                } else {
                    t.start_ms
                };
                let fetch_done_ms = if t.fetch_done_ms != 0 {
                    t.fetch_done_ms
                } else {
                    now
                };
                let result_enqueued_ms = if t.result_enqueued_ms != 0 {
                    t.result_enqueued_ms
                } else {
                    fetch_done_ms
                };
                e.phases = NetPhases {
                    queue_ms: dequeued_ms.wrapping_sub(submitted_ms),
                    dns_ms: t.dns_ms,
                    connect_ms: t.connect_ms,
                    tls_ms: t.tls_ms,
                    send_ms: t.send_ms,
                    wait_ms: t.wait_ms,
                    body_ms: t.body_ms,
                    decode_ms: t.decode_ms,
                    enqueue_ms: result_enqueued_ms.wrapping_sub(fetch_done_ms),
                    ui_ms: t.ui_done_ms.wrapping_sub(result_enqueued_ms),
                    reused_connection: t.reused_connection,
                };
            }
            updated = true;
            break;
        }
    }
    if updated && st.active_tab == tab_index {
        schedule_network_refresh();
    }
}

/// Fallback completion hook for results that don't carry a URL — finds the
/// oldest pending entry of `kind` and marks it done.
pub fn record_request_done_by_kind(tab_index: usize, kind: &str, status: u32, size: u64) {
    let st = crate::state();
    let now = anyos_std::sys::uptime_ms();
    if tab_index >= st.tabs.len() { return; }
    let mut updated = false;
    for e in st.tabs[tab_index].net_entries.iter_mut() {
        if matches!(e.status, NetStatus::Pending) && e.kind == kind {
            e.status = NetStatus::from_http(status);
            e.size = size;
            e.transferred = size;
            e.end_ms = now;
            updated = true;
            break;
        }
    }
    if updated && st.active_tab == tab_index {
        schedule_network_refresh();
    }
}

/// Compose the computed-style summary for the selected DOM node.
pub fn show_selected_node_styles() {
    let st = crate::state();
    if !st.devtools.open {
        return;
    }
    let sel = st.devtools.dom_tree.selected();
    if sel == u32::MAX || (sel as usize) >= st.devtools.tree_to_dom.len() {
        st.devtools.style_pane.set_text("(kein Element ausgewählt)");
        return;
    }
    let dom_id = st.devtools.tree_to_dom[sel as usize];
    if st.active_tab >= st.tabs.len() {
        return;
    }
    let webview = &st.tabs[st.active_tab].webview;
    let dom = match webview.dom() {
        Some(d) => d,
        None => return,
    };
    if dom_id >= dom.nodes.len() {
        return;
    }
    let report = webview
        .devtools_inspector_report(dom_id)
        .unwrap_or_else(|| String::from("(kein Inspector-Report verfügbar)"));
    st.devtools.style_pane.set_text(&report);
    st.devtools.style_pane.set_cursor(0);
}

/// Evaluate the console input text as JavaScript in the active tab.
pub fn eval_console_input() {
    let st = crate::state();
    let mut buf = [0u8; 4096];
    let len = st.devtools.console_input.get_text(&mut buf);
    if len == 0 {
        return;
    }
    let expr = match core::str::from_utf8(&buf[..len as usize]) {
        Ok(s) => s.to_string(),
        Err(_) => return,
    };
    if st.active_tab >= st.tabs.len() {
        return;
    }
    if expr.trim().is_empty() {
        return;
    }
    let t = &mut st.devtools;
    if t.history.last() != Some(&expr) {
        if t.history.len() == 100 {
            t.history.remove(0);
        }
        t.history.push(expr.clone());
    }
    t.history_pos = t.history.len();
    t.draft.clear();
    let changed = st.tabs[st.active_tab].webview.eval_js_for_devtools(&expr);
    st.devtools.console_input.set_text("");
    refresh_console();
    if changed {
        crate::request_layout_refresh(st.active_tab);
    }
}

/// Capture the next page click without activating the underlying link.
pub fn set_picker_active(on: bool) {
    let st = crate::state();
    st.devtools.picker_active = on;
    st.devtools.picker.set_system_icon(
        "pointer",
        ui_lib::IconType::Outline,
        if on { 0xFF58BAFF } else { COLOR_TEXT },
        17,
    );
}

pub fn switch_panel(index: u32) {
    let t = &crate::state().devtools;
    if index >= t.panels.len() as u32 {
        return;
    }
    for (i, &id) in t.panels.iter().enumerate() {
        ui_lib::Control::from_id(id).set_visible(i as u32 == index);
    }
    set_picker_active(false);
    refresh_all();
}

/// Activate one of the kind filters by id (`""`, `"html"`, `"css"`, …) — also
/// updates the visual state of the filter buttons.
pub fn set_kind_filter(kind: &str) {
    let st = crate::state();
    st.devtools.net_filter_kind = kind.to_string();
    for (id, btn) in &st.devtools.net_filter_btns {
        let active = id == kind;
        btn.set_color(if active {
            COLOR_FILTER_ACTIVE
        } else {
            COLOR_FILTER_INACTIVE
        });
        btn.set_text_color(if active { COLOR_TEXT } else { COLOR_DIM });
    }
    if st.devtools.open {
        refresh_network();
    }
}

/// Toggle pause mode for new request recording.
pub fn toggle_pause() {
    let st = crate::state();
    st.devtools.net_paused = !st.devtools.net_paused;
    let icon = if st.devtools.net_paused {
        "player-play"
    } else {
        "player-pause"
    };
    st.devtools
        .net_pause_btn
        .set_system_icon(icon, ui_lib::IconType::Outline, COLOR_TEXT, 16);
}

/// Clear the recorded list (manual button).
pub fn clear_network() {
    let st = crate::state();
    st.tabs[st.active_tab].net_entries.clear();
    st.tabs[st.active_tab].net_selection = None;
    st.devtools.net_rows.clear();
    st.devtools.net_detail.set_text("");
    st.tabs[st.active_tab].nav_start_ms = anyos_std::sys::uptime_ms();
    st.devtools.net_dirty = false;
    if st.devtools.open {
        refresh_network();
    }
}

/// Select the DOM node identified by `dom_id` in the inspector tree, switch
/// to the Inspektor tab and disable picker mode. Called from the click hook
/// in `callbacks::on_link_click` when picker mode is active.
pub fn select_dom_node(dom_id: usize) {
    if !crate::state().devtools.open {
        toggle();
    }
    crate::state().devtools.tab_bar.set_state(0);
    switch_panel(0);
    let st = crate::state();
    let t = &st.devtools;
    if let Some(index) = t.tree_to_dom.iter().position(|&id| id == dom_id) {
        if let Some(dom) = st.tabs[st.active_tab].webview.dom() {
            let mut parent = dom.nodes[dom_id].parent;
            while let Some(id) = parent {
                if let Some(row) = t.tree_to_dom.iter().position(|&node| node == id) {
                    t.dom_tree.set_expanded(row as u32, true);
                }
                parent = dom.nodes[id].parent;
            }
        }
        t.dom_tree.set_selected(index as u32);
        show_selected_node_styles();
    }
}

fn field_text(field: &ui_lib::TextField) -> String {
    let mut buf = [0; 4096];
    let len = field.get_text(&mut buf) as usize;
    String::from_utf8_lossy(&buf[..len.min(buf.len())]).into_owned()
}

fn recall(previous: bool) {
    let t = &mut crate::state().devtools;
    if t.history_pos == t.history.len() {
        t.draft = field_text(&t.console_input);
    }
    t.history_pos = if previous {
        t.history_pos.saturating_sub(1)
    } else {
        (t.history_pos + 1).min(t.history.len())
    };
    let value = t.history.get(t.history_pos).unwrap_or(&t.draft);
    t.console_input.set_text(value);
    t.console_input.set_cursor(value.len() as u32);
    t.console_input.focus();
}

pub fn sources_updated(index: usize) {
    let st = crate::state();
    if st.active_tab == index && st.devtools.open && st.devtools.tab_bar.get_state() == 2 {
        refresh_sources();
    }
}

fn refresh_sources() {
    let st = crate::state();
    let t = &st.devtools;
    t.sources.clear();
    t.source_code.clear_highlights();
    t.source_code.set_text("");
    t.debug_status.set_text("Keine Quellen geladen");
    t.breakpoint.set_enabled(false);
    for button in &t.step_buttons {
        button.set_enabled(false);
    }
    let Some(tab) = st.tabs.get(st.active_tab) else {
        return;
    };
    for file in &tab.debugger.files {
        let title = last_segment(&file.name);
        t.sources.add_root(&title);
    }
    if !tab.debugger.files.is_empty() {
        t.sources.set_selected(tab.debugger.selected as u32);
        show_source();
    }
}

fn show_source() {
    let st = crate::state();
    let t = &st.devtools;
    let Some(tab) = st.tabs.get_mut(st.active_tab) else {
        return;
    };
    let page = &mut tab.debugger;
    let selected = t.sources.selected() as usize;
    let Some(file) = page.files.get(selected) else {
        return;
    };
    page.selected = selected;
    t.source_code.set_text(
        file.text
            .as_deref()
            .unwrap_or("// Quelle noch nicht geladen"),
    );
    t.source_code.clear_highlights();
    for &line in &file.points {
        t.source_code.highlight_line(line - 1, 0xFF58333E);
    }
    let stop = page
        .session
        .as_ref()
        .and_then(|s| s.paused().map(|line| (s.slot, line)));
    t.breakpoint
        .set_enabled(file.slot.is_some() && file.text.is_some() && page.session.is_none());
    for button in &t.step_buttons {
        button.set_enabled(stop.is_some());
    }
    let status = if let Some((slot, line)) = stop {
        if selected == slot {
            t.source_code.highlight_line(line - 1, 0xFF23548C);
            t.source_code.set_cursor(line - 1, 0);
            t.source_code.ensure_line_visible(line - 1);
        }
        format!("Pausiert · Zeile {}    {}", line, page.files[slot].name)
    } else if !file.points.is_empty() {
        format!("Haltepunkte {:?} · Neu laden    {}", file.points, file.name)
    } else {
        file.name.clone()
    };
    t.debug_status.set_text(&status);
    t.debug_status.set_tooltip(&file.name);
}

fn toggle_breakpoint() {
    let st = crate::state();
    let t = &st.devtools;
    let Some(tab) = st.tabs.get_mut(st.active_tab) else {
        return;
    };
    let page = &mut tab.debugger;
    if page.session.is_some() {
        return;
    }
    let Some(file) = page.files.get_mut(page.selected) else {
        return;
    };
    if file.slot.is_none() || file.text.is_none() {
        return;
    }
    let row = t.source_code.cursor().0;
    let line = row + 1;
    match file.points.binary_search(&line) {
        Ok(pos) => {
            file.points.remove(pos);
        }
        Err(pos) => file.points.insert(pos, line),
    }
    show_source();
    t.source_code.set_cursor(row, 0);
    t.source_code.ensure_line_visible(row);
}

pub fn detach() {
    let st = crate::state();
    if let Some(tab) = st.tabs.get_mut(st.active_tab) {
        tab.debugger.detach();
    }
}

pub fn script_finished(index: usize) {
    let st = crate::state();
    let page = &mut st.tabs[index].debugger;
    if page.session.is_some() {
        page.detach();
        sources_updated(index);
    }
}

pub fn poll_debugger() {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(st.active_tab) else {
        return;
    };
    let page = &mut tab.debugger;
    let Some(session) = &page.session else { return };
    if page.shown || session.paused().is_none() {
        return;
    }
    crate::surf_log!(
        "[devtools] paused slot={} line={}",
        session.slot,
        session.paused().unwrap_or(0)
    );
    page.selected = session.slot;
    page.shown = true;
    st.devtools.tab_bar.set_state(2);
    switch_panel(2);
}

fn resume(command: u32) {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(st.active_tab) else {
        return;
    };
    let page = &mut tab.debugger;
    if let Some(session) = &page.session {
        page.shown = false;
        session.resume(command);
        st.devtools.debug_status.set_text("Ausführung läuft");
        for button in &st.devtools.step_buttons {
            button.set_enabled(false);
        }
    }
}

pub fn debug_key(key: u32) -> bool {
    let t = &crate::state().devtools;
    if !t.open || t.tab_bar.get_state() != 2 {
        return false;
    }
    let st = crate::state();
    if key != ui_lib::KEY_F9
        && !st
            .tabs
            .get(st.active_tab)
            .is_some_and(|tab| tab.debugger.shown)
    {
        return false;
    }
    match key {
        ui_lib::KEY_F8 => resume(debugger::CONTINUE),
        ui_lib::KEY_F9 => toggle_breakpoint(),
        ui_lib::KEY_F10 => resume(debugger::OVER),
        ui_lib::KEY_F11 => resume(debugger::INTO),
        _ => return false,
    }
    true
}

fn show_request() {
    let st = crate::state();
    let t = &st.devtools;
    let Some(e) = st.tabs[st.active_tab].net_entries.iter().find(|e| Some(e.id) == st.tabs[st.active_tab].net_selection) else {
        t.net_detail
            .set_text("Anfrage auswählen, um Details und Zeitablauf zu prüfen.");
        t.net_detail.set_cursor(0);
        return;
    };
    let p = &e.phases;
    t.net_detail.set_text(&format!(
        "{}  {}{}\n{} · {} · {} übertragen\nInitiator  {}\n\nZeitablauf\nQueue  {}    DNS  {}    TCP  {}\nTLS  {}    Senden  {}    Warten  {}\nBody  {}    Decode  {}    UI  {}\nÜbergabe  {}    Verbindung  {}",
        e.method, e.host, e.path, e.status.label(), e.kind, humanize_size(e.transferred), e.initiator,
        phase_label(p.queue_ms), phase_label(p.dns_ms), phase_label(p.connect_ms), phase_label(p.tls_ms),
        phase_label(p.send_ms), phase_label(p.wait_ms), phase_label(p.body_ms), phase_label(p.decode_ms),
        phase_label(p.ui_ms), phase_label(p.enqueue_ms), if p.reused_connection { "wiederverwendet" } else { "neu" }
    ));
    t.net_detail.set_cursor(0);
}
