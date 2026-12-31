// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//! Host-mode stub for libanyui_client.
//!
//! Provides minimal implementations of the UI controls that libwebview uses.
//! Canvas stores pixels in a Vec<u32>, other controls are no-ops.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

// ── ID generation ────────────────────────────────────────────────────────────

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
fn next_id() -> u32 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

// ── Callback type ────────────────────────────────────────────────────────────

pub type Callback = extern "C" fn(u32, u32, u64);

// ── Widget trait ─────────────────────────────────────────────────────────────

pub trait Widget {
    fn id(&self) -> u32;
}

// ── Constants ────────────────────────────────────────────────────────────────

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
pub const ORIENTATION_VERTICAL: u32 = 0;
pub const ORIENTATION_HORIZONTAL: u32 = 1;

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

pub const KEY_ENTER: u32 = 0x100;
pub const KEY_BACKSPACE: u32 = 0x101;
pub const KEY_TAB: u32 = 0x102;
pub const KEY_ESCAPE: u32 = 0x103;
pub const MOD_SHIFT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_ALT: u32 = 4;

// Host windows and controls belong to their UI thread. Keep test instances
// and worker threads isolated. No reference into either map escapes a borrow.
use core::cell::RefCell;
use alloc::collections::BTreeMap;

struct CanvasData {
    width: u32,
    height: u32,
    pos_x: i32,
    pos_y: i32,
    pixels: Vec<u32>,
}

#[derive(Default)]
struct ControlText {
    text: Vec<u8>,
    state: u32,
}

std::thread_local! {
    static CANVASES: RefCell<BTreeMap<u32, CanvasData>> = const { RefCell::new(BTreeMap::new()) };
    static CONTROL_TEXTS: RefCell<BTreeMap<u32, ControlText>> = const { RefCell::new(BTreeMap::new()) };
}

fn with_canvas<T>(id: u32, f: impl FnOnce(&mut CanvasData) -> T) -> Option<T> {
    CANVASES.with_borrow_mut(|all| all.get_mut(&id).map(f))
}

fn update_control(id: u32, f: impl FnOnce(&mut ControlText)) {
    CONTROL_TEXTS.with_borrow_mut(|all| f(all.entry(id).or_default()));
}

// ── Control ──────────────────────────────────────────────────────────────────

pub struct Control {
    id: u32,
}

impl Widget for Control {
    fn id(&self) -> u32 {
        self.id
    }
}

impl Control {
    pub fn set_capture_tab(&self, _enabled: bool) -> bool { false }
    pub fn insert_textfield_char(&self, _ch: char) -> bool { false }
    pub fn from_id(id: u32) -> Self {
        Control { id }
    }
    pub fn set_position(&self, x: i32, y: i32) {
        // Store position for canvases (needed for tile compositing)
        with_canvas(self.id, |c| {
            c.pos_x = x;
            c.pos_y = y;
        });
    }
    pub fn set_size(&self, _w: u32, _h: u32) {}
    pub fn get_size(&self) -> (u32, u32) {
        (0, 0)
    }
    pub fn get_position(&self) -> (i32, i32) {
        (0, 0)
    }
    pub fn set_visible(&self, _visible: bool) {}
    pub fn set_color(&self, _color: u32) {}
    pub fn set_style(&self, _key: u32, _value: u32) {}
    pub fn set_mark(&self, _mark: crate::Mark) {}
    pub fn set_text(&self, text: &str) {
        update_control(self.id, |entry| {
            entry.text.clear();
            entry.text.extend_from_slice(text.as_bytes());
        });
    }
    pub fn get_text(&self, buf: &mut [u8]) -> u32 {
        CONTROL_TEXTS.with_borrow(|all| {
            let Some(entry) = all.get(&self.id) else { return 0 };
            let len = entry.text.len().min(buf.len());
            buf[..len].copy_from_slice(&entry.text[..len]);
            len as u32
        })
    }
    pub fn set_state(&self, value: u32) {
        update_control(self.id, |entry| entry.state = value);
    }
    pub fn get_state(&self) -> u32 {
        CONTROL_TEXTS.with_borrow(|all| all.get(&self.id).map_or(0, |e| e.state))
    }
    pub fn add_child(&self, _child_id: u32) {}
    pub fn set_padding(&self, _l: i32, _t: i32, _r: i32, _b: i32) {}
    pub fn set_margin(&self, _l: i32, _t: i32, _r: i32, _b: i32) {}
    pub fn set_dock(&self, _dock: u32) {}
    pub fn set_anchor(&self, _sides: u32) {}
    pub fn set_orientation(&self, _orientation: u32) {}
    pub fn set_enabled(&self, _enabled: bool) {}
    pub fn set_auto_size(&self, _enabled: bool) {}
    pub fn set_min_size(&self, _w: u32, _h: u32) {}
    pub fn set_max_size(&self, _w: u32, _h: u32) {}
    pub fn set_textfield_placeholder(&self, _text: &str) {}
    pub fn set_textfield_password_mode(&self, _enabled: bool) {}
    pub fn set_textfield_read_only(&self, _enabled: bool) {}
    pub fn textfield_select_all(&self) {}
    pub fn set_textfield_cursor(&self, _pos: u32) {}
    pub fn textfield_selection(&self) -> Option<(u32, u32)> { None }
    pub fn set_textfield_selection(&self, _start: u32, _end: u32) {}
    pub fn set_textfield_max_length(&self, _max_len: u32) {}
    pub fn set_textarea_read_only(&self, _enabled: bool) {}
    pub fn textarea_select_all(&self) {}
    pub fn set_textarea_cursor(&self, _pos: u32) {}
    pub fn set_textarea_selection(&self, _start: u32, _end: u32) {}
    pub fn set_textarea_max_length(&self, _max_len: u32) {}
    pub fn set_autocomplete_suggestions(&self, _items: &str) {}
    pub fn set_combobox_items(&self, _items: &str) {}
    pub fn set_combobox_placeholder(&self, _text: &str) {}
    pub fn set_combobox_editable(&self, _editable: bool) {}
    pub fn set_combobox_selected_index(&self, _index: Option<u32>) {}
    pub fn set_split_ratio(&self, _ratio: u32) {}
    pub fn set_scroll_offsets(&self, _x: i32, _y: i32) {}
    pub fn set_font_size(&self, _size: u32) {}
    pub fn get_font_size(&self) -> u32 {
        14
    }
    pub fn set_font(&self, _font_id: u32) {}
    pub fn set_text_color(&self, _color: u32) {}
    pub fn set_appearance(&self, _scheme: u32) {}
    pub fn set_tooltip(&self, _text: &str) {}
    pub fn set_tab_index(&self, _index: u32) {}
    pub fn set_draggable(&self, _draggable: bool) {}
    pub fn set_drop_target(&self, _drop_target: bool) {}
    pub fn open_popup(&self) {}
    pub fn open_popup_at(&self, _x: i32, _y: i32) {}
    pub fn focus(&self) {}
    pub fn has_focus(&self) -> bool { false }
    pub fn bring_to_front(&self) {}
    pub fn move_behind(&self, _front: &Control) {}
    pub fn remove(&self) {}
    pub fn on_event_raw(&self, _event_type: u32, _cb: Callback, _userdata: u64) {}
    pub fn on_click_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_change_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_submit_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_focus_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_blur_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_key_down_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_double_click_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_context_menu_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_context_menu(&self, _f: impl FnMut(u32) + 'static) {}
    pub fn on_mouse_enter_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_mouse_leave_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_mouse_down_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_mouse_up_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_scroll_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_drag_start_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_drag_enter_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_drag_leave_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_drop_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn on_drag_end_raw(&self, _cb: Callback, _userdata: u64) {}
    pub fn set_password_mode(&self, _enabled: bool) {}
}

// ── Container ────────────────────────────────────────────────────────────────

pub struct Container {
    ctrl: Control,
}

impl core::ops::Deref for Container {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for Container {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl Container {
    pub fn add(&self, _child: &impl Widget) {}
    pub fn remove_child(&self, _child: &impl Widget) {}
    pub fn clear(&self) {}
}

// ── View ─────────────────────────────────────────────────────────────────────

pub struct View {
    container: Container,
}

impl core::ops::Deref for View {
    type Target = Container;
    fn deref(&self) -> &Container {
        &self.container
    }
}

impl Widget for View {
    fn id(&self) -> u32 {
        self.container.ctrl.id
    }
}

impl View {
    pub fn from_id(id: u32) -> Self {
        View {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    pub fn new() -> Self {
        View {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
}

// ── ScrollView ───────────────────────────────────────────────────────────────

pub struct ScrollView {
    container: Container,
}

impl core::ops::Deref for ScrollView {
    type Target = Container;
    fn deref(&self) -> &Container {
        &self.container
    }
}

impl Widget for ScrollView {
    fn id(&self) -> u32 {
        self.container.ctrl.id
    }
}

impl ScrollView {
    pub fn from_id(id: u32) -> Self {
        ScrollView {
            container: Container {
                ctrl: Control { id },
            },
        }
    }

    pub fn new() -> Self {
        ScrollView {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
    pub fn on_scroll(&self, _f: impl FnMut(&ScrollChangedEvent) + 'static) {}
    pub fn scroll_offsets(&self) -> (i32, i32) {
        (0, 0)
    }
    pub fn set_scroll_offsets(&self, _x: i32, _y: i32) {}
}

// ── Canvas ───────────────────────────────────────────────────────────────────

pub struct Canvas {
    id: u32,
}

impl Widget for Canvas {
    fn id(&self) -> u32 {
        self.id
    }
}

impl core::ops::Deref for Canvas {
    type Target = Control;
    fn deref(&self) -> &Control {
        // Safety: Control is a zero-cost wrapper around u32
        unsafe { &*((&self.id) as *const u32 as *const Control) }
    }
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        let id = next_id();
        let pixels = vec![0u32; (w * h) as usize];
        CANVASES.with_borrow_mut(|all| {
            all.insert(id, CanvasData {
                width: w,
                height: h,
                pos_x: 0,
                pos_y: 0,
                pixels,
            });
        });
        Canvas { id }
    }

    pub fn get_buffer(&self) -> *mut u32 {
        with_canvas(self.id, |c| c.pixels.as_mut_ptr()).unwrap_or(core::ptr::null_mut())
    }

    pub fn get_stride(&self) -> u32 {
        with_canvas(self.id, |c| c.width).unwrap_or(0)
    }

    pub fn get_height(&self) -> u32 {
        with_canvas(self.id, |c| c.height).unwrap_or(0)
    }

    pub fn clear(&self, color: u32) {
        with_canvas(self.id, |c| c.pixels.fill(color));
    }

    pub fn set_pixel(&self, x: i32, y: i32, color: u32) {
        with_canvas(self.id, |c| {
            if x >= 0 && y >= 0 && (x as u32) < c.width && (y as u32) < c.height {
                c.pixels[(y as u32 * c.width + x as u32) as usize] = color;
            }
        });
    }

    pub fn get_pixel(&self, x: i32, y: i32) -> u32 {
        with_canvas(self.id, |c| {
            if x >= 0 && y >= 0 && (x as u32) < c.width && (y as u32) < c.height {
                return c.pixels[(y as u32 * c.width + x as u32) as usize];
            }
            0
        }).unwrap_or(0)
    }

    pub fn copy_pixels_from(&self, src: &[u32]) {
        with_canvas(self.id, |c| {
            let len = src.len().min(c.pixels.len());
            c.pixels[..len].copy_from_slice(&src[..len]);
        });
    }

    pub fn copy_pixels_to(&self, dst: &mut [u32]) -> usize {
        with_canvas(self.id, |c| {
            let len = dst.len().min(c.pixels.len());
            dst[..len].copy_from_slice(&c.pixels[..len]);
            len
        }).unwrap_or(0)
    }

    pub fn fill_rect(&self, _x: i32, _y: i32, _w: u32, _h: u32, _color: u32) {}
    pub fn draw_text(&self, _x: i32, _y: i32, _color: u32, _font_id: u32, _size: u16, _text: &str) {
    }
    pub fn get_mouse(&self) -> (i32, i32, u32) {
        (0, 0, 0)
    }
    pub fn set_interactive(&self, _enabled: bool) {}
    pub fn on_click(&self, _f: impl FnMut(&ClickEvent) + 'static) {}
    pub fn on_mouse_down(&self, _f: impl FnMut(i32, i32, u32) + 'static) {}
    pub fn on_mouse_up(&self, _f: impl FnMut(i32, i32, u32) + 'static) {}
    pub fn on_mouse_move(&self, _f: impl FnMut(i32, i32) + 'static) {}
    pub fn on_mouse_delta(&self, _f: impl FnMut(i32, i32) + 'static) {}
}

/// Get the pixels of a canvas by ID (host-only helper for surf-host).
/// Returns (pixels, width, height, pos_x, pos_y).
pub fn host_get_canvas_pixels(canvas_id: u32) -> Option<(Vec<u32>, u32, u32, i32, i32)> {
    with_canvas(canvas_id, |c| (c.pixels.clone(), c.width, c.height, c.pos_x, c.pos_y))
}

// ── Window ───────────────────────────────────────────────────────────────────

pub struct Window {
    container: Container,
}

impl core::ops::Deref for Window {
    type Target = Container;
    fn deref(&self) -> &Container {
        &self.container
    }
}

impl Widget for Window {
    fn id(&self) -> u32 {
        self.container.ctrl.id
    }
}

impl Window {
    pub fn content_position(&self) -> (i32, i32) {
        self.get_position()
    }

    pub fn new(_title: &str, _x: i32, _y: i32, _w: u32, _h: u32) -> Self {
        Window {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
    pub fn new_with_flags(_title: &str, _x: i32, _y: i32, _w: u32, _h: u32, _flags: u32) -> Self {
        Window {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
    pub fn set_title(&self, _title: &str) {}
    pub fn destroy(&self) {}
    pub fn resize(&self, _w: u32, _h: u32) {}
    pub fn on_close(&self, _f: impl FnMut(&EventArgs) + 'static) {}
    pub fn on_resize(&self, _f: impl FnMut(&EventArgs) + 'static) {}
    pub fn on_theme_changed(&self, _f: impl FnMut(&EventArgs) + 'static) {}
    pub fn on_key_down(&self, _f: impl FnMut(&KeyEvent) + 'static) {}
    pub fn on_key_up(&self, _f: impl FnMut(&KeyEvent) + 'static) {}
    pub fn on_click(&self, _f: impl FnMut(&ClickEvent) + 'static) {}
}

pub const WIN_FLAG_BORDERLESS: u32 = 0x01;
pub const WIN_FLAG_NOT_RESIZABLE: u32 = 0x02;
pub const WIN_FLAG_ALPHA_HIT_TEST: u32 = 0x800;
/// Leave keyboard focus on the active window until the user clicks this one.
pub const WIN_FLAG_NO_ACTIVATE: u32 = 0x1000;
/// Borderless shell surface. Remains immediately above the wallpaper.
pub const WIN_FLAG_DESKTOP: u32 = 0x2000;
/// Deliver clicks without transferring keyboard focus (e.g. transient menus).
pub const WIN_FLAG_NO_FOCUS_ON_CLICK: u32 = 0x4000;
/// Exclude helper surfaces from the Dock without changing their focus or rendering.
pub const WIN_FLAG_SKIP_TASKBAR: u32 = 0x8000;
/// F10 goes to the program. The menu bar is on Alt+F10 instead. Set by the host
/// of a window with CMD_SET_TASK_FRAME, since creation passes only 16 bits.
pub const WIN_FLAG_OWN_F10: u32 = 0x20000;

// ── TextField ────────────────────────────────────────────────────────────────

pub struct TextField {
    ctrl: Control,
}

impl core::ops::Deref for TextField {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for TextField {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl TextField {
    pub fn new() -> Self {
        TextField {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_placeholder(&self, _text: &str) {}
    pub fn select_all(&self) {}
    pub fn set_password_mode(&self, _enabled: bool) {}
    pub fn on_text_changed(&self, _f: impl FnMut(&TextChangedEvent) + 'static) {}
    pub fn on_submit(&self, _f: impl FnMut(&SubmitEvent) + 'static) {}
}

// ── SearchField ──────────────────────────────────────────────────────────────

pub struct SearchField {
    ctrl: Control,
}

impl core::ops::Deref for SearchField {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for SearchField {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl SearchField {
    pub fn new() -> Self {
        SearchField {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_placeholder(&self, _text: &str) {}
    pub fn on_text_changed(&self, _f: impl FnMut(&TextChangedEvent) + 'static) {}
    pub fn on_submit(&self, _f: impl FnMut(&SubmitEvent) + 'static) {}
}

// ── Checkbox ─────────────────────────────────────────────────────────────────

pub struct Checkbox {
    ctrl: Control,
}

impl core::ops::Deref for Checkbox {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for Checkbox {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl Checkbox {
    pub fn set_pass_enter(&self, _enabled: bool) -> bool { false }
    pub fn new(_label: &str) -> Self {
        Checkbox {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_checked_changed(&self, _f: impl FnMut(&CheckedChangedEvent) + 'static) {}
}

// ── RadioButton ──────────────────────────────────────────────────────────────

pub struct RadioButton {
    ctrl: Control,
}

impl core::ops::Deref for RadioButton {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for RadioButton {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl RadioButton {
    pub fn set_pass_enter(&self, _enabled: bool) -> bool { false }
    pub fn new(_label: &str) -> Self {
        RadioButton {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_checked_changed(&self, _f: impl FnMut(&CheckedChangedEvent) + 'static) {}
}

// ── TextArea ─────────────────────────────────────────────────────────────────

pub struct TextArea {
    ctrl: Control,
}

impl core::ops::Deref for TextArea {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}

impl Widget for TextArea {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}

impl TextArea {
    pub fn new() -> Self {
        TextArea {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_text_changed(&self, _f: impl FnMut(&TextChangedEvent) + 'static) {}
}

// ── Additional controls (stubs for anything else) ────────────────────────────

pub struct Label {
    ctrl: Control,
}
impl core::ops::Deref for Label {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for Label {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl Label {
    pub fn new(_text: &str) -> Self {
        Label {
            ctrl: Control { id: next_id() },
        }
    }
}

pub struct LinkLabel {
    ctrl: Control,
}
impl core::ops::Deref for LinkLabel {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for LinkLabel {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl LinkLabel {
    pub fn new(_text: &str) -> Self {
        LinkLabel {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_click(&self, _f: impl FnMut(&ClickEvent) + 'static) {}
}

pub struct Button {
    ctrl: Control,
}
impl core::ops::Deref for Button {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for Button {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl Button {
    pub fn new(_text: &str) -> Self {
        Button {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_click(&self, _f: impl FnMut(&ClickEvent) + 'static) {}
}

pub struct ProgressBar {
    ctrl: Control,
}
impl core::ops::Deref for ProgressBar {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for ProgressBar {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl ProgressBar {
    pub fn new(_val: u32) -> Self {
        ProgressBar {
            ctrl: Control { id: next_id() },
        }
    }
}

// ── DropDown ────────────────────────────────────────────────────────────────

pub struct DropDown {
    ctrl: Control,
}
impl core::ops::Deref for DropDown {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for DropDown {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl DropDown {
    pub fn new(items: &str) -> Self {
        let dd = DropDown {
            ctrl: Control { id: next_id() },
        };
        // Store items as text so get_text can retrieve them.
        dd.ctrl.set_text(items);
        dd
    }
    pub fn set_items(&self, items: &str) {
        self.ctrl.set_text(items);
    }
    pub fn selected_index(&self) -> u32 {
        self.ctrl.get_state()
    }
    pub fn set_selected_index(&self, idx: u32) {
        self.ctrl.set_state(idx);
    }
    pub fn on_selection_changed(&self, _f: impl FnMut(&SelectionChangedEvent) + 'static) {}
}

// ── Slider ──────────────────────────────────────────────────────────────────

pub struct Slider {
    ctrl: Control,
}
impl core::ops::Deref for Slider {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for Slider {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl Slider {
    pub fn new(value: u32) -> Self {
        let s = Slider {
            ctrl: Control { id: next_id() },
        };
        s.ctrl.set_state(value);
        s
    }
    pub fn on_value_changed(&self, _f: impl FnMut(&ValueChangedEvent) + 'static) {}
}

pub struct Spinner {
    ctrl: Control,
}
impl core::ops::Deref for Spinner {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for Spinner {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl Spinner {
    pub fn new() -> Self {
        Spinner {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn start(&self) -> u32 {
        0
    }
    pub fn stop(_timer_id: u32) {}
    pub fn set_spinner_color(&self, _color: u32) {}
    pub fn set_progress(&self, percent: Option<u32>) {
        self.ctrl.set_state(percent.map_or(u32::MAX, |p| (1 << 31) | p.min(100)));
    }
}

// ── ListBox ─────────────────────────────────────────────────────────────

pub struct ListBox {
    ctrl: Control,
}
impl core::ops::Deref for ListBox {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for ListBox {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl ListBox {
    pub fn new(items: &str) -> Self {
        let lb = ListBox {
            ctrl: Control { id: next_id() },
        };
        lb.ctrl.set_text(items);
        lb
    }
    pub fn set_items(&self, items: &str) {
        self.ctrl.set_text(items);
    }
    pub fn selected_index(&self) -> u32 {
        self.ctrl.get_state()
    }
    pub fn set_selected_index(&self, idx: u32) {
        self.ctrl.set_state(idx);
    }
    pub fn on_selection_changed(&self, _f: impl FnMut(&SelectionChangedEvent) + 'static) {}
}

// ── ColorWell ───────────────────────────────────────────────────────────

pub struct ColorWell {
    ctrl: Control,
}
impl core::ops::Deref for ColorWell {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for ColorWell {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl ColorWell {
    pub fn new() -> Self {
        ColorWell {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_selected_color(&self, color: u32) {
        self.ctrl.set_state(color);
    }
    pub fn get_selected_color(&self) -> u32 {
        self.ctrl.get_state()
    }
    pub fn on_color_selected(&self, _f: impl FnMut(&ColorSelectedEvent) + 'static) {}
    pub fn on_color_chosen(&self, _title: &str, _palette: Palette, _f: impl Fn(u32) + 'static) {}
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Palette {
    Strong,
    Light,
    All,
}

pub struct ColorSelectedEvent {
    pub id: u32,
    pub color: u32,
}

// ── AutoCompleteTextField ────────────────────────────────────────────────

pub struct AutoCompleteTextField {
    ctrl: Control,
}
impl core::ops::Deref for AutoCompleteTextField {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for AutoCompleteTextField {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl AutoCompleteTextField {
    pub fn new() -> Self {
        AutoCompleteTextField {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_placeholder(&self, _text: &str) {}
    pub fn set_suggestions(&self, _items: &str) {}
    pub fn set_password_mode(&self, _enabled: bool) {}
    pub fn on_text_changed(&self, _f: impl FnMut(&TextChangedEvent) + 'static) {}
    pub fn on_submit(&self, _f: impl FnMut(&SubmitEvent) + 'static) {}
}

// ── DateTimePicker / DatePicker / TimePicker ────────────────────────────

pub struct DateTimePicker {
    ctrl: Control,
}
impl core::ops::Deref for DateTimePicker {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for DateTimePicker {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl DateTimePicker {
    pub fn new() -> Self {
        DateTimePicker {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_datetime(&self, day: u32, month: u32, year: u32, hour: u32, minute: u32) {
        self.ctrl.set_state(datetime_pack(year, month, day, hour, minute));
    }
    pub fn get_value(&self) -> u32 {
        self.ctrl.get_state()
    }
    pub fn day(&self) -> u32 {
        let (_, _, d, _, _) = datetime_unpack(self.get_value());
        d
    }
    pub fn month(&self) -> u32 {
        let (_, m, _, _, _) = datetime_unpack(self.get_value());
        m
    }
    pub fn year(&self) -> u32 {
        let (y, _, _, _, _) = datetime_unpack(self.get_value());
        y
    }
    pub fn hour(&self) -> u32 {
        let (_, _, _, h, _) = datetime_unpack(self.get_value());
        h
    }
    pub fn minute(&self) -> u32 {
        let (_, _, _, _, m) = datetime_unpack(self.get_value());
        m
    }
    pub fn on_changed(&self, _f: impl FnMut(&ValueChangedEvent) + 'static) {}
}

pub struct DatePicker {
    ctrl: Control,
}
impl core::ops::Deref for DatePicker {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for DatePicker {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl DatePicker {
    pub fn new() -> Self {
        DatePicker {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_date(&self, day: u32, month: u32, year: u32) {
        self.ctrl.set_state(datetime_pack(year, month, day, 0, 0));
    }
    pub fn day(&self) -> u32 {
        let (_, _, d, _, _) =
            datetime_unpack(self.ctrl.get_state());
        d
    }
    pub fn month(&self) -> u32 {
        let (_, m, _, _, _) =
            datetime_unpack(self.ctrl.get_state());
        m
    }
    pub fn year(&self) -> u32 {
        let (y, _, _, _, _) =
            datetime_unpack(self.ctrl.get_state());
        y
    }
    pub fn on_changed(&self, _f: impl FnMut(&ValueChangedEvent) + 'static) {}
}

pub struct TimePicker {
    ctrl: Control,
}
impl core::ops::Deref for TimePicker {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for TimePicker {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl TimePicker {
    pub fn new() -> Self {
        TimePicker {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn set_time(&self, hour: u32, minute: u32) {
        self.ctrl.set_state(datetime_pack(0, 0, 0, hour, minute));
    }
    pub fn hour(&self) -> u32 {
        let (_, _, _, h, _) =
            datetime_unpack(self.ctrl.get_state());
        h
    }
    pub fn minute(&self) -> u32 {
        let (_, _, _, _, m) =
            datetime_unpack(self.ctrl.get_state());
        m
    }
    pub fn on_changed(&self, _f: impl FnMut(&ValueChangedEvent) + 'static) {}
}

pub fn datetime_pack(year: u32, month: u32, day: u32, hour: u32, minute: u32) -> u32 {
    (minute & 0x3F)
        | ((hour & 0x1F) << 6)
        | ((day & 0x1F) << 11)
        | ((month & 0x0F) << 16)
        | ((year & 0xFFF) << 20)
}

pub fn datetime_unpack(v: u32) -> (u32, u32, u32, u32, u32) {
    let minute = v & 0x3F;
    let hour = (v >> 6) & 0x1F;
    let day = (v >> 11) & 0x1F;
    let month = (v >> 16) & 0x0F;
    let year = (v >> 20) & 0xFFF;
    (year, month, day, hour, minute)
}

pub struct TabBar {
    container: Container,
}
impl core::ops::Deref for TabBar {
    type Target = Container;
    fn deref(&self) -> &Container {
        &self.container
    }
}
impl Widget for TabBar {
    fn id(&self) -> u32 {
        self.container.ctrl.id
    }
}
impl TabBar {
    pub fn new() -> Self {
        TabBar {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
    pub fn add_tab(&self, _title: &str) -> u32 {
        next_id()
    }
    pub fn remove_tab(&self, _index: u32) {}
    pub fn set_tab_title(&self, _index: u32, _title: &str) {}
    pub fn on_tab_changed(&self, _f: impl FnMut(u32) + 'static) {}
    pub fn on_tab_close(&self, _f: impl FnMut(u32) + 'static) {}
    pub fn set_closable(&self, _closable: bool) {}
    pub fn selected_index(&self) -> u32 {
        0
    }
    pub fn select_tab(&self, _index: u32) {}
}

pub struct Toolbar {
    container: Container,
}
impl core::ops::Deref for Toolbar {
    type Target = Container;
    fn deref(&self) -> &Container {
        &self.container
    }
}
impl Widget for Toolbar {
    fn id(&self) -> u32 {
        self.container.ctrl.id
    }
}
impl Toolbar {
    pub fn new() -> Self {
        Toolbar {
            container: Container {
                ctrl: Control { id: next_id() },
            },
        }
    }
}

pub struct IconButton {
    ctrl: Control,
}
impl core::ops::Deref for IconButton {
    type Target = Control;
    fn deref(&self) -> &Control {
        &self.ctrl
    }
}
impl Widget for IconButton {
    fn id(&self) -> u32 {
        self.ctrl.id
    }
}
impl IconButton {
    pub fn new(_text: &str) -> Self {
        IconButton {
            ctrl: Control { id: next_id() },
        }
    }
    pub fn on_click(&self, _f: impl FnMut(&ClickEvent) + 'static) {}
}

// ── Event types ──────────────────────────────────────────────────────────────

pub struct EventArgs {
    pub id: u32,
}
pub struct ClickEvent {
    pub id: u32,
}
pub struct CheckedChangedEvent {
    pub id: u32,
    pub checked: bool,
}
pub struct ScrollChangedEvent {
    pub id: u32,
    pub offset: u32,
}

pub struct TextChangedEvent {
    pub id: u32,
}
impl TextChangedEvent {
    pub fn text(&self) -> alloc::string::String {
        alloc::string::String::new()
    }
}

pub struct SubmitEvent {
    pub id: u32,
}
pub struct ValueChangedEvent {
    pub id: u32,
    pub value: u32,
}
pub struct SelectionChangedEvent {
    pub id: u32,
    pub index: u32,
}

pub struct KeyEvent {
    pub keycode: u32,
    pub char_code: u32,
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
}

// ── Global functions ─────────────────────────────────────────────────────────

pub fn init() -> bool {
    true
}
pub fn shutdown() {}
pub fn run() {}
pub fn run_once() -> bool {
    false
}
pub fn quit() {}

/// Measure text dimensions using libfont_client.
pub fn measure_text(text: &str, font_id: u16, font_size: u16) -> (u32, u32) {
    libfont_client::measure(font_id as u32, font_size, text)
}

pub fn clipboard_get(_buf: &mut [u8]) -> u32 {
    0
}
pub fn clipboard_set(_text: &str) {}

pub fn clipboard_set_html(_html: &str) {}

pub fn clipboard_get_html() -> Option<alloc::string::String> {
    None
}

pub fn get_key_info() -> KeyEvent {
    KeyEvent {
        keycode: 0,
        char_code: 0,
        modifiers: 0,
    }
}
pub fn get_modifiers() -> u32 {
    0
}

pub fn marshal_set_text(_id: u32, _text: &str) {}
pub fn marshal_set_color(_id: u32, _color: u32) {}
pub fn marshal_set_state(_id: u32, _value: u32) {}
pub fn marshal_set_visible(_id: u32, _visible: bool) {}

// ── FileDialog (stub) ────────────────────────────────────────────────────────

pub struct FileDialog;
impl FileDialog {
    pub fn open_file() -> Option<alloc::string::String> {
        None
    }
    pub fn file_with_title(_title: &str, default: Option<&str>) -> Option<alloc::string::String> {
        match default {
            Some(name) => Self::save_file(name),
            None => Self::open_file(),
        }
    }
    pub fn save_file(_default: &str) -> Option<alloc::string::String> {
        None
    }
}

pub fn set_task_visibility(_tid: u32, _visible: bool) {}
