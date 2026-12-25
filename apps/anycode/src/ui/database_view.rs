//! The tab of a database: its tables, the rows of one, and queries.
use alloc::{boxed::Box, format, string::String, vec::Vec};
use anyos_std::i18n::{t, tf};
use libanyui_client as ui;
use ui::Widget;

use crate::app;
use crate::logic::database::{quoted, Cell, Event, Order, Page, Session, Source, Table};
use crate::logic::{databases, linux_tool::LinuxTool};
use crate::util::path;

const SIDE: u32 = 210;
const ROW: u32 = 26;
const FOOT: u32 = 32;
const FIRST: &str = "CREATE TABLE person (\n    id INTEGER PRIMARY KEY,\n    name TEXT NOT NULL,\n    born INTEGER\n);\n";

struct Export {
    to: String,
    text: String,
}

pub struct DatabaseView {
    id: u32,
    file: String,
    panel: ui::View,
    tool: Option<LinuxTool>,
    session: Session,
    writable: bool,
    tree: ui::TreeView,
    tables: Vec<Table>,
    /// The table of every line in the list, the line of a column has the one it belongs to.
    lines: Vec<usize>,
    /// The names of tables in the list, empty for columns.
    names: Vec<String>,
    /// The titles that the grid has now.
    titles: Vec<String>,
    query: ui::TextEditor,
    /// The query that was put there for the table.
    offered: String,
    grid: ui::DataGrid,
    page: Page,
    /// The table whose rows are shown. None after a query.
    table: Option<String>,
    /// The query whose rows are shown.
    asked: String,
    order: Option<(usize, bool)>,
    /// Setting up the list or the grid is not a choice of the user.
    filling: bool,
    /// The next rows are other ones, shown from the first.
    fresh: bool,
    stop: ui::PlainButton,
    add: ui::PlainButton,
    delete: ui::PlainButton,
    export: ui::PlainButton,
    back: ui::PlainButton,
    on: ui::PlainButton,
    place: ui::Label,
    status: ui::Label,
    saving: Option<Export>,
    /// Counts while the tools are being installed.
    waiting: Option<u32>,
    timer: u32,
}

static mut ALL: Vec<Box<DatabaseView>> = Vec::new();
static mut NEXT: u32 = 1;

fn all() -> &'static mut Vec<Box<DatabaseView>> {
    unsafe { &mut *core::ptr::addr_of_mut!(ALL) }
}

pub fn of(id: u32) -> Option<&'static mut DatabaseView> {
    all().iter_mut().map(|view| &mut **view).find(|view| view.id == id)
}

pub fn of_file(file: &str) -> Option<&'static mut DatabaseView> {
    all().iter_mut().map(|view| &mut **view).find(|view| view.file == file)
}

/// The program that reads the database ends with its tab.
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
        super::editor_view::color(&view.query, "query.sql", &app().config.syntax_dir);
        view.draw_tables();
        view.draw_rows();
    }
}

pub fn open(file: &str) -> (u32, ui::View) {
    let id = unsafe {
        NEXT += 1;
        NEXT
    };
    let tc = ui::theme::colors();
    let act = move |act: fn(&mut DatabaseView)| {
        move || {
            if let Some(view) = of(id) {
                act(view);
            }
        }
    };
    let panel = ui::View::new();
    panel.set_dock(ui::DOCK_FILL);
    panel.set_color(tc.editor_bg);

    let side = ui::View::new();
    side.set_dock(ui::DOCK_LEFT);
    side.set_size(SIDE, 400);
    side.set_color(tc.sidebar_bg);
    panel.add(&side);
    let head = ui::View::new();
    head.set_dock(ui::DOCK_TOP);
    head.set_size(SIDE, 38);
    head.set_color(tc.sidebar_bg);
    side.add(&head);
    let again = ui::PlainButton::new("");
    again.set_dock(ui::DOCK_RIGHT);
    again.set_size(28, 28);
    again.set_margin(0, 5, 6, 5);
    again.set_system_icon("refresh", ui::IconType::Outline, tc.text, 16);
    again.set_tooltip(t("Read the database again"));
    let refresh = act(DatabaseView::refresh);
    again.on_click(move |_| refresh());
    head.add(&again);
    let title = super::title(t("Tables"));
    title.set_dock(ui::DOCK_FILL);
    head.add(&title);
    let tree = ui::TreeView::new(SIDE, 300);
    tree.set_dock(ui::DOCK_FILL);
    tree.set_color(tc.sidebar_bg);
    tree.set_indent_width(14);
    tree.set_row_height(24);
    side.add(&tree);
    let choose = act(DatabaseView::chosen);
    tree.on_selection_changed(move |_| choose());

    let bar = ui::View::new();
    bar.set_dock(ui::DOCK_TOP);
    bar.set_size(600, 38);
    bar.set_color(tc.editor_bg);
    panel.add(&bar);
    let next = core::cell::Cell::new(14);
    let tool = |icon: &str, hint: &str, gap: i32, run: fn(&mut DatabaseView)| {
        let button = ui::PlainButton::new("");
        let x = next.get() + gap;
        next.set(x + 32);
        button.set_position(x, 4);
        button.set_size(28, 28);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text, 17);
        button.set_tooltip(hint);
        let run = act(run);
        button.on_click(move |_| run());
        bar.add(&button);
        button
    };
    tool("player-play", &format!("{} ({})", t("Run query"), super::keys("Ctrl+Enter")), 0, DatabaseView::run);
    let stop = tool("player-stop", t("Stop"), 0, |view| view.session.interrupt());
    let add = tool("row-insert-bottom", t("Add row"), 14, DatabaseView::add_row);
    let delete = tool("trash", t("Delete rows"), 0, DatabaseView::delete_rows);
    let export = tool("table-export", t("Save as CSV"), 14, DatabaseView::export);

    let foot = ui::View::new();
    foot.set_dock(ui::DOCK_BOTTOM);
    foot.set_size(600, FOOT);
    foot.set_color(tc.editor_bg);
    panel.add(&foot);
    let turn = |icon: &str, hint: &str, run: fn(&mut DatabaseView)| {
        let button = ui::PlainButton::new("");
        button.set_dock(ui::DOCK_RIGHT);
        button.set_size(26, 26);
        button.set_margin(0, 3, 6, 3);
        button.set_system_icon(icon, ui::IconType::Outline, tc.text, 16);
        button.set_tooltip(hint);
        let run = act(run);
        button.on_click(move |_| run());
        foot.add(&button);
        button
    };
    let on = turn("chevron-right", t("Next rows"), |view| view.turn_page(true));
    let back = turn("chevron-left", t("Previous rows"), |view| view.turn_page(false));
    let label = |dock| {
        let label = ui::Label::new("");
        label.set_dock(dock);
        label.set_size(170, 18);
        label.set_margin(14, 8, 10, 6);
        label.set_font_size(12);
        label.set_text_color(tc.text_secondary);
        foot.add(&label);
        label
    };
    let place = label(ui::DOCK_RIGHT);
    place.set_size(120, 18);
    place.set_text_align(ui::TEXT_ALIGN_RIGHT);
    let status = label(ui::DOCK_FILL);

    let split = ui::SplitView::new();
    split.set_dock(ui::DOCK_FILL);
    split.set_orientation(ui::ORIENTATION_VERTICAL);
    split.set_split_ratio(30);
    split.set_min_split(12);
    split.set_max_split(85);
    panel.add(&split);
    let upper = ui::View::new();
    upper.set_color(tc.editor_bg);
    split.add(&upper);
    let query = ui::TextEditor::new(600, 160);
    query.set_dock(ui::DOCK_FILL);
    query.set_margin(0, 0, 4, 4);
    query.set_submits(true);
    app().config.apply_to_editor(&query);
    super::editor_view::color(&query, "query.sql", &app().config.syntax_dir);
    upper.add(&query);
    query.on_key_down(move |e| {
        if e.keycode == ui::KEY_ENTER && e.ctrl() {
            if let Some(view) = of(id) {
                view.run();
            }
        }
    });
    let lower = ui::View::new();
    lower.set_color(tc.editor_bg);
    split.add(&lower);
    let grid = ui::DataGrid::new(600, 300);
    grid.set_dock(ui::DOCK_FILL);
    grid.set_header_height(ROW + 2);
    grid.set_row_height(ROW);
    grid.set_selection_mode(ui::SELECTION_MULTI);
    grid.set_manual_sort(true);
    lower.add(&grid);
    let menu = ui::ContextMenu::new(&[t("Set to NULL"), "-", t("Delete rows")].join("|"));
    lower.add(&menu);
    grid.set_context_menu(&menu);
    menu.on_item_click(move |e| {
        if let Some(view) = of(id) {
            match e.index {
                0 => view.set_null(),
                _ => view.delete_rows(),
            }
        }
    });
    let sorted = act(DatabaseView::touched);
    grid.on_selection_changed(move |_| sorted());
    grid.on_submit(move |e| {
        if let Some(view) = of(id) {
            view.typed(e.index as usize);
        }
    });

    let timer = ui::set_timer(60, move || {
        if let Some(view) = of(id) {
            view.turn();
        }
    });
    let mut view = Box::new(DatabaseView {
        id,
        file: file.into(),
        panel: panel.clone(),
        tool: None,
        session: Session::default(),
        writable: false,
        tree,
        tables: Vec::new(),
        lines: Vec::new(),
        names: Vec::new(),
        titles: Vec::new(),
        query,
        offered: String::new(),
        grid,
        page: Page::default(),
        table: None,
        asked: String::new(),
        order: None,
        filling: false,
        fresh: false,
        stop,
        add,
        delete,
        export,
        back,
        on,
        place,
        status,
        saving: None,
        waiting: None,
        timer,
    });
    view.start();
    view.draw_state();
    all().push(view);
    (id, panel)
}

impl DatabaseView {
    pub fn focus(&self) {
        self.query.focus();
    }

    fn say(&self, text: &str, mark: ui::Mark) {
        self.status.set_mark(mark);
        self.status.set_text(text);
        self.status.set_tooltip(text);
    }

    /// What holds for the database as such, once the last message is history.
    fn quiet(&self) {
        if self.session.open {
            self.say(t("Open until COMMIT or ROLLBACK"), ui::Mark::Warning);
            self.status.set_tooltip(t("A transaction is open. COMMIT keeps its changes, ROLLBACK drops them."));
        } else {
            self.say(if self.writable { "" } else { t("This file can only be read") }, ui::Mark::Info);
        }
    }

    fn start(&mut self) {
        self.waiting = None;
        self.say(t("Opening the database"), ui::Mark::None);
        match databases::start(self.id, &self.file) {
            databases::Start::Runs(tool, file) => {
                self.tool = Some(tool);
                self.session = Session::new(&file);
            }
            databases::Start::Missing => {
                self.waiting = Some(0);
                self.say(t("The tools for databases have to be installed first."), ui::Mark::Info);
            }
            databases::Start::Outside => self.say(t("Databases can be opened from projects in the Linux environment. Copy the file there first."), ui::Mark::Warning),
            databases::Start::Failed => self.say(t("The database could not be opened"), ui::Mark::Error),
        }
    }

    pub fn refresh(&mut self) {
        if self.tool.is_none() {
            self.start();
        } else if self.session.ready && !self.session.busy() {
            self.session.tables();
            self.show(self.page.from);
        }
        self.draw_state();
    }

    // ── Asking ──

    /// The rows of the chosen table.
    fn show(&mut self, from: i64) {
        let Some(table) = &self.table else { return };
        let by = self.order.and_then(|(column, down)| Some((self.page.columns.get(column)?.as_str(), down)));
        self.session.show(table, from, by);
    }

    /// Other rows than those that are shown now.
    fn show_new(&mut self, from: i64) {
        self.fresh = true;
        self.quiet();
        self.show(from);
    }

    fn chosen(&mut self) {
        let line = self.tree.selected() as usize;
        if self.filling || !self.session.ready {
            return;
        }
        let Some(table) = self.lines.get(line).and_then(|at| self.tables.get(*at)) else { return };
        if self.table.as_ref() == Some(&table.name) {
            return;
        }
        let name = table.name.clone();
        self.offer(&format!("SELECT * FROM {};\n", quoted(&name)));
        self.table = Some(name);
        self.order = None;
        self.show_new(0);
        self.draw_state();
    }

    /// Puts a query there unless the user has written one.
    fn offer(&mut self, sql: &str) {
        let now = self.text();
        if now.trim().is_empty() || now == self.offered {
            self.query.set_text(sql);
            self.offered = self.text();
        }
    }

    fn text(&self) -> String {
        self.query.text_bytes().map_or(String::new(), |text| String::from_utf8_lossy(&text).into_owned())
    }

    pub fn run(&mut self) {
        if !self.session.ready || self.session.busy() {
            return;
        }
        let part = self.query.selected_text();
        let sql = if part.trim().is_empty() { self.text() } else { part };
        self.query.clear_highlights();
        if sql.trim().is_empty() {
            return self.say(t("Write a query first"), ui::Mark::Info);
        }
        self.session.run(&sql);
        self.asked = sql;
        self.say(t("Running"), ui::Mark::None);
        self.draw_state();
    }

    fn turn_page(&mut self, on: bool) {
        let from = if on { self.page.from + self.page.rows.len() as i64 } else { (self.page.from - databases::PAGE).max(0) };
        if !self.session.busy() {
            self.show_new(from);
            self.draw_state();
        }
    }

    /// A click on a title sorts. All rows count, not only those shown.
    fn touched(&mut self) {
        if self.filling || self.table.is_none() {
            return;
        }
        let order = self.grid.sort_order().map(|(column, way)| (column as usize, way == ui::SORT_DESCENDING));
        if order != self.order && !self.session.busy() {
            self.order = order;
            self.show_new(0);
        }
        self.draw_state();
    }

    fn add_row(&mut self) {
        if let Some(table) = self.table.as_ref().filter(|_| self.page.change) {
            self.session.add(table);
            self.draw_state();
        }
    }

    fn selected(&self) -> Vec<usize> {
        (0..self.page.rows.len()).filter(|row| self.grid.is_row_selected(*row as u32)).collect()
    }

    fn delete_rows(&mut self) {
        let rows = self.selected();
        if !self.page.change || rows.is_empty() {
            return;
        }
        let id = self.id;
        let title = match rows.len() {
            1 => String::from(t("Delete this row?")),
            count => tf("Delete {} rows?", &[&count]),
        };
        super::confirm_dialog::show(t("Delete Rows"), &title, t("This changes the database at once."), t("Delete"), move || {
            let Some(view) = of(id) else { return };
            // The rows may have been replaced while the question was open.
            if view.selected() != rows || view.session.busy() {
                return;
            }
            if let Some(table) = &view.table {
                view.session.delete(table, &view.page, &rows);
            }
        });
    }

    fn set_null(&mut self) {
        let row = self.grid.selected_row() as usize;
        let column = self.grid.click_column();
        let column = if column < 0 { return } else { self.grid.display_column(column as u32) };
        if column >= 0 {
            self.set(row, column as usize, None);
        }
    }

    fn set(&mut self, row: usize, column: usize, value: Option<&str>) {
        if !self.page.may_change(row, column) {
            self.say(t("This value cannot be changed here. Use a query with UPDATE."), ui::Mark::Info);
            return;
        }
        if let Some(table) = &self.table {
            self.session.set(table, &self.page, row, column, value);
            self.draw_state();
        }
    }

    /// The user has finished typing into a cell of the row.
    fn typed(&mut self, row: usize) {
        let Some(cells) = self.page.rows.get(row) else { return };
        let mut buffer = alloc::vec![0u8; 16 * 1024];
        let mut change = None;
        for (column, cell) in cells.iter().enumerate() {
            let length = (self.grid.get_cell(row as u32, column as u32, &mut buffer) as usize).min(buffer.len());
            let now = String::from_utf8_lossy(&buffer[..length]);
            if now != shown(cell) {
                change = Some((column, now.into_owned()));
                break;
            }
        }
        if let Some((column, now)) = change {
            self.set(row, column, Some(&now));
            if !self.page.may_change(row, column) {
                self.draw_rows();
            }
        }
    }

    fn export(&mut self) {
        if self.page.columns.is_empty() || self.session.busy() {
            return;
        }
        let name = self.table.as_deref().unwrap_or("query");
        let name: String = name.chars().map(|c| if c.is_alphanumeric() || "-_ ".contains(c) { c } else { '_' }).collect();
        let Some(to) = ui::FileDialog::save_file(&format!("{name}.csv")) else { return };
        self.saving = Some(Export { to, text: String::new() });
        self.session.export(match &self.table {
            Some(table) => Source::Table(table),
            None => Source::Query(&self.asked),
        });
        self.draw_state();
    }

    // ── Answers ──

    fn turn(&mut self) {
        if let Some(count) = &mut self.waiting {
            *count += 1;
            if *count % 20 == 0 && databases::installed() {
                self.start();
            }
            return;
        }
        let Some(tool) = &self.tool else { return };
        let ended = tool.ended();
        let data = tool.read();
        tool.write(&mut self.session.outgoing);
        let events = self.session.receive(&data);
        let any = !events.is_empty();
        let mut told = false;
        for event in events {
            told |= matches!(event, Event::Failed(_));
            self.take(event);
        }
        if ended {
            if !told {
                self.say(t("The database was closed unexpectedly. Read it again."), ui::Mark::Error);
            }
            self.tool = None;
            self.saving = None;
            self.session = Session::default();
        }
        if any || ended {
            self.draw_state();
        }
    }

    fn take(&mut self, event: Event) {
        match event {
            Event::Ready { writable } => {
                self.writable = writable;
                self.quiet();
                self.session.tables();
            }
            Event::Failed(reason) => self.say(&reason, ui::Mark::Error),
            Event::Tables(tables) => {
                self.tables = tables;
                self.draw_tables();
                if self.tables.is_empty() {
                    self.offer(FIRST);
                    self.say(t("Still empty. Run the query to begin."), ui::Mark::Info);
                } else if self.table.is_none() && self.page.columns.is_empty() {
                    // Something to see at once.
                    self.tree.set_selected(0);
                    self.chosen();
                }
            }
            Event::Page(page) => {
                self.page = page;
                self.draw_rows();
            }
            Event::Ran { page, changed, done, ms } => {
                let count = page.as_ref().map(|page| (page.rows.len(), page.more));
                match page {
                    Some(page) => {
                        self.table = None;
                        self.order = None;
                        self.fresh = true;
                        self.page = page;
                        self.draw_rows();
                    }
                    // What is shown may be out of date.
                    None => self.show(self.page.from),
                }
                self.session.tables();
                let time = if ms < 1000 { format!("{ms} ms") } else { format!("{} s", ms / 1000) };
                let text = match count {
                    Some((count, true)) => tf("The first {} rows in {}", &[&count, &time]),
                    Some((1, _)) => tf("1 row in {}", &[&time]),
                    Some((count, _)) => tf("{} rows in {}", &[&count, &time]),
                    None if done == 0 => String::from(t("Write a query first")),
                    None => tf("Done in {}, {} rows changed", &[&time, &changed]),
                };
                match self.session.open {
                    true => self.quiet(),
                    false => self.say(&text, ui::Mark::Success),
                }
            }
            Event::Changed(row, new) => {
                if self.page.put(Some(row), new) {
                    self.draw_rows();
                } else {
                    self.show(self.page.from);
                }
                self.say(t("Saved"), ui::Mark::Success);
            }
            Event::Added(new) => {
                if self.page.put(None, new) {
                    let row = self.page.rows.len() as u32 - 1;
                    self.draw_rows();
                    self.grid.set_selected_row(row);
                } else {
                    self.show(self.page.from);
                }
                self.say(t("Row added. Double-click to change a value."), ui::Mark::Success);
            }
            Event::Deleted(count) => {
                self.grid.set_selected_row(u32::MAX);
                self.show(self.page.from);
                let text = if count == 1 { String::from(t("1 row deleted")) } else { tf("{} rows deleted", &[&count]) };
                self.say(&text, ui::Mark::Success);
            }
            Event::Part(text) => {
                if let Some(saving) = &mut self.saving {
                    saving.text.push_str(&text);
                }
            }
            Event::Exported(count) => {
                let Some(saving) = self.saving.take() else { return };
                if anyos_std::fs::write_bytes(&saving.to, saving.text.as_bytes()).is_ok() {
                    self.say(&tf("{} rows saved in {}", &[&count, &path::basename(&saving.to)]), ui::Mark::Success);
                } else {
                    self.say(t("Unable to save file"), ui::Mark::Error);
                }
            }
            Event::Error { text, .. } if text == "interrupted" => {
                self.saving = None;
                self.say(t("Stopped"), ui::Mark::Info);
            }
            Event::Error { order, text, line } => {
                let known = if text.contains("FOREIGN KEY constraint failed") { t("Other rows depend on this one") } else { &text };
                self.say(known, ui::Mark::Error);
                match order {
                    Order::Run => {
                        // The place is known only if all of the text was run.
                        if let Some(line) = line.filter(|_| self.asked == self.text()) {
                            self.query.highlight_line(line, ui::theme::colors().destructive & 0x00FF_FFFF | 0x3000_0000);
                            self.query.ensure_line_visible(line);
                        }
                        // Those before it have done their work.
                        self.session.tables();
                    }
                    Order::Set(_) => self.draw_rows(),
                    Order::Show => {
                        self.page = Page::default();
                        self.draw_rows();
                    }
                    Order::Export => self.saving = None,
                    _ => {}
                }
            }
        }
    }

    // ── Drawing ──

    fn draw_tables(&mut self) {
        self.filling = true;
        let tc = ui::theme::colors();
        let old = self.lines.iter().enumerate().filter(|(line, _)| self.tree.is_expanded(*line as u32));
        let open: Vec<String> = old.filter_map(|(line, _)| self.names.get(line).cloned()).collect();
        self.tree.clear();
        self.lines.clear();
        self.names.clear();
        let icon = |node: u32, name: &str, color: u32| {
            if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, 16) {
                self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
        };
        for (at, table) in self.tables.iter().enumerate() {
            let node = self.tree.add_root(&table.name);
            icon(node, if table.view { "eye" } else { "table" }, tc.accent);
            self.lines.push(at);
            self.names.push(table.name.clone());
            for column in &table.columns {
                let child = self.tree.add_child(node, format!("{}  {}", column.name, column.kind.to_lowercase()).trim_end());
                icon(child, if column.key { "key" } else { "columns" }, tc.text_secondary);
                self.tree.set_node_text_color(child, tc.text_secondary);
                self.lines.push(at);
                self.names.push(String::new());
            }
            self.tree.set_expanded(node, open.contains(&table.name));
            if self.table.as_ref() == Some(&table.name) {
                self.tree.set_selected(node);
            }
        }
        self.filling = false;
    }

    fn draw_rows(&mut self) {
        self.filling = true;
        let tc = ui::theme::colors();
        let page = &self.page;
        let columns: Vec<ui::ColumnDef> = page
            .columns
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let longest = page.rows.iter().take(60).map(|row| shown(&row[at]).chars().count()).chain([name.chars().count() + 3]).max().unwrap_or(0) as u32;
                let column = ui::ColumnDef::new(name).width((longest * 8 + 24).clamp(64, 320));
                if page.numbers.get(at) == Some(&true) { column.align(ui::ALIGN_RIGHT).numeric() } else { column }
            })
            .collect();
        // Setting the columns forgets how wide the user has made them.
        let titles: Vec<String> = page.columns.clone();
        if titles != self.titles {
            self.grid.set_columns(&columns);
            self.titles = titles;
        }
        self.grid.set_row_count(page.rows.len() as u32);
        let texts: Vec<Vec<String>> = page.rows.iter().map(|row| row.iter().map(shown).collect()).collect();
        let rows: Vec<Vec<&str>> = texts.iter().map(|row| row.iter().map(String::as_str).collect()).collect();
        self.grid.set_data(&rows);
        let colors: Vec<u32> = page.rows.iter().flatten().map(|cell| if matches!(cell, Cell::Text(_) | Cell::Part(_)) { tc.text } else { tc.text_secondary }).collect();
        self.grid.set_cell_colors(&colors);
        if core::mem::take(&mut self.fresh) {
            self.grid.set_selected_row(u32::MAX);
            self.grid.set_scroll_offset(0);
        }
        let mut mask = 0;
        for column in (0..page.columns.len().min(32)).filter(|column| page.change && page.fixed.get(*column) != Some(&true)) {
            mask |= 1 << column;
        }
        self.grid.set_editable_columns(mask);
        self.grid.set_empty_text(if page.columns.is_empty() { "" } else { t("No rows") });
        self.filling = false;
    }

    fn draw_state(&self) {
        let ready = self.session.ready;
        let busy = self.session.busy();
        let page = &self.page;
        self.stop.set_enabled(busy);
        self.add.set_enabled(ready && page.change && self.table.is_some());
        self.delete.set_enabled(ready && page.change && self.grid.selected_row() != u32::MAX);
        self.export.set_enabled(ready && !page.columns.is_empty());
        let pages = self.table.is_some() && !page.columns.is_empty();
        self.back.set_visible(pages);
        self.on.set_visible(pages);
        self.back.set_enabled(page.from > 0);
        self.on.set_enabled(page.more);
        self.place.set_text(&match (pages, page.rows.len() as i64, page.count) {
            (false, ..) | (_, 0, _) => String::new(),
            (_, rows, Some(count)) => tf("{}–{} of {}", &[&(page.from + 1), &(page.from + rows), &count]),
            (_, rows, None) => tf("{}–{} of many", &[&(page.from + 1), &(page.from + rows)]),
        });
    }
}

fn shown(cell: &Cell) -> String {
    match cell {
        Cell::Null => String::from("NULL"),
        Cell::Text(text) => text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect(),
        Cell::Part(text) => text.chars().take(200).map(|c| if c.is_control() { ' ' } else { c }).chain(['…']).collect(),
        Cell::Bytes(count) => tf("{} bytes", &[count]),
    }
}
