//! Properties and events of what is selected, and the list of all elements.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::{t, tf};
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::IconType;

use crate::logic::designer::{self, DesignerControl, DesignerDocument};
use crate::logic::designer_arrange::{sides_text, BOTTOM, LEFT, RIGHT, TOP};
use crate::logic::design as editor;
use crate::logic::storyboard::StoryboardSegue;

const EVENTS: [&str; 4] = ["OnClick", "OnDoubleClick", "OnChanged", "OnSubmit"];
const WIDTH: u32 = 240;
const ROW: i32 = 24;
const PICKER_W: u32 = 84;
const PICKER_H: u32 = 64;

type Nodes = Rc<RefCell<Vec<(u32, Option<String>)>>>;

/// A line of the properties or events.
#[derive(Clone)]
pub struct Row {
    /// As the file knows it.
    pub name: String,
    pub label: String,
    pub value: String,
    /// How the value is edited: 0 text, 1 number, 2 switch, 3 colour, 4 choice.
    pub kind: char,
    /// Values with what the user reads for them.
    pub choices: Vec<(String, String)>,
}

impl Row {
    fn new(name: &'static str, value: String) -> Self {
        let choices = choices(name).iter().map(|c| (String::from(*c), String::from(t(c)))).collect();
        Self { name: name.into(), label: readable(name).into(), value, kind: editor_kind(name), choices }
    }

    fn shown(&self) -> &str {
        self.choices.iter().find(|(value, _)| *value == self.value).map_or(&self.value, |(_, shown)| shown)
    }
}

/// An entry in the list of elements. Each follows its parent and comes before
/// the parent's next child.
pub struct Element {
    pub parent: Option<usize>,
    pub key: Option<String>,
    pub label: String,
    pub icon: &'static str,
}

/// Everything about what is selected on a design surface.
pub struct Details {
    pub title: String,
    pub subtitle: String,
    pub rows: Vec<Row>,
    pub events: Vec<Row>,
    pub elements: Vec<Element>,
    pub selected: Vec<Option<String>>,
    pub can_delete: bool,
}

pub struct InspectorPanel {
    pub panel: ui::View,
    pub property_grid: ui::DataGrid,
    pub event_grid: ui::DataGrid,
    pub btn_pick_color: ui::PlainButton,
    pub btn_delete: ui::PlainButton,
    title: ui::Label,
    subtitle: ui::Label,
    tabs: ui::SegmentedControl,
    property_page: ui::View,
    event_page: ui::View,
    empty: ui::Label,
    tree: ui::TreeView,
    anchor_box: ui::View,
    anchor: ui::Canvas,
    anchor_hint: ui::Label,
    sides: Rc<Cell<u32>>,
    properties: RefCell<Vec<Row>>,
    events: RefCell<Vec<Row>>,
    nodes: Nodes,
    outline: RefCell<String>,
    filling: Rc<Cell<bool>>,
}

impl InspectorPanel {
    pub fn new() -> Self {
        let tc = ui::theme::colors();
        let area = || {
            let view = ui::View::new();
            view.set_dock(ui::DOCK_FILL);
            view.set_color(tc.sidebar_bg);
            view
        };
        let panel = area();

        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(WIDTH, 50);
        header.set_color(tc.sidebar_bg);
        panel.add(&header);
        let button = |icon: &str, hint: &str, right: i32| {
            let button = ui::PlainButton::new("");
            button.set_dock(ui::DOCK_RIGHT);
            button.set_size(30, 30);
            button.set_margin(0, 10, right, 10);
            button.set_system_icon(icon, IconType::Outline, tc.text, 18);
            button.set_tooltip(t(hint));
            button.set_visible(false);
            header.add(&button);
            button
        };
        let btn_delete = button("trash", "Delete", 8);
        let btn_pick_color = button("palette", "Pick color", 0);
        let names = ui::View::new();
        names.set_dock(ui::DOCK_FILL);
        names.set_color(tc.sidebar_bg);
        header.add(&names);
        let title = ui::Label::new(t("Properties"));
        title.set_dock(ui::DOCK_TOP);
        title.set_size(150, 18);
        title.set_margin(12, 8, 4, 0);
        title.set_font(1);
        title.set_font_size(13);
        title.set_text_color(tc.text);
        names.add(&title);
        let subtitle = ui::Label::new("");
        subtitle.set_dock(ui::DOCK_TOP);
        subtitle.set_size(150, 16);
        subtitle.set_margin(12, 2, 4, 0);
        subtitle.set_font_size(11);
        subtitle.set_text_color(tc.text_secondary);
        names.add(&subtitle);

        let tabs = ui::SegmentedControl::new(t("Properties|Events"));
        tabs.set_dock(ui::DOCK_TOP);
        tabs.set_size(WIDTH, 28);
        tabs.set_margin(4, 2, 4, 6);
        panel.add(&tabs);

        // Everything on the form, below the properties.
        let tree = ui::TreeView::new(WIDTH, 180);
        tree.set_dock(ui::DOCK_BOTTOM);
        tree.set_size(WIDTH, 180);
        tree.set_indent_width(14);
        tree.set_row_height(ROW as u32);
        panel.add(&tree);
        let line = ui::Divider::new();
        line.set_dock(ui::DOCK_BOTTOM);
        line.set_size(WIDTH, 1);
        panel.add(&line);

        let empty = ui::Label::new(t("Select something to see its properties."));
        empty.set_dock(ui::DOCK_TOP);
        empty.set_size(WIDTH, 40);
        empty.set_margin(12, 12, 12, 0);
        empty.set_font_size(12);
        empty.set_text_color(tc.text_secondary);
        panel.add(&empty);

        let property_page = area();
        panel.add(&property_page);
        let event_page = area();
        panel.add(&event_page);

        let anchor_box = ui::View::new();
        anchor_box.set_dock(ui::DOCK_BOTTOM);
        anchor_box.set_size(WIDTH, PICKER_H + 20);
        anchor_box.set_color(tc.sidebar_bg);
        property_page.add(&anchor_box);
        let anchor = ui::Canvas::new(PICKER_W, PICKER_H);
        anchor.set_position(12, 10);
        anchor.set_interactive(true);
        anchor.set_tooltip(t("Click a side to hold it"));
        anchor_box.add(&anchor);
        let label = ui::Label::new(t("Anchor"));
        label.set_position(PICKER_W as i32 + 24, 12);
        label.set_size(120, 18);
        label.set_font_size(12);
        label.set_text_color(tc.text);
        anchor_box.add(&label);
        let anchor_hint = ui::Label::new("");
        anchor_hint.set_position(PICKER_W as i32 + 24, 32);
        anchor_hint.set_size(120, 36);
        anchor_hint.set_font_size(11);
        anchor_hint.set_text_color(tc.text_secondary);
        anchor_box.add(&anchor_hint);

        // Beside the names, up to the scroll bar.
        let grid = |first: &str, second: &str, names: u32| {
            let grid = ui::DataGrid::new(WIDTH, 320);
            grid.set_dock(ui::DOCK_FILL);
            grid.set_columns(&[ui::ColumnDef::new(t(first)).width(names), ui::ColumnDef::new(t(second)).width(196 - names)]);
            grid.set_row_height(26);
            grid.set_header_height(24);
            grid.set_selection_mode(ui::SELECTION_SINGLE);
            grid.set_editable_columns(1 << 1);
            grid
        };
        let property_grid = grid("Property", "Value", 112);
        property_page.add(&property_grid);
        let event_grid = grid("Event", "Function", 80);
        event_grid.set_empty_text(t("This control has no events"));
        event_page.add(&event_grid);

        let sides = Rc::new(Cell::new(LEFT | TOP));
        let held = sides.clone();
        anchor.on_mouse_down(move |x, y, _| {
            let side = side_at(x, y);
            if side != 0 {
                editor::set_property("Anchor", &sides_text(held.get() ^ side));
            }
        });
        let nodes: Nodes = Rc::new(RefCell::new(Vec::new()));
        let filling = Rc::new(Cell::new(false));
        let (list, busy) = (nodes.clone(), filling.clone());
        tree.on_selection_changed(move |_| {
            if busy.get() {
                return;
            }
            let node = tree.selected();
            let name = list.borrow().iter().find(|(n, _)| *n == node).map(|(_, name)| name.clone());
            if let Some(name) = name {
                editor::select_element(name.as_deref());
            }
        });

        let this = Self {
            panel,
            property_grid,
            event_grid,
            btn_pick_color,
            btn_delete,
            title,
            subtitle,
            tabs,
            property_page,
            event_page,
            empty,
            tree,
            anchor_box,
            anchor,
            anchor_hint,
            sides,
            properties: RefCell::new(Vec::new()),
            events: RefCell::new(Vec::new()),
            nodes,
            outline: RefCell::new(String::new()),
            filling,
        };
        this.tabs.connect_panels(&[&this.property_page, &this.event_page]);
        this.show_file("");
        this
    }

    /// `grid` is for something with properties, `form` for a form.
    fn arrange(&self, grid: bool, form: bool) {
        self.empty.set_visible(!grid);
        self.tabs.set_visible(form);
        let events = form && self.tabs.get_state() == 1;
        self.property_page.set_visible(grid && !events);
        self.event_page.set_visible(events);
        self.tree.set_visible(form);
        self.btn_pick_color.set_visible(false);
        if !form {
            self.anchor_box.set_visible(false);
        }
    }

    pub fn show_file(&self, file_path: &str) {
        self.title.set_text(t("Properties"));
        self.subtitle.set_text(crate::util::path::basename(file_path));
        self.btn_delete.set_visible(false);
        self.properties.borrow_mut().clear();
        self.events.borrow_mut().clear();
        self.arrange(false, false);
    }

    pub fn show_form(&self, doc: &DesignerDocument, selected: &[String]) {
        let controls: Vec<&DesignerControl> = selected.iter().filter_map(|name| doc.control(name)).collect();
        let kind = |control: &DesignerControl| t(crate::ui::designer_toolbox::look(control.kind.as_str()).0);
        let (title, subtitle) = match &controls[..] {
            [] => (doc.form_name.clone(), t("Form")),
            [control] => (control.name.clone(), kind(control)),
            all => (tf("{} controls", &[&all.len()]), t("Changes apply to all of them")),
        };

        // Rows all of them have; different values stay empty.
        let mut rows = Vec::new();
        if let Some((first, others)) = controls.split_first() {
            for name in first.property_rows() {
                if name == "Anchor" || (name == "Name" && !others.is_empty())
                    || !others.iter().all(|c| c.property_rows().contains(&name)) {
                    continue;
                }
                let value = first.property_value(name);
                let same = others.iter().all(|c| c.property_value(name) == value);
                rows.push(Row::new(name, if same { value } else { String::new() }));
            }
        } else {
            rows.extend(DesignerDocument::form_property_rows().iter().map(|name| Row::new(name, doc.form_property_value(name))));
        }
        let events = match &controls[..] {
            [] => alloc::vec![Row::new("OnLoad", doc.on_load.clone())],
            [control] => EVENTS
                .into_iter()
                .filter(|event| designer::supports_event(control, event))
                .map(|event| Row::new(event, control.bound_event(event)))
                .collect(),
            _ => Vec::new(),
        };
        self.show_details(Details {
            title,
            subtitle: subtitle.into(),
            rows,
            events,
            elements: elements(doc),
            // The one chosen last; without one it is the form.
            selected: alloc::vec![selected.last().cloned()],
            can_delete: !controls.is_empty(),
        });
        let free: Vec<&&DesignerControl> = controls.iter().filter(|c| doc.is_free(&c.name)).collect();
        if let Some(last) = free.last() {
            self.sides.set(last.sides());
            self.draw_sides();
        }
        self.anchor_box.set_visible(!free.is_empty());
    }

    pub fn show_details(&self, details: Details) {
        self.title.set_text(&details.title);
        self.subtitle.set_text(&details.subtitle);
        self.btn_delete.set_visible(details.can_delete);
        self.fill_properties(details.rows);
        let mut raw = String::new();
        for (index, row) in details.events.iter().enumerate() {
            append_row(&mut raw, index, &row.label, &row.value);
        }
        *self.events.borrow_mut() = details.events;
        self.event_grid.set_data_raw(raw.as_bytes());
        self.arrange(true, true);
        self.anchor_box.set_visible(false);
        self.property_chosen();
        self.fill_outline(&details.elements, &details.selected);
    }

    fn fill_properties(&self, rows: Vec<Row>) {
        let before = self.chosen_row(&self.property_grid, &self.properties);
        let scroll = self.property_grid.scroll_offset();
        let (mut raw, mut kinds, mut options) = (String::new(), String::new(), String::new());
        for (index, row) in rows.iter().enumerate() {
            append_row(&mut raw, index, &row.label, row.shown());
            if index > 0 {
                kinds.push('\x1e');
                options.push('\x1e');
            }
            kinds.push(row.kind);
            for (i, (_, choice)) in row.choices.iter().enumerate() {
                if i > 0 {
                    options.push('|');
                }
                options.push_str(choice);
            }
        }
        let old = self.properties.borrow();
        let same = old.len() == rows.len() && old.iter().zip(&rows).all(|(a, b)| a.name == b.name);
        drop(old);
        let row = before.and_then(|old| rows.iter().position(|row| row.name == old.name)).unwrap_or(0);
        *self.properties.borrow_mut() = rows;
        self.property_grid.set_data_raw(raw.as_bytes());
        self.property_grid.set_row_editor_kinds(&kinds);
        self.property_grid.set_row_editor_options(&options);
        self.property_grid.set_selected_row(row as u32);
        self.property_grid.set_scroll_offset(if same { scroll } else { 0 });
    }

    fn fill_outline(&self, elements: &[Element], selected: &[Option<String>]) {
        self.filling.set(true);
        let mut key = String::new();
        for element in elements {
            for part in [element.key.as_deref().unwrap_or(""), &element.label, element.icon] {
                key.push('\x1f');
                key.push_str(part);
            }
        }
        if *self.outline.borrow() != key {
            let tc = ui::theme::colors();
            self.tree.clear();
            let mut nodes = self.nodes.borrow_mut();
            nodes.clear();
            for element in elements {
                let node = match element.parent.map(|i| nodes[i].0) {
                    Some(parent) => {
                        let node = self.tree.add_child(parent, &element.label);
                        self.tree.set_expanded(parent, true);
                        node
                    }
                    None => self.tree.add_root(&element.label),
                };
                if let Some(icon) = ui::Icon::system(element.icon, IconType::Outline, tc.accent, 16) {
                    self.tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
                }
                nodes.push((node, element.key.clone()));
            }
            drop(nodes);
            *self.outline.borrow_mut() = key;
        }
        let last = selected.last();
        let node = self.nodes.borrow().iter().find(|(_, key)| Some(key) == last).map(|(node, _)| *node);
        if let Some(node) = node.filter(|node| *node != self.tree.selected()) {
            self.tree.set_selected(node);
            // Every element is a row as long as nothing is folded.
            let row = self.nodes.borrow().iter().position(|(n, _)| *n == node).unwrap_or(0) as i32 * ROW;
            let (top, height) = (self.tree.scroll(), self.tree.get_size().1 as i32 - 4);
            if row < top || row + ROW > top + height {
                self.tree.set_scroll(row - height / 2);
            }
        }
        self.filling.set(false);
    }

    /// The four sides as bars around a small control; held ones are coloured.
    fn draw_sides(&self) {
        let tc = ui::theme::colors();
        let sides = self.sides.get();
        let (w, h) = (PICKER_W as i32, PICKER_H as i32);
        let (cx, cy) = (w / 2, h / 2);
        self.anchor.clear(tc.sidebar_bg);
        self.anchor.draw_rect(0, 0, PICKER_W, PICKER_H, tc.separator, 1);
        self.anchor.fill_rect(cx - 16, cy - 10, 32, 20, tc.control_bg);
        for (side, x, y, w, h) in [
            (LEFT, 5, cy - 1, cx - 26, 3),
            (RIGHT, cx + 21, cy - 1, cx - 26, 3),
            (TOP, cx - 1, 5, 3, cy - 19),
            (BOTTOM, cx - 1, cy + 14, 3, cy - 19),
        ] {
            let color = if sides & side != 0 { tc.accent } else { tc.separator };
            self.anchor.fill_rect(x, y, w as u32, h as u32, color);
        }
        let across = sides & (LEFT | RIGHT) == LEFT | RIGHT;
        let down = sides & (TOP | BOTTOM) == TOP | BOTTOM;
        self.anchor_hint.set_text(t(match (across, down) {
            (true, true) => "Grows with the window",
            (true, false) => "Grows in width",
            (false, true) => "Grows in height",
            _ => "Keeps its size",
        }));
    }

    pub fn show_storyboard_segue(&self, _storyboard: &str, segue: &StoryboardSegue) {
        self.title.set_text(&segue.id);
        self.subtitle.set_text(&alloc::format!("{} \u{2192} {}", segue.from_control, segue.to_form));
        self.btn_delete.set_visible(true);
        let rows = [
            ("Id", segue.id.clone()),
            ("FromForm", segue.from_form.clone()),
            ("FromControl", segue.from_control.clone()),
            ("TriggerEvent", segue.trigger_event.clone()),
            ("ToForm", segue.to_form.clone()),
            ("Condition", segue.condition.clone()),
            ("NavigationMode", segue.navigation_mode.clone()),
            ("Handler", segue.handler.clone()),
        ];
        self.fill_properties(rows.into_iter().map(|(name, value)| Row::new(name, value)).collect());
        self.arrange(true, false);
    }

    /// Another row was chosen: colours get their button.
    pub fn property_chosen(&self) {
        let row = self.chosen_row(&self.property_grid, &self.properties);
        let page = self.tabs.get_state() == 0;
        self.btn_pick_color.set_visible(page && row.is_some_and(|row| row.kind == '3'));
    }

    fn chosen_row(&self, grid: &ui::DataGrid, rows: &RefCell<Vec<Row>>) -> Option<Row> {
        rows.borrow().get(grid.selected_row() as usize).cloned()
    }

    /// The chosen property and what its field shows.
    pub fn chosen_property(&self) -> Option<(String, String)> {
        let row = self.chosen_row(&self.property_grid, &self.properties)?;
        let shown = value_of(&self.property_grid);
        let choice = row.choices.into_iter().find(|(_, label)| *label == shown);
        Some((row.name, choice.map_or(shown, |(value, _)| value)))
    }

    pub fn chosen_event(&self) -> Option<(String, String)> {
        let row = self.chosen_row(&self.event_grid, &self.events)?;
        Some((row.name, value_of(&self.event_grid)))
    }
}

/// The form and its controls, nested like on the form.
fn elements(doc: &DesignerDocument) -> Vec<Element> {
    let form = Element { parent: None, key: None, label: doc.form_name.clone(), icon: "app-window" };
    let mut all = alloc::vec![form];
    let below = |name: Option<&str>, at: usize| doc.children(name).into_iter().rev().map(move |name| (name, at));
    let mut open: Vec<(String, usize)> = below(None, 0).collect();
    while let Some((name, parent)) = open.pop() {
        let Some(control) = doc.control(&name) else { continue };
        let icon = crate::ui::designer_toolbox::look(control.kind.as_str()).1;
        open.extend(below(Some(&name), all.len()));
        all.push(Element { parent: Some(parent), key: Some(name.clone()), label: name, icon });
    }
    all
}

/// The side of the picker at a place, or 0 for its middle.
fn side_at(x: i32, y: i32) -> u32 {
    let (dx, dy) = (x - PICKER_W as i32 / 2, y - PICKER_H as i32 / 2);
    if dx.abs() < 14 && dy.abs() < 9 {
        return 0;
    }
    // Compared by the picker's shape, so that corners go to the nearer side.
    if dx.abs() * PICKER_H as i32 > dy.abs() * PICKER_W as i32 {
        if dx < 0 { LEFT } else { RIGHT }
    } else if dy < 0 {
        TOP
    } else {
        BOTTOM
    }
}

fn value_of(grid: &ui::DataGrid) -> String {
    let mut buf = [0u8; 2048];
    let len = grid.get_cell(grid.selected_row(), 1, &mut buf) as usize;
    String::from(core::str::from_utf8(&buf[..len.min(buf.len())]).unwrap_or("").trim())
}

fn append_row(out: &mut String, index: usize, name: &str, value: &str) {
    if index > 0 {
        out.push('\x1e');
    }
    let clean = |c: &char| *c != '\x1e' && *c != '\x1f';
    out.extend(name.chars().filter(clean));
    out.push('\x1f');
    out.extend(value.chars().filter(clean));
}

/// The property's name for the user.
fn readable(name: &'static str) -> &'static str {
    t(match name {
        "X" => "Left Position",
        "Y" => "Top Position",
        "BackgroundColor" => "Background",
        "TextColor" => "Text Colour",
        "FontSize" => "Font Size",
        "FontWeight" => "Font Weight",
        "TextAlign" => "Alignment",
        "ReadOnly" => "Read Only",
        "MaxLength" => "Longest Text",
        "SelectedIndex" => "Selected Entry",
        "ActivePage" => "Shown Page",
        "PageHeight" => "Page Height",
        "Items" => "Entries",
        "OnClick" => "Click",
        "OnDoubleClick" => "Double Click",
        "OnChanged" => "Change",
        "OnSubmit" => "Enter Key",
        "OnLoad" => "Form Opens",
        "FromForm" => "From Form",
        "FromControl" => "From Control",
        "TriggerEvent" => "Trigger",
        "ToForm" => "To Form",
        "NavigationMode" => "Opens In",
        "Handler" => "Function",
        other => other,
    })
}

fn editor_kind(name: &str) -> char {
    match name {
        "X" | "Y" | "Width" | "Height" | "FontSize" | "SelectedIndex" | "ActivePage" | "PageHeight" | "Value"
        | "MaxLength" => '1',
        "Enabled" | "Visible" | "ReadOnly" | "Password" | "Checked" => '2',
        "TextColor" | "BackgroundColor" => '3',
        _ if !choices(name).is_empty() => '4',
        _ => '0',
    }
}

fn choices(name: &str) -> &'static [&'static str] {
    match name {
        "Dock" => &["None", "Top", "Bottom", "Left", "Right", "Fill"],
        "Orientation" => &["Vertical", "Horizontal"],
        "TextAlign" => &["Left", "Center", "Right"],
        "FontWeight" => &["Normal", "Bold"],
        "NavigationMode" => &["SameWindow", "NewWindow", "Dialog"],
        _ => &[],
    }
}
