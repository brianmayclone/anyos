//! The windows of one macOS program. AppKit in the program describes what is
//! in them, the controls are those of libanyui and live here. Only what the
//! program draws by itself comes as a picture, through shared memory.
//! All it sends is untrusted: sizes are checked, texts are only shown.
//!
//! A message to here: kind, number of the window or control, length of the
//! data, data. An event back: eight numbers, the first two are kind and window
//! or control, the last is the length of a text that follows.
//! `system/mxe/appkit` has the other side. Nothing here runs before a program connects, so command
//! line programs need no display.
use anyos_std::net::{LxeBuffer, LxeStream, LXE_MAX_FDS};
use anyos_std::{audio, format, fs, i18n, Box, println, process, sys, vec, String, Vec};
use alloc::rc::Rc;
use core::cell::Cell;
use core::sync::atomic::Ordering;
use libanyui_client::{self as ui, dpi, Widget};

use crate::code_key::Keys;
use crate::handover::Inbox;
use crate::microphone::{self, Microphone};
use crate::secrets;

const MAX_EDGE: u32 = 8192;
/// Views inside a window may be larger than it: what a scroll view moves.
const MAX_INNER: u32 = 1 << 20;
const MAX_MESSAGE: usize = 1 << 20;
const MAX_WINDOWS: usize = 256;
const MAX_PARTS: usize = 16384;
const MAX_TEXT: usize = 1 << 18;
const MAX_AREA: usize = (1 << 20) - 64;
const MAX_ICON: u32 = 256;
/// Pixels of a picture of a control.
const MAX_DRAWN: u32 = 1 << 22;
const MAX_COLUMNS: u32 = 256;
/// Time to end after the desktop asked for it, for example to save a document.
const PATIENCE_MS: u32 = 5_000;

mod event {
    pub const HELLO: i32 = 1;
    pub const MOUSE: i32 = 2;
    pub const SCROLL: i32 = 3;
    pub const KEY: i32 = 4;
    pub const RESIZED: i32 = 5;
    pub const CLOSE: i32 = 6;
    pub const FOCUS: i32 = 7;
    pub const MENU: i32 = 8;
    pub const SHOWN: i32 = 9;
    pub const CLIPBOARD: i32 = 10;
    /// A control was used: what happened, its state.
    pub const CONTROL: i32 = 11;
    pub const PICKED: i32 = 12;
    /// Number of the keyboard layout, its characters as text.
    pub const LAYOUT: i32 = 13;
    /// To a helper of the program: the name of the listener for its windows.
    pub const ELSEWHERE: i32 = 14;
    /// Something is dragged over a window: phase, place, effects, format and
    /// the payload. When a drag of the program ends: phase and effect.
    pub const DRAG: i32 = 15;
    /// The answer of the print dialog: 0 cancelled, 1 printer or 2 a file, copies,
    /// first and last page, landscape. The text has width and height of the paper.
    pub const PRINTED: i32 = 16;
    /// The user opens a document, its path is the text.
    pub const OPEN: i32 = 17;
}
/// What `SET` and `TEXT` change.
mod property {
    pub const STATE: u32 = 1;
    pub const ENABLED: u32 = 2;
    pub const VISIBLE: u32 = 3;
    pub const COLOR: u32 = 4;
    pub const TEXT_COLOR: u32 = 5;
    pub const FONT_SIZE: u32 = 6;
    pub const FOCUS: u32 = 7;
    pub const READ_ONLY: u32 = 8;
    pub const PASSWORD: u32 = 9;
    pub const ALIGNMENT: u32 = 10;
    pub const FRONT: u32 = 11;
    pub const SELECTION: u32 = 12;
    pub const FONT: u32 = 13;
    pub const ROW_HEIGHT: u32 = 14;
    pub const HEADER_HEIGHT: u32 = 15;
    pub const MULTIPLE: u32 = 16;
    pub const EDITABLE: u32 = 17;
    pub const SHOW_ROW: u32 = 18;
    pub const FLAT: u32 = 19;
    pub const SCROLL_X: u32 = 20;
    pub const SCROLL_Y: u32 = 21;
    /// Row times 256 plus column.
    pub const EDIT_CELL: u32 = 22;
    pub const TEXT: u32 = 1;
    pub const PLACEHOLDER: u32 = 2;
    pub const ITEMS: u32 = 3;
    pub const TOOLTIP: u32 = 4;
    /// Tables: header, width, alignment of each column, as libanyui takes them.
    pub const COLUMNS: u32 = 5;
    /// Two characters per row: `0` + level, `0` + triangle (none, closed, open).
    pub const TREE: u32 = 6;
    /// Selected rows, such as `0-2,5`.
    pub const ROWS: u32 = 7;
    /// First and last byte.
    pub const SELECTED: u32 = 8;
}
mod action {
    pub const CLICK: i32 = 1;
    pub const CHANGE: i32 = 2;
    pub const SUBMIT: i32 = 3;
    pub const FOCUS: i32 = 4;
    pub const BLUR: i32 = 5;
    /// The right button was released over a table.
    pub const CONTEXT: i32 = 6;
}
mod drag {
    pub const ENTER: i32 = 1;
    pub const OVER: i32 = 2;
    pub const LEAVE: i32 = 3;
    pub const DROP: i32 = 4;
    pub const ENDED: i32 = 5;
}
mod message {
    pub const CREATE: u32 = 1;
    pub const DESTROY: u32 = 2;
    pub const TITLE: u32 = 3;
    pub const BUFFER: u32 = 4;
    pub const FRAME: u32 = 5;
    pub const SIZE: u32 = 6;
    pub const MOVE: u32 = 7;
    pub const VISIBLE: u32 = 8;
    pub const MENU: u32 = 9;
    pub const CLIPBOARD: u32 = 10;
    pub const LIMITS: u32 = 11;
    pub const ADD: u32 = 12;
    pub const REMOVE: u32 = 13;
    pub const PLACE: u32 = 14;
    pub const SET: u32 = 15;
    pub const TEXT: u32 = 16;
    pub const MODAL: u32 = 17;
    pub const PICTURE: u32 = 18;
    /// A file dialog. Owner, wishes (0 closes it), then texts.
    pub const PICK: u32 = 19;
    /// Something for another application: 1 a page, 2 a file, 3 a folder to show.
    pub const OPEN: u32 = 20;
    /// A notification: title and text.
    pub const NOTE: u32 = 21;
    /// A menu at a place of a window: x, y, items as libanyui takes them.
    pub const POPUP: u32 = 22;
    /// Draw a control into the memory that comes along: kind, value, look, colour,
    /// width and height, pixels across and down, then the text.
    pub const DRAW: u32 = 23;
    /// Whether anything can be dropped on this window.
    pub const DROPS: u32 = 24;
    /// The effect that the program wants for what is over its window, 0 for none.
    pub const ACCEPT: u32 = 25;
    /// Drag something out of a canvas: format, effects, the point of the
    /// picture below the pointer, its size and pixels, payload.
    pub const DRAG: u32 = 26;
    /// The print dialog: owner, 1 for paper alone, copies, first and last page
    /// (0 for all), 1 for landscape, width and height of the paper in
    /// hundredths of a point, then a title.
    pub const PRINT: u32 = 27;
    /// A PDF file for the printer, in shared memory: size and copies.
    pub const SPOOL: u32 = 28;
    /// 1 begins a recording into shared memory, see `microphone`, 0 ends it.
    pub const RECORD: u32 = 29;
    /// A password for the keyring or from it, see `secrets`: what to do, number, length.
    pub const SECRET: u32 = 30;
    /// The look of all windows: 0 follows the desktop, 1 is dark, 2 is light.
    pub const APPEARANCE: u32 = 31;
}

struct Pane {
    id: u32,
    window: ui::Window,
    popup: Option<ui::Control>,
}

/// A control in a window.
struct Part {
    id: u32,
    parent: u32,
    kind: u32,
    control: ui::Control,
    picture: Option<Picture>,
}

/// What a view of the program shows by itself.
struct Picture {
    canvas: ui::Canvas,
    buffer: Option<(LxeBuffer, u32, u32)>,
    frame: u32,
    pressed: u32,
    wheel: i32,
}

struct State {
    stream: LxeStream,
    output: Vec<u8>,
    input: Vec<u8>,
    descriptors: Vec<u32>,
    panes: Vec<Pane>,
    parts: Vec<Part>,
    clipboard: String,
    /// How many requests could not be done.
    refused: u32,
    scale: u32,
    closing: Option<u32>,
    /// Number, owner, wishes and texts of a file dialog to open.
    pick: Option<(u32, u32, u32, String)>,
    /// The one that is open.
    picking: u32,
    /// Print dialogs that the user confirmed and whose job has not come yet.
    /// Without one nothing goes to the printer.
    jobs: u32,
    gone: bool,
    /// Keyboard layout that the program knows.
    layout: Option<u32>,
    /// The look that the program wants, see `message::APPEARANCE`.
    appearance: u32,
    helpers: Helpers,
    microphone: Microphone,
    /// Where the keyring has the passwords of the program, if it may keep any.
    secrets: Option<String>,
}

/// Programs that the program has started can have windows too. Each of them
/// gets an `mxe` of its own, as all windows here belong to one connection.
#[derive(Default)]
struct Helpers {
    listener: Option<LxeStream>,
    keys: Option<Keys>,
    program: String,
    running: Vec<u32>,
    count: u32,
}

const MAX_HELPERS: usize = 32;

impl Helpers {
    fn welcome(&mut self) {
        if let Some(keys) = &mut self.keys {
            keys.tend();
        }
        self.running.retain(|&tid| process::try_waitpid(tid) == process::STILL_RUNNING);
        let Some(Ok(Some(stream))) = self.listener.as_ref().map(|l| l.accept()) else { return };
        if self.running.len() >= MAX_HELPERS {
            return;
        }
        self.count += 1;
        let name = format!("@mxe-{}-{}", process::getpid(), self.count);
        let tid = process::spawn_here("/System/bin/mxe", &format!("mxe helper {} \"{}\"", name, self.program));
        if tid == 0 || tid == u32::MAX {
            return;
        }
        self.running.push(tid);
        let mut answer = Vec::new();
        for word in [event::ELSEWHERE, 0, 0, 0, 0, 0, 0, name.len() as i32] {
            answer.extend_from_slice(&word.to_le_bytes());
        }
        answer.extend_from_slice(name.as_bytes());
        // A new stream has room for this.
        stream.write(&answer);
    }
}
anyos_std::global_app_state!(State);

fn send(kind: i32, window: u32, values: [i32; 6]) {
    let output = &mut app().output;
    output.extend_from_slice(&kind.to_le_bytes());
    output.extend_from_slice(&window.to_le_bytes());
    values.iter().for_each(|v| output.extend_from_slice(&v.to_le_bytes()));
}

fn pane(id: u32) -> Option<&'static mut Pane> {
    app().panes.iter_mut().find(|p| p.id == id)
}

fn part(id: u32) -> Option<&'static mut Part> {
    app().parts.iter_mut().find(|p| p.id == id)
}

fn picture(id: u32) -> Option<&'static mut Picture> {
    part(id)?.picture.as_mut()
}

fn word(data: &[u8], index: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(index * 4..index * 4 + 4)?.try_into().ok()?))
}

/// One line without control characters.
fn text(data: &[u8], limit: usize) -> String {
    String::from_utf8_lossy(data).chars().map(|c| if c.is_control() { ' ' } else { c }).take(limit).collect()
}

fn mouse(id: u32, action: i32, x: i32, y: i32, button: u32) {
    send(event::MOUSE, id, [action, x, y, (button | ui::get_modifiers() << 8) as i32, sys::uptime_ms() as i32, 0]);
}

fn key(id: u32, down: i32, key: &ui::KeyEvent) {
    if down == 1 {
        offer_clipboard();
    }
    offer_layout();
    send(event::KEY, id, [down, key.keycode as i32, key.char_code as i32, key.modifiers as i32, sys::uptime_ms() as i32, 0]);
}

/// The layout can change at any time, for example in the menu bar.
fn offer_layout() {
    let now = crate::keys::current();
    if app().layout != Some(now) {
        app().layout = Some(now);
        let table = crate::keys::table(now);
        send(event::LAYOUT, 0, [now as i32, crate::keys::KEYS as i32, 0, 0, 0, table.len() as i32]);
        app().output.extend_from_slice(table.as_bytes());
    }
}

/// Text copied elsewhere becomes available to the program that has the focus.
fn offer_clipboard() {
    let mut bytes = vec![0; 65536];
    let length = (ui::clipboard_get(&mut bytes) as usize).min(bytes.len());
    let Ok(text) = core::str::from_utf8(&bytes[..length]) else { return };
    if text != app().clipboard {
        app().clipboard = String::from(text);
        send(event::CLIPBOARD, 0, [0, 0, 0, 0, 0, length as i32]);
        app().output.extend_from_slice(text.as_bytes());
    }
}

fn create(id: u32, data: &[u8]) -> Option<()> {
    let a = app();
    let value = |i| word(data, i);
    let (x, y, w, h, flags) = (value(0)? as i32, value(1)? as i32, value(2)?, value(3)?, value(4)?);
    if id == 0 || pane(id).is_some() || part(id).is_some() || a.panes.len() >= MAX_WINDOWS || !(1..=MAX_EDGE).contains(&w) || !(1..=MAX_EDGE).contains(&h) {
        return None;
    }
    // A program does not get windows that cover the desktop or the Dock.
    let allowed = ui::WIN_FLAG_BORDERLESS | ui::WIN_FLAG_NOT_RESIZABLE | ui::WIN_FLAG_ALWAYS_ON_TOP | ui::WIN_FLAG_NO_CLOSE
        | ui::WIN_FLAG_NO_MINIMIZE | ui::WIN_FLAG_NO_MAXIMIZE | ui::WIN_FLAG_SHADOW | ui::WIN_FLAG_NO_ACTIVATE
        | ui::WIN_FLAG_NO_FOCUS_ON_CLICK | ui::WIN_FLAG_SKIP_TASKBAR | ui::WIN_FLAG_ALPHA_HIT_TEST;
    let window = ui::Window::new_with_flags(&text(data.get(20..)?, 120), x, y, w, h, flags & allowed);
    if flags & ui::WIN_FLAG_ALPHA_HIT_TEST != 0 {
        window.set_color(0); // the desktop shows through where the program draws nothing
    }
    window.on_key_down(move |e| key(id, 1, e));
    window.on_key_up(move |e| key(id, 0, e));
    window.on_focus(move |_| {
        offer_clipboard();
        send(event::FOCUS, id, [1, 0, 0, 0, 0, 0]);
    });
    window.on_blur(move |_| send(event::FOCUS, id, [0; 6]));
    window.on_resize(move |_| {
        if let Some(p) = pane(id) {
            let (w, h) = p.window.get_size();
            if w > 0 && h > 0 {
                send(event::RESIZED, id, [w as i32, h as i32, 0, 0, 0, 0]);
            }
        }
    });
    // The program decides, it may have an unsaved document.
    window.on_close_request(move |_| send(event::CLOSE, id, [0; 6]));
    let target = ui::Control::from_id(window.id());
    for (what, phase) in [(ui::EVENT_DRAG_ENTER, drag::ENTER), (ui::EVENT_DRAG, drag::OVER), (ui::EVENT_DRAG_LEAVE, drag::LEAVE), (ui::EVENT_DROP, drag::DROP)] {
        target.on_event(what, move |_| dragged(id, phase));
    }
    window.set_appearance(a.appearance);
    a.panes.push(Pane { id, window, popup: None });
    Some(())
}

/// Files are separated by line ends on the way, as text cannot hold a NUL.
fn dragged(id: u32, phase: i32) {
    let (x, y) = ui::drag_pos().unwrap_or((0, 0));
    let effects = if phase == drag::DROP { ui::drag_effect() } else { ui::drag_allowed_effects() };
    let (payload, format) = if matches!(phase, drag::ENTER | drag::DROP) { ui::drag_get_payload() } else { (Vec::new(), ui::drag_format()) };
    let text = match format {
        ui::DND_FORMAT_FILES => ui::drag_get_files().iter().filter(|_| !payload.is_empty()).filter(|p| !p.contains('\n')).cloned().collect::<Vec<_>>().join("\n"),
        ui::DND_FORMAT_TEXT | ui::DND_FORMAT_URI_LIST => String::from_utf8_lossy(&payload).replace('\0', ""),
        _ => String::new(),
    };
    send(event::DRAG, id, [phase | (ui::get_modifiers() << 8) as i32, x, y, effects as i32, format as i32, text.len() as i32]);
    app().output.extend_from_slice(text.as_bytes());
}

/// The program saw the button go down on this canvas and moves the pointer now.
fn begin_drag(id: u32, data: &[u8]) -> Option<()> {
    let (format, effects) = (word(data, 0)?, word(data, 1)? & ui::DND_EFFECT_ALL);
    let (hot_x, hot_y, w, h) = (word(data, 2)? as i32, word(data, 3)? as i32, word(data, 4)?, word(data, 5)?);
    if w > MAX_ICON || h > MAX_ICON {
        return None;
    }
    let (image, text) = data.get(24..)?.split_at_checked(w as usize * h as usize * 4)?;
    let text = core::str::from_utf8(text).ok()?;
    let ended = move |effect: u32| send(event::DRAG, id, [drag::ENDED, 0, 0, effect as i32, 0, 0]);
    let Some(p) = picture(id).filter(|p| ui::drag_begin(&p.canvas)) else {
        ended(0);
        return Some(());
    };
    // The end takes the place of the release of the button.
    p.pressed = 0;
    match format {
        ui::DND_FORMAT_FILES => ui::drag_set_files(&text.split('\n').collect::<Vec<_>>(), effects),
        ui::DND_FORMAT_TEXT => ui::drag_set_payload(format, text.as_bytes(), effects),
        // Only the program itself understands it.
        _ => ui::drag_set_payload(ui::DND_FORMAT_CUSTOM, b"mxe", effects),
    }
    if !image.is_empty() {
        let pixels: Vec<u32> = image.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        ui::drag_set_image(&pixels, w, h, hot_x, hot_y);
    }
    Some(())
}

fn canvas(id: u32, w: u32, h: u32) -> ui::Canvas {
    let canvas = ui::Canvas::new(w, h);
    canvas.set_interactive(true);
    canvas.on_wheel(move |delta| {
        if let Some(p) = picture(id) {
            p.wheel = delta;
            let (x, y, _) = p.canvas.get_mouse();
            send(event::SCROLL, id, [x, y, delta, ui::get_modifiers() as i32, sys::uptime_ms() as i32, 0]);
        }
    });
    canvas.on_mouse_down(move |x, y, button| {
        let Some(p) = picture(id) else { return };
        // A turn of the wheel also arrives as a click.
        if core::mem::take(&mut p.wheel) == 0 {
            p.pressed = button.max(1);
            mouse(id, 1, x, y, p.pressed);
        }
    });
    canvas.on_mouse_up(move |x, y, _| {
        let Some(p) = picture(id) else { return };
        let button = core::mem::take(&mut p.pressed);
        if button != 0 {
            mouse(id, 0, x, y, button);
        }
    });
    ui::Control::from_id(canvas.id()).on_event(ui::EVENT_DRAG_END, move |_| {
        send(event::DRAG, id, [drag::ENDED, 0, 0, ui::drag_effect() as i32, 0, 0]);
    });
    canvas.on_mouse_move(move |x, y| {
        if let Some(p) = picture(id) {
            mouse(id, 2, x, y, p.pressed);
        }
    });
    canvas
}

fn known(kind: u32) -> bool {
    matches!(kind, ui::KIND_VIEW | ui::KIND_LABEL | ui::KIND_BUTTON | ui::KIND_TEXTFIELD | ui::KIND_TOGGLE
        | ui::KIND_CHECKBOX | ui::KIND_SLIDER | ui::KIND_RADIO_BUTTON | ui::KIND_PROGRESS_BAR | ui::KIND_STEPPER
        | ui::KIND_SEGMENTED | ui::KIND_SCROLL_VIEW | ui::KIND_TAB_BAR | ui::KIND_GROUP_BOX | ui::KIND_DIVIDER
        | ui::KIND_COLOR_WELL | ui::KIND_SEARCH_FIELD | ui::KIND_TEXT_AREA | ui::KIND_CANVAS | ui::KIND_DROP_DOWN
        | ui::KIND_SPINNER | ui::KIND_COMBO_BOX | ui::KIND_DATA_GRID | ui::KIND_ICON_BUTTON | ui::KIND_DATE_TIME_PICKER)
}

/// Every control of the program is an ordinary one of the desktop.
fn add(id: u32, data: &[u8]) -> Option<()> {
    let value = |i| word(data, i);
    let (parent, kind, x, y, w, h) = (value(0)?, value(1)?, value(2)? as i32, value(3)? as i32, value(4)?, value(5)?);
    let text = core::str::from_utf8(data.get(24..)?).ok()?;
    if !known(kind) || id == 0 || w.max(h) > MAX_INNER || text.len() > MAX_TEXT
        || pane(id).is_some() || part(id).is_some() || app().parts.len() >= MAX_PARTS {
        return None;
    }
    let owner = pane(parent).map(|p| p.window.id()).or_else(|| part(parent).map(|p| p.control.id()))?;
    let (control, picture) = if kind == ui::KIND_CANVAS {
        let canvas = canvas(id, w.clamp(1, MAX_EDGE), h.clamp(1, MAX_EDGE));
        (ui::Control::from_id(canvas.id()), Some(Picture { canvas, buffer: None, frame: 0, pressed: 0, wheel: 0 }))
    } else {
        (ui::Control::create(kind, text), None)
    };
    control.set_position(x, y);
    control.set_size(w, h);
    ui::Control::from_id(owner).add_child(control.id());
    let used = move |what: i32| {
        move |_: u32| {
            let Some(p) = part(id) else { return };
            let mut text = Vec::new();
            if matches!(p.kind, ui::KIND_TEXTFIELD | ui::KIND_SEARCH_FIELD | ui::KIND_TEXT_AREA | ui::KIND_COMBO_BOX) {
                // Most texts are short; the area takes no more than MAX_AREA.
                for room in [4096, MAX_TEXT, MAX_AREA] {
                    text = vec![0; room];
                    let length = p.control.get_text(&mut text) as usize;
                    text.truncate(length);
                    if length + 1 < room {
                        break;
                    }
                }
            } else if p.kind == ui::KIND_DATA_GRID {
                text = table_state(&ui::DataGrid::from_id(p.control.id()), p.control.get_state(), what).into_bytes();
            }
            let (from, to) = if p.kind == ui::KIND_TEXT_AREA {
                let area = ui::TextArea::from_id(p.control.id());
                area.selection().unwrap_or((area.cursor(), area.cursor()))
            } else if p.kind == ui::KIND_SCROLL_VIEW {
                let (x, y) = ui::ScrollView::from_id(p.control.id()).scroll_offsets();
                (x as u32, y as u32)
            } else {
                (0, 0)
            };
            send(event::CONTROL, id, [what, p.control.get_state() as i32, ui::get_modifiers() as i32, from as i32, to as i32, text.len() as i32]);
            app().output.extend_from_slice(&text);
        }
    };
    match kind {
        ui::KIND_CANVAS | ui::KIND_VIEW | ui::KIND_LABEL | ui::KIND_GROUP_BOX | ui::KIND_DIVIDER | ui::KIND_SPINNER | ui::KIND_PROGRESS_BAR => {}
        ui::KIND_BUTTON => control.on_event(ui::EVENT_CLICK, used(action::CLICK)),
        ui::KIND_ICON_BUTTON => {
            ui::IconButton::from_id(control.id()).set_centered(true);
            control.on_event(ui::EVENT_CLICK, used(action::CLICK));
        }
        _ => {
            control.on_event(ui::EVENT_CHANGE, used(action::CHANGE));
            if kind != ui::KIND_TAB_BAR {
                // For tabs it means that they can be closed.
                control.on_event(ui::EVENT_SUBMIT, used(action::SUBMIT));
            }
            control.on_event(ui::EVENT_FOCUS, used(action::FOCUS));
            control.on_event(ui::EVENT_BLUR, used(action::BLUR));
            if kind == ui::KIND_TEXT_AREA {
                let area = ui::TextArea::from_id(control.id());
                area.set_max_length(MAX_AREA as u32 - 2);
                area.keep_selection(true);
            }
            if kind == ui::KIND_DATA_GRID {
                control.on_event(ui::EVENT_CLICK, used(action::CLICK));
                control.on_context_menu(used(action::CONTEXT));
                // Only the program knows how to compare its values.
                ui::DataGrid::from_id(control.id()).set_manual_sort(true);
            }
        }
    }
    app().parts.push(Part { id, parent, kind, control, picture });
    Some(())
}

/// What the user did to a table: order, triangle, column, selected rows,
/// whether a cell is being edited, and the text of the cell last used. Numbers are -1 if there is none.
fn table_state(grid: &ui::DataGrid, row: u32, what: i32) -> String {
    let sort = grid.sort_order().map_or(-1, |(column, direction)| (column * 4 + direction) as i32);
    // Told once, and the focus arrives before the change.
    let toggled = if what == action::CHANGE { grid.take_toggled() } else { None }.map_or(-1, |row| row as i32);
    let column = u32::try_from(grid.click_column()).map_or(-1, |c| grid.display_column(c));
    let mut out = format!("{sort} {toggled} {column} ");
    let count = grid.row_count();
    let mut row_from = 0;
    while row_from < count {
        if !grid.is_row_selected(row_from) {
            row_from += 1;
            continue;
        }
        let mut end = row_from;
        while end + 1 < count && grid.is_row_selected(end + 1) {
            end += 1;
        }
        out.push_str(&format!("{row_from}-{end},"));
        row_from = end + 1;
    }
    out.push_str(if grid.is_editing() { " 1\u{1e}" } else { " 0\u{1e}" });
    if column >= 0 && row < count {
        let mut cell = vec![0; 4096];
        let length = grid.get_cell(row, column as u32, &mut cell) as usize;
        out.push_str(&String::from_utf8_lossy(&cell[..length.min(4096)]));
    }
    out
}

/// Forgets a control or window together with all that is in it.
fn forget(id: u32) {
    let parts = &mut app().parts;
    let mut gone = vec![id];
    let mut next = 0;
    while let Some(&parent) = gone.get(next) {
        gone.extend(parts.iter().filter(|p| p.parent == parent).map(|p| p.id));
        next += 1;
    }
    parts.retain(|p| !gone.contains(&p.id));
}

fn set(p: &Part, what: u32, value: u32) {
    let c = &p.control;
    let field = matches!(p.kind, ui::KIND_TEXTFIELD | ui::KIND_SEARCH_FIELD);
    let table = p.kind == ui::KIND_DATA_GRID;
    let grid = ui::DataGrid::from_id(c.id());
    match what {
        property::STATE if table => {}
        property::ROW_HEIGHT if table => grid.set_row_height(value.clamp(16, 1024)),
        property::HEADER_HEIGHT if table => grid.set_header_height(value.min(256)),
        property::MULTIPLE if table => grid.set_selection_mode((value != 0) as u32),
        property::EDITABLE if table => grid.set_editable_columns(value),
        property::EDIT_CELL if table => {
            grid.edit_cell(value / 256, value % 256);
        }
        // Scrolls there. The program sends its selection again afterwards.
        property::SHOW_ROW if table => grid.set_selected_row(value),
        property::SCROLL_X | property::SCROLL_Y if p.kind == ui::KIND_SCROLL_VIEW => {
            let view = ui::ScrollView::from_id(c.id());
            let (x, y) = view.scroll_offsets();
            let value = value.min(1 << 20) as i32;
            if what == property::SCROLL_X { view.set_scroll_offsets(value, y) } else { view.set_scroll_offsets(x, value) }
        }
        property::STATE => c.set_state(value),
        property::ENABLED => c.set_enabled(value != 0),
        property::VISIBLE => c.set_visible(value != 0),
        property::COLOR => c.set_color(value),
        property::TEXT_COLOR => c.set_text_color(value),
        property::FONT_SIZE => c.set_font_size(value.clamp(6, 200)),
        property::FONT => c.set_font(value.min(4)),
        property::FOCUS => c.focus(),
        property::FRONT => c.bring_to_front(),
        property::READ_ONLY if field => c.set_textfield_read_only(value != 0),
        property::READ_ONLY if p.kind == ui::KIND_TEXT_AREA => c.set_textarea_read_only(value != 0),
        property::PASSWORD if field => c.set_textfield_password_mode(value != 0),
        // All characters from the first number to the second one, 16 bits each.
        property::SELECTION if field => c.set_textfield_selection(value & 0xffff, value >> 16),
        property::FLAT if p.kind == ui::KIND_DROP_DOWN => c.set_style(ui::STYLE_FLAT, value),
        property::FLAT if p.kind == ui::KIND_ICON_BUTTON => ui::IconButton::from_id(c.id()).set_flat_style(value != 0),
        property::ALIGNMENT if p.kind == ui::KIND_LABEL => c.set_state(value.min(2)),
        _ => {}
    }
}

fn set_table(grid: &ui::DataGrid, what: u32, text: &str) {
    match what {
        property::COLUMNS => grid.set_columns_raw(text.as_bytes()),
        property::ITEMS if text.is_empty() => grid.set_row_count(0),
        property::ITEMS => {
            // Keep the place in a table that only got new values.
            let place = grid.scroll_offset();
            grid.set_data_raw(text.as_bytes());
            grid.set_scroll_offset(place);
        }
        property::TREE => {
            let rows = text.as_bytes().chunks_exact(2);
            let level = |c: u8| c.saturating_sub(b'0') as u16;
            grid.set_row_indents(&rows.clone().map(|r| level(r[0]) * 16).collect::<Vec<_>>());
            grid.set_disclosure(&rows.map(|r| level(r[1]).min(2) as u8).collect::<Vec<_>>());
        }
        property::ROWS => {
            grid.set_selected_row(u32::MAX);
            for range in text.split(',') {
                let Some((from, to)) = range.split_once('-') else { continue };
                let (Ok(from), Ok(to)) = (from.parse::<u32>(), to.parse::<u32>()) else { continue };
                (from..=to.min(grid.row_count().saturating_sub(1))).for_each(|row| grid.set_row_selected(row, true));
            }
        }
        _ => {}
    }
}

fn set_text(p: &Part, what: u32, text: &str) {
    match (what, p.kind) {
        (_, ui::KIND_DATA_GRID) if what != property::TOOLTIP => set_table(&ui::DataGrid::from_id(p.control.id()), what, text),
        (property::TEXT, _) => p.control.set_text(text),
        (property::TOOLTIP, _) => p.control.set_tooltip(text),
        (property::SELECTED, ui::KIND_TEXT_AREA) => {
            if let Some((Ok(from), Ok(to))) = text.split_once(' ').map(|(a, b)| (a.parse(), b.parse())) {
                ui::TextArea::from_id(p.control.id()).set_selection(from, to);
            }
        }
        (property::PLACEHOLDER, ui::KIND_COMBO_BOX) => p.control.set_combobox_placeholder(text),
        (property::PLACEHOLDER, ui::KIND_TEXTFIELD | ui::KIND_SEARCH_FIELD) => p.control.set_textfield_placeholder(text),
        (property::ITEMS, ui::KIND_COMBO_BOX) => p.control.set_combobox_items(text),
        (property::ITEMS, _) => p.control.set_text(text),
        _ => {}
    }
}

/// A small picture inside a control: of the button itself, or of a segment
/// or a cell. Physical pixels; without any the picture goes away.
fn icon(p: &Part, data: &[u8]) -> Option<()> {
    let [column, row, symbol, w, h] = [word(data, 0)?, word(data, 1)?, word(data, 2)?, word(data, 3)?, word(data, 4)?];
    let bytes = data.get(20..)?;
    if w > MAX_ICON || h > MAX_ICON || bytes.len() != w as usize * h as usize * 4 {
        return None;
    }
    let pixels: Vec<u32> = bytes.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let id = p.control.id();
    match p.kind {
        ui::KIND_ICON_BUTTON if !pixels.is_empty() => {
            // A button with text would change its size to fit both.
            let (width, height) = p.control.get_size();
            ui::IconButton::from_id(id).set_pixels(&pixels, w, h);
            p.control.set_size(width, height);
        }
        ui::KIND_SEGMENTED => ui::SegmentedControl::from_id(id).set_icon(column, &pixels, w, h, symbol != 0),
        ui::KIND_DATA_GRID => {
            let grid = ui::DataGrid::from_id(id);
            if row < grid.row_count() && column < MAX_COLUMNS {
                grid.set_cell_icon(row, column, &pixels, w, h);
            }
        }
        _ => {}
    }
    Some(())
}

fn buffer(id: u32, data: &[u8]) -> Option<()> {
    let a = app();
    let (w, h) = (word(data, 0)?, word(data, 1)?);
    if a.descriptors.is_empty() {
        return None;
    }
    let fd = a.descriptors.remove(0);
    let target = picture(id).filter(|_| (1..=MAX_EDGE).contains(&w) && (1..=MAX_EDGE).contains(&h));
    let Some(p) = target else {
        fs::close(fd);
        return None;
    };
    p.buffer = Some((LxeBuffer::memory(fd, w as usize * h as usize * 4).ok()?, w, h));
    p.canvas.set_pixel_size(w, h).then_some(())
}

fn print(id: u32, data: &[u8]) -> Option<()> {
    let [owner, setup, copies, first, last, landscape, width, height] = {
        let mut all = [0; 8];
        for (i, v) in all.iter_mut().enumerate() {
            *v = word(data, i)?;
        }
        all
    };
    let title = shortened(core::str::from_utf8(data.get(32..)?).ok()?, 60);
    let points = |v: u32| v.clamp(7_200, 1_440_000) as f64 / 100.;
    let options = ui::PrintOptions {
        copies,
        range: (first > 0 && first <= last).then_some((first, last)),
        paper: (points(width), points(height)),
        landscape: landscape != 0,
    };
    let done = move |target: i32, o: ui::PrintOptions| {
        let paper = format!("{:.2} {:.2}", o.paper.0, o.paper.1);
        let (first, last) = o.range.unwrap_or((0, 0));
        send(event::PRINTED, id, [target, o.copies as i32, first as i32, last as i32, o.landscape as i32, paper.len() as i32]);
        app().output.extend_from_slice(paper.as_bytes());
    };
    let owner = pane(owner).map(|p| &p.window);
    if setup != 0 {
        ui::PrintDialog::page_setup(owner, options, move |c| done(c.is_some() as i32, c.unwrap_or(options)));
    } else {
        ui::PrintDialog::show(owner, title, options, move |c| match c {
            Some((ui::PrintTarget::Printer, o)) => {
                app().jobs += 1;
                done(1, o);
            }
            Some((ui::PrintTarget::Pdf, o)) => done(2, o),
            None => done(0, options),
        });
    }
    Some(())
}

fn spool(data: &[u8]) -> Option<()> {
    let a = app();
    let (size, copies) = (word(data, 0)? as usize, word(data, 1)?);
    if a.descriptors.is_empty() {
        return None;
    }
    let fd = a.descriptors.remove(0);
    if a.jobs == 0 || size == 0 || size > anyos_std::printing::MAX_PDF_BYTES {
        fs::close(fd);
        a.jobs = a.jobs.saturating_sub(1);
        ui::show_notification(i18n::t("Not printed"), i18n::t("The document is too large for the printer."), None, 5000);
        return Some(());
    }
    a.jobs -= 1;
    let buffer = LxeBuffer::memory(fd, size.next_multiple_of(4)).ok()?;
    let mut file: Vec<u8> = buffer.words().iter().flat_map(|w| w.load(Ordering::Relaxed).to_le_bytes()).collect();
    file.truncate(size);
    libprint::submit(file, copies);
    Some(())
}

/// The desktop asks the user before any sound comes.
fn record(data: &[u8]) -> Option<()> {
    let a = app();
    if word(data, 0)? == 0 {
        a.microphone.pause();
        return Some(());
    }
    if a.descriptors.is_empty() {
        return None;
    }
    let buffer = LxeBuffer::memory(a.descriptors.remove(0), microphone::BYTES).ok()?;
    a.microphone.start(buffer);
    Some(())
}

fn secret(data: &[u8]) -> Option<()> {
    let a = app();
    let (what, number, length) = (word(data, 0)?, word(data, 1)?, word(data, 2)?);
    if a.descriptors.is_empty() {
        return None;
    }
    let buffer = LxeBuffer::memory(a.descriptors.remove(0), secrets::BYTES).ok()?;
    secrets::answer(a.secrets.as_deref(), &buffer, what as u8, number, length as usize);
    Some(())
}

/// A picture of a control for cells. The program waits for the word behind the
/// pixels: 1 is a picture, 2 none.
fn draw(data: &[u8]) -> Option<()> {
    let a = app();
    if a.descriptors.is_empty() {
        return None;
    }
    let fd = a.descriptors.remove(0);
    let sizes = || {
        let [w, h, width, height] = [word(data, 4)?, word(data, 5)?, word(data, 6)?, word(data, 7)?];
        let fits = |v: u32| (1..=MAX_EDGE).contains(&v);
        (fits(w) && fits(h) && fits(width) && fits(height) && width * height <= MAX_DRAWN).then_some([w, h, width, height])
    };
    let Some([w, h, width, height]) = sizes() else {
        fs::close(fd);
        return None;
    };
    let count = width as usize * height as usize;
    let buffer = LxeBuffer::memory(fd, (count + 1) * 4).ok()?;
    let text = core::str::from_utf8(data.get(32..)?).ok()?;
    let mut pixels = anyos_std::vec![0; count];
    let (kind, look) = (word(data, 0)?, [word(data, 1)?, word(data, 2)? & 15 | a.appearance << 4, word(data, 3)?]);
    let drawn = known(kind) && ui::draw_control(kind, look, (w, h), text, &mut pixels, width, height);
    for (target, pixel) in buffer.words().iter().zip(&pixels) {
        target.store(multiplied(*pixel), Ordering::Relaxed);
    }
    buffer.words()[count].store(if drawn { 1 } else { 2 }, Ordering::Release);
    Some(())
}

fn multiplied(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    let part = |shift: u32| (((pixel >> shift & 255) * alpha + 127) / 255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}

/// Colours of a macOS program are multiplied by their alpha, those of a canvas are not.
fn straight(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    if alpha == 255 || alpha == 0 {
        return pixel;
    }
    let part = |shift: u32| (((pixel >> shift & 255) * 255 + alpha / 2) / alpha).min(255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}

fn frame(id: u32, data: &[u8]) -> Option<()> {
    let p = picture(id)?;
    let (buffer, w, h) = p.buffer.as_ref()?;
    let [x, y, width, height] = [word(data, 0)?, word(data, 1)?, word(data, 2)?, word(data, 3)?];
    if x.checked_add(width)? > *w || y.checked_add(height)? > *h {
        return None;
    }
    let (target, stride) = (p.canvas.get_buffer(), p.canvas.get_stride() as usize);
    if target.is_null() || stride != *w as usize || p.canvas.get_height() != *h {
        return None;
    }
    for row in y as usize..(y + height) as usize {
        let start = row * stride + x as usize;
        // SAFETY: both have w * h pixels, the rectangle lies inside.
        let line = unsafe { core::slice::from_raw_parts_mut(target.add(start), width as usize) };
        for (pixel, source) in line.iter_mut().zip(&buffer.words()[start..]) {
            *pixel = straight(source.load(Ordering::Relaxed));
        }
    }
    p.frame = p.frame.wrapping_add(1).max(1);
    p.canvas.set_state(p.frame);
    send(event::SHOWN, id, [0; 6]);
    Some(())
}

/// None ends the connection: the program does not keep to the protocol.
fn handle(kind: u32, id: u32, data: &[u8]) -> Option<()> {
    if kind == message::CREATE {
        return create(id, data);
    }
    if kind == message::CLIPBOARD {
        let text = core::str::from_utf8(data).ok()?;
        app().clipboard = String::from(text);
        ui::clipboard_set(text);
        return Some(());
    }
    match kind {
        message::BUFFER => return buffer(id, data),
        message::DRAW => return draw(data),
        message::DRAG => return begin_drag(id, data),
        message::PRINT => return print(id, data),
        message::SPOOL => return spool(data),
        message::RECORD => return record(data),
        message::SECRET => return secret(data),
        message::APPEARANCE => {
            let look = word(data, 0).filter(|v| *v <= 2)?;
            app().appearance = look;
            for p in &app().panes {
                p.window.set_appearance(look);
            }
            return Some(());
        }
        message::ACCEPT => {
            pane(id)?;
            match word(data, 0)? {
                0 => ui::drag_reject(),
                effect => drop(ui::drag_accept(effect)),
            }
            return Some(());
        }
        message::FRAME => return frame(id, data),
        message::ADD => return add(id, data),
        _ => {}
    }
    if let Some(p) = part(id) {
        match kind {
            message::REMOVE => {
                p.control.remove();
                forget(id);
            }
            message::PLACE => {
                let (w, h) = (word(data, 2)?, word(data, 3)?);
                if w.max(h) > MAX_INNER {
                    return None;
                }
                p.control.set_position(word(data, 0)? as i32, word(data, 1)? as i32);
                p.control.set_size(w, h);
            }
            message::SET => set(p, word(data, 0)?, word(data, 1)?),
            message::PICTURE => return icon(p, data),
            message::TEXT => set_text(p, word(data, 0)?, core::str::from_utf8(data.get(4..)?).ok()?),
            _ => {}
        }
        return Some(());
    }
    if kind == message::PICK {
        let (owner, wishes) = (word(data, 0)?, word(data, 1)?);
        let text = String::from(core::str::from_utf8(data.get(8..)?).ok()?);
        if wishes == 0 {
            if app().picking == id {
                ui::FilePanel::cancel();
            } else if app().pick.as_ref().is_some_and(|p| p.0 == id) {
                app().pick = None;
                picked(id, "");
            }
        } else if let Some(old) = app().pick.replace((id, owner, wishes, text)) {
            picked(old.0, "");
        }
        return Some(());
    }
    if kind == message::OPEN {
        open(word(data, 0)?, core::str::from_utf8(data.get(4..)?).ok()?);
        return Some(());
    }
    if kind == message::NOTE {
        let note = core::str::from_utf8(data).ok()?;
        let (title, text) = note.split_once('\x1F')?;
        ui::show_notification(shortened(title, 80), shortened(text, 300), None, 5000);
        return Some(());
    }
    let p = pane(id)?;
    let size = || Some((word(data, 0)?, word(data, 1)?)).filter(|(w, h)| (1..=MAX_EDGE).contains(w) && (1..=MAX_EDGE).contains(h));
    match kind {
        message::DROPS => ui::Control::from_id(p.window.id()).set_drop_target(word(data, 0)? != 0),
        message::DESTROY => {
            p.window.destroy();
            app().panes.retain(|p| p.id != id);
            forget(id);
        }
        message::TITLE => p.window.set_title(&text(data, 120)),
        message::SIZE => {
            let (w, h) = size()?;
            p.window.resize(w, h);
        }
        message::MOVE => p.window.move_to(word(data, 0)? as i32, word(data, 1)? as i32),
        message::VISIBLE => p.window.set_visible(word(data, 0)? != 0),
        message::MODAL => {
            // The owner gets no input until this window is gone.
            let owner = word(data, 0)?;
            if let Some(o) = pane(owner).filter(|_| owner != id) {
                p.window.set_modal(&o.window);
            }
        }
        message::LIMITS => {
            let (w, h) = size()?;
            p.window.set_min_size(w, h);
        }
        message::MENU if data.len() <= 65536 => {
            ui::MenuBar::set(p.window.id(), data).on_item(move |e| send(event::MENU, id, [e.item_id as i32, 0, 0, 0, 0, 0]));
        }
        message::POPUP if data.len() <= 65536 => {
            let (x, y) = (word(data, 0)? as i32, word(data, 1)? as i32);
            let menu = ui::ContextMenu::new(core::str::from_utf8(data.get(8..)?).ok()?);
            // Item 0: closed without a choice.
            let chosen = Rc::new(Cell::new(false));
            let choice = chosen.clone();
            menu.on_item_click(move |e| {
                choice.set(true);
                send(event::MENU, id, [e.index as i32 + 1, 1, 0, 0, 0, 0]);
            });
            menu.on_close(move || {
                if !chosen.get() {
                    send(event::MENU, id, [0, 1, 0, 0, 0, 0]);
                }
            });
            let owner = ui::Control::from_id(p.window.id());
            owner.set_context_menu(&menu);
            owner.open_popup_at(x, y);
            // The window must not show it by itself later.
            owner.set_context_menu(&ui::Control::from_id(0));
            if let Some(old) = p.popup.replace(ui::Control::from_id(menu.id())) {
                old.remove();
            }
        }
        _ => {}
    }
    Some(())
}

fn flush() {
    let a = app();
    while !a.output.is_empty() {
        let written = a.stream.write(&a.output);
        if written <= 0 {
            // A program that does not read loses its connection some time.
            if a.output.len() > 4 * MAX_MESSAGE {
                a.output.clear();
            }
            return;
        }
        a.output.drain(..written as usize);
    }
}

/// Say which request was left out, but not without end.
fn refused(kind: u32, id: u32, data: &[u8]) {
    let a = app();
    a.refused += 1;
    if a.refused <= 20 {
        let first: Vec<i32> = (0..6).map_while(|i| word(data, i)).map(|v| v as i32).collect();
        println!("mxe: request {} for {} left out, {} bytes, {:?}", kind, id, data.len(), first);
    }
}

/// Handle everything the program has sent. None after it has gone.
fn receive() -> Option<bool> {
    let a = app();
    let mut busy = false;
    let mut chunk = [0; 16384];
    while a.input.len() < 2 * MAX_MESSAGE {
        match a.stream.available() {
            Some(0) => break,
            Some(_) => {}
            // What it sent before it went still counts.
            None if busy => break,
            None => return None,
        }
        let mut fds = [0; LXE_MAX_FDS];
        let (n, count) = a.stream.receive(&mut chunk, &mut fds).ok()?;
        if n == 0 {
            break;
        }
        a.descriptors.extend_from_slice(&fds[..count]);
        a.input.extend_from_slice(&chunk[..n]);
        busy = true;
    }
    let input = core::mem::take(&mut a.input);
    let mut rest = &input[..];
    while let (Some(kind), Some(id), Some(length)) = (word(rest, 0), word(rest, 1), word(rest, 2)) {
        let length = length as usize;
        if length > MAX_MESSAGE {
            return None;
        }
        let Some(data) = rest.get(12..12 + length) else { break };
        // One request that cannot be done must not close every window of the program.
        if handle(kind, id, data).is_none() {
            refused(kind, id, data);
        }
        rest = &rest[12 + length..];
    }
    a.input = rest.to_vec();
    Some(busy)
}

/// Show the file dialog of libanyui. The program goes on meanwhile.
fn pick((id, owner, wishes, text): (u32, u32, u32, String)) {
    app().picking = id;
    let timer = ui::set_timer(10, || {
        let a = app();
        a.helpers.welcome();
        if !a.gone && receive().is_none() {
            a.gone = true;
        }
        if a.gone {
            ui::FilePanel::cancel();
        }
        flush();
    });
    let mut texts = text.split('\x1F');
    let mut next = || texts.next().unwrap_or("");
    let paths = ui::FilePanel {
        owner: pane(owner).map_or(0, |p| p.window.id()),
        files: wishes & 1 != 0,
        folders: wishes & 2 != 0,
        many: wishes & 4 != 0,
        save: wishes & 8 != 0,
        hidden: wishes & 16 != 0,
        packages: wishes & 32 != 0,
        folder: next(),
        name: next(),
        title: next(),
        action: next(),
        kinds: next(),
        ..Default::default()
    }
    .run()
    .join("\x1E");
    ui::kill_timer(timer);
    app().picking = 0;
    picked(id, &paths);
}

fn shortened(text: &str, most: usize) -> &str {
    let end = (0..=most.min(text.len())).rev().find(|&i| text.is_char_boundary(i));
    &text[..end.unwrap_or(0)]
}

/// Pages go to the browser, files to the application for their type. Programs
/// are not started this way.
fn open(kind: u32, target: &str) {
    if target.chars().any(char::is_control) {
        return;
    }
    let page = target.starts_with("https://") || target.starts_with("http://");
    match kind {
        1 if page && !target.contains(' ') => {
            // A program such as `open` ends at once. The request must arrive before.
            if let Some(launch) = process::launch_app_async("/Applications/Surf.app", &format!("Surf {}", target)) {
                for _ in 0..40 {
                    if launch.poll().is_some() {
                        break;
                    }
                    process::sleep(25);
                }
            }
        }
        2 if target.starts_with('/') && !target.trim_end_matches('/').ends_with(".app") => {
            // The Finder asks before it starts a program, and says what does not work.
            present(target);
        }
        // The folder that the file is in.
        3 if target.starts_with('/') => {
            let folder = target.trim_end_matches('/').rsplit_once('/').map_or("/", |(folder, _)| if folder.is_empty() { "/" } else { folder });
            present(folder);
        }
        _ => {}
    }
}

/// Stays open when the program that asked for it ends.
fn present(path: &str) {
    process::detach(process::spawn("/System/bin/open", &format!("open --choose {}", path)));
}

/// Every request gets exactly one answer.
fn picked(id: u32, paths: &str) {
    send(event::PICKED, id, [0, 0, 0, 0, 0, paths.len() as i32]);
    app().output.extend_from_slice(paths.as_bytes());
}

fn connect(stream: LxeStream, helpers: Helpers) -> bool {
    let _ = anyos_std::ui::window::compositor_channel();
    if !ui::init() {
        println!("mxe: no display");
        return false;
    }
    // The program drops what a window may not have while another one is modal.
    ui::Window::block_owners_only(true);
    i18n::init();
    let scale = ui::theme::get_scale_factor();
    let (mut w, mut h) = (0, 0);
    libsyscall::screen_size(&mut w, &mut h);
    let (w, h) = (dpi::logical_size(w, scale), dpi::logical_size(h, scale));
    let (x, y, aw, ah) = anyos_std::display::primary_work_area(w, h).unwrap_or((0, 0, w, h));
    unsafe {
        APP = Some(State {
            stream,
            output: Vec::new(),
            input: Vec::new(),
            descriptors: Vec::new(),
            panes: Vec::new(),
            parts: Vec::new(),
            clipboard: String::new(),
            refused: 0,
            scale,
            closing: None,
            pick: None,
            picking: 0,
            jobs: 0,
            gone: false,
            layout: None,
            appearance: 0,
            helpers,
            microphone: Microphone::default(),
            secrets: None,
        });
    }
    // Three events: the screen, if there is a microphone, and the part of the
    // screen that windows may use. The last one ends the greeting.
    send(event::HELLO, 0, [1, app().scale as i32, w as i32, h as i32, (ui::get_theme() == 0) as i32, 0]);
    offer_layout();
    send(event::HELLO, 0, [3, audio::input_gain(None).is_some() as i32, 0, 0, 0, 0]);
    send(event::HELLO, 0, [2, x as i32, y as i32, aw as i32, ah as i32, 0]);
    true
}

/// The name under which a program finds this side.
pub fn listen() -> Option<(LxeStream, String)> {
    let name = format!("@mxe-{}", process::getpid());
    LxeStream::listen(&name).ok().map(|l| (l, name))
}

/// Serve the program until it ends. Returns its status.
pub fn serve(tid: u32, program: &str, listener: Option<LxeStream>, keys: Option<Keys>, home: &str) -> u32 {
    if listener.is_none() {
        return process::waitpid(tid);
    }
    let mut helpers = Helpers { listener, keys, program: program.into(), running: Vec::new(), count: 0 };
    // A program that replaces itself with `exec` loses its connection and opens
    // a new one. LibreOffice does that after its first start.
    loop {
        let began = sys::uptime_ms();
        let stream = loop {
            let status = process::try_waitpid(tid);
            if status != process::STILL_RUNNING {
                return status;
            }
            if let Some(keys) = &mut helpers.keys {
                keys.tend();
            }
            if let Some(Ok(Some(stream))) = helpers.listener.as_ref().map(|l| l.accept()) {
                break stream;
            }
            // Most command line programs end soon, the others can wait a little.
            process::sleep(if sys::uptime_ms().wrapping_sub(began) < 1000 { 2 } else { 20 });
        };
        if !connect(stream, helpers) {
            return process::waitpid(tid);
        }
        if let Some(status) = show(program, Some(tid), Inbox::open(home, program)) {
            return status;
        }
        helpers = core::mem::take(&mut app().helpers);
    }
}

/// The windows of a program that `program` has started and that was sent here.
pub fn help(name: &str, program: &str) {
    let Ok(listener) = LxeStream::listen_for_siblings(name) else { return };
    let began = sys::uptime_ms();
    let stream = loop {
        if let Ok(Some(stream)) = listener.accept() {
            break stream;
        }
        if sys::uptime_ms().wrapping_sub(began) > PATIENCE_MS {
            return;
        }
        process::sleep(2);
    };
    let helpers = Helpers { listener: None, keys: None, program: String::new(), running: Vec::new(), count: 0 };
    if connect(stream, helpers) {
        show(program, None, None);
    }
}

/// Until the program ends or closes the connection. Returns its status when it
/// is known. Without a `tid`, the end of the connection is all there is.
fn show(program: &str, tid: Option<u32>, inbox: Option<Inbox>) -> Option<u32> {
    let file = match program.find(".app/Contents/") {
        Some(end) => &program[..end],
        None => program,
    };
    app().microphone.name = text(file.rsplit('/').next().unwrap_or(file).as_bytes(), 31);
    app().microphone.program = tid.unwrap_or(0);
    // Only for the program that this `mxe` started itself: the command line of a
    // helper could name any other.
    app().secrets = tid.and_then(|_| secrets::folder(program));
    let status = attend(program, tid, inbox);
    app().microphone.end();
    // A program may end right after it has printed.
    while libprint::tend() {
        ui::run_once();
        process::sleep(8);
    }
    status
}
fn attend(program: &str, tid: Option<u32>, inbox: Option<Inbox>) -> Option<u32> {
    let _shown = crate::dock::announce(program);
    let mut last = sys::uptime_ms();
    loop {
        if let Some(tid) = tid {
            let status = process::try_waitpid(tid);
            if status != process::STILL_RUNNING {
                // Its last wishes may still be on the way, such as a print job.
                while !app().gone && receive() == Some(true) {}
                return Some(status);
            }
        }
        app().helpers.welcome();
        for file in inbox.as_ref().map(Inbox::take).into_iter().flatten() {
            send(event::OPEN, 0, [0, 0, 0, 0, 0, file.len() as i32]);
            app().output.extend_from_slice(file.as_bytes());
            ui::focus_by_tid(process::getpid());
        }
        // Without windows the toolkit reports the end, but the program can open one later.
        let ended = !app().panes.is_empty() && !ui::run_once();
        let now = sys::uptime_ms();
        match receive().filter(|_| !app().gone) {
            Some(true) => last = now,
            Some(false) => {}
            None => {
                app().panes.drain(..).for_each(|p| p.window.destroy());
                app().descriptors.drain(..).for_each(|fd| {
                    fs::close(fd);
                });
                ui::run_once();
                return None;
            }
        }
        libprint::tend();
        if app().microphone.tend() {
            ui::show_notification(&app().microphone.name, i18n::t("There is no free microphone for this app."), None, 5000);
        }
        if let Some(wishes) = app().pick.take() {
            pick(wishes);
            continue;
        }
        let a = app();
        if ended && a.closing.is_none() && !a.panes.is_empty() {
            send(event::CLOSE, 0, [0; 6]);
            a.closing = Some(now);
        }
        flush();
        if a.closing.is_some_and(|since| now.wrapping_sub(since) > PATIENCE_MS) {
            tid.map(process::kill);
            return None;
        }
        process::sleep(if now.wrapping_sub(last) < 500 { 2 } else { 8 });
    }
}
