//! The list of controls a form can get.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::i18n::t;
use core::cell::{Cell, RefCell};
use libanyui_client as ui;
use ui::IconType;

use crate::logic::form_editor::Event;
use crate::ui::design_sheet::Send;

/// Groups in the order they are shown, the most used ones first.
pub const CATEGORIES: [&str; 6] =
    ["Common Controls", "Containers", "Data", "Menus & Toolbars", "Media", "Feedback"];

/// The groups of forms for Windows.
pub const WINDOWS_CATEGORIES: [&str; 4] = ["Common Controls", "Containers", "Data", "Media"];

/// Kind, name for the user, symbol, group.
pub type Item = (&'static str, &'static str, &'static str, &'static str);

pub const CONTROLS: &[Item] = &[
    ("Alert", "Notice", "alert-triangle", "Feedback"),
    ("Badge", "Badge", "badge", "Feedback"),
    ("StatusIndicator", "Status", "circle-dot", "Feedback"),
    ("Spinner", "Progress Ring", "loader", "Feedback"),
    ("Tag", "Tag", "tag", "Feedback"),
    ("Tooltip", "Hint", "message", "Feedback"),
    ("Button", "Button", "rectangle", "Common Controls"),
    ("IconButton", "Toolbar Button", "square-rounded", "Common Controls"),
    ("ImageButton", "Picture Button", "photo", "Common Controls"),
    ("PlainButton", "Plain Button", "rectangle", "Common Controls"),
    ("Label", "Text", "typography", "Common Controls"),
    ("LinkLabel", "Link", "link", "Common Controls"),
    ("TextField", "Text Field", "forms", "Common Controls"),
    ("AutoCompleteTextField", "Text with Suggestions", "input-spark", "Common Controls"),
    ("SearchField", "Search Field", "input-search", "Common Controls"),
    ("TextArea", "Text Area", "article", "Common Controls"),
    ("TextEditor", "Code Editor", "file-text", "Common Controls"),
    ("CheckBox", "Check Box", "checkbox", "Common Controls"),
    ("RadioButton", "Option", "circle-dot", "Common Controls"),
    ("Toggle", "Toggle Switch", "toggle-right", "Common Controls"),
    ("ProgressBar", "Progress Bar", "progress", "Common Controls"),
    ("Slider", "Slider", "adjustments-horizontal", "Common Controls"),
    ("Stepper", "Stepper", "plus-minus", "Common Controls"),
    ("ColorWell", "Colour Field", "palette", "Common Controls"),
    ("DatePicker", "Date", "calendar", "Common Controls"),
    ("DateTimePicker", "Date and Time", "calendar", "Common Controls"),
    ("TimePicker", "Time", "clock", "Common Controls"),
    ("DropDown", "Drop-down List", "select", "Common Controls"),
    ("ComboBox", "Combo Box", "selector", "Common Controls"),
    ("RadioGroup", "Option Group", "list", "Common Controls"),
    ("SegmentedControl", "Segments", "layout-columns", "Common Controls"),
    ("ListBox", "List", "list", "Data"),
    ("TreeView", "Tree", "list-tree", "Data"),
    ("DataGrid", "Data Table", "table", "Data"),
    ("TableView", "Simple Table", "table", "Data"),
    ("Toolbar", "Toolbar", "layout-navbar", "Menus & Toolbars"),
    ("NavigationBar", "Heading Bar", "layout-navbar", "Menus & Toolbars"),
    ("TabBar", "Tabs", "browser", "Menus & Toolbars"),
    ("Card", "Card", "layout-cards", "Containers"),
    ("Expander", "Expandable Area", "fold-down", "Containers"),
    ("FlowPanel", "Flow Panel", "layout-grid", "Containers"),
    ("GroupBox", "Group", "box", "Containers"),
    ("ScrollView", "Scroll Area", "arrows-vertical", "Containers"),
    ("SplitView", "Split View", "layout-columns", "Containers"),
    ("StackPanel", "Stack Panel", "layout-rows", "Containers"),
    ("TableLayout", "Table Panel", "layout-grid", "Containers"),
    ("Panel", "Panel", "container", "Containers"),
    ("Divider", "Line", "separator-horizontal", "Containers"),
    ("Canvas", "Drawing Area", "brush", "Media"),
    ("ImageView", "Picture", "photo", "Media"),
];

const WIDTH: u32 = 210;
const SHUT: u32 = 38;
const DRAG: &str = "anycode-control:";

/// The kind chosen for the next click on the form.
#[derive(Clone)]
pub struct Chosen {
    kind: Rc<Cell<Option<&'static str>>>,
    tree: ui::TreeView,
}

impl Chosen {
    /// The kind, once. The list shows nothing chosen afterwards.
    pub fn take(&self) -> Option<String> {
        let kind = self.kind.take()?;
        self.tree.set_selected(u32::MAX);
        Some(String::from(kind))
    }
}

pub struct Toolbox {
    pub panel: ui::View,
    chosen: Chosen,
}

type Rows = Rc<RefCell<Vec<(u32, &'static str)>>>;

impl Toolbox {
    /// `groups` in the order they are shown.
    pub fn new(groups: &'static [&'static str], items: &[Item], send: &Send) -> Self {
        let items: Rc<[Item]> = Rc::from(items);
        let tc = ui::theme::colors();
        let panel = ui::View::new();
        panel.set_dock(ui::DOCK_LEFT);
        panel.set_size(WIDTH, 600);
        panel.set_color(tc.sidebar_bg);

        let header = ui::View::new();
        header.set_dock(ui::DOCK_TOP);
        header.set_size(WIDTH, 38);
        header.set_color(tc.sidebar_bg);
        panel.add(&header);
        let fold = ui::PlainButton::new("");
        fold.set_dock(ui::DOCK_RIGHT);
        fold.set_size(30, 30);
        fold.set_margin(2, 4, 4, 4);
        fold.set_system_icon("layout-sidebar-left-collapse", IconType::Outline, tc.text, 18);
        fold.set_tooltip(t("Collapse Toolbox"));
        header.add(&fold);
        let search = ui::SearchField::new();
        search.set_dock(ui::DOCK_FILL);
        search.set_margin(8, 5, 0, 5);
        search.set_textfield_placeholder(t("Controls"));
        header.add(&search);

        let tree = ui::TreeView::new(WIDTH, 560);
        tree.set_dock(ui::DOCK_FILL);
        tree.set_indent_width(12);
        tree.set_row_height(26);
        tree.set_draggable(true);
        panel.add(&tree);
        let rows: Rows = Rc::new(RefCell::new(Vec::new()));
        fill(&tree, &rows, groups, &items, "");

        let chosen = Chosen { kind: Rc::new(Cell::new(None)), tree };
        let kind_of = |rows: &Rows, node: u32| rows.borrow().iter().find(|(n, _)| *n == node).map(|(_, kind)| *kind);
        let (list, pick) = (rows.clone(), chosen.clone());
        tree.on_selection_changed(move |_| pick.kind.set(kind_of(&list, tree.selected())));
        // Without a place: below the others.
        let (pick, send) = (chosen.clone(), send.clone());
        let add = move || {
            if let Some(kind) = pick.take() {
                send(Event::Add { kind });
            }
        };
        let add_on_enter = add.clone();
        tree.on_enter(move |_| add_on_enter());
        tree.on_double_click(move |_| add());
        let list = rows.clone();
        tree.on_drag_start(move |_| {
            let node = if tree.hovered() != u32::MAX { tree.hovered() } else { tree.selected() };
            let Some(kind) = kind_of(&list, node) else { return ui::drag_set_text("") };
            let text = alloc::format!("{}{}", DRAG, kind);
            ui::drag_set_text(&text);
            ui::drag_set_payload(ui::DND_FORMAT_TEXT, text.as_bytes(), ui::DND_EFFECT_COPY);
        });
        search.on_text_changed(move |e| fill(&tree, &rows, groups, &items, &e.text()));

        let open = Cell::new(true);
        fold.on_click(move |_| {
            open.set(!open.get());
            let open = open.get();
            panel.set_size(if open { WIDTH } else { SHUT }, 600);
            search.set_visible(open);
            tree.set_visible(open);
            let (icon, hint) = if open {
                ("layout-sidebar-left-collapse", "Collapse Toolbox")
            } else {
                ("layout-sidebar-left-expand", "Expand Toolbox")
            };
            fold.set_system_icon(icon, IconType::Outline, tc.text, 18);
            fold.set_tooltip(t(hint));
        });
        Self { panel, chosen }
    }

    pub fn chosen(&self) -> Chosen {
        self.chosen.clone()
    }

    pub fn choose_pointer(&self) {
        self.chosen.take();
    }
}

fn fill(tree: &ui::TreeView, rows: &Rows, groups: &[&'static str], items: &[Item], filter: &str) {
    let tc = ui::theme::colors();
    let filter = filter.trim().to_lowercase();
    let fits = |name: &str, kind: &str| {
        filter.is_empty() || t(name).to_lowercase().contains(&filter) || kind.to_lowercase().contains(&filter)
    };
    tree.clear();
    let mut rows = rows.borrow_mut();
    rows.clear();
    for (index, category) in groups.iter().enumerate() {
        let found: Vec<_> = items.iter().filter(|c| c.3 == *category && fits(c.1, c.0)).collect();
        if found.is_empty() {
            continue;
        }
        let group = tree.add_root(t(category));
        tree.set_node_text_color(group, tc.text_secondary);
        for (kind, name, icon, _) in found {
            let node = tree.add_child(group, t(name));
            tree.set_node_text_color(node, tc.text);
            if let Some(icon) = ui::Icon::system(icon, IconType::Outline, tc.accent, 16) {
                tree.set_node_icon(node, &icon.pixels, icon.width, icon.height);
            }
            rows.push((node, kind));
        }
        tree.set_expanded(group, index < 2 || !filter.is_empty());
    }
}

/// The kind that is being dragged from the list.
pub fn dragged_kind() -> Option<String> {
    let mut text = ui::drag_get_text();
    if text.is_empty() {
        let (bytes, format) = ui::drag_get_payload();
        if format == ui::DND_FORMAT_TEXT {
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    text.strip_prefix(DRAG).filter(|kind| !kind.is_empty()).map(String::from)
}

/// Name and symbol of a kind for the user.
pub fn look(kind: &str) -> (&'static str, &'static str) {
    CONTROLS.iter().find(|c| c.0 == kind).map_or(("Control", "box"), |c| (c.1, c.2))
}
