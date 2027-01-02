// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT

// ── Control kind constants (match libanyui's ControlKind enum) ───────

pub const KIND_WINDOW: u32 = 0;
pub const KIND_VIEW: u32 = 1;
pub const KIND_LABEL: u32 = 2;
pub const KIND_BUTTON: u32 = 3;
pub const KIND_TEXTFIELD: u32 = 4;
pub const KIND_TOGGLE: u32 = 5;
pub const KIND_CHECKBOX: u32 = 6;
pub const KIND_SLIDER: u32 = 7;
pub const KIND_RADIO_BUTTON: u32 = 8;
pub const KIND_PROGRESS_BAR: u32 = 9;
pub const KIND_STEPPER: u32 = 10;
pub const KIND_SEGMENTED: u32 = 11;
pub const KIND_TABLE_VIEW: u32 = 12;
pub const KIND_SCROLL_VIEW: u32 = 13;
pub const KIND_SIDEBAR: u32 = 14;
pub const KIND_NAVIGATION_BAR: u32 = 15;
pub const KIND_TAB_BAR: u32 = 16;
pub const KIND_TOOLBAR: u32 = 17;
pub const KIND_CARD: u32 = 18;
pub const KIND_GROUP_BOX: u32 = 19;
pub const KIND_SPLIT_VIEW: u32 = 20;
pub const KIND_DIVIDER: u32 = 21;
pub const KIND_ALERT: u32 = 22;
pub const KIND_CONTEXT_MENU: u32 = 23;
pub const KIND_TOOLTIP: u32 = 24;
pub const KIND_IMAGE_VIEW: u32 = 25;
pub const KIND_STATUS_INDICATOR: u32 = 26;
pub const KIND_COLOR_WELL: u32 = 27;
pub const KIND_SEARCH_FIELD: u32 = 28;
pub const KIND_TEXT_AREA: u32 = 29;
pub const KIND_ICON_BUTTON: u32 = 30;
pub const KIND_BADGE: u32 = 31;
pub const KIND_TAG: u32 = 32;
pub const KIND_STACK_PANEL: u32 = 33;
pub const KIND_FLOW_PANEL: u32 = 34;
pub const KIND_TABLE_LAYOUT: u32 = 35;
pub const KIND_CANVAS: u32 = 36;
pub const KIND_EXPANDER: u32 = 37;
pub const KIND_DATA_GRID: u32 = 38;
pub const KIND_TEXT_EDITOR: u32 = 39;
pub const KIND_TREE_VIEW: u32 = 40;
pub const KIND_RADIO_GROUP: u32 = 41;
pub const KIND_DROP_DOWN: u32 = 42;
pub const KIND_AUTO_COMPLETE_TEXT_FIELD: u32 = 43;
pub const KIND_SPINNER: u32 = 44;
pub const KIND_PLAIN_BUTTON: u32 = 45;
pub const KIND_DATE_TIME_PICKER: u32 = 46;
pub const KIND_LIST_BOX: u32 = 47;
pub const KIND_COMBO_BOX: u32 = 48;
pub const KIND_LINK_LABEL: u32 = 49;
pub const KIND_ANTI_ALIAS_FILTER_CONTAINER: u32 = 50;
pub const KIND_RICH_TEXT_EDITOR: u32 = 51;
pub const KIND_TIMELINE: u32 = 52;
pub const KIND_TILE_GRID: u32 = 53;
pub const KIND_SUGGESTION_LIST: u32 = 54;

// ── DockStyle constants ─────────────────────────────────────────────

pub const DOCK_NONE: u32 = 0;
pub const DOCK_TOP: u32 = 1;
pub const DOCK_BOTTOM: u32 = 2;
pub const DOCK_LEFT: u32 = 3;
pub const DOCK_RIGHT: u32 = 4;
pub const DOCK_FILL: u32 = 5;

/// Sides for `set_anchor`, added up.
pub const ANCHOR_LEFT: u32 = 1;
pub const ANCHOR_TOP: u32 = 2;
pub const ANCHOR_RIGHT: u32 = 4;
pub const ANCHOR_BOTTOM: u32 = 8;

// ── Generic style keys for Control::set_style() ─────────────────────

pub const STYLE_BG: u32 = 1;
pub const STYLE_BORDER: u32 = 2;
pub const STYLE_ACTIVE_BG: u32 = 3;
pub const STYLE_ACTIVE_TEXT: u32 = 4;
pub const STYLE_INACTIVE_BG: u32 = 5;
pub const STYLE_INACTIVE_TEXT: u32 = 6;
pub const STYLE_HOVER_BG: u32 = 7;
pub const STYLE_RADIUS: u32 = 8;
pub const STYLE_ACCENT: u32 = 9;
pub const STYLE_FILTER_STRENGTH: u32 = 10;
pub const STYLE_FILTER_QUALITY: u32 = 11;
/// One-based UTF-8 byte position of a caption's access key. Zero hides the cue.
pub const STYLE_MNEMONIC: u32 = 12;
/// Display a DataGrid as a list with rounded selection and no grid lines.
pub const STYLE_PLAIN_LIST: u32 = 13;
/// A drop-down list without a frame until the pointer is over it.
pub const STYLE_FLAT: u32 = 14;
/// Symbol in front of a caption, a `Mark`.
pub const STYLE_MARK: u32 = 15;
/// Put the icon after an IconButton caption.
pub const STYLE_TRAILING_ICON: u32 = 16;
/// View inset reserved for a soft shadow, in logical pixels.
pub const STYLE_SHADOW_INSET: u32 = 17;

// ── Orientation constants ───────────────────────────────────────────

pub const ORIENTATION_VERTICAL: u32 = 0;
pub const ORIENTATION_HORIZONTAL: u32 = 1;

// ── Event type constants ────────────────────────────────────────────

pub const EVENT_CLICK: u32 = 1;
pub const EVENT_CHANGE: u32 = 2;
pub const EVENT_KEY: u32 = 3;
pub const EVENT_FOCUS: u32 = 4;
pub const EVENT_BLUR: u32 = 5;
pub const EVENT_CLOSE: u32 = 6;
pub const EVENT_RESIZE: u32 = 7;
pub const EVENT_SCROLL: u32 = 8;
pub const EVENT_DRAG: u32 = 9;
pub const EVENT_CONTEXT_MENU: u32 = 10;
pub const EVENT_DOUBLE_CLICK: u32 = 11;
pub const EVENT_MOUSE_ENTER: u32 = 12;
pub const EVENT_MOUSE_LEAVE: u32 = 13;
pub const EVENT_MOUSE_DOWN: u32 = 14;
pub const EVENT_MOUSE_UP: u32 = 15;
pub const EVENT_MOUSE_MOVE: u32 = 16;
pub const EVENT_SUBMIT: u32 = 17;
pub const EVENT_FULLSCREEN_ENTER: u32 = 18;
pub const EVENT_FULLSCREEN_EXIT: u32 = 19;
pub const EVENT_KEY_UP: u32 = 20;
pub const EVENT_DRAG_START: u32 = 21;
pub const EVENT_DRAG_ENTER: u32 = 22;
pub const EVENT_DRAG_LEAVE: u32 = 23;
pub const EVENT_DROP: u32 = 24;
pub const EVENT_DRAG_END: u32 = 25;
pub const EVENT_CLOSE_REQUEST: u32 = 26;
pub const EVENT_MOUSE_DELTA: u32 = 27;
pub const EVENT_THEME_CHANGED: u32 = 28;
const EVENT_TITLE_ACTION: u32 = 29;
const EVENT_NEW_TAB: u32 = 30;
pub const EVENT_MAXIMIZED: u32 = 31;
pub const EVENT_RESTORED: u32 = 32;

/// Callback type: extern "C" fn(control_id: u32, event_type: u32, userdata: u64)
pub type Callback = extern "C" fn(u32, u32, u64);

// ══════════════════════════════════════════════════════════════════════
//  Internal: cached function pointers from libanyui.so
// ══════════════════════════════════════════════════════════════════════

struct AnyuiLib {
    _handle: DlHandle,
    // Core
    init: extern "C" fn() -> u32,
    shutdown: extern "C" fn(),
    create_window: extern "C" fn(*const u8, u32, i32, i32, u32, u32, u32) -> u32,
    add_control: extern "C" fn(u32, u32, i32, i32, u32, u32, *const u8, u32) -> u32,
    create_control: extern "C" fn(u32, *const u8, u32) -> u32,
    add_child: extern "C" fn(u32, u32),
    set_text: extern "C" fn(u32, *const u8, u32),
    get_text: extern "C" fn(u32, *mut u8, u32) -> u32,
    set_position: extern "C" fn(u32, i32, i32),
    set_size: extern "C" fn(u32, u32, u32),
    set_visible: extern "C" fn(u32, u32),
    set_color: extern "C" fn(u32, u32),
    set_style: Option<extern "C" fn(u32, u32, u32)>,
    set_state: extern "C" fn(u32, u32),
    get_state: extern "C" fn(u32) -> u32,
    on_event_fn: extern "C" fn(u32, u32, Callback, u64),
    on_click_fn: extern "C" fn(u32, Callback, u64),
    on_change_fn: extern "C" fn(u32, Callback, u64),
    on_submit_fn: extern "C" fn(u32, Callback, u64),
    run_fn: extern "C" fn(),
    run_once_fn: extern "C" fn() -> u32,
    quit_fn: extern "C" fn(),
    remove_fn: extern "C" fn(u32),
    remove_child_fn: extern "C" fn(u32, u32),
    clear_children_fn: extern "C" fn(u32),
    destroy_window: extern "C" fn(u32),
    resize_window: extern "C" fn(u32, u32, u32),
    window_content_position: Option<extern "C" fn(u32, *mut i32, *mut i32)>,
    move_window: extern "C" fn(u32, i32, i32),
    minimize_window: extern "C" fn(u32),
    exit_fullscreen: Option<extern "C" fn(u32)>,
    set_fullscreen_capable: extern "C" fn(u32, u32),
    get_fullscreen_info: extern "C" fn(*mut u32) -> u32,
    set_cursor_visible: extern "C" fn(u32, u32),
    flush_display: extern "C" fn(u32, u32, u32, u32),
    // Layout
    set_padding: extern "C" fn(u32, i32, i32, i32, i32),
    set_margin: extern "C" fn(u32, i32, i32, i32, i32),
    set_dock: extern "C" fn(u32, u32),
    set_anchor: extern "C" fn(u32, u32),
    set_disabled: extern "C" fn(u32, u32),
    set_auto_size: extern "C" fn(u32, u32),
    set_min_size: extern "C" fn(u32, u32, u32),
    set_max_size: extern "C" fn(u32, u32, u32),
    // Text styling
    set_font_size: extern "C" fn(u32, u32),
    get_font_size: extern "C" fn(u32) -> u32,
    set_font: extern "C" fn(u32, u32),
    set_text_color: extern "C" fn(u32, u32),
    // Container properties
    set_orientation: extern "C" fn(u32, u32),
    set_columns: extern "C" fn(u32, u32),
    set_row_height: extern "C" fn(u32, u32),
    set_column_widths: extern "C" fn(u32, *const u32, u32),
    // SplitView properties
    set_split_ratio: extern "C" fn(u32, u32),
    set_min_split: extern "C" fn(u32, u32),
    set_max_split: extern "C" fn(u32, u32),
    pub(crate) splitview_set_resizable: extern "C" fn(u32, u32),
    // Canvas
    canvas_set_pixel: extern "C" fn(u32, i32, i32, u32),
    canvas_clear: extern "C" fn(u32, u32),
    canvas_fill_rect: extern "C" fn(u32, i32, i32, u32, u32, u32),
    canvas_draw_line: extern "C" fn(u32, i32, i32, i32, i32, u32),
    canvas_draw_rect: extern "C" fn(u32, i32, i32, u32, u32, u32, u32),
    canvas_draw_circle: extern "C" fn(u32, i32, i32, i32, u32),
    canvas_fill_circle: extern "C" fn(u32, i32, i32, i32, u32),
    canvas_get_buffer: extern "C" fn(u32) -> *mut u32,
    draw_control: Option<extern "C" fn(u32, u32, u32, u32, u32, u32, *const u8, u32, *mut u32, u32, u32) -> u32>,
    canvas_get_stride: extern "C" fn(u32) -> u32,
    canvas_get_height: extern "C" fn(u32) -> u32,
    canvas_set_pixel_size: Option<extern "C" fn(u32, u32, u32) -> u32>,
    // Canvas extensions
    canvas_set_interactive: extern "C" fn(u32, u32),
    canvas_get_mouse: extern "C" fn(u32, *mut i32, *mut i32, *mut u32),
    canvas_get_wheel: extern "C" fn(u32) -> i32,
    canvas_fill_ellipse: extern "C" fn(u32, i32, i32, i32, i32, u32),
    canvas_draw_ellipse: extern "C" fn(u32, i32, i32, i32, i32, u32),
    canvas_flood_fill: extern "C" fn(u32, i32, i32, u32),
    canvas_draw_thick_line: extern "C" fn(u32, i32, i32, i32, i32, u32, u32),
    canvas_get_pixel: extern "C" fn(u32, i32, i32) -> u32,
    canvas_copy_from: extern "C" fn(u32, *const u32, u32),
    canvas_update_rect: extern "C" fn(u32, *const u32, u32, *const u32),
    canvas_copy_to: extern "C" fn(u32, *mut u32, u32) -> u32,
    canvas_draw_text: extern "C" fn(u32, i32, i32, u32, u32, u16, *const u8, u32),
    // TextField-specific
    textfield_set_prefix: extern "C" fn(u32, u32),
    textfield_set_postfix: extern "C" fn(u32, u32),
    textfield_set_password: extern "C" fn(u32, u32),
    textfield_insert_char: Option<extern "C" fn(u32, u32) -> u32>,
    radiobutton_set_pass_enter: Option<extern "C" fn(u32, u32) -> u32>,
    checkbox_set_pass_enter: Option<extern "C" fn(u32, u32) -> u32>,
    textfield_set_capture_tab: Option<extern "C" fn(u32, u32) -> u32>,
    deferred_tab: Option<extern "C" fn(u32, u32) -> u32>,
    textfield_set_placeholder: extern "C" fn(u32, *const u8, u32),
    textfield_select_all: extern "C" fn(u32),
    textfield_set_read_only: extern "C" fn(u32, u32),
    textfield_set_cursor: extern "C" fn(u32, u32),
    textfield_get_cursor: extern "C" fn(u32) -> u32,
    textfield_set_selection: extern "C" fn(u32, u32, u32),
    textfield_get_selection: extern "C" fn(u32, *mut u32, *mut u32) -> u32,
    textfield_wrap_lines: Option<extern "C" fn(u32, u32) -> u32>,
    textfield_set_max_length: extern "C" fn(u32, u32),
    textfield_set_progress: Option<extern "C" fn(u32, u32, u32)>,
    textarea_set_read_only: extern "C" fn(u32, u32),
    textarea_select_all: extern "C" fn(u32),
    textarea_set_cursor: extern "C" fn(u32, u32),
    textarea_get_cursor: extern "C" fn(u32) -> u32,
    textarea_set_selection: extern "C" fn(u32, u32, u32),
    textarea_get_selection: extern "C" fn(u32, *mut u32, *mut u32) -> u32,
    textarea_set_max_length: extern "C" fn(u32, u32),
    // RichTextEditor
    richtext_set_text: extern "C" fn(u32, *const u8, u32),
    richtext_set_html: extern "C" fn(u32, *const u8, u32),
    richtext_get_html: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_get_text: extern "C" fn(u32, *mut u8, u32, u32) -> u32,
    richtext_insert_text: extern "C" fn(u32, *const u8, u32),
    richtext_set_prop: extern "C" fn(u32, u32, u32),
    richtext_get_prop: extern "C" fn(u32, u32) -> i32,
    richtext_set_link: extern "C" fn(u32, *const u8, u32),
    richtext_get_link: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_edit: extern "C" fn(u32, u32) -> i32,
    richtext_set_read_only: extern "C" fn(u32, u32),
    richtext_move_caret: extern "C" fn(u32, u32),
    richtext_char_count: extern "C" fn(u32) -> u32,
    richtext_set_signature: extern "C" fn(u32, *const u8, u32, u32),
    richtext_has_signature: extern "C" fn(u32) -> u32,
    richtext_get_html_embedded: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_insert_image: extern "C" fn(u32, *const u8, u32) -> u32,
    richtext_add_resource: extern "C" fn(u32, *const u8, u32, *const u8, u32) -> u32,
    richtext_image_count: extern "C" fn(u32) -> u32,
    richtext_image_info: extern "C" fn(u32, u32, u32, *mut u8, u32) -> u32,
    richtext_find: extern "C" fn(u32, *const u8, u32, u32) -> u32,
    richtext_count: extern "C" fn(u32, *const u8, u32, u32) -> u32,
    richtext_set_rtf: extern "C" fn(u32, *const u8, u32) -> i32,
    richtext_get_rtf: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_set_lines: extern "C" fn(u32, *const u8, u32) -> u32,
    richtext_get_lines: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_get_selected: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_set_font_name: extern "C" fn(u32, *const u8, u32),
    richtext_get_font_name: extern "C" fn(u32, *mut u8, u32) -> u32,
    richtext_insert_table: extern "C" fn(u32, u32, u32) -> u32,
    richtext_pages: extern "C" fn(u32, u32, u32, *mut u8, u32) -> u32,
    richtext_replace: extern "C" fn(u32, *const u8, u32, *const u8, u32, u32, u32) -> u32,
    // AutoCompleteTextField
    autocomplete_set_suggestions: extern "C" fn(u32, *const u8, u32),
    // ComboBox
    combobox_set_items: extern "C" fn(u32, *const u8, u32),
    combobox_set_placeholder: extern "C" fn(u32, *const u8, u32),
    combobox_set_editable: extern "C" fn(u32, u32),
    combobox_set_pass_enter: Option<extern "C" fn(u32, u32) -> u32>,
    combobox_get_editable: extern "C" fn(u32) -> u32,
    combobox_set_selected_index: extern "C" fn(u32, u32),
    combobox_get_selected_index: extern "C" fn(u32) -> u32,
    // Marshal (cross-thread)
    marshal_set_text: extern "C" fn(u32, *const u8, u32),
    marshal_set_color: extern "C" fn(u32, u32),
    marshal_set_state: extern "C" fn(u32, u32),
    marshal_set_visible: extern "C" fn(u32, u32),
    marshal_set_position: extern "C" fn(u32, i32, i32),
    marshal_set_size: extern "C" fn(u32, u32, u32),
    marshal_dispatch: extern "C" fn(extern "C" fn(u64), u64),
    // Context menu
    set_context_menu: extern "C" fn(u32, u32),
    set_draggable: extern "C" fn(u32, u32),
    set_drop_target: extern "C" fn(u32, u32),
    drag_is_active: extern "C" fn() -> u32,
    drag_get_source: extern "C" fn() -> u32,
    drag_get_target: extern "C" fn() -> u32,
    drag_set_text: extern "C" fn(*const u8, u32),
    drag_get_text: extern "C" fn(*mut u8, u32) -> u32,
    set_drop_formats: extern "C" fn(u32, u32),
    drag_begin: extern "C" fn(u32) -> u32,
    drag_set_payload: extern "C" fn(u32, *const u8, u32, u32),
    drag_set_image: extern "C" fn(*const u32, u32, u32, i32, i32) -> u32,
    drag_get_payload: extern "C" fn(*mut u8, u32, *mut u32) -> u32,
    drag_get_format: extern "C" fn() -> u32,
    drag_get_allowed_effects: extern "C" fn() -> u32,
    drag_accept: extern "C" fn(u32) -> u32,
    drag_reject: extern "C" fn(),
    drag_get_effect: extern "C" fn() -> u32,
    drag_get_pos: extern "C" fn(*mut i32, *mut i32) -> u32,
    open_popup: extern "C" fn(u32),
    open_popup_at: Option<extern "C" fn(u32, i32, i32)>,
    // Tooltip
    set_tooltip: extern "C" fn(u32, *const u8, u32),
    // MessageBox
    message_box: extern "C" fn(u32, *const u8, u32, *const u8, u32),
    // IconButton
    iconbutton_set_pixels: extern "C" fn(u32, *const u32, u32, u32),
    iconbutton_set_flat: extern "C" fn(u32, u32),
    // ImageView
    imageview_set_pixels: extern "C" fn(u32, *const u32, u32, u32),
    imageview_set_scale_mode: extern "C" fn(u32, u32),
    imageview_get_image_size: extern "C" fn(u32, *mut u32, *mut u32) -> u32,
    imageview_clear: extern "C" fn(u32),
    // DataGrid
    datagrid_set_columns: extern "C" fn(u32, *const u8, u32),
    datagrid_get_column_count: extern "C" fn(u32) -> u32,
    datagrid_set_column_width: extern "C" fn(u32, u32, u32),
    datagrid_get_column_width: extern "C" fn(u32, u32) -> u32,
    datagrid_get_display_column: extern "C" fn(u32, u32) -> i32,
    datagrid_set_column_sort_type: extern "C" fn(u32, u32, u32),
    datagrid_set_data: extern "C" fn(u32, *const u8, u32),
    datagrid_set_cell: extern "C" fn(u32, u32, u32, *const u8, u32),
    datagrid_get_cell: extern "C" fn(u32, u32, u32, *mut u8, u32) -> u32,
    datagrid_set_cell_colors: extern "C" fn(u32, *const u32, u32),
    datagrid_set_cell_bg_colors: extern "C" fn(u32, *const u32, u32),
    datagrid_set_row_count: extern "C" fn(u32, u32),
    datagrid_get_row_count: extern "C" fn(u32) -> u32,
    datagrid_set_selection_mode: extern "C" fn(u32, u32),
    datagrid_set_editable_columns: extern "C" fn(u32, u32),
    datagrid_set_cell_marks: extern "C" fn(u32, *const u8, u32),
    datagrid_edit_cell: extern "C" fn(u32, u32, u32) -> u32,
    datagrid_is_editing: extern "C" fn(u32) -> u32,
    datagrid_set_row_editor_kinds: extern "C" fn(u32, *const u8, u32),
    datagrid_set_row_editor_options: extern "C" fn(u32, *const u8, u32),
    datagrid_get_selected_row: extern "C" fn(u32) -> u32,
    datagrid_set_selected_row: extern "C" fn(u32, u32),
    datagrid_is_row_selected: extern "C" fn(u32, u32) -> u32,
    datagrid_sort: extern "C" fn(u32, u32, u32),
    datagrid_set_row_height: extern "C" fn(u32, u32),
    datagrid_set_header_height: extern "C" fn(u32, u32),
    datagrid_set_char_colors: extern "C" fn(u32, *const u32, u32, *const u32, u32),
    datagrid_set_cell_icon: extern "C" fn(u32, u32, u32, *const u32, u32, u32),
    datagrid_set_minimap: extern "C" fn(u32, *const u32, u32),
    datagrid_set_row_indents: extern "C" fn(u32, *const u16, u32),
    datagrid_set_manual_sort: Option<extern "C" fn(u32, u32)>,
    datagrid_get_sort: Option<extern "C" fn(u32) -> i32>,
    datagrid_set_disclosure: Option<extern "C" fn(u32, *const u8, u32)>,
    textarea_keep_selection: Option<extern "C" fn(u32, u32)>,
    iconbutton_set_centered: Option<extern "C" fn(u32, u32)>,
    iconbutton_set_symbol: Option<extern "C" fn(u32, *const u8, u32, u32, u32, u32)>,
    segmented_set_icon: Option<extern "C" fn(u32, u32, *const u32, u32, u32, u32)>,
    timeline_set_data: Option<extern "C" fn(u32, *const TimelineItem, u32, *const u8, u32, *const u8, u32, u64)>,
    timeline_set_head: Option<extern "C" fn(u32, u32)>,
    timeline_show: Option<extern "C" fn(u32, u64, u64)>,
    set_appearance: Option<extern "C" fn(u32, u32)>,
    timeline_get: Option<extern "C" fn(u32, *mut u64, *mut u64) -> u32>,
    datagrid_take_toggled: Option<extern "C" fn(u32) -> u32>,
    datagrid_remap_selection: Option<extern "C" fn(u32, *const u32, u32) -> u32>,
    datagrid_set_row_selected: Option<extern "C" fn(u32, u32, u32)>,
    datagrid_set_indent_column: extern "C" fn(u32, u32),
    datagrid_get_click_col: extern "C" fn(u32) -> i32,
    datagrid_set_connectors: extern "C" fn(u32, *const u8, u32),
    datagrid_set_connector_column: extern "C" fn(u32, u32),
    // TextEditor
    texteditor_set_text: extern "C" fn(u32, *const u8, u32),
    texteditor_get_text: extern "C" fn(u32, *mut u8, u32) -> u32,
    texteditor_set_syntax: extern "C" fn(u32, *const u8, u32),
    texteditor_set_cursor: extern "C" fn(u32, u32, u32),
    texteditor_get_cursor: extern "C" fn(u32, *mut u32, *mut u32),
    texteditor_set_line_height: extern "C" fn(u32, u32),
    texteditor_set_tab_width: extern "C" fn(u32, u32),
    texteditor_set_show_line_numbers: extern "C" fn(u32, u32),
    texteditor_set_font: extern "C" fn(u32, u32, u32),
    texteditor_insert_text: extern "C" fn(u32, *const u8, u32),
    texteditor_get_line_count: extern "C" fn(u32) -> u32,
    texteditor_copy: extern "C" fn(u32) -> u32,
    texteditor_cut: extern "C" fn(u32) -> u32,
    texteditor_paste: extern "C" fn(u32) -> u32,
    texteditor_select_all: extern "C" fn(u32),
    texteditor_highlight_line: extern "C" fn(u32, u32, u32),
    texteditor_set_line_colors: extern "C" fn(u32, u32, u32, *const u32, u32),
    texteditor_set_palette: extern "C" fn(u32, *const u32),
    texteditor_clear_highlights: extern "C" fn(u32),
    texteditor_add_diagnostic: extern "C" fn(u32, u32, u32, u32, u32, u32),
    texteditor_clear_diagnostics: extern "C" fn(u32),
    texteditor_set_read_only: extern "C" fn(u32, u32),
    texteditor_ensure_line_visible: extern "C" fn(u32, u32),
    texteditor_toggle_fold_at_cursor: Option<extern "C" fn(u32)>,
    texteditor_set_suggesting: Option<extern "C" fn(u32, u32)>,
    texteditor_get_caret_position: Option<extern "C" fn(u32, *mut i32)>,
    texteditor_get_hovered: Option<extern "C" fn(u32, *mut u32) -> u32>,
    texteditor_replace_range: Option<extern "C" fn(u32, *const u32, *const u8, u32)>,
    texteditor_set_find: Option<extern "C" fn(u32, *const u8, u32, u32) -> u32>,
    texteditor_find: Option<extern "C" fn(u32, u32, *mut u32)>,
    texteditor_replace_found: Option<extern "C" fn(u32, *const u8, u32, u32) -> u32>,
    texteditor_edit_lines: Option<extern "C" fn(u32, u32) -> u32>,
    texteditor_undo: Option<extern "C" fn(u32, u32) -> u32>,
    texteditor_set_changes: Option<extern "C" fn(u32, *const u32, u32)>,
    texteditor_fold_all: Option<extern "C" fn(u32, u32)>,
    texteditor_selection: Option<extern "C" fn(u32, *mut u32, u32)>,
    texteditor_set_option: Option<extern "C" fn(u32, u32, u32)>,
    texteditor_set_names: Option<extern "C" fn(u32, *const u32, u32)>,
    texteditor_add_carets: Option<extern "C" fn(u32, u32) -> u32>,
    texteditor_follow_text: Option<extern "C" fn(u32, *const u8, u32) -> u32>,
    texteditor_get_length: Option<extern "C" fn(u32) -> u32>,
    texteditor_get_line: Option<extern "C" fn(u32, u32, *mut u8, u32) -> u32>,
    texteditor_insert_with_stops: Option<extern "C" fn(u32, *const u32, *const u8, u32, *const u32, u32)>,
    texteditor_next_stop: Option<extern "C" fn(u32) -> u32>,
    texteditor_set_app_keys: Option<extern "C" fn(u32, *const [u32; 3], u32)>,
    texteditor_set_notes_clickable: Option<extern "C" fn(u32, u32)>,
    texteditor_take_clicked_note: Option<extern "C" fn(u32) -> u32>,
    texteditor_set_hints: Option<extern "C" fn(u32, *const u8, u32)>,
    texteditor_set_notes: Option<extern "C" fn(u32, *const u8, u32)>,
    texteditor_get_selected_text: Option<extern "C" fn(u32, *mut u8, u32) -> u32>,
    texteditor_set_marks: Option<extern "C" fn(u32, *const u32, u32)>,
    texteditor_take_clicked_mark: Option<extern "C" fn(u32) -> u32>,
    // TreeView
    treeview_add_node: extern "C" fn(u32, u32, *const u8, u32) -> u32,
    treeview_remove_node: extern "C" fn(u32, u32),
    treeview_set_node_text: extern "C" fn(u32, u32, *const u8, u32),
    treeview_set_node_icon: extern "C" fn(u32, u32, *const u32, u32, u32),
    treeview_set_node_style: extern "C" fn(u32, u32, u32),
    treeview_set_node_text_color: extern "C" fn(u32, u32, u32),
    treeview_set_expanded: extern "C" fn(u32, u32, u32),
    treeview_get_expanded: extern "C" fn(u32, u32) -> u32,
    treeview_get_selected: extern "C" fn(u32) -> u32,
    treeview_drop_node: Option<extern "C" fn(u32) -> u32>,
    treeview_get_hovered: extern "C" fn(u32) -> u32,
    treeview_set_selected: extern "C" fn(u32, u32),
    treeview_clear: extern "C" fn(u32),
    treeview_get_scroll: Option<extern "C" fn(u32) -> i32>,
    treeview_set_scroll: Option<extern "C" fn(u32, i32)>,
    treeview_set_node_menu: Option<extern "C" fn(u32, u32, u32)>,
    treeview_get_node_count: extern "C" fn(u32) -> u32,
    treeview_set_indent_width: extern "C" fn(u32, u32),
    treeview_set_row_height: extern "C" fn(u32, u32),
    // Timer
    set_timer_fn: extern "C" fn(u32, Callback, u64) -> u32,
    kill_timer_fn: extern "C" fn(u32),
    // File dialogs
    open_folder_fn: extern "C" fn(*mut u8, u32) -> u32,
    open_file_fn: extern "C" fn(*mut u8, u32) -> u32,
    file_panel: Option<extern "C" fn(u32, *const u8, u32, *mut u8, u32) -> u32>,
    file_panel_cancel: Option<extern "C" fn()>,
    file_with_title_fn: Option<extern "C" fn(*mut u8, u32, *const u8, u32, *const u8, u32) -> u32>,
    save_file_fn: extern "C" fn(*mut u8, u32, *const u8, u32) -> u32,
    create_folder_fn: extern "C" fn(*mut u8, u32) -> u32,
    // Blur-behind
    set_glass: Option<extern "C" fn(u32, u32, u32)>,
    set_blur_behind: extern "C" fn(u32, u32),
    // Focus management
    set_focus: extern "C" fn(u32),
    has_focus: extern "C" fn(u32) -> u32,
    // Z-order
    bring_to_front: extern "C" fn(u32),
    move_behind: extern "C" fn(u32, u32),
    set_tab_index: extern "C" fn(u32, u32),
    // Screen size
    screen_size: extern "C" fn(*mut u32, *mut u32),
    // Notifications
    show_notification: extern "C" fn(*const u8, u32, *const u8, u32, *const u32, u32),
    show_notification_numbered: extern "C" fn(*const u8, u32, *const u8, u32, *const u32, u32, u32),
    // Theme
    pub(crate) set_theme: extern "C" fn(u32),
    pub(crate) get_theme: extern "C" fn() -> u32,
    pub(crate) get_theme_colors_ptr: extern "C" fn() -> *const u8,
    pub(crate) apply_accent_style: extern "C" fn(u32, u32, u32, u32),
    // Font smoothing
    pub(crate) set_font_smoothing: extern "C" fn(u32),
    pub(crate) get_font_smoothing: extern "C" fn() -> u32,
    // DPI scale factor
    pub(crate) set_scale_factor: extern "C" fn(u32),
    pub(crate) get_scale_factor: extern "C" fn() -> u32,
    // Window title
    begin_transition: Option<extern "C" fn(u32, u32, u32) -> u32>,
    splitview_set_first_size: Option<extern "C" fn(u32, u32)>,
    set_window_clip: Option<extern "C" fn(u32, u32, i32, i32, i32, i32) -> u32>,
    set_title_actions: Option<extern "C" fn(u32, *const TitleAction, u32) -> u32>,
    set_title: extern "C" fn(u32, *const u8, u32),
    // Key event info
    get_key_info: extern "C" fn(*mut u32, *mut u32, *mut u32),
    // Clipboard
    clipboard_set: extern "C" fn(*const u8, u32),
    clipboard_get: extern "C" fn(*mut u8, u32) -> u32,
    clipboard_set_html: extern "C" fn(*const u8, u32),
    clipboard_get_html: extern "C" fn(*mut u8, u32) -> u32,
    clipboard_sequence: Option<extern "C" fn() -> u32>,
    clipboard_set_uri_list: Option<extern "C" fn(*const u8, u32) -> u32>,
    clipboard_get_uri_list: Option<extern "C" fn(*mut u8, u32) -> u32>,
    clipboard_set_secret: extern "C" fn(*const u8, u32),
    clipboard_get_marked: extern "C" fn(*mut u8, u32, *mut u32) -> u32,
    // Size/Position query
    get_size: extern "C" fn(u32, *mut u32, *mut u32),
    get_position: extern "C" fn(u32, *mut i32, *mut i32),
    get_abs_position: extern "C" fn(u32, *mut i32, *mut i32),
    scrollview_get_offsets: extern "C" fn(u32, *mut i32, *mut i32),
    scrollview_set_offsets: extern "C" fn(u32, i32, i32),
    // DataGrid scroll
    datagrid_get_scroll_offset: extern "C" fn(u32) -> u32,
    datagrid_set_scroll_offset: extern "C" fn(u32, u32),
    // Text measurement
    measure_text_fn: extern "C" fn(*const u8, u32, u16, u16) -> u64,
    // Compositor channel access
    get_compositor_channel_fn: extern "C" fn() -> u32,
    // Window lifecycle callbacks
    on_window_opened_fn: extern "C" fn(Callback, u64),
    on_window_closed_fn: extern "C" fn(Callback, u64),
    on_window_list_fn: extern "C" fn(Callback, u64),
    request_window_list_fn: extern "C" fn(),
    get_window_list_buffer_fn: extern "C" fn(*mut u32) -> *const u32,
    // Focus by task ID
    focus_by_tid_fn: extern "C" fn(u32),
    // Modal dialog API
    set_modal: extern "C" fn(u32, u32),
    clear_modal: extern "C" fn(u32),
    keep_above: Option<extern "C" fn(u32, u32)>,
    block_owners_only: Option<extern "C" fn(u32)>,
    set_maximized: Option<extern "C" fn(u32, u32)>,
    // Tray icon
    add_status_icon_fn: extern "C" fn(u32, *const u32),
    remove_status_icon_fn: extern "C" fn(u32),
    on_tray_click_fn: extern "C" fn(u32, Callback, u64),
    on_tray_menu: Option<extern "C" fn(u32, Callback, u64)>,
    open_tray_menu: Option<extern "C" fn(u32) -> u32>,
    // Menu bar
    set_menu_fn: extern "C" fn(u32, *const u8, u32),
    update_menu_item_fn: extern "C" fn(u32, u32, u32),
    on_menu_item_fn: extern "C" fn(u32, Callback, u64),
    // TabBar extensions
    pub(crate) tabbar_set_pinned: Option<extern "C" fn(u32, u32, u32)>,
    pub(crate) tabbar_set_busy: Option<extern "C" fn(u32, u32, u32)>,
    pub(crate) tile_grid_set_options: Option<extern "C" fn(u32, u32, u32, u32)>,
    pub(crate) tile_grid_set_picture: Option<unsafe extern "C" fn(u32, u32, *const u32, u32, u32, u32)>,
    pub(crate) tile_grid_full_height: Option<extern "C" fn(u32, u32) -> u32>,
    pub(crate) tile_grid_take_move: Option<extern "C" fn(u32) -> u32>,
    pub(crate) tabbar_get_pressed: Option<extern "C" fn(u32) -> u32>,
    pub(crate) tabbar_show_plus: extern "C" fn(u32, u32),
    pub(crate) tabbar_set_tab_icon: extern "C" fn(u32, u32, *const u32, u32, u32),
}

static mut LIB: Option<AnyuiLib> = None;

pub fn lib() -> &'static AnyuiLib {
    unsafe { LIB.as_ref().expect("libanyui not loaded") }
}

/// Resolve a function pointer from the loaded library, or panic.
unsafe fn resolve<T: Copy>(handle: &DlHandle, name: &str) -> T {
    let ptr = match dl_sym(handle, name) {
        Some(p) => p,
        None => panic!("symbol '{}' not found in libanyui.so", name),
    };
    core::mem::transmute_copy::<*const (), T>(&ptr)
}

/// Resolve an optional function pointer from libanyui.so.
///
/// This is used for newly added ABI surface so newer clients can still start
/// against an older system library. The feature becomes a no-op until the
/// matching libanyui.so is installed.
unsafe fn resolve_optional<T: Copy>(handle: &DlHandle, name: &str) -> Option<T> {
    let ptr = dl_sym(handle, name)?;
    Some(core::mem::transmute_copy::<*const (), T>(&ptr))
}

// ══════════════════════════════════════════════════════════════════════
//  Public API — init / shutdown / run
// ══════════════════════════════════════════════════════════════════════

/// Load and initialize libanyui.so. Call once at program start.
/// Returns true on success.
pub fn init() -> bool {
    let already_loaded = unsafe { (*core::ptr::addr_of!(LIB)).is_some() };
    if already_loaded {
        return true;
    }

    // Older libanyui builds assume that the compositor is mapped.
    if anyos_std::process::desktop() == 0 {
        return false;
    }
    let handle = match dl_open("/Libraries/libanyui.so") {
        Some(h) => h,
        None => return false,
    };

    unsafe {
        let lib = AnyuiLib {
            // Core
            init: resolve(&handle, "anyui_init"),
            shutdown: resolve(&handle, "anyui_shutdown"),
            create_window: resolve(&handle, "anyui_create_window"),
            add_control: resolve(&handle, "anyui_add_control"),
            create_control: resolve(&handle, "anyui_create_control"),
            add_child: resolve(&handle, "anyui_add_child"),
            set_text: resolve(&handle, "anyui_set_text"),
            get_text: resolve(&handle, "anyui_get_text"),
            set_position: resolve(&handle, "anyui_set_position"),
            set_size: resolve(&handle, "anyui_set_size"),
            set_visible: resolve(&handle, "anyui_set_visible"),
            set_color: resolve(&handle, "anyui_set_color"),
            set_style: resolve_optional(&handle, "anyui_set_style"),
            set_state: resolve(&handle, "anyui_set_state"),
            get_state: resolve(&handle, "anyui_get_state"),
            on_event_fn: resolve(&handle, "anyui_on_event"),
            on_click_fn: resolve(&handle, "anyui_on_click"),
            on_change_fn: resolve(&handle, "anyui_on_change"),
            on_submit_fn: resolve(&handle, "anyui_on_submit"),
            run_fn: resolve(&handle, "anyui_run"),
            run_once_fn: resolve(&handle, "anyui_run_once"),
            quit_fn: resolve(&handle, "anyui_quit"),
            remove_fn: resolve(&handle, "anyui_remove"),
            remove_child_fn: resolve(&handle, "anyui_remove_child"),
            clear_children_fn: resolve(&handle, "anyui_clear_children"),
            destroy_window: resolve(&handle, "anyui_destroy_window"),
            resize_window: resolve(&handle, "anyui_resize_window"),
            window_content_position: resolve_optional(&handle, "anyui_window_content_position"),
            move_window: resolve(&handle, "anyui_move_window"),
            minimize_window: resolve(&handle, "anyui_minimize_window"),
            exit_fullscreen: resolve_optional(&handle, "anyui_exit_fullscreen"),
            set_fullscreen_capable: resolve(&handle, "anyui_set_fullscreen_capable"),
            get_fullscreen_info: resolve(&handle, "anyui_get_fullscreen_info"),
            set_cursor_visible: resolve(&handle, "anyui_set_cursor_visible"),
            flush_display: resolve(&handle, "anyui_flush_display"),
            // Layout
            set_padding: resolve(&handle, "anyui_set_padding"),
            set_margin: resolve(&handle, "anyui_set_margin"),
            set_dock: resolve(&handle, "anyui_set_dock"),
            set_anchor: resolve(&handle, "anyui_set_anchor"),
            set_disabled: resolve(&handle, "anyui_set_disabled"),
            set_auto_size: resolve(&handle, "anyui_set_auto_size"),
            set_min_size: resolve(&handle, "anyui_set_min_size"),
            set_max_size: resolve(&handle, "anyui_set_max_size"),
            // Text styling
            set_font_size: resolve(&handle, "anyui_set_font_size"),
            get_font_size: resolve(&handle, "anyui_get_font_size"),
            set_font: resolve(&handle, "anyui_set_font"),
            set_text_color: resolve(&handle, "anyui_set_text_color"),
            // Container properties
            set_orientation: resolve(&handle, "anyui_set_orientation"),
            set_columns: resolve(&handle, "anyui_set_columns"),
            set_row_height: resolve(&handle, "anyui_set_row_height"),
            set_column_widths: resolve(&handle, "anyui_set_column_widths"),
            // SplitView properties
            set_split_ratio: resolve(&handle, "anyui_set_split_ratio"),
            set_min_split: resolve(&handle, "anyui_set_min_split"),
            set_max_split: resolve(&handle, "anyui_set_max_split"),
            splitview_set_resizable: resolve(&handle, "anyui_splitview_set_resizable"),
            // Canvas
            canvas_set_pixel: resolve(&handle, "anyui_canvas_set_pixel"),
            canvas_clear: resolve(&handle, "anyui_canvas_clear"),
            canvas_fill_rect: resolve(&handle, "anyui_canvas_fill_rect"),
            canvas_draw_line: resolve(&handle, "anyui_canvas_draw_line"),
            canvas_draw_rect: resolve(&handle, "anyui_canvas_draw_rect"),
            canvas_draw_circle: resolve(&handle, "anyui_canvas_draw_circle"),
            canvas_fill_circle: resolve(&handle, "anyui_canvas_fill_circle"),
            canvas_get_buffer: resolve(&handle, "anyui_canvas_get_buffer"),
            draw_control: resolve_optional(&handle, "anyui_draw_control"),
            canvas_get_stride: resolve(&handle, "anyui_canvas_get_stride"),
            canvas_get_height: resolve(&handle, "anyui_canvas_get_height"),
            canvas_set_pixel_size: resolve_optional(&handle, "anyui_canvas_set_pixel_size"),
            // Canvas extensions
            canvas_set_interactive: resolve(&handle, "anyui_canvas_set_interactive"),
            canvas_get_mouse: resolve(&handle, "anyui_canvas_get_mouse"),
            canvas_get_wheel: resolve(&handle, "anyui_canvas_get_wheel"),
            canvas_fill_ellipse: resolve(&handle, "anyui_canvas_fill_ellipse"),
            canvas_draw_ellipse: resolve(&handle, "anyui_canvas_draw_ellipse"),
            canvas_flood_fill: resolve(&handle, "anyui_canvas_flood_fill"),
            canvas_draw_thick_line: resolve(&handle, "anyui_canvas_draw_thick_line"),
            canvas_get_pixel: resolve(&handle, "anyui_canvas_get_pixel"),
            canvas_copy_from: resolve(&handle, "anyui_canvas_copy_from"),
            canvas_update_rect: resolve(&handle, "anyui_canvas_update_rect"),
            canvas_copy_to: resolve(&handle, "anyui_canvas_copy_to"),
            canvas_draw_text: resolve(&handle, "anyui_canvas_draw_text"),
            // TextField-specific
            textfield_set_prefix: resolve(&handle, "anyui_textfield_set_prefix"),
            textfield_set_postfix: resolve(&handle, "anyui_textfield_set_postfix"),
            textfield_set_password: resolve(&handle, "anyui_textfield_set_password"),
            textfield_insert_char: resolve_optional(&handle, "anyui_textfield_insert_char"),
            radiobutton_set_pass_enter: resolve_optional(&handle, "anyui_radiobutton_set_pass_enter"),
            checkbox_set_pass_enter: resolve_optional(&handle, "anyui_checkbox_set_pass_enter"),
            textfield_set_capture_tab: resolve_optional(&handle, "anyui_textfield_set_capture_tab"),
            deferred_tab: resolve_optional(&handle, "anyui_deferred_tab"),
            textfield_set_placeholder: resolve(&handle, "anyui_textfield_set_placeholder"),
            textfield_select_all: resolve(&handle, "anyui_textfield_select_all"),
            textfield_set_read_only: resolve(&handle, "anyui_textfield_set_read_only"),
            textfield_set_cursor: resolve(&handle, "anyui_textfield_set_cursor"),
            textfield_get_cursor: resolve(&handle, "anyui_textfield_get_cursor"),
            textfield_set_selection: resolve(&handle, "anyui_textfield_set_selection"),
            textfield_get_selection: resolve(&handle, "anyui_textfield_get_selection"),
            textfield_wrap_lines: resolve_optional(&handle, "anyui_textfield_wrap_lines"),
            textfield_set_max_length: resolve(&handle, "anyui_textfield_set_max_length"),
            textfield_set_progress: resolve_optional(&handle, "anyui_textfield_set_progress"),
            textarea_set_read_only: resolve(&handle, "anyui_textarea_set_read_only"),
            textarea_select_all: resolve(&handle, "anyui_textarea_select_all"),
            textarea_set_cursor: resolve(&handle, "anyui_textarea_set_cursor"),
            textarea_get_cursor: resolve(&handle, "anyui_textarea_get_cursor"),
            textarea_set_selection: resolve(&handle, "anyui_textarea_set_selection"),
            textarea_get_selection: resolve(&handle, "anyui_textarea_get_selection"),
            textarea_set_max_length: resolve(&handle, "anyui_textarea_set_max_length"),
            richtext_set_text: resolve(&handle, "anyui_richtext_set_text"),
            richtext_set_html: resolve(&handle, "anyui_richtext_set_html"),
            richtext_get_html: resolve(&handle, "anyui_richtext_get_html"),
            richtext_get_text: resolve(&handle, "anyui_richtext_get_text"),
            richtext_insert_text: resolve(&handle, "anyui_richtext_insert_text"),
            richtext_set_prop: resolve(&handle, "anyui_richtext_set_prop"),
            richtext_get_prop: resolve(&handle, "anyui_richtext_get_prop"),
            richtext_set_link: resolve(&handle, "anyui_richtext_set_link"),
            richtext_get_link: resolve(&handle, "anyui_richtext_get_link"),
            richtext_edit: resolve(&handle, "anyui_richtext_edit"),
            richtext_set_read_only: resolve(&handle, "anyui_richtext_set_read_only"),
            richtext_move_caret: resolve(&handle, "anyui_richtext_move_caret"),
            richtext_char_count: resolve(&handle, "anyui_richtext_char_count"),
            richtext_set_signature: resolve(&handle, "anyui_richtext_set_signature"),
            richtext_has_signature: resolve(&handle, "anyui_richtext_has_signature"),
            richtext_get_html_embedded: resolve(&handle, "anyui_richtext_get_html_embedded"),
            richtext_insert_image: resolve(&handle, "anyui_richtext_insert_image"),
            richtext_add_resource: resolve(&handle, "anyui_richtext_add_resource"),
            richtext_image_count: resolve(&handle, "anyui_richtext_image_count"),
            richtext_image_info: resolve(&handle, "anyui_richtext_image_info"),
            richtext_find: resolve(&handle, "anyui_richtext_find"),
            richtext_count: resolve(&handle, "anyui_richtext_count"),
            richtext_set_rtf: resolve(&handle, "anyui_richtext_set_rtf"),
            richtext_get_rtf: resolve(&handle, "anyui_richtext_get_rtf"),
            richtext_set_lines: resolve(&handle, "anyui_richtext_set_lines"),
            richtext_get_lines: resolve(&handle, "anyui_richtext_get_lines"),
            richtext_get_selected: resolve(&handle, "anyui_richtext_get_selected"),
            richtext_set_font_name: resolve(&handle, "anyui_richtext_set_font_name"),
            richtext_get_font_name: resolve(&handle, "anyui_richtext_get_font_name"),
            richtext_insert_table: resolve(&handle, "anyui_richtext_insert_table"),
            richtext_pages: resolve(&handle, "anyui_richtext_pages"),
            richtext_replace: resolve(&handle, "anyui_richtext_replace"),
            // AutoCompleteTextField
            autocomplete_set_suggestions: resolve(&handle, "anyui_autocomplete_set_suggestions"),
            // ComboBox
            combobox_set_items: resolve(&handle, "anyui_combobox_set_items"),
            combobox_set_placeholder: resolve(&handle, "anyui_combobox_set_placeholder"),
            combobox_set_editable: resolve(&handle, "anyui_combobox_set_editable"),
            combobox_set_pass_enter: resolve_optional(&handle, "anyui_combobox_set_pass_enter"),
            combobox_get_editable: resolve(&handle, "anyui_combobox_get_editable"),
            combobox_set_selected_index: resolve(&handle, "anyui_combobox_set_selected_index"),
            combobox_get_selected_index: resolve(&handle, "anyui_combobox_get_selected_index"),
            // Marshal (cross-thread)
            marshal_set_text: resolve(&handle, "anyui_marshal_set_text"),
            marshal_set_color: resolve(&handle, "anyui_marshal_set_color"),
            marshal_set_state: resolve(&handle, "anyui_marshal_set_state"),
            marshal_set_visible: resolve(&handle, "anyui_marshal_set_visible"),
            marshal_set_position: resolve(&handle, "anyui_marshal_set_position"),
            marshal_set_size: resolve(&handle, "anyui_marshal_set_size"),
            marshal_dispatch: resolve(&handle, "anyui_marshal_dispatch"),
            // Context menu
            set_context_menu: resolve(&handle, "anyui_set_context_menu"),
            set_draggable: resolve(&handle, "anyui_set_draggable"),
            set_drop_target: resolve(&handle, "anyui_set_drop_target"),
            drag_is_active: resolve(&handle, "anyui_drag_is_active"),
            drag_get_source: resolve(&handle, "anyui_drag_get_source"),
            drag_get_target: resolve(&handle, "anyui_drag_get_target"),
            drag_set_text: resolve(&handle, "anyui_drag_set_text"),
            drag_get_text: resolve(&handle, "anyui_drag_get_text"),
            set_drop_formats: resolve(&handle, "anyui_set_drop_formats"),
            drag_begin: resolve(&handle, "anyui_drag_begin"),
            drag_set_payload: resolve(&handle, "anyui_drag_set_payload"),
            drag_set_image: resolve(&handle, "anyui_drag_set_image"),
            drag_get_payload: resolve(&handle, "anyui_drag_get_payload"),
            drag_get_format: resolve(&handle, "anyui_drag_get_format"),
            drag_get_allowed_effects: resolve(&handle, "anyui_drag_get_allowed_effects"),
            drag_accept: resolve(&handle, "anyui_drag_accept"),
            drag_reject: resolve(&handle, "anyui_drag_reject"),
            drag_get_effect: resolve(&handle, "anyui_drag_get_effect"),
            drag_get_pos: resolve(&handle, "anyui_drag_get_pos"),
            open_popup: resolve(&handle, "anyui_open_popup"),
            open_popup_at: resolve_optional(&handle, "anyui_open_popup_at"),
            // Tooltip
            set_tooltip: resolve(&handle, "anyui_set_tooltip"),
            // MessageBox
            message_box: resolve(&handle, "anyui_message_box"),
            // IconButton
            iconbutton_set_pixels: resolve(&handle, "anyui_iconbutton_set_pixels"),
            iconbutton_set_flat: resolve(&handle, "anyui_iconbutton_set_flat"),
            // ImageView
            imageview_set_pixels: resolve(&handle, "anyui_imageview_set_pixels"),
            imageview_set_scale_mode: resolve(&handle, "anyui_imageview_set_scale_mode"),
            imageview_get_image_size: resolve(&handle, "anyui_imageview_get_image_size"),
            imageview_clear: resolve(&handle, "anyui_imageview_clear"),
            // DataGrid
            datagrid_set_columns: resolve(&handle, "anyui_datagrid_set_columns"),
            datagrid_get_column_count: resolve(&handle, "anyui_datagrid_get_column_count"),
            datagrid_set_column_width: resolve(&handle, "anyui_datagrid_set_column_width"),
            datagrid_get_column_width: resolve(&handle, "anyui_datagrid_get_column_width"),
            datagrid_get_display_column: resolve(&handle, "anyui_datagrid_get_display_column"),
            datagrid_set_column_sort_type: resolve(&handle, "anyui_datagrid_set_column_sort_type"),
            datagrid_set_data: resolve(&handle, "anyui_datagrid_set_data"),
            datagrid_set_cell: resolve(&handle, "anyui_datagrid_set_cell"),
            datagrid_get_cell: resolve(&handle, "anyui_datagrid_get_cell"),
            datagrid_set_cell_colors: resolve(&handle, "anyui_datagrid_set_cell_colors"),
            datagrid_set_cell_bg_colors: resolve(&handle, "anyui_datagrid_set_cell_bg_colors"),
            datagrid_set_row_count: resolve(&handle, "anyui_datagrid_set_row_count"),
            datagrid_get_row_count: resolve(&handle, "anyui_datagrid_get_row_count"),
            datagrid_set_selection_mode: resolve(&handle, "anyui_datagrid_set_selection_mode"),
            datagrid_set_editable_columns: resolve(&handle, "anyui_datagrid_set_editable_columns"),
            datagrid_set_cell_marks: resolve(&handle, "anyui_datagrid_set_cell_marks"),
            datagrid_edit_cell: resolve(&handle, "anyui_datagrid_edit_cell"),
            datagrid_is_editing: resolve(&handle, "anyui_datagrid_is_editing"),
            datagrid_set_row_editor_kinds: resolve(&handle, "anyui_datagrid_set_row_editor_kinds"),
            datagrid_set_row_editor_options: resolve(
                &handle,
                "anyui_datagrid_set_row_editor_options",
            ),
            datagrid_get_selected_row: resolve(&handle, "anyui_datagrid_get_selected_row"),
            datagrid_set_selected_row: resolve(&handle, "anyui_datagrid_set_selected_row"),
            datagrid_is_row_selected: resolve(&handle, "anyui_datagrid_is_row_selected"),
            datagrid_sort: resolve(&handle, "anyui_datagrid_sort"),
            datagrid_set_row_height: resolve(&handle, "anyui_datagrid_set_row_height"),
            datagrid_set_header_height: resolve(&handle, "anyui_datagrid_set_header_height"),
            datagrid_set_char_colors: resolve(&handle, "anyui_datagrid_set_char_colors"),
            datagrid_set_cell_icon: resolve(&handle, "anyui_datagrid_set_cell_icon"),
            datagrid_set_minimap: resolve(&handle, "anyui_datagrid_set_minimap"),
            datagrid_set_row_indents: resolve(&handle, "anyui_datagrid_set_row_indents"),
            datagrid_set_manual_sort: resolve_optional(&handle, "anyui_datagrid_set_manual_sort"),
            datagrid_get_sort: resolve_optional(&handle, "anyui_datagrid_get_sort"),
            datagrid_set_disclosure: resolve_optional(&handle, "anyui_datagrid_set_disclosure"),
            textarea_keep_selection: resolve_optional(&handle, "anyui_textarea_keep_selection"),
            iconbutton_set_centered: resolve_optional(&handle, "anyui_iconbutton_set_centered"),
            iconbutton_set_symbol: resolve_optional(&handle, "anyui_iconbutton_set_symbol"),
            segmented_set_icon: resolve_optional(&handle, "anyui_segmented_set_icon"),
            timeline_set_data: resolve_optional(&handle, "anyui_timeline_set_data"),
            timeline_set_head: resolve_optional(&handle, "anyui_timeline_set_head"),
            timeline_show: resolve_optional(&handle, "anyui_timeline_show"),
            set_appearance: resolve_optional(&handle, "anyui_set_appearance"),
            timeline_get: resolve_optional(&handle, "anyui_timeline_get"),
            datagrid_take_toggled: resolve_optional(&handle, "anyui_datagrid_take_toggled"),
            datagrid_remap_selection: resolve_optional(&handle, "anyui_datagrid_remap_selection"),
            datagrid_set_row_selected: resolve_optional(&handle, "anyui_datagrid_set_row_selected"),
            datagrid_set_indent_column: resolve(&handle, "anyui_datagrid_set_indent_column"),
            datagrid_get_click_col: resolve(&handle, "anyui_datagrid_get_click_col"),
            datagrid_set_connectors: resolve(&handle, "anyui_datagrid_set_connectors"),
            datagrid_set_connector_column: resolve(&handle, "anyui_datagrid_set_connector_column"),
            // TextEditor
            texteditor_set_text: resolve(&handle, "anyui_texteditor_set_text"),
            texteditor_get_text: resolve(&handle, "anyui_texteditor_get_text"),
            texteditor_set_syntax: resolve(&handle, "anyui_texteditor_set_syntax"),
            texteditor_set_cursor: resolve(&handle, "anyui_texteditor_set_cursor"),
            texteditor_get_cursor: resolve(&handle, "anyui_texteditor_get_cursor"),
            texteditor_set_line_height: resolve(&handle, "anyui_texteditor_set_line_height"),
            texteditor_set_tab_width: resolve(&handle, "anyui_texteditor_set_tab_width"),
            texteditor_set_show_line_numbers: resolve(
                &handle,
                "anyui_texteditor_set_show_line_numbers",
            ),
            texteditor_set_font: resolve(&handle, "anyui_texteditor_set_font"),
            texteditor_insert_text: resolve(&handle, "anyui_texteditor_insert_text"),
            texteditor_get_line_count: resolve(&handle, "anyui_texteditor_get_line_count"),
            texteditor_copy: resolve(&handle, "anyui_texteditor_copy"),
            texteditor_cut: resolve(&handle, "anyui_texteditor_cut"),
            texteditor_paste: resolve(&handle, "anyui_texteditor_paste"),
            texteditor_select_all: resolve(&handle, "anyui_texteditor_select_all"),
            texteditor_highlight_line: resolve(&handle, "anyui_texteditor_highlight_line"),
            texteditor_set_line_colors: resolve(&handle, "anyui_texteditor_set_line_colors"),
            texteditor_set_palette: resolve(&handle, "anyui_texteditor_set_palette"),
            texteditor_clear_highlights: resolve(&handle, "anyui_texteditor_clear_highlights"),
            texteditor_add_diagnostic: resolve(&handle, "anyui_texteditor_add_diagnostic"),
            texteditor_clear_diagnostics: resolve(&handle, "anyui_texteditor_clear_diagnostics"),
            texteditor_set_read_only: resolve(&handle, "anyui_texteditor_set_read_only"),
            texteditor_ensure_line_visible: resolve(
                &handle,
                "anyui_texteditor_ensure_line_visible",
            ),
            texteditor_toggle_fold_at_cursor: resolve_optional(
                &handle,
                "anyui_texteditor_toggle_fold_at_cursor",
            ),
            texteditor_set_suggesting: resolve_optional(
                &handle,
                "anyui_texteditor_set_suggesting",
            ),
            texteditor_get_caret_position: resolve_optional(
                &handle,
                "anyui_texteditor_get_caret_position",
            ),
            texteditor_get_hovered: resolve_optional(&handle, "anyui_texteditor_get_hovered"),
            texteditor_set_find: resolve_optional(&handle, "anyui_texteditor_set_find"),
            texteditor_find: resolve_optional(&handle, "anyui_texteditor_find"),
            texteditor_replace_found: resolve_optional(&handle, "anyui_texteditor_replace_found"),
            texteditor_edit_lines: resolve_optional(&handle, "anyui_texteditor_edit_lines"),
            texteditor_undo: resolve_optional(&handle, "anyui_texteditor_undo"),
            texteditor_set_changes: resolve_optional(&handle, "anyui_texteditor_set_changes"),
            texteditor_fold_all: resolve_optional(&handle, "anyui_texteditor_fold_all"),
            texteditor_selection: resolve_optional(&handle, "anyui_texteditor_selection"),
            texteditor_set_option: resolve_optional(&handle, "anyui_texteditor_set_option"),
            texteditor_set_names: resolve_optional(&handle, "anyui_texteditor_set_names"),
            texteditor_add_carets: resolve_optional(&handle, "anyui_texteditor_add_carets"),
            texteditor_follow_text: resolve_optional(&handle, "anyui_texteditor_follow_text"),
            texteditor_get_length: resolve_optional(&handle, "anyui_texteditor_get_length"),
            texteditor_get_line: resolve_optional(&handle, "anyui_texteditor_get_line"),
            texteditor_insert_with_stops: resolve_optional(&handle, "anyui_texteditor_insert_with_stops"),
            texteditor_next_stop: resolve_optional(&handle, "anyui_texteditor_next_stop"),
            texteditor_set_app_keys: resolve_optional(&handle, "anyui_texteditor_set_app_keys"),
            texteditor_set_notes_clickable: resolve_optional(&handle, "anyui_texteditor_set_notes_clickable"),
            texteditor_take_clicked_note: resolve_optional(&handle, "anyui_texteditor_take_clicked_note"),
            texteditor_set_hints: resolve_optional(&handle, "anyui_texteditor_set_hints"),
            texteditor_set_notes: resolve_optional(&handle, "anyui_texteditor_set_notes"),
            texteditor_get_selected_text: resolve_optional(
                &handle,
                "anyui_texteditor_get_selected_text",
            ),
            texteditor_replace_range: resolve_optional(
                &handle,
                "anyui_texteditor_replace_range",
            ),
            texteditor_set_marks: resolve_optional(&handle, "anyui_texteditor_set_marks"),
            texteditor_take_clicked_mark: resolve_optional(
                &handle,
                "anyui_texteditor_take_clicked_mark",
            ),
            // TreeView
            treeview_add_node: resolve(&handle, "anyui_treeview_add_node"),
            treeview_remove_node: resolve(&handle, "anyui_treeview_remove_node"),
            treeview_set_node_text: resolve(&handle, "anyui_treeview_set_node_text"),
            treeview_set_node_icon: resolve(&handle, "anyui_treeview_set_node_icon"),
            treeview_set_node_style: resolve(&handle, "anyui_treeview_set_node_style"),
            treeview_set_node_text_color: resolve(&handle, "anyui_treeview_set_node_text_color"),
            treeview_set_expanded: resolve(&handle, "anyui_treeview_set_expanded"),
            treeview_get_expanded: resolve(&handle, "anyui_treeview_get_expanded"),
            treeview_get_selected: resolve(&handle, "anyui_treeview_get_selected"),
            treeview_drop_node: resolve_optional(&handle, "anyui_treeview_drop_node"),
            treeview_get_hovered: resolve(&handle, "anyui_treeview_get_hovered"),
            treeview_set_selected: resolve(&handle, "anyui_treeview_set_selected"),
            treeview_clear: resolve(&handle, "anyui_treeview_clear"),
            treeview_get_scroll: resolve_optional(&handle, "anyui_treeview_get_scroll"),
            treeview_set_scroll: resolve_optional(&handle, "anyui_treeview_set_scroll"),
            treeview_set_node_menu: resolve_optional(&handle, "anyui_treeview_set_node_menu"),
            treeview_get_node_count: resolve(&handle, "anyui_treeview_get_node_count"),
            treeview_set_indent_width: resolve(&handle, "anyui_treeview_set_indent_width"),
            treeview_set_row_height: resolve(&handle, "anyui_treeview_set_row_height"),
            // Timer
            set_timer_fn: resolve(&handle, "anyui_set_timer"),
            kill_timer_fn: resolve(&handle, "anyui_kill_timer"),
            // File dialogs
            open_folder_fn: resolve(&handle, "anyui_open_folder"),
            open_file_fn: resolve(&handle, "anyui_open_file"),
            file_panel: resolve_optional(&handle, "anyui_file_panel"),
            file_panel_cancel: resolve_optional(&handle, "anyui_file_panel_cancel"),
            file_with_title_fn: resolve_optional(&handle, "anyui_file_with_title"),
            save_file_fn: resolve(&handle, "anyui_save_file"),
            create_folder_fn: resolve(&handle, "anyui_create_folder"),
            // Blur-behind
            set_glass: resolve_optional(&handle, "anyui_set_glass"),
            set_blur_behind: resolve(&handle, "anyui_set_blur_behind"),
            // Focus management
            set_focus: resolve(&handle, "anyui_set_focus"),
            has_focus: resolve(&handle, "anyui_has_focus"),
            bring_to_front: resolve(&handle, "anyui_bring_to_front"),
            move_behind: resolve(&handle, "anyui_move_behind"),
            set_tab_index: resolve(&handle, "anyui_set_tab_index"),
            // Screen size
            screen_size: resolve(&handle, "anyui_screen_size"),
            // Notifications
            show_notification: resolve(&handle, "anyui_show_notification"),
            show_notification_numbered: resolve(&handle, "anyui_show_notification_numbered"),
            // Theme
            set_theme: resolve(&handle, "anyui_set_theme"),
            get_theme: resolve(&handle, "anyui_get_theme"),
            get_theme_colors_ptr: resolve(&handle, "anyui_get_theme_colors_ptr"),
            apply_accent_style: resolve(&handle, "anyui_apply_accent_style"),
            // Font smoothing
            set_font_smoothing: resolve(&handle, "anyui_set_font_smoothing"),
            get_font_smoothing: resolve(&handle, "anyui_get_font_smoothing"),
            // DPI scale factor
            set_scale_factor: resolve(&handle, "anyui_set_scale_factor"),
            get_scale_factor: resolve(&handle, "anyui_get_scale_factor"),
            // Window title
            begin_transition: resolve_optional(&handle, "anyui_begin_transition"),
            splitview_set_first_size: resolve_optional(&handle, "anyui_splitview_set_first_size"),
            set_window_clip: resolve_optional(&handle, "anyui_set_window_clip"),
            set_title_actions: resolve_optional(&handle, "anyui_set_title_actions"),
            set_title: resolve(&handle, "anyui_set_title"),
            // Key event info
            get_key_info: resolve(&handle, "anyui_get_key_info"),
            // Clipboard
            clipboard_set: resolve(&handle, "anyui_clipboard_set"),
            clipboard_get: resolve(&handle, "anyui_clipboard_get"),
            clipboard_set_html: resolve(&handle, "anyui_clipboard_set_html"),
            clipboard_get_html: resolve(&handle, "anyui_clipboard_get_html"),
            clipboard_sequence: resolve_optional(&handle, "anyui_clipboard_sequence"),
            clipboard_set_uri_list: resolve_optional(&handle, "anyui_clipboard_set_uri_list"),
            clipboard_get_uri_list: resolve_optional(&handle, "anyui_clipboard_get_uri_list"),
            clipboard_set_secret: resolve(&handle, "anyui_clipboard_set_secret"),
            clipboard_get_marked: resolve(&handle, "anyui_clipboard_get_marked"),
            // Size/Position query
            get_size: resolve(&handle, "anyui_get_size"),
            get_position: resolve(&handle, "anyui_get_position"),
            get_abs_position: resolve(&handle, "anyui_get_abs_position"),
            scrollview_get_offsets: resolve(&handle, "anyui_scrollview_get_offsets"),
            scrollview_set_offsets: resolve(&handle, "anyui_scrollview_set_offsets"),
            // DataGrid scroll
            datagrid_get_scroll_offset: resolve(&handle, "anyui_datagrid_get_scroll_offset"),
            datagrid_set_scroll_offset: resolve(&handle, "anyui_datagrid_set_scroll_offset"),
            measure_text_fn: resolve(&handle, "anyui_measure_text"),
            get_compositor_channel_fn: resolve(&handle, "anyui_get_compositor_channel"),
            on_window_opened_fn: resolve(&handle, "anyui_on_window_opened"),
            on_window_closed_fn: resolve(&handle, "anyui_on_window_closed"),
            on_window_list_fn: resolve(&handle, "anyui_on_window_list"),
            request_window_list_fn: resolve(&handle, "anyui_request_window_list"),
            get_window_list_buffer_fn: resolve(&handle, "anyui_get_window_list_buffer"),
            focus_by_tid_fn: resolve(&handle, "anyui_focus_by_tid"),
            // Modal dialog API
            set_modal: resolve(&handle, "anyui_set_modal"),
            clear_modal: resolve(&handle, "anyui_clear_modal"),
            keep_above: resolve_optional(&handle, "anyui_keep_above"),
            block_owners_only: resolve_optional(&handle, "anyui_block_owners_only"),
            set_maximized: resolve_optional(&handle, "anyui_set_maximized"),
            // Tray icon
            add_status_icon_fn: resolve(&handle, "anyui_add_status_icon"),
            remove_status_icon_fn: resolve(&handle, "anyui_remove_status_icon"),
            on_tray_click_fn: resolve(&handle, "anyui_on_tray_click"),
            on_tray_menu: resolve_optional(&handle, "anyui_on_tray_menu"),
            open_tray_menu: resolve_optional(&handle, "anyui_open_tray_menu"),
            // Menu bar
            set_menu_fn: resolve(&handle, "anyui_set_menu"),
            update_menu_item_fn: resolve(&handle, "anyui_update_menu_item"),
            on_menu_item_fn: resolve(&handle, "anyui_on_menu_item"),
            tabbar_set_pinned: resolve_optional(&handle, "anyui_tabbar_set_pinned"),
            tabbar_set_busy: resolve_optional(&handle, "anyui_tabbar_set_busy"),
            tile_grid_set_options: resolve_optional(&handle, "anyui_tile_grid_set_options"),
            tile_grid_set_picture: resolve_optional(&handle, "anyui_tile_grid_set_picture"),
            tile_grid_full_height: resolve_optional(&handle, "anyui_tile_grid_full_height"),
            tile_grid_take_move: resolve_optional(&handle, "anyui_tile_grid_take_move"),
            tabbar_get_pressed: resolve_optional(&handle, "anyui_tabbar_get_pressed"),
            tabbar_show_plus: resolve(&handle, "anyui_tabbar_show_plus"),
            tabbar_set_tab_icon: resolve(&handle, "anyui_tabbar_set_tab_icon"),
            _handle: handle,
        };
        if (lib.init)() == 0 {
            return false;
        }
        LIB = Some(lib);
    }

    true
}

/// Shut down libanyui and destroy all windows.
pub fn shutdown() {
    (lib().shutdown)();
}

/// Run the event loop. Blocks until all windows are closed or `quit()` is called.
pub fn run() {
    (lib().run_fn)();
}

/// Process one frame. Returns true if windows remain open.
pub fn run_once() -> bool {
    (lib().run_once_fn)() != 0
}

/// Signal the event loop to exit.
pub fn quit() {
    (lib().quit_fn)();
}

/// Measure text dimensions using the font engine.
/// Returns (width, height) in pixels.
/// `font_id`: 0 = normal, 1 = bold.
pub fn measure_text(text: &str, font_id: u16, font_size: u16) -> (u32, u32) {
    let packed = (lib().measure_text_fn)(text.as_ptr(), text.len() as u32, font_id, font_size);
    ((packed >> 32) as u32, packed as u32)
}

/// Get the compositor event channel ID for direct IPC commands.
pub fn get_compositor_channel() -> u32 {
    (lib().get_compositor_channel_fn)()
}

/// Register a callback for when any window is opened.
/// Callback receives (app_tid, 0x0060, userdata).
pub fn on_window_opened(mut f: impl FnMut(u32) + 'static) {
    let (thunk, ud) = events::register(move |id, _| f(id));
    (lib().on_window_opened_fn)(thunk, ud);
}

/// Register a callback for when an app's last window is closed.
/// Callback receives (app_tid, 0x0061, userdata).
pub fn on_window_closed(mut f: impl FnMut(u32) + 'static) {
    let (thunk, ud) = events::register(move |id, _| f(id));
    (lib().on_window_closed_fn)(thunk, ud);
}

/// Register a callback for the window list response.
/// Callback receives the total number of window TIDs.
/// Use `get_window_list_buffer()` inside the callback to read the TIDs.
pub fn on_window_list(mut f: impl FnMut(u32) + 'static) {
    let (thunk, ud) = events::register(move |count, _| f(count));
    (lib().on_window_list_fn)(thunk, ud);
}

/// Request the compositor to send the list of all window owner TIDs.
/// The response arrives asynchronously via the `on_window_list` callback.
pub fn request_window_list() {
    (lib().request_window_list_fn)();
}

/// Read the window list buffer (valid only inside the `on_window_list` callback).
/// Returns a slice of owner TIDs for all currently open windows.
pub fn get_window_list_buffer() -> &'static [u32] {
    let mut count: u32 = 0;
    let ptr = (lib().get_window_list_buffer_fn)(&mut count);
    if ptr.is_null() || count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, count as usize) }
    }
}

/// Focus the window belonging to a specific task ID via compositor IPC.
pub fn focus_by_tid(tid: u32) {
    (lib().focus_by_tid_fn)(tid);
}

/// Change the Dock entry of a single-window host after a guest visibility change.
/// Ordinary minimization leaves the entry available for restoring the window.
pub fn set_task_visibility(tid: u32, visible: bool) {
    if tid == anyos_std::process::getpid() {
        let cmd = [0x103C, tid, visible as u32, 0, 0];
        anyos_std::ipc::evt_chan_emit(get_compositor_channel(), &cmd);
    }
}

// ══════════════════════════════════════════════════════════════════════
//  Widget trait — implemented by all control types
// ══════════════════════════════════════════════════════════════════════

/// Base trait for all UI controls. Provides the control's unique ID.
pub trait Widget {
    fn id(&self) -> u32;
}

// ══════════════════════════════════════════════════════════════════════
//  Control — base type with common properties
// ══════════════════════════════════════════════════════════════════════

/// Base control handle. All typed controls Deref to this.
///
/// Provides common properties: position, size, visibility, color, state,
/// layout (padding, margin, dock), text styling, and event callbacks.
#[derive(Clone, Copy)]
pub struct Control {
    id: u32,
}

impl Widget for Control {
    fn id(&self) -> u32 {
        self.id
    }
}

impl Control {
    /// Wrap a raw control ID.
    pub fn from_id(id: u32) -> Self {
        Self { id }
    }

    /// Reserve Tab and Shift+Tab of a text or date field for its key handler. A
    /// date field moves between its parts first. Off by default.
    /// Without an on_key_down handler, normal focus traversal still applies.
    /// Returns false if the library lacks this option or the field is gone.
    pub fn set_capture_tab(&self, enabled: bool) -> bool {
        lib().textfield_set_capture_tab.is_some_and(|set| set(self.id, enabled as u32) != 0)
    }

    /// Create a control of a kind that is known only at run time, such as one
    /// that another program describes. It has no parent yet.
    pub fn create(kind: u32, text: &str) -> Self {
        Self { id: (lib().create_control)(kind, text.as_ptr(), text.len() as u32) }
    }

    /// Call the closure with the ID of the control for each event of a type.
    pub fn on_event(&self, event_type: u32, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_event_raw(event_type, thunk, ud);
    }

    // ── Position / Size ──

    pub fn set_position(&self, x: i32, y: i32) {
        (lib().set_position)(self.id, x, y);
    }

    pub fn set_size(&self, w: u32, h: u32) {
        (lib().set_size)(self.id, w, h);
    }

    pub fn get_size(&self) -> (u32, u32) {
        let mut w: u32 = 0;
        let mut h: u32 = 0;
        (lib().get_size)(self.id, &mut w, &mut h);
        (w, h)
    }

    pub fn get_position(&self) -> (i32, i32) {
        let mut x: i32 = 0;
        let mut y: i32 = 0;
        (lib().get_position)(self.id, &mut x, &mut y);
        (x, y)
    }

    pub fn get_abs_position(&self) -> (i32, i32) {
        let mut x: i32 = 0;
        let mut y: i32 = 0;
        (lib().get_abs_position)(self.id, &mut x, &mut y);
        (x, y)
    }

    // ── Visibility ──

    pub fn set_visible(&self, visible: bool) {
        (lib().set_visible)(self.id, visible as u32);
    }

    // ── Color ──

    pub fn set_color(&self, color: u32) {
        (lib().set_color)(self.id, color);
    }

    pub fn set_style(&self, key: u32, value: u32) {
        if let Some(set_style) = lib().set_style {
            set_style(self.id, key, value);
        }
    }

    /// Put a symbol in front of the text of a label or button. The text keeps
    /// its normal colour.
    pub fn set_mark(&self, mark: Mark) {
        self.set_style(STYLE_MARK, mark as u32);
    }

    // ── Text ──

    pub fn set_text(&self, text: &str) {
        (lib().set_text)(self.id, text.as_ptr(), text.len() as u32);
    }

    pub fn get_text(&self, buf: &mut [u8]) -> u32 {
        (lib().get_text)(self.id, buf.as_mut_ptr(), buf.len() as u32)
    }

    // ── Children ──

    /// Add a child control by ID (for dynamic container manipulation).
    pub fn add_child(&self, child_id: u32) {
        (lib().add_child)(self.id, child_id);
    }

    // ── State (numeric value: slider position, toggle on/off, etc.) ──

    pub fn set_state(&self, value: u32) {
        (lib().set_state)(self.id, value);
    }

    pub fn get_state(&self) -> u32 {
        (lib().get_state)(self.id)
    }

    // ── Layout properties ──

    pub fn set_padding(&self, left: i32, top: i32, right: i32, bottom: i32) {
        (lib().set_padding)(self.id, left, top, right, bottom);
    }

    pub fn set_margin(&self, left: i32, top: i32, right: i32, bottom: i32) {
        (lib().set_margin)(self.id, left, top, right, bottom);
    }

    pub fn set_dock(&self, dock_style: u32) {
        (lib().set_dock)(self.id, dock_style);
    }

    /// Keep the distance to these sides of the parent when it changes its
    /// size: `ANCHOR_LEFT | ANCHOR_RIGHT` grows with it, `ANCHOR_RIGHT` moves
    /// along, 0 stays in the middle. Give the parent its size before adding.
    pub fn set_anchor(&self, sides: u32) {
        (lib().set_anchor)(self.id, sides);
    }

    pub fn set_orientation(&self, orientation: u32) {
        (lib().set_orientation)(self.id, orientation);
    }

    /// Enable or disable the control. Disabled controls are non-interactive and dimmed.
    pub fn set_enabled(&self, enabled: bool) {
        (lib().set_disabled)(self.id, if enabled { 0 } else { 1 });
    }

    pub fn set_auto_size(&self, enabled: bool) {
        (lib().set_auto_size)(self.id, enabled as u32);
    }

    pub fn set_min_size(&self, min_w: u32, min_h: u32) {
        (lib().set_min_size)(self.id, min_w, min_h);
    }

    pub fn set_max_size(&self, max_w: u32, max_h: u32) {
        (lib().set_max_size)(self.id, max_w, max_h);
    }

    // ── Common editor/control-specific properties ──

    pub fn set_textfield_placeholder(&self, text: &str) {
        (lib().textfield_set_placeholder)(self.id, text.as_ptr(), text.len() as u32);
    }

    pub fn set_textfield_password_mode(&self, enabled: bool) {
        (lib().textfield_set_password)(self.id, enabled as u32);
    }

    pub fn set_textfield_read_only(&self, enabled: bool) {
        (lib().textfield_set_read_only)(self.id, enabled as u32);
    }

    pub fn textfield_select_all(&self) {
        (lib().textfield_select_all)(self.id);
    }

    pub fn set_textfield_cursor(&self, pos: u32) {
        (lib().textfield_set_cursor)(self.id, pos);
    }

    pub fn set_textfield_selection(&self, start: u32, end: u32) {
        (lib().textfield_set_selection)(self.id, start, end);
    }

    pub fn set_textfield_max_length(&self, max_len: u32) {
        (lib().textfield_set_max_length)(self.id, max_len);
    }

    pub fn set_textarea_read_only(&self, enabled: bool) {
        (lib().textarea_set_read_only)(self.id, enabled as u32);
    }

    pub fn textarea_select_all(&self) {
        (lib().textarea_select_all)(self.id);
    }

    pub fn set_textarea_cursor(&self, pos: u32) {
        (lib().textarea_set_cursor)(self.id, pos);
    }

    pub fn set_textarea_selection(&self, start: u32, end: u32) {
        (lib().textarea_set_selection)(self.id, start, end);
    }

    pub fn set_textarea_max_length(&self, max_len: u32) {
        (lib().textarea_set_max_length)(self.id, max_len);
    }

    pub fn set_autocomplete_suggestions(&self, items: &str) {
        (lib().autocomplete_set_suggestions)(self.id, items.as_ptr(), items.len() as u32);
    }

    pub fn set_combobox_items(&self, items: &str) {
        (lib().combobox_set_items)(self.id, items.as_ptr(), items.len() as u32);
    }

    pub fn set_combobox_placeholder(&self, text: &str) {
        (lib().combobox_set_placeholder)(self.id, text.as_ptr(), text.len() as u32);
    }

    pub fn set_combobox_editable(&self, editable: bool) {
        (lib().combobox_set_editable)(self.id, editable as u32);
    }

    pub fn set_combobox_selected_index(&self, index: Option<u32>) {
        (lib().combobox_set_selected_index)(self.id, index.unwrap_or(u32::MAX));
    }

    pub fn set_split_ratio(&self, ratio: u32) {
        (lib().set_split_ratio)(self.id, ratio);
    }

    pub fn set_scroll_offsets(&self, x: i32, y: i32) {
        (lib().scrollview_set_offsets)(self.id, x, y);
    }

    // ── Text styling ──

    pub fn set_font_size(&self, size: u32) {
        (lib().set_font_size)(self.id, size);
    }

    pub fn get_font_size(&self) -> u32 {
        (lib().get_font_size)(self.id)
    }

    pub fn set_font(&self, font_id: u32) {
        (lib().set_font)(self.id, font_id);
    }

    pub fn set_text_color(&self, color: u32) {
        (lib().set_text_color)(self.id, color);
    }

    /// Draw this control and everything on it for a background that does not
    /// follow the desktop: 0 = like the surroundings, 1 = dark, 2 = light.
    pub fn set_appearance(&self, scheme: u32) {
        if let Some(set) = lib().set_appearance {
            set(self.id, scheme);
        }
    }

    // ── Events / Callbacks (raw FFI) ──

    pub fn on_event_raw(&self, event_type: u32, cb: Callback, userdata: u64) {
        (lib().on_event_fn)(self.id, event_type, cb, userdata);
    }

    pub fn on_click_raw(&self, cb: Callback, userdata: u64) {
        (lib().on_click_fn)(self.id, cb, userdata);
    }

    pub fn on_change_raw(&self, cb: Callback, userdata: u64) {
        (lib().on_change_fn)(self.id, cb, userdata);
    }

    pub fn on_mouse_enter_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_MOUSE_ENTER, cb, userdata);
    }

    pub fn on_mouse_leave_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_MOUSE_LEAVE, cb, userdata);
    }

    /// Register a closure for mouse-enter (hover start).
    pub fn on_mouse_enter(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_mouse_enter_raw(thunk, ud);
    }

    /// Register a closure for mouse-leave (hover end).
    pub fn on_mouse_leave(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_mouse_leave_raw(thunk, ud);
    }

    pub fn on_double_click_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DOUBLE_CLICK, cb, userdata);
    }

    /// Register a closure for double-click events.
    pub fn on_double_click(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_double_click_raw(thunk, ud);
    }

    pub fn on_context_menu_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_CONTEXT_MENU, cb, userdata);
    }

    /// Register a closure for a right click on this control. An attached menu is
    /// already measured by then: change its items on mouse down instead.
    pub fn on_context_menu(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_context_menu_raw(thunk, ud);
    }

    pub fn on_focus_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_FOCUS, cb, userdata);
    }

    pub fn on_blur_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_BLUR, cb, userdata);
    }

    pub fn on_scroll_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_SCROLL, cb, userdata);
    }

    pub fn on_key_down_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_KEY, cb, userdata);
    }

    /// Register a typed key-down handler on this control.
    /// The closure receives a `KeyEvent` with keycode, char_code, and modifiers.
    /// Fires when this control consumes a key event (e.g. TextEditor handles Ctrl+C).
    pub fn on_key_down(&self, mut f: impl FnMut(&KeyEvent) + 'static) {
        let (thunk, ud) = events::register(move |_id, _| {
            let ke = get_key_info();
            f(&ke);
        });
        (lib().on_event_fn)(self.id, EVENT_KEY, thunk, ud);
    }

    pub fn on_mouse_down_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_MOUSE_DOWN, cb, userdata);
    }

    pub fn on_mouse_up_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_MOUSE_UP, cb, userdata);
    }

    pub fn on_drag_start_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DRAG_START, cb, userdata);
    }

    pub fn on_drag_enter_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DRAG_ENTER, cb, userdata);
    }

    pub fn on_drag_leave_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DRAG_LEAVE, cb, userdata);
    }

    pub fn on_drop_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DROP, cb, userdata);
    }

    pub fn on_drag_end_raw(&self, cb: Callback, userdata: u64) {
        self.on_event_raw(EVENT_DRAG_END, cb, userdata);
    }

    pub fn on_drag_start(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_drag_start_raw(thunk, ud);
    }

    pub fn on_drag_enter(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_drag_enter_raw(thunk, ud);
    }

    pub fn on_drag_leave(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_drag_leave_raw(thunk, ud);
    }

    pub fn on_drop(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_drop_raw(thunk, ud);
    }

    pub fn on_drag_end(&self, mut f: impl FnMut(u32) + 'static) {
        let (thunk, ud) = events::register(move |id, _| f(id));
        self.on_drag_end_raw(thunk, ud);
    }

    pub fn on_submit_raw(&self, cb: Callback, userdata: u64) {
        (lib().on_submit_fn)(self.id, cb, userdata);
    }

    // ── Context menu ──

    /// Attach a context menu to this control. Shown on right-click.
    pub fn set_context_menu(&self, menu: &impl Widget) {
        (lib().set_context_menu)(self.id, menu.id());
    }

    /// Allow this control to begin a drag session after a pointer drag gesture.
    pub fn set_draggable(&self, draggable: bool) {
        (lib().set_draggable)(self.id, draggable as u32);
    }

    /// Allow this control to receive drag enter/leave/drop callbacks.
    ///
    /// Newly enabled drop targets accept all payload formats by default;
    /// narrow with [`set_drop_formats`](Control::set_drop_formats).
    pub fn set_drop_target(&self, drop_target: bool) {
        (lib().set_drop_target)(self.id, drop_target as u32);
    }

    /// Restrict which payload formats this drop target accepts. Build
    /// `mask` with [`dnd_format_mask`] (OR several together for multiple
    /// formats) or pass [`DND_FORMAT_ACCEPT_ANY`] for the default.
    ///
    /// Non-matching drags never fire DRAG_ENTER/DROP on this control.
    pub fn set_drop_formats(&self, mask: u32) {
        (lib().set_drop_formats)(self.id, mask);
    }

    /// Open this control's context menu below the control (for left-click popups).
    pub fn open_popup(&self) {
        (lib().open_popup)(self.id);
    }

    /// Open this control's context menu at a place of its window. A negative
    /// place is that of the pointer.
    pub fn open_popup_at(&self, x: i32, y: i32) {
        match lib().open_popup_at {
            Some(open) => open(self.id, x, y),
            None => self.open_popup(),
        }
    }

    // ── Tooltip ──

    /// Set tooltip text for this control. Shown automatically on hover.
    /// Pass empty string to remove.
    pub fn set_tooltip(&self, text: &str) {
        let bytes = text.as_bytes();
        (lib().set_tooltip)(self.id, bytes.as_ptr(), bytes.len() as u32);
    }

    // ── Focus ──

    /// Enable soft wrapping, returning the visible line count. Enter still submits.
    pub fn textfield_wrap_lines(&self, max_lines:u32)->u32 {
        lib().textfield_wrap_lines.map_or(1, |wrap|wrap(self.id,max_lines))
    }

    /// Programmatically set keyboard focus to this control.
    pub fn focus(&self) {
        (lib().set_focus)(self.id);
    }

    /// Whether this control gets the keys of its window.
    pub fn has_focus(&self) -> bool {
        (lib().has_focus)(self.id) != 0
    }

    /// Set the tab focus order index. Controls with lower tab_index get focus
    /// first when Tab is pressed. The index is cascaded: parent tab_index sorts
    /// first, then child tab_index. Default is 0 (insertion order).
    pub fn set_tab_index(&self, index: u32) {
        (lib().set_tab_index)(self.id, index);
    }

    // ── Z-order ──

    /// Move this control to the end of its parent's child list (render on top).
    pub fn bring_to_front(&self) {
        (lib().bring_to_front)(self.id);
    }

    /// Move this control directly behind another one of the same parent.
    pub fn move_behind(&self, front: &Control) {
        (lib().move_behind)(self.id, front.id);
    }

    // ── Removal ──

    pub fn remove(&self) {
        (lib().remove_fn)(self.id);
    }
}

// ══════════════════════════════════════════════════════════════════════
//  Container — extends Control, adds generic add()
// ══════════════════════════════════════════════════════════════════════

/// A control that can contain child controls.
///
/// Inherits all `Control` methods via Deref. Adds `add()` to attach children.
#[derive(Clone, Copy)]
pub struct Container {
    ctrl: Control,
}

/// Set the text payload for the currently active drag session.
pub fn drag_set_text(text: &str) {
    let bytes = text.as_bytes();
    (lib().drag_set_text)(bytes.as_ptr(), bytes.len() as u32);
}

/// Get the text payload for the currently active drag session.
pub fn drag_get_text() -> alloc::string::String {
    let len = (lib().drag_get_text)(core::ptr::null_mut(), 0) as usize;
    if len == 0 {
        return alloc::string::String::new();
    }
    let mut buf = alloc::vec![0u8; len];
    let n = (lib().drag_get_text)(buf.as_mut_ptr(), buf.len() as u32) as usize;
    buf.truncate(core::cmp::min(n, buf.len()));
    alloc::string::String::from_utf8_lossy(&buf).into_owned()
}

/// Return true when a drag session is active.
pub fn drag_is_active() -> bool {
    (lib().drag_is_active)() != 0
}

/// Get the current drag source control ID, or 0 if no drag is active.
pub fn drag_source() -> u32 {
    (lib().drag_get_source)()
}

/// Get the current drag target control ID, or 0 if no target is active.
pub fn drag_target() -> u32 {
    (lib().drag_get_target)()
}

// ── Drag & Drop constants (mirror libanyui::dnd) ────────────────────────

pub const DND_FORMAT_NONE: u32 = 0;
pub const DND_FORMAT_TEXT: u32 = 1;
pub const DND_FORMAT_URI_LIST: u32 = 2;
pub const DND_FORMAT_FILES: u32 = 3;
pub const DND_FORMAT_CUSTOM: u32 = 0x1000;
pub const DND_FORMAT_ACCEPT_ANY: u32 = 0xFFFF_FFFF;

pub const DND_EFFECT_NONE: u32 = 0;
pub const DND_EFFECT_COPY: u32 = 1;
pub const DND_EFFECT_MOVE: u32 = 2;
pub const DND_EFFECT_LINK: u32 = 4;
pub const DND_EFFECT_ALL: u32 = DND_EFFECT_COPY | DND_EFFECT_MOVE | DND_EFFECT_LINK;

/// Build a format mask accepting a single format (convenience for
/// `Control::set_drop_formats`).
pub const fn dnd_format_mask(fmt: u32) -> u32 {
    if fmt == 0 {
        0
    } else {
        1u32 << (fmt & 31)
    }
}

/// Begin a drag from `control` now, while the left button is down on it. For
/// sources that decide themselves when a movement becomes a drag. Install the
/// payload right afterwards. The control gets EVENT_DRAG_END but no mouse-up;
/// `drag_effect()` tells then what the target did.
pub fn drag_begin(control: &impl Widget) -> bool {
    (lib().drag_begin)(control.id()) != 0
}

/// Install a typed payload on the currently active drag session. Call from
/// a DRAG_START callback on the source control. `allowed_effects` is a
/// bitmask of `DND_EFFECT_*` bits describing what the source permits; the
/// framework intersects this with the target's requested effects and the
/// modifier keys to pick the final effect.
pub fn drag_set_payload(format: u32, data: &[u8], allowed_effects: u32) {
    (lib().drag_set_payload)(format, data.as_ptr(), data.len() as u32, allowed_effects);
}

/// Read the current drag payload. Returns the raw bytes and the format.
/// Returns `(Vec::new(), DND_FORMAT_NONE)` when no drag is active.
pub fn drag_get_payload() -> (alloc::vec::Vec<u8>, u32) {
    let mut fmt: u32 = 0;
    let len = (lib().drag_get_payload)(core::ptr::null_mut(), 0, &mut fmt) as usize;
    if len == 0 {
        return (alloc::vec::Vec::new(), fmt);
    }
    let mut buf = alloc::vec![0u8; len];
    let n = (lib().drag_get_payload)(buf.as_mut_ptr(), buf.len() as u32, &mut fmt) as usize;
    buf.truncate(core::cmp::min(n, buf.len()));
    (buf, fmt)
}

/// Install a list of absolute filesystem paths as the drag payload (format
/// `DND_FORMAT_FILES`). Paths are stored NUL-separated, no trailing NUL.
/// Call from a DRAG_START callback on the source. Empty paths are skipped.
pub fn drag_set_files(paths: &[&str], allowed_effects: u32) {
    let mut buf: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    for (i, p) in paths.iter().filter(|p| !p.is_empty()).enumerate() {
        if i > 0 {
            buf.push(0);
        }
        buf.extend_from_slice(p.as_bytes());
    }
    drag_set_payload(DND_FORMAT_FILES, &buf, allowed_effects);
}

/// Attach a drag-image (ghost) to the active drag. `pixels` is `w * h`
/// ARGB8888 pixels (top-left origin). The hot-spot is the offset within
/// the image that should track the cursor — e.g. `(0, 0)` for "follow the
/// cursor's tip", or `(w/2, h/2)` for "centre the image on the cursor".
///
/// Must be called *after* `drag_set_payload` (which announces the drag to
/// the compositor). Replaces any previously-attached image. Max 1024×1024.
pub fn drag_set_image(pixels: &[u32], w: u32, h: u32, hot_x: i32, hot_y: i32) -> bool {
    if (w as usize) * (h as usize) > pixels.len() {
        return false;
    }
    (lib().drag_set_image)(pixels.as_ptr(), w, h, hot_x, hot_y) != 0
}

/// Decode a `DND_FORMAT_FILES` payload into a list of paths. Returns an
/// empty vec when the active drag is not a files-format drag.
pub fn drag_get_files() -> alloc::vec::Vec<alloc::string::String> {
    let (bytes, fmt) = drag_get_payload();
    if fmt != DND_FORMAT_FILES || bytes.is_empty() {
        return alloc::vec::Vec::new();
    }
    bytes
        .split(|&b| b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| alloc::string::String::from_utf8_lossy(s).into_owned())
        .collect()
}

/// Current drag payload format identifier.
pub fn drag_format() -> u32 {
    (lib().drag_get_format)()
}

/// Effect bits the source is willing to permit.
pub fn drag_allowed_effects() -> u32 {
    (lib().drag_get_allowed_effects)()
}

/// Drop-target opt-in. Call this from a DRAG_ENTER (or DRAG / over) callback
/// to accept the drop and negotiate an effect. Returns the effect that was
/// actually negotiated (0 = rejected).
pub fn drag_accept(requested_effects: u32) -> u32 {
    (lib().drag_accept)(requested_effects)
}

/// Reject the drop from a drop-target callback. Equivalent to "do not call
/// `drag_accept`" but explicit.
pub fn drag_reject() {
    (lib().drag_reject)();
}

/// Currently negotiated drop effect (0 while no target has accepted).
pub fn drag_effect() -> u32 {
    (lib().drag_get_effect)()
}

/// Current pointer position during an active drag (logical,
/// window-relative). Returns `None` when no drag is in progress.
pub fn drag_pos() -> Option<(i32, i32)> {
    let mut x: i32 = 0;
    let mut y: i32 = 0;
    if (lib().drag_get_pos)(&mut x, &mut y) != 0 {
        Some((x, y))
    } else {
        None
    }
}

/// Human-readable label for an effect bitmask. Mirrors
/// `libanyui::dnd::effect_label`.
pub fn drag_effect_label(effect: u32) -> &'static str {
    match effect {
        DND_EFFECT_COPY => "copy",
        DND_EFFECT_MOVE => "move",
        DND_EFFECT_LINK => "link",
        DND_EFFECT_NONE => "none",
        _ => "multi",
    }
}

impl Widget for Container {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl core::ops::Deref for Container {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Container {
    /// Attach a child widget to this container.
    pub fn add(&self, child: &impl Widget) {
        (lib().add_child)(self.ctrl.id, child.id());
    }

    /// Remove a specific child from this container and destroy it (including descendants).
    pub fn remove_child(&self, child: &impl Widget) {
        (lib().remove_child_fn)(self.ctrl.id, child.id());
    }

    /// Animate the next change of this area. Call it right before `clear` or
    /// before showing another page. False means the change appears at once,
    /// which is also the case when the user turned animations off.
    pub fn begin_transition(&self, kind: Transition) -> bool {
        lib().begin_transition.is_some_and(|begin| begin(self.ctrl.id, kind as u32, 320) != 0)
    }

    /// Remove and destroy ALL children of this container.
    /// The container itself is preserved.
    pub fn clear(&self) {
        (lib().clear_children_fn)(self.ctrl.id);
    }
}

// ══════════════════════════════════════════════════════════════════════
//  Macros for generating typed control structs
// ══════════════════════════════════════════════════════════════════════

/// How the contents of a container change, see `Container::begin_transition`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    Fade = 0,
    /// The next page comes in from the right.
    Forward = 1,
    /// The previous page comes back from the left.
    Back = 2,
}

/// Generate a leaf control (non-container). Derefs to Control.
macro_rules! leaf_control {
    ($name:ident, $kind:expr) => {
        #[derive(Clone, Copy)]
        pub struct $name {
            ctrl: Control,
        }

        impl Widget for $name {
            fn id(&self) -> u32 {
                self.ctrl.id
            }
        }

        impl core::ops::Deref for $name {
            type Target = Control;
            fn deref(&self) -> &Control {
                &self.ctrl
            }
        }
    };
}

/// Generate a container control. Derefs to Container (which Derefs to Control).
macro_rules! container_control {
    ($name:ident, $kind:expr) => {
        #[derive(Clone, Copy)]
        pub struct $name {
            container: Container,
        }

        impl Widget for $name {
            fn id(&self) -> u32 {
                self.container.ctrl.id
            }
        }

        impl core::ops::Deref for $name {
            type Target = Container;
            fn deref(&self) -> &Container {
                &self.container
            }
        }
    };
}

// ══════════════════════════════════════════════════════════════════════
//  Controls — each control type lives in its own file under controls/
// ══════════════════════════════════════════════════════════════════════

mod controls;
pub use controls::*;

// ══════════════════════════════════════════════════════════════════════
//  Marshal (cross-thread UI access)
// ══════════════════════════════════════════════════════════════════════

/// Set a control's text from a worker thread (deferred to UI thread).
pub fn marshal_set_text(id: u32, text: &str) {
    (lib().marshal_set_text)(id, text.as_ptr(), text.len() as u32);
}

/// Set a control's color from a worker thread.
pub fn marshal_set_color(id: u32, color: u32) {
    (lib().marshal_set_color)(id, color);
}

/// Set a control's state from a worker thread.
pub fn marshal_set_state(id: u32, value: u32) {
    (lib().marshal_set_state)(id, value);
}

/// Set a control's visibility from a worker thread.
pub fn marshal_set_visible(id: u32, visible: bool) {
    (lib().marshal_set_visible)(id, visible as u32);
}

/// Set a control's position from a worker thread.
pub fn marshal_set_position(id: u32, x: i32, y: i32) {
    (lib().marshal_set_position)(id, x, y);
}

/// Set a control's size from a worker thread.
pub fn marshal_set_size(id: u32, w: u32, h: u32) {
    (lib().marshal_set_size)(id, w, h);
}

/// Dispatch a callback to be executed on the UI thread.
pub fn marshal_dispatch(cb: extern "C" fn(u64), userdata: u64) {
    (lib().marshal_dispatch)(cb, userdata);
}

/// Draw a control that belongs to no window. `look` holds its value, the bits
/// 1 pressed, 2 disabled, 4 focused, 8 under the pointer, 16 on a dark and 32 on
/// a light background whatever the desktop has, and a colour or 0.
/// `size` is logical, `width` and `height` are the pixels. False with an older libanyui.
pub fn draw_control(kind: u32, look: [u32; 3], size: (u32, u32), text: &str, pixels: &mut [u32], width: u32, height: u32) -> bool {
    pixels.len() as u64 >= width as u64 * height as u64
        && lib().draw_control.is_some_and(|draw| {
            draw(kind, look[0], look[1], look[2], size.0, size.1, text.as_ptr(), text.len() as u32, pixels.as_mut_ptr(), width, height) != 0
        })
}

// ── Timer API ────────────────────────────────────────────────────────

/// Register a periodic timer that fires a closure on the UI thread.
/// Returns a timer ID that can be passed to `kill_timer()`.
pub fn set_timer(interval_ms: u32, mut f: impl FnMut() + 'static) -> u32 {
    let (thunk, ud) = events::register(move |_id, _event_type| {
        f();
    });
    set_timer_raw(interval_ms, thunk, ud)
}

/// Register a callback directly. Useful for short-lived animations which
/// repeatedly start and stop without allocating a new closure each time.
pub fn set_timer_raw(interval_ms: u32, cb: Callback, userdata: u64) -> u32 {
    (lib().set_timer_fn)(interval_ms, cb, userdata)
}

/// Remove a previously registered timer. No-op if the ID is invalid.
pub fn kill_timer(timer_id: u32) {
    (lib().kill_timer_fn)(timer_id);
}

// ── Blur-behind API ─────────────────────────────────────────────────

/// Enable or disable blur-behind on a window (frosted glass effect).
/// radius=0 disables, radius>0 enables with the given blur kernel radius.
pub fn set_blur_behind(window: &impl Widget, radius: u32) {
    (lib().set_blur_behind)(window.id(), radius);
}

/// Opt into the compositor's hardware lens. A zero width and height track
/// the whole window across resizes. Radius zero clears the request.
/// The normal tint and optional blur remain the independent fallback.
pub fn set_glass(window: &impl Widget, x: i32, y: i32, width: u32, height: u32, radius: u32) {
    if let Some(send) = lib().set_glass {
        if x < 0 || y < 0 || (x as u32 | y as u32 | width | height) > 0x3fff {
            send(window.id(), 0, 0);
            return;
        }
        let radius = radius.min(255);
        let xy = x as u32 | ((y as u32) << 14) | ((radius & 15) << 28);
        let wh = width | (height << 14) | ((radius >> 4) << 28);
        send(window.id(), xy, wh);
    }
}

// ── Screen size API ─────────────────────────────────────────────────

/// Get screen dimensions of the *primary* output.
///
/// On multi-monitor setups this returns only the primary's size — for
/// the full virtual desktop, walk [`Screen::list`] and union the rects.
pub fn screen_size() -> (u32, u32) {
    let mut w: u32 = 0;
    let mut h: u32 = 0;
    (lib().screen_size)(&mut w, &mut h);
    (w, h)
}

/// Usable primary desktop rectangle as (x, y, width, height), in logical
/// pixels. Excludes the visible menu bar and the resting, non-hidden dock.
/// On older compositors this falls back to the full primary screen.
pub fn work_area() -> (u32, u32, u32, u32) {
    let (w, h) = screen_size();
    anyos_std::display::primary_work_area(w, h).unwrap_or((0, 0, w, h))
}

// ── Multi-monitor screen API ────────────────────────────────────────

/// One display output (monitor) the compositor scans out to.
///
/// Each `Screen` lives at a rectangular position in the virtual desktop
/// (the union of all output rects). For a window dragged to a particular
/// output, [`Screen::for_window`] returns the screen whose rect contains
/// the window's titlebar centre.
///
/// Built on top of [`anyos_std::display`] which wraps `SYS_DISPLAY_LIST`.
/// No `is_compositor()` privilege needed — every app can enumerate
/// outputs to do per-screen layout, e.g. "fullscreen on the screen the
/// window is currently on".
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub id: u32,
    pub virtual_x: i32,
    pub virtual_y: i32,
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub primary: bool,
    pub physical_mm: (u16, u16),
    pub edid_hash: u64,
    /// HiDPI scale factor in percent (100 = 1.0x, 200 = 2.0x). Apps
    /// multiply font sizes / padding / icon sizes by `scale_percent /
    /// 100` to render at the right physical size on HiDPI panels.
    /// Heuristic default is 200% on outputs at least 2560 px wide,
    /// 100% otherwise; user-configurable via `display.conf` once
    /// displayd's persistence layer lands.
    pub scale_percent: u16,
}

impl Screen {
    /// Right edge in virtual coordinates (exclusive).
    pub fn right(&self) -> i32 {
        self.virtual_x + self.width as i32
    }
    /// Bottom edge in virtual coordinates (exclusive).
    pub fn bottom(&self) -> i32 {
        self.virtual_y + self.height as i32
    }

    /// Refresh rate in Hz, rounded.
    pub fn refresh_hz(&self) -> u32 {
        (self.refresh_mhz + 500) / 1000
    }

    /// Scale a logical pixel value to physical pixels for this screen,
    /// e.g. `screen.scale_px(16) == 32` on a 200% HiDPI output.
    pub fn scale_px(&self, logical: u32) -> u32 {
        (logical * self.scale_percent as u32) / 100
    }

    /// Enumerate all currently connected outputs.
    pub fn list() -> alloc::vec::Vec<Screen> {
        let infos = anyos_std::display::list(16);
        let mut out: alloc::vec::Vec<Screen> = alloc::vec::Vec::with_capacity(infos.len());
        // The kernel doesn't currently report virtual_x/y in the FFI
        // (that lives in the layout, not the connector). For now derive
        // a left-to-right stack the same way the compositor does at
        // boot. Future: extend SYS_DISPLAY_LIST with the active layout
        // entry per output, and read virtual_x/y from there.
        let mut next_x = 0i32;
        for info in &infos {
            if !info.is_connected() {
                continue;
            }
            let w = if info.current_w > 0 {
                info.current_w
            } else {
                info.preferred_w
            };
            let h = if info.current_h > 0 {
                info.current_h
            } else {
                info.preferred_h
            };
            if w == 0 || h == 0 {
                continue;
            }
            // Until displayd persists per-output scale via display.conf
            // (separate phase) we mirror the compositor's heuristic:
            // ≥ 2560 px wide → 200%, otherwise 100%. Apps that want a
            // different policy can override locally based on
            // physical_mm + width (= computed DPI).
            let scale_percent = if w >= 2560 { 200u16 } else { 100u16 };
            out.push(Screen {
                id: info.id,
                virtual_x: next_x,
                virtual_y: 0,
                width: w,
                height: h,
                refresh_mhz: info.refresh_mhz,
                primary: info.is_primary() || info.id == 0,
                physical_mm: info.physical_mm_pair(),
                edid_hash: info.edid_hash,
                scale_percent,
            });
            next_x += w as i32;
        }
        out
    }

    /// Return the primary screen, if one is reported.
    pub fn primary() -> Option<Screen> {
        Screen::list().into_iter().find(|s| s.primary)
    }

    /// Return the screen whose rect contains the virtual-desktop point
    /// `(vx, vy)`. Falls back to the primary when the point is outside
    /// every output (e.g. between two non-contiguous outputs).
    pub fn at(vx: i32, vy: i32) -> Option<Screen> {
        let screens = Screen::list();
        for s in &screens {
            if vx >= s.virtual_x && vy >= s.virtual_y && vx < s.right() && vy < s.bottom() {
                return Some(*s);
            }
        }
        screens.into_iter().find(|s| s.primary)
    }

    /// Return the screen the window referenced by `window_id` currently
    /// sits on (using the window's titlebar centre as the reference
    /// point — same convention the compositor uses for maximize). The
    /// kernel doesn't expose per-window output info yet, so this falls
    /// back to the primary screen when window position can't be
    /// resolved client-side; callers that want exact tracking should
    /// query the compositor (CMD_GET_WINDOW_POS) and pass the position
    /// to [`Screen::at`] explicitly.
    pub fn for_window(_window_id: u32) -> Option<Screen> {
        Screen::primary()
    }
}

// ── Fullscreen API ──────────────────────────────────────────────────

/// Fullscreen info returned by `get_fullscreen_info()`.
#[derive(Clone, Copy, Debug)]
pub struct FullscreenInfo {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    /// Direct framebuffer pointer (0 if SHM compositing mode).
    pub fb_ptr: u32,
}

/// Get fullscreen info from the last EVT_FULLSCREEN_ENTER event.
/// Returns Some(info) if currently in fullscreen, None otherwise.
pub fn get_fullscreen_info() -> Option<FullscreenInfo> {
    let mut buf = [0u32; 4];
    let result = (lib().get_fullscreen_info)(buf.as_mut_ptr());
    if result != 0 {
        Some(FullscreenInfo {
            width: buf[0],
            height: buf[1],
            stride: buf[2],
            fb_ptr: buf[3],
        })
    } else {
        None
    }
}

/// Flush a display region after direct framebuffer writes.
///
/// When in fullscreen mode with direct framebuffer access (`fb_ptr != 0` from
/// [`get_fullscreen_info()`]), the app writes pixels directly to GPU VRAM.
/// After writing, call this function to tell the GPU to refresh the updated
/// region on screen. Without this call, changes may not be visible on
/// virtualized displays (e.g. SVGA).
///
/// # Arguments
/// * `x`, `y` - Top-left corner of the dirty region (pixels)
/// * `w`, `h` - Size of the dirty region (pixels)
///
/// Pass `(0, 0, screen_width, screen_height)` to flush the entire screen.
pub fn flush_display(x: u32, y: u32, w: u32, h: u32) {
    (lib().flush_display)(x, y, w, h);
}

// ── Notification API ─────────────────────────────────────────────────

/// Show a notification banner via the compositor.
///
/// - `title`: notification title (max 64 bytes)
/// - `message`: notification body (max 128 bytes)
/// - `icon`: optional 16x16 ARGB pixel data (256 u32s), or None
/// - `timeout_ms`: auto-dismiss timeout in milliseconds (0 = default 5s)
pub fn show_notification(title: &str, message: &str, icon: Option<&[u32; 256]>, timeout_ms: u32) {
    let icon_ptr = match icon {
        Some(pixels) => pixels.as_ptr(),
        None => core::ptr::null(),
    };
    (lib().show_notification)(
        title.as_ptr(),
        title.len() as u32,
        message.as_ptr(),
        message.len() as u32,
        icon_ptr,
        timeout_ms,
    );
}

/// Notifications that tell this thread when the user clicks on them.
pub struct Notifications {
    channel: u32,
    clicks: u32,
    last: u32,
    /// Shown and not clicked, the oldest first.
    shown: alloc::vec::Vec<u32>,
}

impl Notifications {
    pub fn new() -> Self {
        let channel = anyos_std::ipc::evt_chan_create("compositor");
        let clicks = anyos_std::ipc::evt_chan_subscribe(channel, 0x3010);
        Self { channel, clicks, last: 0, shown: alloc::vec::Vec::new() }
    }

    /// Like [`show_notification`]. Returns the number that [`Self::clicked`] reports.
    pub fn show(&mut self, title: &str, message: &str, icon: Option<&[u32; 256]>, timeout_ms: u32) -> u32 {
        self.last = self.last % 0xFF_FFFF + 1;
        if self.shown.len() == 16 {
            self.shown.remove(0);
        }
        self.shown.push(self.last);
        (lib().show_notification_numbered)(
            title.as_ptr(),
            title.len() as u32,
            message.as_ptr(),
            message.len() as u32,
            icon.map_or(core::ptr::null(), |pixels| pixels.as_ptr()),
            timeout_ms,
            self.last,
        );
        self.last
    }

    /// The next notification of this thread that the user has clicked on. Every
    /// program can send on this channel, so others are ignored.
    pub fn clicked(&mut self) -> Option<u32> {
        let mut event = [0; 5];
        while anyos_std::ipc::evt_chan_poll(self.channel, self.clicks, &mut event) {
            if event[0] != 0x3010 || event[2] != anyos_std::process::getpid() {
                continue;
            }
            if let Some(i) = self.shown.iter().position(|n| *n == event[1]) {
                return Some(self.shown.remove(i));
            }
        }
        None
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        anyos_std::ipc::evt_chan_unsubscribe(self.channel, self.clicks);
    }
}

// ══════════════════════════════════════════════════════════════════════
//  Key event API
// ══════════════════════════════════════════════════════════════════════

// Key codes (must match compositor key constants)
pub const KEY_ENTER: u32 = 0x100;
pub const KEY_BACKSPACE: u32 = 0x101;
pub const KEY_TAB: u32 = 0x102;
pub const KEY_ESCAPE: u32 = 0x103;
pub const KEY_SPACE: u32 = 0x104;
pub const KEY_UP: u32 = 0x105;
pub const KEY_DOWN: u32 = 0x106;
pub const KEY_LEFT: u32 = 0x107;
pub const KEY_RIGHT: u32 = 0x108;
pub const KEY_DELETE: u32 = 0x120;
pub const KEY_HOME: u32 = 0x121;
pub const KEY_END: u32 = 0x122;
pub const KEY_PAGE_UP: u32 = 0x123;
pub const KEY_PAGE_DOWN: u32 = 0x124;
pub const KEY_F1: u32 = 0x140;
pub const KEY_F2: u32 = 0x141;
pub const KEY_F3: u32 = 0x142;
pub const KEY_F4: u32 = 0x143;
pub const KEY_F5: u32 = 0x144;
pub const KEY_F6: u32 = 0x145;
pub const KEY_F7: u32 = 0x146;
pub const KEY_F8: u32 = 0x147;
pub const KEY_F9: u32 = 0x148;
pub const KEY_F10: u32 = 0x149;
pub const KEY_F11: u32 = 0x14A;
pub const KEY_F12: u32 = 0x14B;
/// The Dock alone receives this, for a tap without another key.
pub const KEY_LEFT_SUPER: u32 = 0x170;
/// The sign-in screen alone receives this, for the power button of the computer.
pub const KEY_POWER: u32 = 0x172;

// Modifier flags
pub const MOD_SHIFT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_ALT: u32 = 4;
pub const MOD_ALTGR: u32 = 16;

/// Information about a keyboard event.
#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    /// The virtual key code (KEY_* constants or ASCII value).
    pub keycode: u32,
    /// The character code (Unicode codepoint, 0 for non-printable keys).
    pub char_code: u32,
    /// Modifier flags (MOD_SHIFT, MOD_CTRL, MOD_ALT).
    pub modifiers: u32,
}

impl KeyEvent {
    pub fn shift(&self) -> bool {
        self.modifiers & MOD_SHIFT != 0
    }
    pub fn ctrl(&self) -> bool {
        self.modifiers & MOD_CTRL != 0
    }
    pub fn alt(&self) -> bool {
        self.modifiers & MOD_ALT != 0
    }
    /// AltGr selects the third character of a key and is not Alt.
    pub fn altgr(&self) -> bool {
        self.modifiers & MOD_ALTGR != 0
    }
}

/// Query the most recent key event info.
/// Call this from inside an EVENT_KEY callback to get the key that was pressed.
pub fn get_key_info() -> KeyEvent {
    let mut keycode: u32 = 0;
    let mut char_code: u32 = 0;
    let mut modifiers: u32 = 0;
    (lib().get_key_info)(&mut keycode, &mut char_code, &mut modifiers);
    KeyEvent {
        keycode,
        char_code,
        modifiers,
    }
}

/// Query the current modifier key state (Shift=1, Ctrl=2, Alt=4).
///
/// Valid inside any event callback (key, click, mouse down/up).
/// The framework updates this on both keyboard and mouse events.
pub fn get_modifiers() -> u32 {
    let mut modifiers: u32 = 0;
    (lib().get_key_info)(core::ptr::null_mut(), core::ptr::null_mut(), &mut modifiers);
    modifiers
}

mod clipboard;
pub use clipboard::*;

// ══════════════════════════════════════════════════════════════════════
//  Theme API
// ══════════════════════════════════════════════════════════════════════

pub fn set_theme(light: bool) {
    (lib().set_theme)(light as u32);
}

pub fn get_theme() -> u32 {
    (lib().get_theme)()
}
