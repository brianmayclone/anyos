//! The terminals of the lower panel: shells of anyOS and LXE, and those of
//! extensions, which may also draw the content themselves.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use anyos_std::json::Value;
use anyos_std::{ipc, process};
use libanyui_client as ui;
use libterminal::{Palette, TerminalBuffer, ATTR_REVERSE, ATTR_STRIKETHROUGH, ATTR_UNDERLINE, COLOR_FG};
use ui::Widget;

use crate::logic::{extensions, lsp, workspace};

const PAD: i32 = 6;
const MONO: u32 = 4;
const WHEEL_LINES: usize = 3;
const SHELL: &str = "/System/bin/sh";

type Place = (usize, usize);

struct Terminal {
    id: u32,
    name: String,
    buf: TerminalBuffer,
    input: u32,
    output: u32,
    /// 0 when an extension writes the content itself.
    tid: u32,
    /// Made by an extension, which wants to know what happens to it.
    foreign: bool,
    /// Without a terminal of the kernel; the size goes between the keys.
    raw: bool,
    ended: bool,
    /// An extension works with it and has not shown it yet.
    hidden: bool,
    /// Its output stays readable when the program has ended well.
    stays: bool,
    /// Text for the program that did not fit into its input yet.
    unsent: Vec<u8>,
    marked: Option<(Place, Place)>,
}

pub struct Terminals {
    pub panel: ui::View,
    list: ui::DropDown,
    canvas: ui::Canvas,
    close: ui::PlainButton,
    items: Vec<Terminal>,
    active: usize,
    next: u32,
    focused: bool,
    /// Whether the key the terminal just saw was for the program.
    took_key: Option<bool>,
    folder: String,
    font: u16,
    cell: (i32, i32),
    size: (usize, usize),
    dragging: bool,
    dirty: bool,
}

fn palette() -> Palette {
    if ui::get_theme() == 1 {
        (
            [0xFF24292F, 0xFFCF222E, 0xFF116329, 0xFF7D4E00, 0xFF0969DA, 0xFF8250DF, 0xFF1B7C83, 0xFF6E7781],
            [0xFF57606A, 0xFFA40E26, 0xFF1A7F37, 0xFF633C01, 0xFF218BFF, 0xFFA475F9, 0xFF3192AA, 0xFF8C959F],
        )
    } else {
        (
            [0xFF3B3F46, 0xFFE06C75, 0xFF98C379, 0xFFE5C07B, 0xFF61AFEF, 0xFFC678DD, 0xFF56B6C2, 0xFFD0D4DB],
            [0xFF7F848E, 0xFFF0808A, 0xFFB0DC90, 0xFFF5D38F, 0xFF7FC4FF, 0xFFDA94EE, 0xFF70D0DC, 0xFFFFFFFF],
        )
    }
}

fn terminals() -> &'static mut Terminals {
    &mut crate::app().terminals
}

/// Whether Linux programs of this folder can have a shell of their own.
fn linux_shell() -> bool {
    crate::util::path::exists(&format!("{}/bin/bash", workspace::LINUX))
}

impl Terminals {
    pub fn new(font: u16) -> Self {
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_FILL);
        panel.set_color(tc.editor_bg);
        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(400, 34);
        header.set_color(tc.editor_bg);
        panel.add(&header);
        // The first one added is the rightmost.
        let tool = |icon: &str, tip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 3, 4, 3);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text_secondary, 16);
            button.set_tooltip(tip);
            header.add(&button);
            button
        };
        let close = tool("trash", t("Close Terminal"));
        let add = tool("plus", t("New Terminal"));
        let list = ui::DropDown::new("");
        list.set_position(6, 3);
        list.set_size(240, 28);
        header.add(&list);
        let canvas = ui::Canvas::new(400, 200);
        canvas.set_dock(ui::DOCK_FILL);
        canvas.set_console_input();
        panel.add(&canvas);

        add.on_click(|_| ask_new());
        close.on_click(|_| terminals().close_active());
        list.on_selection_changed(|e| {
            let s = terminals();
            let chosen = s.visible().nth(e.index as usize);
            if let Some(index) = chosen {
                s.active = index;
                s.selected();
            }
        });
        canvas.on_focus_raw(focus_changed, 1);
        canvas.on_blur_raw(focus_changed, 0);
        canvas.on_key_down(|e| terminals().key(e));
        canvas.on_wheel(|dz| {
            let s = terminals();
            if let Some(item) = s.items.get_mut(s.active) {
                match dz {
                    1.. => item.buf.scroll_up(dz as usize * WHEEL_LINES),
                    _ => item.buf.scroll_down(dz.unsigned_abs() as usize * WHEEL_LINES),
                }
                s.dirty = true;
            }
        });
        canvas.on_mouse_down(|x, y, button| {
            let s = terminals();
            s.focus();
            if button == 1 {
                let place = s.place(x, y);
                if let Some(item) = s.items.get_mut(s.active) {
                    item.marked = Some((place, place));
                    s.dragging = true;
                }
                s.dirty = true;
            }
        });
        canvas.on_mouse_move(|x, y| {
            let s = terminals();
            if s.dragging {
                let place = s.place(x, y);
                if let Some((_, end)) = s.items.get_mut(s.active).and_then(|i| i.marked.as_mut()) {
                    *end = place;
                }
                s.dirty = true;
            }
        });
        canvas.on_mouse_up(|_, _, _| {
            let s = terminals();
            s.dragging = false;
            if let Some(item) = s.items.get_mut(s.active) {
                item.marked = item.marked.filter(|(from, to)| from != to);
            }
            s.dirty = true;
        });
        let menu = ui::ContextMenu::new(&[t("Copy"), t("Paste"), t("Clear")].join("|"));
        panel.add(&menu);
        canvas.set_context_menu(&menu);
        menu.on_item_click(|e| {
            let s = terminals();
            match e.index {
                0 => s.copy(),
                1 => s.paste(),
                _ => s.clear(),
            }
        });

        Self {
            panel,
            list,
            canvas,
            close,
            items: Vec::new(),
            active: usize::MAX,
            next: 1,
            focused: false,
            took_key: None,
            folder: String::from("/Users/Shared"),
            font,
            cell: cell_size(font),
            size: (80, 24),
            dragging: false,
            dirty: true,
        }
    }

    /// New shells start in this folder.
    pub fn set_folder(&mut self, folder: &str) {
        self.folder = String::from(folder);
    }

    pub fn set_font(&mut self, font: u16) {
        self.font = font;
        self.cell = cell_size(font);
        self.dirty = true;
    }

    /// Light or dark has changed.
    pub fn recolor(&mut self) {
        self.dirty = true;
    }

    /// The tab is in front. The first look at it starts a shell.
    pub fn shown(&mut self) {
        if self.visible().next().is_none() {
            let linux = workspace::relative(&self.folder, workspace::LINUX).is_some() && linux_shell();
            self.add_shell(linux);
        }
        self.focus();
    }

    fn focus(&mut self) {
        // Focus from a program does not come back as an event.
        self.canvas.focus();
        self.focused = true;
        self.dirty = true;
    }

    fn add_shell(&mut self, linux: bool) {
        let folder = self.folder.clone();
        if linux {
            let inside = workspace::relative(&folder, workspace::LINUX).unwrap_or("/root");
            let command = format!("lxe run --user /usr/bin/env -C {inside} TERM=xterm-256color /bin/bash -i");
            self.start(0, "Linux", "/System/bin/lxe", &command);
        } else {
            anyos_std::fs::chdir(&folder);
            let (columns, rows) = self.size;
            self.start(0, "anyOS", SHELL, &format!("sh -t {columns} {rows}"));
        }
    }

    /// `id` is 0 for a terminal of the user.
    fn start(&mut self, id: u32, name: &str, program: &str, command: &str) -> bool {
        let number = self.next;
        let owner = format!("anycode:{}:term{number}", process::getpid());
        let input = ipc::pipe_create(&format!("{owner}:in"));
        let output = ipc::pipe_create(&format!("{owner}:out"));
        let tid = if input == 0 || output == 0 || command.len() > 255 {
            u32::MAX
        } else {
            // The shell of anyOS edits its line itself.
            let spawn = if program == SHELL { process::spawn_streams } else { process::spawn_piped_full };
            spawn(program, command, output, input)
        };
        if tid == u32::MAX {
            for pipe in [input, output] {
                if pipe != 0 {
                    ipc::pipe_close(pipe);
                }
            }
            crate::app().status.set_analysis_status(t("The terminal could not be started"));
            return false;
        }
        self.add(id, name, input, output, tid);
        if let Some(item) = self.items.last_mut() {
            item.raw = program == SHELL;
            item.resized(self.size);
        }
        true
    }

    fn add(&mut self, id: u32, name: &str, input: u32, output: u32, tid: u32) {
        let (columns, rows) = self.size;
        let number = self.next;
        self.next += 1;
        let same = self.items.iter().filter(|i| i.name == name || i.name.starts_with(&format!("{name} ("))).count();
        self.items.push(Terminal {
            id: if id == 0 { number | 1 << 31 } else { id },
            name: if same == 0 { String::from(name) } else { format!("{name} ({})", same + 1) },
            buf: TerminalBuffer::new(columns, rows, palette),
            input,
            output,
            tid,
            foreign: id != 0,
            raw: false,
            ended: false,
            hidden: false,
            stays: false,
            unsent: Vec::new(),
            marked: None,
        });
        self.active = self.items.len() - 1;
        self.update_list();
    }

    fn visible(&self) -> impl Iterator<Item = usize> + '_ {
        self.items.iter().enumerate().filter(|(_, item)| !item.hidden).map(|(index, _)| index)
    }

    fn update_list(&mut self) {
        let visible: Vec<usize> = self.visible().collect();
        let names: Vec<&str> = visible.iter().map(|i| self.items[*i].name.as_str()).collect();
        self.list.set_items(&names.join("|"));
        // A closed one gives way to its neighbour.
        let place = visible.iter().position(|i| *i >= self.active).unwrap_or(visible.len().saturating_sub(1));
        self.active = visible.get(place).copied().unwrap_or(usize::MAX);
        self.list.set_state(place as u32);
        self.list.set_visible(!visible.is_empty());
        // It keeps its place, so that a click too many does not hit the other button.
        self.close.set_enabled(!visible.is_empty());
        self.selected();
    }

    fn selected(&mut self) {
        self.dirty = true;
        if extensions::host().is_some() {
            let id = self.items.get(self.active).filter(|i| i.foreign).map_or(0, |i| i.id);
            tell("anycode/terminalActive", &[("id", id.into())]);
        }
    }

    fn close_active(&mut self) {
        if self.active < self.items.len() {
            self.remove(self.active, 3);
            self.focus();
        }
    }

    /// `reason` as extensions know it: 2 the program ended, 3 the user, 4 the extension.
    fn remove(&mut self, index: usize, reason: u32) {
        let item = self.items.remove(index);
        item.stop();
        if item.foreign && !item.ended {
            item.closed(None, reason);
        }
        if index < self.active && self.active != usize::MAX {
            self.active -= 1;
        }
        self.update_list();
    }

    /// Looks for output, ended programs and a changed size.
    pub fn poll(&mut self) {
        let mut done = None;
        for (index, item) in self.items.iter_mut().enumerate() {
            self.dirty |= item.read() && index == self.active;
            item.flush();
            if item.tid != 0 && !item.ended {
                let code = process::try_waitpid(item.tid);
                if code != process::STILL_RUNNING {
                    // Ended by a signal: the number a shell shows.
                    let code = if code >> 16 == 0x5343 { 128 + (code & 0x7f) } else { code };
                    while item.read() {}
                    item.ended = true;
                    self.dirty = true;
                    if item.foreign {
                        item.closed(Some(code), 2);
                    }
                    if code == 0 && !item.stays {
                        done = Some(index);
                    } else {
                        let note = tf("The program ended with code {}", &[&code]);
                        item.buf.feed(format!("\r\n\x1b[0;90m{note}\x1b[0m\r\n").as_bytes());
                    }
                }
            }
        }
        if let Some(index) = done {
            self.remove(index, 2);
        }
        self.fit();
        if self.dirty {
            self.dirty = false;
            self.draw();
        }
    }

    fn fit(&mut self) {
        let (w, h) = self.canvas.get_size();
        let count = |all: u32, cell: i32, least| ((all as i32 - 2 * PAD) / cell).clamp(least, 1000) as usize;
        let size = (count(w, self.cell.0, 20), count(h, self.cell.1, 2));
        if size == self.size || w == 0 || h < 2 * self.cell.1 as u32 {
            return;
        }
        self.size = size;
        self.dirty = true;
        for item in &mut self.items {
            item.buf.cols = size.0;
            item.buf.visible_rows = size.1;
            item.buf.clamp_scroll();
            item.resized(size);
        }
    }

    fn place(&self, x: i32, y: i32) -> Place {
        let top = self.items.get(self.active).map_or(0, |i| i.buf.scroll_offset);
        let cell = |at: i32, size: i32, count: usize| ((at - PAD).max(0) / size).min(count as i32 - 1) as usize;
        (top + cell(y, self.cell.1, self.size.1), cell(x, self.cell.0, self.size.0))
    }

    /// Whether the last key went to the program. The window sees every key
    /// after the control with the focus.
    pub fn took_key(&mut self) -> bool {
        let took = self.took_key.take();
        if self.focused && took.is_none() {
            // Another control got the focus from a program, without an event.
            self.focused = false;
            self.dirty = true;
        }
        took.unwrap_or(false)
    }

    fn key(&mut self, e: &ui::KeyEvent) {
        // Function keys and Ctrl+Shift belong to the window.
        let function = (ui::KEY_F1..=ui::KEY_F12).contains(&e.keycode);
        self.took_key = Some(!function && !(e.ctrl() && e.shift()));
        self.focused = true;
        let letter = (e.char_code < 128).then(|| (e.char_code as u8).to_ascii_uppercase());
        if e.ctrl() && e.shift() {
            match letter {
                Some(b'C') => self.copy(),
                Some(b'V') => self.paste(),
                _ => {}
            }
            return;
        }
        let page = self.size.1.saturating_sub(1).max(1);
        let Some(item) = self.items.get_mut(self.active) else {
            return;
        };
        self.dirty = true;
        if e.shift() && matches!(e.keycode, ui::KEY_PAGE_UP | ui::KEY_PAGE_DOWN) {
            match e.keycode {
                ui::KEY_PAGE_UP => item.buf.scroll_up(page),
                _ => item.buf.scroll_down(page),
            }
            return;
        }
        let bytes = key_bytes(e, item.buf.app_cursor);
        if !bytes.is_empty() {
            item.marked = None;
            item.buf.scroll_down(usize::MAX / 2);
            item.send(&bytes);
        }
    }

    fn copy(&self) {
        let Some(item) = self.items.get(self.active) else { return };
        let Some((from, to)) = item.marked.map(|(a, b)| if a <= b { (a, b) } else { (b, a) }) else { return };
        let mut text = String::new();
        for row in from.0..=to.0 {
            let Some(line) = item.buf.lines.get(row) else { break };
            let start = if row == from.0 { from.1 } else { 0 };
            let end = if row == to.0 { to.1 + 1 } else { usize::MAX };
            let part: String = line.iter().take(end).skip(start).filter(|c| c.width != 0).map(|c| c.ch).collect();
            let wrapped = item.buf.soft_wraps.get(row).copied().unwrap_or(false);
            text.push_str(if wrapped { &part } else { part.trim_end() });
            if row != to.0 && !wrapped {
                text.push('\n');
            }
        }
        ui::clipboard_set(&text);
    }

    fn paste(&mut self) {
        let mut buf = alloc::vec![0u8; 64 * 1024];
        let length = ui::clipboard_get(&mut buf) as usize;
        if let Some(item) = self.items.get_mut(self.active) {
            let text = String::from_utf8_lossy(&buf[..length.min(buf.len())]).replace("\r\n", "\n").replace('\n', "\r");
            if item.buf.bracketed_paste {
                item.send(format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).as_bytes());
            } else {
                item.send(text.as_bytes());
            }
        }
    }

    /// Leaves the line with the cursor.
    fn clear(&mut self) {
        if let Some(buf) = self.items.get_mut(self.active).map(|i| &mut i.buf) {
            if buf.alt_lines.is_none() {
                let row = buf.cursor_row.min(buf.lines.len());
                buf.lines.drain(..row);
                buf.soft_wraps.drain(..row.min(buf.soft_wraps.len()));
                buf.cursor_row = 0;
                buf.scroll_offset = 0;
            }
        }
        self.dirty = true;
    }

    fn draw(&self) {
        let tc = ui::theme::colors();
        let (w, h) = self.canvas.get_size();
        if w == 0 || h == 0 {
            return;
        }
        // Text is drawn for the real pixels of the screen.
        let mut scale = ui::theme::get_scale_factor().clamp(100, 300);
        let pixels = (ui::dpi::scale_size(w, scale), ui::dpi::scale_size(h, scale));
        if (self.canvas.get_stride(), self.canvas.get_height()) != pixels
            && !self.canvas.set_pixel_size(pixels.0, pixels.1)
        {
            self.canvas.set_pixel_size(0, 0);
            scale = 100;
        }
        self.canvas.clear(tc.editor_bg);
        let Some(item) = self.items.get(self.active) else { return };
        let edge = |v: i32| ui::dpi::edge(v, scale);
        let fill = |x: i32, y: i32, w: i32, h: i32, color: u32| {
            let (left, top) = (edge(x), edge(y));
            self.canvas.fill_rect(left, top, (edge(x + w) - left).max(1) as u32, (edge(y + h) - top).max(1) as u32, color);
        };
        let size = ui::dpi::scale_size(self.font as u32, scale) as u16;
        let (cw, ch) = self.cell;
        let buf = &item.buf;
        let marked = item.marked.map(|(a, b)| if a <= b { (a, b) } else { (b, a) });
        for (row, line) in buf.lines.iter().enumerate().skip(buf.scroll_offset).take(buf.visible_rows) {
            let y = PAD + (row - buf.scroll_offset) as i32 * ch;
            // Neighbours that look the same are drawn together.
            let mut run = String::new();
            let mut at = (0, 0);
            let mut style = (0, 0, 0u8);
            let flush = |run: &mut String, (from, to): (i32, i32), (fg, bg, attr): (u32, u32, u8)| {
                if from == to {
                    return;
                }
                let (x, width) = (PAD + from * cw, (to - from) * cw);
                if bg != 0 {
                    fill(x, y, width, ch, bg);
                }
                if !run.trim_end().is_empty() {
                    self.canvas.draw_text(edge(x), edge(y), fg, MONO, size, run);
                }
                if attr & ATTR_UNDERLINE != 0 {
                    fill(x, y + ch - 1, width, 1, fg);
                }
                if attr & ATTR_STRIKETHROUGH != 0 {
                    fill(x, y + ch / 2, width, 1, fg);
                }
                run.clear();
            };
            for (col, cell) in line.iter().enumerate().take(buf.cols).filter(|(_, c)| c.width != 0) {
                let mut fg = if cell.fg == COLOR_FG { tc.text } else { cell.fg };
                let mut bg = cell.bg;
                if cell.attr & ATTR_REVERSE != 0 {
                    (fg, bg) = (if bg == 0 { tc.editor_bg } else { bg }, fg);
                }
                if marked.is_some_and(|(from, to)| (row, col) >= from && (row, col) <= to) {
                    (fg, bg) = (tc.text, tc.selection);
                }
                let look = (fg, bg, cell.attr & (ATTR_UNDERLINE | ATTR_STRIKETHROUGH));
                let single = cell.width == 2 || cell.combining != '\0';
                if look != style || single || at.1 != col as i32 {
                    flush(&mut run, at, style);
                    at = (col as i32, col as i32);
                    style = look;
                }
                run.push(cell.ch);
                if cell.combining != '\0' {
                    run.push(cell.combining);
                }
                at.1 = col as i32 + cell.width as i32;
                if single {
                    flush(&mut run, at, style);
                    at.0 = at.1;
                }
            }
            flush(&mut run, at, style);
        }
        let row = buf.cursor_row as i32 - buf.scroll_offset as i32;
        if buf.cursor_visible && !item.ended && (0..buf.visible_rows as i32).contains(&row) {
            let (x, y) = (PAD + buf.cursor_col.min(buf.cols - 1) as i32 * cw, PAD + row * ch);
            if self.focused {
                fill(x, y, 2, ch, tc.accent);
            } else {
                fill(x, y + ch - 2, cw, 2, tc.text_secondary);
            }
        }
        // How far up the view is, only while it is not at the end.
        let (all, seen) = (buf.lines.len() as i32, buf.visible_rows as i32);
        if all > seen && (buf.scroll_offset as i32) < all - seen {
            let height = (h as i32 * seen / all).max(20);
            let y = (h as i32 - height) * buf.scroll_offset as i32 / (all - seen);
            fill(w as i32 - 7, y, 4, height, tc.separator);
        }
    }

    /// A message of the extension host.
    pub fn told(&mut self, method: &str, params: &Value) {
        let id = params["id"].as_u64().unwrap_or(0) as u32;
        let text = |key: &str| params[key].as_str().unwrap_or("");
        let index = self.items.iter().position(|i| i.foreign && i.id == id);
        match (method, index) {
            ("anycode/terminalOpen", None) if id != 0 => {
                let script = text("script");
                let before = self.active;
                if script.is_empty() {
                    self.add(id, text("name"), 0, 0, 0);
                    if let Some(item) = self.items.last_mut() {
                        item.resized(self.size);
                    }
                } else if !self.start(id, text("name"), "/System/bin/lxe", &format!("lxe run --user /bin/sh {script}")) {
                    tell("anycode/terminalClosed", &[("id", id.into()), ("reason", 0u64.into())]);
                    return;
                }
                // Opening one does not take the view away from another.
                if let Some(item) = self.items.last_mut() {
                    item.hidden = params["hidden"].as_bool() == Some(true);
                    item.stays = params["stays"].as_bool() == Some(true);
                }
                if before != usize::MAX {
                    self.active = before;
                }
                self.update_list();
            }
            ("anycode/terminalShow", Some(index)) => {
                self.items[index].hidden = false;
                self.active = index;
                self.update_list();
                crate::app().output.reveal_terminal();
                if params["focus"].as_bool() == Some(true) {
                    self.focus();
                }
            }
            ("anycode/terminalText", Some(index)) => self.items[index].send(text("text").as_bytes()),
            ("anycode/terminalData", Some(index)) => {
                self.items[index].buf.feed(text("text").as_bytes());
                self.dirty = true;
            }
            ("anycode/terminalName", Some(index)) => {
                self.items[index].name = String::from(text("name"));
                self.update_list();
            }
            ("anycode/terminalClose", Some(index)) => self.remove(index, 4),
            _ => {}
        }
    }

    /// Without the host nobody writes to its terminals any more.
    pub fn host_ended(&mut self) {
        while let Some(index) = self.items.iter().position(|i| i.foreign) {
            self.items[index].ended = true;
            self.remove(index, 4);
        }
    }
}

impl Terminal {
    fn read(&mut self) -> bool {
        if self.output == 0 {
            return false;
        }
        let mut buf = [0u8; 16 * 1024];
        let n = ipc::pipe_read(self.output, &mut buf);
        if n == 0 || n == u32::MAX {
            return false;
        }
        self.buf.feed(&buf[..n as usize]);
        let replies = core::mem::take(&mut self.buf.replies);
        self.unsent.extend_from_slice(&replies);
        true
    }

    fn send(&mut self, bytes: &[u8]) {
        if self.tid == 0 {
            let text = String::from_utf8_lossy(bytes);
            tell("anycode/terminalInput", &[("id", (self.id as u64).into()), ("text", (&*text).into())]);
        } else if !self.ended {
            self.unsent.extend_from_slice(bytes);
            self.flush();
        }
    }

    fn flush(&mut self) {
        while !self.unsent.is_empty() && self.input != 0 {
            let part = self.unsent.len().min(4096);
            let n = ipc::pipe_write(self.input, &self.unsent[..part]);
            if n == 0 || n == u32::MAX {
                break;
            }
            self.unsent.drain(..n as usize);
        }
    }

    fn resized(&mut self, (columns, rows): (usize, usize)) {
        if self.raw {
            return self.send(format!("\x1b[8;{rows};{columns}t").as_bytes());
        }
        if self.tid != 0 {
            ipc::pty_set_winsize(self.input, columns as u16, rows as u16);
            return;
        }
        tell("anycode/terminalSize", &[
            ("id", (self.id as u64).into()),
            ("columns", (columns as u64).into()),
            ("rows", (rows as u64).into()),
        ]);
    }

    fn closed(&self, code: Option<u32>, reason: u32) {
        let mut fields = alloc::vec![("id", (self.id as u64).into()), ("reason", (reason as u64).into())];
        if let Some(code) = code {
            fields.push(("code", (code as u64).into()));
        }
        tell("anycode/terminalClosed", &fields);
    }

    fn stop(&self) {
        if self.tid != 0 && !self.ended {
            process::kill(self.tid);
        }
        for pipe in [self.input, self.output] {
            if pipe != 0 {
                ipc::pipe_close(pipe);
            }
        }
    }
}

fn tell(method: &'static str, fields: &[(&str, Value)]) {
    extensions::send(alloc::vec![(method, lsp::object(fields))]);
}

fn cell_size(font: u16) -> (i32, i32) {
    let (w, h) = ui::measure_text("W", MONO as u16, font);
    ((w as i32).max(4), (h as i32).max(8))
}

extern "C" fn focus_changed(_: u32, _: u32, gained: u64) {
    let s = terminals();
    s.focused = gained != 0;
    s.dirty = true;
}

pub fn ask_new() {
    let begin = |linux: bool| {
        let s = terminals();
        s.add_shell(linux);
        s.focus();
    };
    if linux_shell() {
        super::choice_dialog::show(t("New Terminal"), t("Shell"), &["anyOS", "Linux"], t("Open"), move |index| begin(index == 1));
    } else {
        begin(false);
    }
}

fn key_bytes(e: &ui::KeyEvent, app_cursor: bool) -> Vec<u8> {
    let letter = char::from_u32(e.char_code).filter(|_| e.char_code != 0);
    if e.ctrl() && !e.alt() {
        if let Some(c) = letter.map(|c| c.to_ascii_lowercase()).filter(char::is_ascii_lowercase) {
            return alloc::vec![c as u8 & 0x1f];
        }
    }
    let cursor = |c: char| {
        // Ctrl with a cursor key moves by words.
        if e.ctrl() {
            format!("\x1b[1;5{c}")
        } else {
            format!("\x1b{}{c}", if app_cursor { 'O' } else { '[' })
        }
    };
    let text = match e.keycode {
        ui::KEY_ENTER => String::from("\r"),
        ui::KEY_BACKSPACE => String::from("\x7f"),
        ui::KEY_TAB if e.shift() => String::from("\x1b[Z"),
        ui::KEY_TAB => String::from("\t"),
        ui::KEY_ESCAPE => String::from("\x1b"),
        ui::KEY_UP => cursor('A'),
        ui::KEY_DOWN => cursor('B'),
        ui::KEY_RIGHT => cursor('C'),
        ui::KEY_LEFT => cursor('D'),
        ui::KEY_HOME => cursor('H'),
        ui::KEY_END => cursor('F'),
        ui::KEY_DELETE => String::from("\x1b[3~"),
        ui::KEY_PAGE_UP => String::from("\x1b[5~"),
        ui::KEY_PAGE_DOWN => String::from("\x1b[6~"),
        _ => letter.map(String::from).unwrap_or_default(),
    };
    text.into_bytes()
}
