//! The tab of a notebook: its cells, what they have put out, and the bar
//! that runs them.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use super::notice::fitted;
use crate::app;
use crate::logic::notebook::{shown, Kind, Notebook, Shown, Table};
use crate::logic::notebook_kernel::{Event, Kernel, State};
use crate::logic::{commands, file_manager, linux_tool::LinuxTool, markdown, notebooks};

const GUTTER: i32 = 58;
const RIGHT: i32 = 22;
const GAP: i32 = 14;
/// Room above and below the text of a cell.
const PAD: i32 = 8;
const LINES: u32 = 20;
const ROWS: u32 = 12;
const ROW: u32 = 26;
const ASK: i32 = 40;

enum Drawn {
    Text(ui::TextEditor),
    Picture(ui::ImageView),
    Other(ui::Control),
}

impl Drawn {
    fn control(&self) -> ui::Control {
        ui::Control::from_id(match self {
            Self::Text(text) => text.id(),
            Self::Picture(picture) => picture.id(),
            Self::Other(control) => control.id(),
        })
    }
}

/// One output on the screen.
struct Block {
    shown: Shown,
    drawn: Drawn,
    height: i32,
}

struct CellView {
    key: u32,
    frame: ui::View,
    mark: ui::View,
    play: ui::PlainButton,
    count: ui::Label,
    field: ui::View,
    editor: Option<ui::TextEditor>,
    rich: Option<ui::RichTextEditor>,
    blocks: Vec<Block>,
}

pub struct NotebookView {
    id: u32,
    file: String,
    pub panel: ui::View,
    book: Notebook,
    kernel: Kernel,
    tool: Option<LinuxTool>,
    stop: ui::PlainButton,
    again: ui::PlainButton,
    up: ui::PlainButton,
    down: ui::PlainButton,
    status: ui::Label,
    scroll: ui::ScrollView,
    cells: Vec<CellView>,
    chosen: u32,
    list: ui::Card,
    items: ui::TreeView,
    /// Suggestions for a cell: where the text to replace starts.
    offer: Option<(u32, usize, Vec<String>)>,
    /// The cell that asks for a line of text.
    question: Option<(u32, ui::View)>,
    width: i32,
    timer: u32,
}

static mut ALL: Vec<Box<NotebookView>> = Vec::new();
static mut NEXT: u32 = 1;

fn all() -> &'static mut Vec<Box<NotebookView>> {
    unsafe { &mut *core::ptr::addr_of_mut!(ALL) }
}

pub fn of(id: u32) -> Option<&'static mut NotebookView> {
    all().iter_mut().map(|view| &mut **view).find(|view| view.id == id)
}

pub fn of_file(file: &str) -> Option<&'static mut NotebookView> {
    all().iter_mut().map(|view| &mut **view).find(|view| view.file == file)
}

/// The notebook in front.
pub fn active() -> Option<&'static mut NotebookView> {
    of_file(&app().file_mgr.active_file()?.path)
}

/// The program of the notebook ends with its tab.
pub fn close(id: u32) {
    if let Some(at) = all().iter().position(|view| view.id == id) {
        let view = all().remove(at);
        ui::kill_timer(view.timer);
        view.panel.remove();
        if let Some(tool) = &view.tool {
            tool.kill();
        }
    }
}

pub fn recolor() {
    for view in all() {
        view.draw_all();
    }
}

/// None if the file is no notebook that can be shown.
pub fn open(file: &str, content: &[u8]) -> Option<(u32, ui::View)> {
    let book = Notebook::read(core::str::from_utf8(content).ok()?)?;
    let id = unsafe {
        NEXT += 1;
        NEXT
    };
    let tc = ui::theme::colors();
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(tc.editor_bg);

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_TOP);
    bar.set_size(600, 38);
    bar.set_color(tc.editor_bg);
    panel.add(&bar);
    let place = core::cell::Cell::new(14);
    let tool = |icon: &str, hint: &str, gap: i32, act: fn(&mut NotebookView)| {
        let button = ui::PlainButton::new("");
        let x = place.get() + gap;
        place.set(x + 32);
        button.set_position(x, 4);
        button.set_size(28, 28);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text, 17);
        button.set_tooltip(hint);
        button.on_click(move |_| {
            if let Some(view) = of(id) {
                act(view);
            }
        });
        bar.add(&button);
        button
    };
    tool("player-play", &format!("{} ({})", t("Run cell"), super::keys("Ctrl+Enter")), 0, |view| view.run(view.chosen));
    tool("player-track-next", t("Run all cells"), 0, NotebookView::run_all);
    let stop = tool("player-stop", t("Stop"), 0, NotebookView::interrupt);
    let again = tool("refresh", t("Restart and forget all values"), 0, NotebookView::restart);
    tool("code-plus", t("Add code below"), 14, |view| view.add(Kind::Code));
    tool("text-plus", t("Add text below"), 0, |view| view.add(Kind::Text));
    let up = tool("arrow-up", t("Move cell up"), 14, |view| view.shift(true));
    let down = tool("arrow-down", t("Move cell down"), 0, |view| view.shift(false));
    tool("eraser", t("Clear all outputs"), 0, NotebookView::clear);
    tool("trash", t("Delete cell"), 0, NotebookView::delete);
    let status = ui::Label::new("");
    status.set_position(place.get() + 16, 10);
    status.set_size(320, 20);
    status.set_font_size(12);
    status.set_text_color(tc.text_secondary);
    bar.add(&status);

    let scroll = ui::ScrollView::new();
    scroll.set_dock(ui::DOCK_FILL);
    scroll.set_color(tc.editor_bg);
    panel.add(&scroll);

    let list = ui::Card::new();
    list.set_size(320, 200);
    list.set_color(tc.sidebar_bg);
    list.set_visible(false);
    panel.add(&list);
    let items = ui::TreeView::new(320, 200);
    items.set_dock(ui::DOCK_FILL);
    items.set_margin(4, 4, 4, 4);
    items.set_indent_width(0);
    items.set_row_height(ROW);
    items.set_color(tc.sidebar_bg);
    list.add(&items);
    items.on_double_click(move |_| {
        if let Some(view) = of(id) {
            view.accept();
        }
    });

    let timer = ui::set_timer(60, move || {
        if let Some(view) = of(id) {
            view.turn();
        }
    });
    let chosen = book.cells[0].key;
    let mut view = Box::new(NotebookView {
        id,
        file: file.into(),
        panel: panel.clone(),
        book,
        kernel: Kernel::new(),
        tool: None,
        stop,
        again,
        up,
        down,
        status,
        scroll,
        cells: Vec::new(),
        chosen,
        list,
        items,
        offer: None,
        question: None,
        width: 0,
        timer,
    });
    view.draw_all();
    all().push(view);
    Some((id, panel))
}

impl NotebookView {
    // ── The file ──

    pub fn write(&self, to: &str) -> bool {
        file_manager::write_file(to, self.book.write().as_bytes())
    }

    pub fn renamed(&mut self, file: &str) {
        self.file = file.into();
    }

    pub fn identity(&self) -> u32 {
        self.panel.id()
    }

    fn changed(&self) {
        // While cells run there is always more to come.
        commands::notebook_changed(&self.file, !self.kernel.busy());
    }

    // ── Running ──

    /// Whether there is a program that takes cells. It may still start.
    fn started(&mut self, then: fn(&mut NotebookView)) -> bool {
        if self.tool.is_some() {
            return true;
        }
        if !self.book.is_python() {
            self.say(t("Only notebooks in Python can run here."), ui::Mark::Error);
            return false;
        }
        let id = self.id;
        let go_on = move || {
            if let Some(view) = of(id) {
                then(view);
            }
        };
        self.say(t("Starting Python"), ui::Mark::None);
        match notebooks::start(id, &self.file, go_on) {
            notebooks::Start::Runs(tool, folder) => {
                self.tool = Some(tool);
                self.kernel.starts(&folder);
                true
            }
            notebooks::Start::Later => {
                self.say("", ui::Mark::None);
                false
            }
            notebooks::Start::Failed => {
                self.say(t("Python could not be started"), ui::Mark::Error);
                false
            }
        }
    }

    pub fn run(&mut self, key: u32) {
        self.choose(key);
        let Some(cell) = self.book.cell(key) else { return };
        match cell.kind {
            Kind::Code => {}
            Kind::Text => return self.edit(key, false),
            Kind::Raw => return,
        }
        let code = cell.source.clone();
        if code.trim().is_empty() || self.kernel.running() == Some(key) || !self.started(|view| view.run(view.chosen)) {
            return;
        }
        self.kernel.run(key, &code);
        self.draw_state();
    }

    pub fn run_all(&mut self) {
        if !self.started(NotebookView::run_all) {
            return;
        }
        let cells: Vec<(u32, String)> = self.book.cells.iter().filter(|c| c.kind == Kind::Code && !c.source.trim().is_empty()).map(|c| (c.key, c.source.clone())).collect();
        for (key, code) in cells {
            self.kernel.run(key, &code);
        }
        self.draw_state();
    }

    /// Runs the cell and goes to the next one, which is made at the end.
    fn run_on(&mut self, key: u32) {
        self.run(key);
        let Some(at) = self.book.place(key) else { return };
        match self.book.cells.get(at + 1).map(|cell| cell.key) {
            Some(next) => {
                self.choose(next);
                self.focus(next);
                self.reveal(next);
            }
            None => self.add(Kind::Code),
        }
    }

    pub fn busy(&self) -> bool {
        self.kernel.busy()
    }

    pub fn interrupt(&mut self) {
        self.kernel.interrupt();
        self.draw_state();
    }

    pub fn restart(&mut self) {
        self.halt();
        self.kernel = Kernel::new();
        self.started(|_| {});
        self.draw_state();
    }

    fn halt(&mut self) {
        if let Some(tool) = self.tool.take() {
            tool.kill();
        }
        self.kernel.ended();
        self.unask();
    }

    fn turn(&mut self) {
        let width = self.scroll.get_size().0 as i32;
        if width != self.width && width > 0 && self.panel.get_size().0 > 0 {
            self.arrange();
        }
        let Some(tool) = &self.tool else { return };
        let ended = tool.ended();
        let data = tool.read();
        tool.write(&mut self.kernel.outgoing);
        let events = self.kernel.receive(&data);
        let mut touched: Vec<u32> = Vec::new();
        let any = !events.is_empty();
        let finished = events.iter().any(|event| matches!(event, Event::Done { .. }));
        let seen = self.in_view(self.chosen);
        for event in events {
            self.take(event, &mut touched);
        }
        if ended {
            self.tool = None;
            self.kernel.ended();
            self.unask();
        }
        touched.sort_unstable();
        touched.dedup();
        for key in &touched {
            self.draw_outputs(*key);
        }
        if !touched.is_empty() {
            self.arrange();
            // The result comes into view, unless the reader went elsewhere.
            if finished && seen {
                self.reveal(self.chosen);
                if touched.contains(&self.chosen) {
                    self.reveal_outputs(self.chosen);
                }
            }
            self.changed();
        }
        if any || ended {
            self.draw_state();
        }
    }

    fn take(&mut self, event: Event, touched: &mut Vec<u32>) {
        match event {
            Event::Ready => {}
            Event::Started(key) => {
                self.book.empty(key);
                if let Some(cell) = self.book.cell(key) {
                    cell.count = None;
                }
                touched.push(key);
            }
            Event::Output(key, output, name) => {
                self.book.put(key, output, name.as_deref());
                touched.push(key);
            }
            Event::Update(name, output) => touched.extend(self.book.update(&name, output)),
            Event::Clear(key, wait) => {
                self.book.clear(key, wait);
                touched.push(key);
            }
            Event::Ask { cell, prompt, secret } => self.ask(cell, &prompt, secret),
            Event::Done { cell: key, count, .. } => {
                if let Some(cell) = self.book.cell(key) {
                    cell.count = Some(count);
                }
                self.unask();
                touched.push(key);
            }
            Event::Matches { from, list } => self.suggest(from, list),
        }
    }

    // ── Cells ──

    fn choose(&mut self, key: u32) {
        if self.chosen != key {
            self.hide_offer();
        }
        self.chosen = key;
        self.draw_state();
    }

    fn focus(&self, key: u32) {
        if let Some(editor) = self.view(key).and_then(|cell| cell.editor.as_ref()) {
            editor.focus();
        }
    }

    pub fn focus_chosen(&self) {
        self.focus(self.chosen);
    }

    fn view(&self, key: u32) -> Option<&CellView> {
        self.cells.iter().find(|cell| cell.key == key)
    }

    fn add(&mut self, kind: Kind) {
        let at = self.book.place(self.chosen).map_or(self.book.cells.len(), |at| at + 1);
        let key = self.book.insert(at, kind);
        self.draw_cell(key, true);
        self.arrange();
        self.choose(key);
        self.focus(key);
        self.reveal(key);
        self.changed();
    }

    fn delete(&mut self) {
        let Some(at) = self.book.place(self.chosen) else { return };
        let key = self.chosen;
        if self.kernel.running() == Some(key) {
            self.kernel.interrupt();
        }
        self.kernel.forget(key);
        if self.question.as_ref().is_some_and(|q| q.0 == key) {
            self.unask();
        }
        self.book.remove(key);
        if let Some(at) = self.cells.iter().position(|cell| cell.key == key) {
            self.cells.remove(at).frame.remove();
        }
        if self.book.cells.is_empty() {
            let key = self.book.insert(0, Kind::Code);
            self.draw_cell(key, false);
        }
        let next = self.book.cells[at.min(self.book.cells.len() - 1)].key;
        self.arrange();
        self.choose(next);
        self.changed();
    }

    fn shift(&mut self, up: bool) {
        let Some(at) = self.book.place(self.chosen) else { return };
        let to = if up { at.wrapping_sub(1) } else { at + 1 };
        if to < self.book.cells.len() {
            self.book.cells.swap(at, to);
            self.arrange();
            self.reveal(self.chosen);
            self.draw_state();
            self.changed();
        }
    }

    fn clear(&mut self) {
        let keys: Vec<u32> = self.book.cells.iter().map(|cell| cell.key).collect();
        for key in keys {
            self.book.empty(key);
            if let Some(cell) = self.book.cell(key) {
                cell.count = None;
            }
            self.draw_outputs(key);
        }
        self.arrange();
        self.draw_state();
        self.changed();
    }

    /// Text is formatted until somebody wants to change it.
    fn edit(&mut self, key: u32, on: bool) {
        if self.book.cell(key).is_none_or(|cell| cell.kind != Kind::Text || !on && cell.source.trim().is_empty()) {
            return;
        }
        self.draw_cell(key, on);
        self.arrange();
        self.choose(key);
        if on {
            self.focus(key);
        }
    }

    fn typed(&mut self, key: u32) {
        let Some(text) = self.view(key).and_then(|cell| cell.editor.as_ref()).and_then(|editor| editor.text_bytes()) else { return };
        let Some(cell) = self.book.cell(key) else { return };
        let text = String::from_utf8_lossy(&text).into_owned();
        if text == cell.source {
            return;
        }
        let lines = |text: &str| text.matches('\n').count();
        let grown = lines(&text) != lines(&cell.source);
        cell.source = text;
        self.hide_offer();
        if grown {
            self.arrange();
            self.reveal(key);
        }
        self.changed();
    }

    fn key(&mut self, key: u32, e: &ui::KeyEvent) {
        if self.offer.is_some() {
            match e.keycode {
                ui::KEY_ESCAPE => self.hide_offer(),
                ui::KEY_UP => self.items.set_selected(self.items.selected().saturating_sub(1)),
                ui::KEY_DOWN => {
                    let last = self.offer.as_ref().map_or(0, |o| o.2.len() as u32 - 1);
                    self.items.set_selected((self.items.selected() + 1).min(last));
                }
                ui::KEY_ENTER | ui::KEY_TAB => self.accept(),
                ui::KEY_LEFT | ui::KEY_RIGHT | ui::KEY_HOME | ui::KEY_END => self.hide_offer(),
                _ => {}
            }
            return;
        }
        if e.keycode == ui::KEY_ENTER && e.shift() {
            self.run_on(key);
        } else if e.keycode == ui::KEY_ENTER && e.ctrl() {
            self.run(key);
        } else if e.keycode == ui::KEY_ESCAPE {
            self.edit(key, false);
        }
    }

    // ── Suggestions ──

    pub fn complete(&mut self) {
        let key = self.chosen;
        let Some((row, col)) = self.view(key).and_then(|cell| cell.editor.as_ref()).map(|editor| editor.cursor()) else { return };
        let Some(cell) = self.book.cell(key).filter(|cell| cell.kind == Kind::Code) else { return };
        let mut before: usize = cell.source.split('\n').take(row as usize).map(|line| line.chars().count() + 1).sum();
        // The caret counts bytes.
        let line = cell.source.split('\n').nth(row as usize).unwrap_or("");
        before += line.get(..col as usize).unwrap_or(line).chars().count();
        let code = cell.source.clone();
        if self.kernel.state != State::Ready {
            self.say(t("Suggestions appear once Python runs."), ui::Mark::None);
            return;
        }
        self.kernel.complete(&code, before);
    }

    fn suggest(&mut self, from: usize, list: Vec<String>) {
        self.hide_offer();
        let key = self.chosen;
        let Some(cell) = self.view(key) else { return };
        let Some(editor) = cell.editor.as_ref().filter(|_| !list.is_empty()) else { return };
        let (x, y) = editor.caret_position();
        let (fx, fy) = cell.field.get_position();
        let left = cell.frame.get_position().0 + fx + x;
        let top = cell.frame.get_position().1 + fy + PAD + y - self.scroll.scroll_offsets().1 + self.scroll.get_position().1;
        let height = (list.len() as i32).min(8) * ROW as i32 + 10;
        let (width, bottom) = self.panel.get_size();
        let below = top + 4;
        let y = if below + height > bottom as i32 && top - 24 - height > 0 { top - 26 - height } else { below };
        self.list.set_position(left.min(width as i32 - 328).max(0), y);
        self.list.set_size(320, height as u32);
        self.items.clear();
        for name in &list {
            // The part in front of the last point stands in the text already.
            self.items.add_root(name.rsplit('.').find(|part| !part.is_empty()).unwrap_or(name));
        }
        self.items.set_selected(0);
        editor.set_suggesting(true);
        self.list.set_visible(true);
        self.list.bring_to_front();
        self.offer = Some((key, from, list));
    }

    pub fn hide_offer(&mut self) {
        if let Some((key, ..)) = self.offer.take() {
            self.list.set_visible(false);
            if let Some(editor) = self.view(key).and_then(|cell| cell.editor.as_ref()) {
                editor.set_suggesting(false);
            }
        }
    }

    fn accept(&mut self) {
        let Some((key, from, list)) = self.offer.take() else { return };
        self.offer = Some((key, from, Vec::new()));
        self.hide_offer();
        let Some(word) = list.get(self.items.selected() as usize) else { return };
        let Some(source) = self.book.cell(key).map(|cell| cell.source.clone()) else { return };
        let Some(editor) = self.view(key).and_then(|cell| cell.editor.as_ref()) else { return };
        let at = source.char_indices().nth(from).map_or(source.len(), |c| c.0);
        let row = source[..at].matches('\n').count() as u32;
        let col = (at - source[..at].rfind('\n').map_or(0, |n| n + 1)) as u32;
        let end = editor.cursor();
        if end.0 == row && end.1 >= col {
            editor.replace_range((row, col), end, word);
            editor.set_cursor(row, col + word.len() as u32);
            editor.focus();
        }
        self.typed(key);
    }

    // ── Questions of the program ──

    fn ask(&mut self, key: u32, prompt: &str, secret: bool) {
        self.unask();
        let tc = ui::theme::colors();
        let prompt = fitted(prompt.trim(), 220, 13);
        let words = if prompt.is_empty() { 0 } else { ui::measure_text(&prompt, 0, 13).0 as i32 + 12 };
        let Some(cell) = self.view(key) else { return };
        let row = ui::View::new();
        row.set_color(tc.editor_bg);
        cell.frame.add(&row);
        let label = ui::Label::new(&prompt);
        label.set_position(0, 11);
        label.set_size(230, 20);
        label.set_font_size(13);
        label.set_text_color(tc.text);
        row.add(&label);
        let line = ui::TextField::new();
        line.set_position(words, 5);
        line.set_size(300, 30);
        line.set_font_size(13);
        line.set_password_mode(secret);
        row.add(&line);
        let (id, field) = (self.id, line.id());
        line.on_submit(move |_| {
            let mut typed = alloc::vec![0u8; 16 * 1024];
            let length = (ui::Control::from_id(field).get_text(&mut typed) as usize).min(typed.len());
            if let Some(view) = of(id) {
                view.kernel.answer(core::str::from_utf8(&typed[..length]).unwrap_or(""));
                view.unask();
                view.arrange();
                if let Some(editor) = view.view(view.chosen).and_then(|cell| cell.editor.as_ref()) {
                    editor.focus();
                }
            }
        });
        self.question = Some((key, row));
        self.arrange();
        self.reveal(key);
        line.focus();
    }

    fn unask(&mut self) {
        if let Some((_, row)) = self.question.take() {
            row.remove();
        }
    }

    // ── Drawing ──

    fn say(&self, text: &str, mark: ui::Mark) {
        self.status.set_mark(mark);
        self.status.set_text(text);
    }

    fn draw_all(&mut self) {
        self.unask();
        for cell in self.cells.drain(..) {
            cell.frame.remove();
        }
        let keys: Vec<u32> = self.book.cells.iter().map(|cell| cell.key).collect();
        for key in keys {
            self.draw_cell(key, false);
        }
        self.arrange();
        self.draw_state();
    }

    /// Builds the controls of a cell. Without text there is only something to
    /// see while it is edited.
    fn draw_cell(&mut self, key: u32, edited: bool) {
        let old = self.cells.iter().position(|cell| cell.key == key);
        if let Some(at) = old {
            self.cells.remove(at).frame.remove();
        }
        let Some(cell) = self.book.cell(key) else { return };
        let (kind, source) = (cell.kind, cell.source.clone());
        let tc = ui::theme::colors();
        let id = self.id;
        let frame = ui::View::new();
        frame.set_color(tc.editor_bg);
        self.scroll.add(&frame);
        let mark = ui::View::new();
        mark.set_color(tc.accent);
        frame.add(&mark);
        let formatted = kind == Kind::Text && !edited && !source.trim().is_empty();
        let play = ui::PlainButton::new("");
        play.set_position(12, 3);
        play.set_size(28, 26);
        let (icon, hint) = match kind {
            Kind::Code => ("player-play", t("Run cell")),
            _ if formatted => ("pencil", t("Edit text")),
            _ => ("check", t("Finish editing")),
        };
        play.set_system_icon(icon, ui::IconType::Outline, tc.text_secondary, 16);
        play.set_tooltip(hint);
        play.set_visible(kind != Kind::Raw);
        play.on_click(move |_| {
            if let Some(view) = of(id) {
                match formatted {
                    true => view.edit(key, true),
                    false => view.run(key),
                }
            }
        });
        frame.add(&play);
        let count = ui::Label::new("");
        count.set_position(6, 29);
        count.set_size(40, 16);
        count.set_font_size(11);
        count.set_text_align(ui::TEXT_ALIGN_CENTER);
        count.set_text_color(tc.text_secondary);
        frame.add(&count);
        let field = ui::View::new();
        field.set_color(if formatted { tc.editor_bg } else { tc.card_bg });
        frame.add(&field);
        let choose = move |_| {
            if let Some(view) = of(id) {
                view.choose(key);
            }
        };
        let (mut editor, mut rich) = (None, None);
        if formatted {
            let text = ui::RichTextEditor::new();
            text.set_read_only(true);
            text.set_color(super::NO_FIELD);
            text.set_html(&markdown::to_html(&source));
            text.on_event(ui::EVENT_FOCUS, choose);
            text.on_double_click(move |_| {
                if let Some(view) = of(id) {
                    view.edit(key, true);
                }
            });
            field.add(&text);
            rich = Some(text);
        } else {
            let text = ui::TextEditor::new(400, 40);
            let config = &app().config;
            config.apply_to_editor(&text);
            text.set_show_line_numbers(false);
            super::editor_view::color(&text, if kind == Kind::Code { "cell.py" } else { "cell.md" }, &config.syntax_dir);
            text.set_palette([tc.card_bg, 0, 0, tc.card_bg, 0]);
            text.set_color(super::NO_FIELD);
            text.set_text(&source);
            text.set_submits(true);
            text.on_event(ui::EVENT_FOCUS, choose);
            text.on_text_changed(move |_| {
                if let Some(view) = of(id) {
                    view.typed(key);
                }
            });
            text.on_key_down(move |e| {
                if let Some(view) = of(id) {
                    view.key(key, e);
                }
            });
            field.add(&text);
            editor = Some(text);
        }
        let at = old.unwrap_or(self.cells.len());
        self.cells.insert(at, CellView { key, frame, mark, play, count, field, editor, rich, blocks: Vec::new() });
        self.draw_outputs(key);
        self.draw_state();
    }

    /// Changes only what is new, so that long outputs do not flicker.
    fn draw_outputs(&mut self, key: u32) {
        let Some(outputs) = self.book.cell(key).map(|cell| cell.outputs.iter().filter_map(shown).collect::<Vec<_>>()) else { return };
        let config = &app().config;
        let Some(cell) = self.cells.iter_mut().find(|cell| cell.key == key) else { return };
        let count = outputs.len();
        for (at, new) in outputs.into_iter().enumerate() {
            if let Some(block) = cell.blocks.get_mut(at) {
                if block.shown == new {
                    continue;
                }
                if let (Shown::Text(_), Shown::Text(text), Drawn::Text(editor)) = (&block.shown, &new, &block.drawn) {
                    editor.set_text(text);
                    block.height = text_height(text, config.line_height);
                    editor.ensure_line_visible(text.matches('\n').count() as u32);
                    block.shown = new;
                    continue;
                }
                for block in cell.blocks.drain(at..) {
                    block.drawn.control().remove();
                }
            }
            let (drawn, height) = draw(&new);
            cell.frame.add(&drawn.control());
            cell.blocks.push(Block { shown: new, drawn, height });
        }
        for block in cell.blocks.drain(count..) {
            block.drawn.control().remove();
        }
    }

    fn arrange(&mut self) {
        let width = self.scroll.get_size().0 as i32;
        self.width = width;
        let inner = (width - GUTTER - RIGHT).max(120);
        let line = app().config.line_height as i32;
        let mut y = 8;
        for cell in &self.book.cells {
            let Some(view) = self.cells.iter_mut().find(|view| view.key == cell.key) else { continue };
            let mut height;
            if let Some(rich) = &view.rich {
                rich.set_position(0, 0);
                rich.set_size(inner as u32, 40);
                height = (rich.prop(ui::RichProp::Height) + 4).max(34);
                rich.set_size(inner as u32, height as u32);
            } else {
                let lines = cell.source.matches('\n').count() as i32 + 1;
                height = lines * line + 4 + 2 * PAD;
            }
            if let Some(editor) = &view.editor {
                editor.set_position(10, PAD);
                editor.set_size((inner - 14) as u32, (height - 2 * PAD) as u32);
            }
            view.field.set_position(GUTTER, 0);
            view.field.set_size(inner as u32, height as u32);
            for block in &view.blocks {
                height += 8;
                let mut size = (inner as u32, block.height as u32);
                if let Drawn::Picture(picture) = &block.drawn {
                    let (w, h) = picture.image_size();
                    let fit = w.min(inner as u32).max(1);
                    size = (fit, h * fit / w.max(1));
                }
                let control = block.drawn.control();
                control.set_position(GUTTER, height);
                control.set_size(size.0, size.1.max(1));
                height += size.1 as i32;
            }
            if let Some((_, row)) = self.question.as_ref().filter(|q| q.0 == cell.key) {
                row.set_position(GUTTER, height + 4);
                row.set_size(inner as u32, ASK as u32);
                height += 4 + ASK;
            }
            view.mark.set_position(4, 0);
            view.mark.set_size(3, height as u32);
            view.frame.set_position(0, y);
            view.frame.set_size((width - RIGHT).max(1) as u32, height as u32);
            y += height + GAP;
        }
    }

    /// Scrolls so that the caret or the start of the cell can be seen.
    fn reveal(&self, key: u32) {
        let Some(cell) = self.view(key) else { return };
        let (x, now) = self.scroll.scroll_offsets();
        let room = self.scroll.get_size().1 as i32;
        let start = cell.frame.get_position().1;
        let line = app().config.line_height as i32;
        let caret = cell.editor.as_ref().map_or(0, |editor| editor.cursor().0 as i32) * line;
        let asked = self.question.as_ref().is_some_and(|q| q.0 == key);
        let (from, to) = match asked {
            true => (start + cell.frame.get_size().1 as i32 - ASK, start + cell.frame.get_size().1 as i32),
            false => (start + caret, start + caret + line + 2 * PAD),
        };
        let to_show = if from < now + 8 { from - 8 } else if to > now + room - 8 { to - room + 8 } else { return };
        self.scroll.set_scroll_offsets(x, to_show.max(0));
    }

    fn caret_line(&self, key: u32) -> Option<i32> {
        let cell = self.view(key)?;
        let row = cell.editor.as_ref().map_or(0, |editor| editor.cursor().0 as i32);
        Some(cell.frame.get_position().1 + row * app().config.line_height as i32)
    }

    fn in_view(&self, key: u32) -> bool {
        let now = self.scroll.scroll_offsets().1;
        self.caret_line(key).is_some_and(|y| y >= now && y < now + self.scroll.get_size().1 as i32)
    }

    /// Scrolls down to the end of the outputs, as long as the caret stays.
    fn reveal_outputs(&self, key: u32) {
        let (Some(cell), Some(caret)) = (self.view(key), self.caret_line(key)) else { return };
        let (x, now) = self.scroll.scroll_offsets();
        let end = cell.frame.get_position().1 + cell.frame.get_size().1 as i32 + 8;
        let wanted = (end - self.scroll.get_size().1 as i32).min(caret - 8);
        if wanted > now {
            self.scroll.set_scroll_offsets(x, wanted);
        }
    }

    fn draw_state(&mut self) {
        let kernel = &self.kernel;
        for cell in &self.book.cells {
            let Some(view) = self.cells.iter().find(|view| view.key == cell.key) else { continue };
            view.mark.set_visible(cell.key == self.chosen);
            view.count.set_visible(cell.kind == Kind::Code);
            let runs = kernel.running() == Some(cell.key) || kernel.waits(cell.key);
            let text = match cell.count {
                _ if runs => String::from("[*]"),
                Some(count) => format!("[{count}]"),
                None => String::new(),
            };
            view.count.set_text(&text);
            view.play.set_enabled(!runs);
        }
        let place = self.book.place(self.chosen).unwrap_or(0);
        self.up.set_enabled(place > 0);
        self.down.set_enabled(place + 1 < self.book.cells.len());
        self.stop.set_enabled(kernel.busy());
        self.again.set_enabled(kernel.state != State::Off);
        match kernel.state {
            State::Off => {}
            State::Starting => self.say(t("Starting Python"), ui::Mark::None),
            State::Ended => self.say(t("Python has ended. All values are gone."), ui::Mark::Error),
            State::Ready if self.question.is_some() => self.say(t("The program waits for your answer"), ui::Mark::None),
            State::Ready if kernel.busy() => self.say(t("Running"), ui::Mark::None),
            State::Ready => self.say(&tf("Python {} is ready", &[&kernel.version]), ui::Mark::None),
        }
        if self.is_active() {
            commands::update_action_state();
        }
    }

    fn is_active(&self) -> bool {
        app().file_mgr.active_file().is_some_and(|file| file.path == self.file)
    }
}

fn text_height(text: &str, line: u32) -> i32 {
    let lines = text.matches('\n').count() as u32 + 1;
    (lines.min(LINES) * line + 4) as i32
}

/// The control for an output and its height. Pictures know theirs.
fn draw(shown: &Shown) -> (Drawn, i32) {
    let tc = ui::theme::colors();
    match shown {
        Shown::Text(text) | Shown::Error(text) => {
            let config = &app().config;
            let editor = ui::TextEditor::new(400, 40);
            config.apply_to_editor(&editor);
            editor.set_show_line_numbers(false);
            editor.set_read_only(true);
            editor.set_palette([tc.editor_bg, 0, 0, tc.editor_bg, 0]);
            editor.set_color(super::NO_FIELD);
            editor.set_text(text);
            if let Shown::Error(_) = shown {
                // The last line says what went wrong.
                editor.ensure_line_visible(text.matches('\n').count() as u32);
            }
            (Drawn::Text(editor), text_height(text, config.line_height))
        }
        Shown::Markdown(text) => {
            let rich = ui::RichTextEditor::new();
            rich.set_read_only(true);
            rich.set_color(super::NO_FIELD);
            rich.set_size(600, 40);
            rich.set_html(&markdown::to_html(text));
            (Drawn::Other(ui::Control::from_id(rich.id())), rich.prop(ui::RichProp::Height) + 4)
        }
        Shown::Picture(data) => {
            let picture = ui::ImageView::from_bytes(data, 100, 100);
            picture.set_scale_mode(ui::SCALE_FIT);
            picture.set_color(tc.editor_bg);
            (Drawn::Picture(picture), 0)
        }
        Shown::Table(table) => draw_table(table),
    }
}

fn draw_table(table: &Table) -> (Drawn, i32) {
    let grid = ui::DataGrid::new(600, 200);
    let columns: Vec<ui::ColumnDef> = table
        .head
        .iter()
        .enumerate()
        .map(|(c, name)| {
            let longest = table.rows.iter().map(|row| row[c].chars().count()).chain([name.chars().count() + 2]).max().unwrap_or(0) as u32;
            let column = ui::ColumnDef::new(name).width((longest * 8 + 24).clamp(56, 320));
            match table.rows.iter().all(|row| row[c].parse::<f64>().is_ok()) {
                true => column.align(ui::ALIGN_RIGHT).numeric(),
                false => column,
            }
        })
        .collect();
    grid.set_columns(&columns);
    grid.set_header_height(ROW + 2);
    grid.set_row_height(ROW);
    grid.set_row_count(table.rows.len() as u32);
    let rows: Vec<Vec<&str>> = table.rows.iter().map(|row| row.iter().map(String::as_str).collect()).collect();
    grid.set_data(&rows);
    let shown = (table.rows.len() as u32).min(ROWS);
    (Drawn::Other(ui::Control::from_id(grid.id())), (ROW + 2 + shown * ROW + 4) as i32)
}
