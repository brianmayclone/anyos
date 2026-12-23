//! The side views that extensions add. One of them is shown at a time.
use alloc::{format, string::String, vec::Vec};
use anyos_std::i18n::t;
use anyos_std::json::Value;
use libanyui_client as ui;
use ui::Widget;

use super::notice::wrap;
use super::{pick_dialog, sidebar};
use crate::logic::{extensions, lsp, webviews};

const TOOLS: usize = 4;
const ICON: u32 = 16;

struct Choice {
    id: String,
    /// It shows a page instead of a tree.
    page: bool,
    name: String,
    group: String,
}

struct Command {
    name: String,
    title: String,
    /// One of our pictures, or none.
    icon: String,
}

/// A row of the tree. Closed rows have a hidden one below them for the arrow.
#[derive(Clone, Copy)]
struct Row {
    node: u32,
    /// 0 has nothing below, 1 is closed, 2 is open.
    state: u32,
}

struct Menu {
    menu: ui::ContextMenu,
    commands: Vec<String>,
}

pub struct ViewsPanel {
    pub panel: ui::View,
    list: ui::DropDown,
    tools: [ui::PlainButton; TOOLS],
    more: ui::PlainButton,
    message: ui::View,
    welcome: ui::View,
    tree: ui::TreeView,
    views: Vec<Choice>,
    /// The view that the user looks at.
    pub shown: String,
    commands: Vec<Command>,
    rows: Vec<Option<Row>>,
    /// Menus by their commands. Rows of one kind share one.
    menus: Vec<Menu>,
    /// What stands above the tree or instead of it, to break it again.
    texts: (String, Vec<(String, String)>),
    /// The page that stands in place of the tree.
    page: Option<ui::View>,
    /// The tree is being filled, its events do not come from the user.
    filling: bool,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[][..], |a| &a[..])
}

impl ViewsPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let strip = |dock, height| {
            let view = ui::View::new();
            view.set_dock(dock);
            view.set_size(200, height);
            view.set_color(tc.sidebar_bg);
            view
        };
        let panel = strip(ui::DOCK_FILL, 400);
        let header = strip(ui::DOCK_TOP, 32);
        panel.add(&header);
        // The first one added is the rightmost.
        let tool = |icon: &str, tip: &str| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(28, 28);
            button.set_margin(0, 2, 2, 2);
            button.set_system_icon(icon, ui::IconType::Outline, tc.text_secondary, ICON);
            button.set_tooltip(tip);
            button.set_visible(false);
            header.add(&button);
            button
        };
        let more = tool("dots", t("More"));
        let tools = core::array::from_fn(|_| tool("point", ""));
        let title = ui::Label::new(t("VIEWS"));
        title.set_position(12, 9);
        title.set_size(90, 16);
        title.set_font_size(11);
        title.set_text_color(tc.text_secondary);
        header.add(&title);

        let list = ui::DropDown::new("");
        list.set_dock(ui::DOCK_TOP);
        list.set_size(200, 30);
        list.set_margin(10, 2, 10, 6);
        panel.add(&list);
        let message = strip(ui::DOCK_TOP, 0);
        message.set_visible(false);
        panel.add(&message);
        let welcome = strip(ui::DOCK_TOP, 0);
        welcome.set_visible(false);
        panel.add(&welcome);
        let tree = ui::TreeView::new(200, 400);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_color(tc.sidebar_bg);
        tree.set_indent_width(14);
        tree.set_row_height(24);
        panel.add(&tree);

        Self {
            panel,
            list,
            tools,
            more,
            message,
            welcome,
            tree,
            views: Vec::new(),
            shown: String::new(),
            commands: Vec::new(),
            rows: Vec::new(),
            menus: Vec::new(),
            texts: Default::default(),
            page: None,
            filling: false,
        }
    }

    pub fn wire(&self) {
        self.list.on_selection_changed(|e| {
            let id = this().views.get(e.index as usize).map(|v| v.id.clone());
            if let Some(id) = id {
                this().choose(&id);
            }
        });
        for (i, button) in self.tools.iter().enumerate() {
            button.on_click(move |_| {
                if let Some(at) = this().quick().get(i) {
                    this().act(0, &this().commands[*at].name);
                }
            });
        }
        self.more.on_click(|_| {
            let s = this();
            let quick = s.quick();
            let rest: Vec<usize> = (0..s.commands.len()).filter(|i| !quick.contains(i)).collect();
            let rows = rest
                .iter()
                .map(|i| pick_dialog::Row { label: s.commands[*i].title.clone(), detail: String::new(), picked: false })
                .collect();
            let names: Vec<String> = rest.iter().map(|i| s.commands[*i].name.clone()).collect();
            let title = s.views.iter().find(|v| v.id == s.shown).map_or("", |v| v.name.as_str());
            pick_dialog::show(title, rows, false, move |chosen| {
                if let Some(name) = chosen.and_then(|c| names.get(*c.first()?)) {
                    this().act(0, name);
                }
            });
        });
        self.tree.on_selection_changed(|e| {
            let s = this();
            if s.filling || s.toggled() {
                return;
            }
            if let Some(Some(row)) = s.rows.get(e.index as usize) {
                s.tell("anycode/viewChoose", row.node, ("run", Value::Bool(true)));
            }
        });
        self.tree.on_node_clicked(|_| {
            let s = this();
            if !s.filling {
                s.toggled();
            }
        });
        self.tree.on_context_menu(|_| {
            let s = this();
            if s.tree.hovered() != u32::MAX {
                s.filling = true;
                s.tree.set_selected(s.tree.hovered());
                s.filling = false;
            }
        });
    }

    /// Takes over which row the user opened or closed.
    fn toggled(&mut self) -> bool {
        for i in 0..self.rows.len() {
            let Some(row) = &mut self.rows[i] else { continue };
            if row.state == 0 {
                continue;
            }
            let open = self.tree.is_expanded(i as u32);
            if open != (row.state == 2) {
                row.state = 1 + open as u32;
                let node = row.node;
                self.tell("anycode/viewOpen", node, ("open", Value::Bool(open)));
                return true;
            }
        }
        false
    }

    /// Commands with a button of their own.
    fn quick(&self) -> Vec<usize> {
        let with = self.commands.iter().enumerate().filter(|(_, c)| !c.icon.is_empty());
        with.map(|(i, _)| i).take(TOOLS).collect()
    }

    fn tell(&self, method: &'static str, node: u32, more: (&str, Value)) {
        let params = lsp::object(&[("id", self.shown.as_str().into()), ("node", node.into()), more]);
        extensions::send(alloc::vec![(method, params)]);
    }

    fn act(&self, node: u32, command: &str) {
        self.tell("anycode/viewAct", node, ("command", command.into()));
    }

    pub fn add_page(&self, page: &ui::View) {
        page.set_visible(false);
        self.panel.add(page);
    }

    /// Shows a page, or the tree again.
    pub fn show_page(&mut self, page: Option<&ui::View>) {
        if let Some(old) = self.page.take() {
            old.set_visible(false);
        }
        self.tree.set_visible(page.is_none());
        if let Some(page) = page {
            page.set_visible(true);
            self.page = Some(page.clone());
        }
    }

    /// Tells the extension whether somebody looks at its view.
    pub fn look(&self, visible: bool) {
        let id = if visible { self.shown.as_str() } else { "" };
        extensions::send(alloc::vec![("anycode/viewShow", lsp::object(&[("id", id.into())]))]);
    }

    /// Opens a view in the side bar.
    pub fn choose(&mut self, id: &str) {
        let Some(index) = self.views.iter().position(|v| v.id == id) else { return };
        if self.shown != id {
            self.shown = String::from(id);
            self.clear();
            webviews::look_at(id);
        }
        self.list.set_state(index as u32);
        self.look(true);
    }

    fn clear(&mut self) {
        self.filling = true;
        self.tree.clear();
        self.filling = false;
        self.rows.clear();
        self.commands.clear();
        self.texts = Default::default();
        self.show_tools();
        self.fit();
    }

    /// The views that exist now. True if there are any.
    pub fn set_views(&mut self, params: &Value) -> bool {
        let had = !self.views.is_empty();
        self.views = list(&params["views"])
            .iter()
            .map(|v| Choice {
                id: String::from(text(&v["id"])),
                page: v["page"].as_bool() == Some(true),
                name: String::from(text(&v["name"])),
                group: String::from(text(&v["group"])),
            })
            .collect();
        let names: Vec<String> = self
            .views
            .iter()
            .map(|v| {
                let name = if v.name.is_empty() || v.name == v.group {
                    v.group.clone()
                } else if v.group.is_empty() {
                    v.name.clone()
                } else {
                    format!("{} – {}", v.group, v.name)
                };
                name.replace('|', " ")
            })
            .collect();
        self.list.set_items(&names.join("|"));
        let index = self.views.iter().position(|v| v.id == self.shown);
        match (index, self.views.first()) {
            (Some(index), _) => {
                self.list.set_state(index as u32);
                // The host has started again and does not know who looks.
                if !had && crate::app().sidebar_view == 7 {
                    self.look(true);
                }
            }
            (None, Some(first)) => {
                self.shown = first.id.clone();
                self.list.set_state(0);
                self.clear();
                if crate::app().sidebar_view == 7 {
                    self.look(true);
                }
            }
            // The chosen view may come back when the host starts again.
            (None, None) => self.clear(),
        }
        !self.views.is_empty()
    }

    pub fn set_rows(&mut self, params: &Value) {
        if text(&params["id"]) != self.shown {
            return;
        }
        let tc = ui::theme::colors();
        let number = |v: &Value| v.as_i64().unwrap_or(0) as u32;
        let icon = |v: &Value| String::from(text(&v["icon"]["name"]));
        self.commands = list(&params["tools"])
            .iter()
            .map(|c| Command { name: String::from(text(&c["command"])), title: String::from(text(&c["title"])), icon: icon(c) })
            .collect();
        self.show_tools();

        let before = self.rows.get(self.tree.selected() as usize).copied().flatten().map(|r| r.node);
        let wanted = params["select"].as_i64().map(|n| n as u32);
        let scroll = self.tree.scroll();
        self.filling = true;
        self.tree.clear();
        self.rows.clear();
        // The last row of every depth, below which the next one stands.
        let mut above: Vec<u32> = Vec::new();
        for row in list(&params["rows"]) {
            let depth = (number(&row["depth"]) as usize).min(above.len());
            above.truncate(depth);
            let (name, detail) = (text(&row["text"]), text(&row["detail"]));
            let label = match (name, detail) {
                ("", detail) => String::from(detail),
                (name, "") => String::from(name),
                _ => format!("{name}   {detail}"),
            };
            let at = match above.last() {
                Some(parent) => self.tree.add_child(*parent, &label),
                None => self.tree.add_root(&label),
            };
            above.push(at);
            let picture = &row["icon"];
            if let Some(name) = picture["name"].as_str() {
                let color = match text(&picture["kind"]) {
                    "error" | "red" => tc.destructive,
                    "warning" | "yellow" | "orange" => tc.warning,
                    "passed" | "green" => tc.success,
                    "blue" => tc.accent,
                    _ => tc.text_secondary,
                };
                self.draw(at, name, color);
            } else if row["file"]["folder"].as_bool() == Some(true) {
                self.draw(at, "folder", tc.accent);
            } else if let Some(file) = row["file"]["name"].as_str() {
                let (glyph, tint) = sidebar::file_symbol(file).unwrap_or(("file", tc.text_secondary));
                self.draw(at, glyph, tint);
            }
            let row_state = Row { node: number(&row["node"]), state: number(&row["state"]) };
            if let Some(menu) = self.menu(&row["menu"]) {
                self.tree.set_node_menu(at, &self.menus[menu].menu);
            }
            self.rows.push(Some(row_state));
        }
        // Arrows need something below. Rows are added at the end, so that the
        // numbers of the others stay.
        for i in 0..self.rows.len() {
            match self.rows[i].map(|r| r.state) {
                Some(1) => {
                    self.tree.add_child(i as u32, "");
                    self.rows.push(None);
                    self.tree.set_expanded(i as u32, false);
                }
                Some(2) => self.tree.set_expanded(i as u32, true),
                _ => {}
            }
        }
        let find = |node: u32| self.rows.iter().position(|r| r.is_some_and(|r| r.node == node));
        if let Some(at) = wanted.or(before).and_then(find) {
            self.tree.set_selected(at as u32);
        }
        self.tree.set_scroll(scroll);
        self.filling = false;

        let mut welcome: Vec<(String, String)> = list(&params["welcome"])
            .iter()
            .map(|w| match w["title"].as_str() {
                Some(title) => (String::from(title), String::from(text(&w["link"]))),
                None => (String::from(text(&w["text"])), String::new()),
            })
            .collect();
        let message = String::from(text(&params["message"]));
        let page = self.views.iter().any(|v| v.page && v.id == self.shown);
        if !page && self.rows.is_empty() && welcome.is_empty() && message.is_empty() && params["ready"].as_bool() == Some(true) {
            welcome.push((String::from(t("Nothing to show")), String::new()));
        }
        if self.texts != (message.clone(), welcome.clone()) {
            self.texts = (message, welcome);
            self.fit();
        }
    }

    fn draw(&self, node: u32, name: &str, color: u32) {
        if let Some(icon) = ui::Icon::system(name, ui::IconType::Outline, color, ICON) {
            self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
        }
    }

    /// The menu with these commands.
    fn menu(&mut self, entries: &Value) -> Option<usize> {
        let entries = list(entries);
        if entries.is_empty() {
            return None;
        }
        let commands: Vec<String> = entries.iter().map(|e| String::from(text(&e["command"]))).collect();
        if let Some(at) = self.menus.iter().position(|m| m.commands == commands) {
            return Some(at);
        }
        let titles: Vec<String> = entries.iter().map(|e| text(&e["title"]).replace('|', " ")).collect();
        let menu = ui::ContextMenu::new(&titles.join("|"));
        self.panel.add(&menu);
        let at = self.menus.len();
        menu.on_item_click(move |e| {
            let s = this();
            let row = s.rows.get(s.tree.selected() as usize).copied().flatten();
            if let (Some(row), Some(command)) = (row, s.menus[at].commands.get(e.index as usize)) {
                s.act(row.node, command);
            }
        });
        self.menus.push(Menu { menu, commands });
        Some(at)
    }

    fn show_tools(&self) {
        let tc = ui::theme::colors();
        let quick = self.quick();
        // The buttons stand from right to left.
        for (i, button) in self.tools.iter().enumerate() {
            let command = quick.get(i).map(|at| &self.commands[*at]);
            button.set_visible(command.is_some());
            if let Some(command) = command {
                button.set_system_icon(&command.icon, ui::IconType::Outline, tc.text_secondary, ICON);
                button.set_tooltip(&command.title);
            }
        }
        self.more.set_visible(quick.len() < self.commands.len());
    }

    /// Breaks the texts for the width of the side bar.
    pub fn fit(&self) {
        let tc = ui::theme::colors();
        let width = self.panel.get_size().0.max(160);
        let label = |parent: &ui::View, line: &str, y: i32| {
            let label = ui::Label::new(line);
            label.set_position(12, y);
            label.set_size(width - 24, 18);
            label.set_font_size(12);
            label.set_text_color(tc.text_secondary);
            parent.add(&label);
        };
        let (message, welcome) = &self.texts;
        self.message.clear();
        let lines = if message.is_empty() { Vec::new() } else { wrap(message, width - 28, 12, 4) };
        for (i, line) in lines.iter().enumerate() {
            label(&self.message, line, 2 + 18 * i as i32);
        }
        self.message.set_size(width, 18 * lines.len() as u32 + 8);
        self.message.set_visible(!lines.is_empty());

        self.welcome.clear();
        let mut y = 4;
        for (title, link) in welcome {
            if link.is_empty() {
                for line in wrap(title, width - 28, 12, 6) {
                    label(&self.welcome, &line, y);
                    y += 18;
                }
                y += 6;
                continue;
            }
            let button = ui::Button::new(&super::notice::fitted(title, width - 48, 12));
            button.set_position(12, y);
            button.set_size(width - 24, 28);
            button.set_font_size(12);
            button.set_color(tc.accent);
            let link = link.clone();
            button.on_click(move |_| this().act(0, &link));
            self.welcome.add(&button);
            y += 36;
        }
        self.welcome.set_size(width, y as u32);
        self.welcome.set_visible(!welcome.is_empty());
    }
}

fn this() -> &'static mut ViewsPanel {
    &mut crate::app().views_panel
}
