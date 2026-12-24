//! Which classes, properties and events of Windows Forms the designer knows.
use super::values::Kind;
use super::*;
use DesignerControlKind as Control;

pub struct Class {
    pub kind: Control,
    pub class: &'static str,
    /// Start of the name of new ones.
    pub name: &'static str,
    /// Always set on new ones: member and value. `@` stands for the namespace.
    pub fixed: &'static [(&'static str, &'static str)],
    pub event: Option<Event>,
}

pub struct Event {
    /// The designer's name for it.
    pub name: &'static str,
    pub member: &'static str,
    /// Begin of the names of its delegate and of its data.
    pub data: &'static str,
}

/// Property of the designer, member of the class, its value if nothing is set.
pub struct Property {
    pub name: &'static str,
    pub member: &'static str,
    pub kind: Kind,
    pub usual: &'static str,
}

const fn event(name: &'static str, member: &'static str) -> Option<Event> {
    Some(Event { name, member, data: "" })
}

const fn class(kind: Control, class: &'static str, name: &'static str, event: Option<Event>) -> Class {
    Class { kind, class, name, fixed: &[], event }
}

const STYLED: &[(&str, &str)] = &[("UseVisualStyleBackColor", "true")];
const CLICK: Event = Event { name: "OnClick", member: "Click", data: "" };
const DOUBLE_CLICK: Event = Event { name: "OnDoubleClick", member: "DoubleClick", data: "" };
pub const LOAD: Event = Event { name: "OnLoad", member: "Load", data: "" };

/// The first one of a kind is made for it, the others are only read.
pub const CLASSES: &[Class] = &[
    Class { kind: Control::Button, class: "Button", name: "button", fixed: STYLED, event: None },
    class(Control::Label, "Label", "label", None),
    Class { kind: Control::LinkLabel, class: "LinkLabel", name: "linkLabel", fixed: &[],
        event: Some(Event { name: "OnClick", member: "LinkClicked", data: "LinkLabelLinkClicked" }) },
    class(Control::TextField, "TextBox", "textBox", event("OnChanged", "TextChanged")),
    Class { kind: Control::TextArea, class: "TextBox", name: "textBox", fixed: &[("Multiline", "true")],
        event: event("OnChanged", "TextChanged") },
    Class { kind: Control::CheckBox, class: "CheckBox", name: "checkBox", fixed: STYLED, event: event("OnChanged", "CheckedChanged") },
    Class { kind: Control::RadioButton, class: "RadioButton", name: "radioButton", fixed: STYLED,
        event: event("OnChanged", "CheckedChanged") },
    class(Control::ComboBox, "ComboBox", "comboBox", event("OnChanged", "SelectedIndexChanged")),
    Class { kind: Control::DropDown, class: "ComboBox", name: "comboBox", fixed: &[("DropDownStyle", "@ComboBoxStyle.DropDownList")],
        event: event("OnChanged", "SelectedIndexChanged") },
    class(Control::ListBox, "ListBox", "listBox", event("OnChanged", "SelectedIndexChanged")),
    Class { kind: Control::TreeView, class: "TreeView", name: "treeView", fixed: &[],
        event: Some(Event { name: "OnChanged", member: "AfterSelect", data: "TreeView" }) },
    class(Control::DataGrid, "DataGridView", "dataGridView", event("OnChanged", "SelectionChanged")),
    class(Control::DateTimePicker, "DateTimePicker", "dateTimePicker", event("OnChanged", "ValueChanged")),
    class(Control::Stepper, "NumericUpDown", "numericUpDown", event("OnChanged", "ValueChanged")),
    class(Control::Slider, "TrackBar", "trackBar", event("OnChanged", "ValueChanged")),
    class(Control::ProgressBar, "ProgressBar", "progressBar", None),
    class(Control::ImageView, "PictureBox", "pictureBox", None),
    class(Control::GroupBox, "GroupBox", "groupBox", None),
    class(Control::Panel, "Panel", "panel", None),
    class(Control::FlowPanel, "FlowLayoutPanel", "flowLayoutPanel", None),
    class(Control::Panel, "TabPage", "tabPage", None),
];

/// Kind, name for the user, symbol, group.
pub const TOOLBOX: &[(&str, &str, &str, &str)] = &[
    ("Button", "Button", "rectangle", "Common Controls"),
    ("Label", "Text", "typography", "Common Controls"),
    ("LinkLabel", "Link", "link", "Common Controls"),
    ("TextField", "Text Field", "forms", "Common Controls"),
    ("TextArea", "Text Area", "article", "Common Controls"),
    ("CheckBox", "Check Box", "checkbox", "Common Controls"),
    ("RadioButton", "Option", "circle-dot", "Common Controls"),
    ("DropDown", "Drop-down List", "select", "Common Controls"),
    ("ComboBox", "Combo Box", "selector", "Common Controls"),
    ("Stepper", "Stepper", "plus-minus", "Common Controls"),
    ("Slider", "Slider", "adjustments-horizontal", "Common Controls"),
    ("DateTimePicker", "Date and Time", "calendar", "Common Controls"),
    ("ProgressBar", "Progress Bar", "progress", "Common Controls"),
    ("ListBox", "List", "list", "Data"),
    ("TreeView", "Tree", "list-tree", "Data"),
    ("DataGrid", "Data Table", "table", "Data"),
    ("GroupBox", "Group", "box", "Containers"),
    ("Panel", "Panel", "container", "Containers"),
    ("FlowPanel", "Flow Panel", "layout-grid", "Containers"),
    ("ImageView", "Picture", "photo", "Media"),
];

const fn property(name: &'static str, member: &'static str, kind: Kind, usual: &'static str) -> Property {
    Property { name, member, kind, usual }
}

const TEXT: Property = property("Text", "Text", Kind::Text, "");
const CHECKED: Property = property("Checked", "Checked", Kind::Flag, "false");
const READ_ONLY: Property = property("ReadOnly", "ReadOnly", Kind::Flag, "false");
const LENGTH: Property = property("MaxLength", "MaxLength", Kind::Number, "32767");
const HINT: Property = property("Placeholder", "PlaceholderText", Kind::Text, "");
const HIDDEN: Property = property("Password", "UseSystemPasswordChar", Kind::Flag, "false");
const ITEMS: Property = property("Items", "Items", Kind::Items, "");
const VALUE: Property = property("Value", "Value", Kind::Number, "0");
const DECIMAL: Property = property("Value", "Value", Kind::Decimal, "0");

const SHARED: &[Property] = &[
    property("TextColor", "ForeColor", Kind::Color, ""),
    property("BackgroundColor", "BackColor", Kind::Color, ""),
    property("Anchor", "Anchor", Kind::Sides, "Left, Top"),
    property("Dock", "Dock", Kind::Dock, "None"),
    property("Enabled", "Enabled", Kind::Flag, "true"),
    property("Visible", "Visible", Kind::Flag, "true"),
];

fn own(kind: Control) -> &'static [Property] {
    match kind {
        Control::Button | Control::Label | Control::LinkLabel | Control::GroupBox => &[TEXT],
        Control::TextField => &[TEXT, HINT, READ_ONLY, HIDDEN, LENGTH],
        Control::TextArea => &[TEXT, READ_ONLY, LENGTH],
        Control::CheckBox | Control::RadioButton => &[TEXT, CHECKED],
        Control::DropDown | Control::ListBox => &[ITEMS],
        Control::ComboBox => &[TEXT, ITEMS],
        Control::ProgressBar | Control::Slider => &[VALUE],
        Control::Stepper => &[DECIMAL],
        _ => &[],
    }
}

/// Without place and size.
pub fn properties(kind: Control) -> impl Iterator<Item = &'static Property> {
    own(kind).iter().chain(SHARED)
}

/// The class of a field, for one that is drawn as a plain box.
pub const OTHER: &str = "Class";

pub fn known(control: &DesignerControl) -> Option<&'static Class> {
    if !control.property_value(OTHER).is_empty() {
        return None;
    }
    CLASSES.iter().find(|class| class.kind == control.kind)
}

pub fn events(control: &DesignerControl) -> impl Iterator<Item = &'static Event> {
    let known = known(control);
    let own = known.and_then(|class| class.event.as_ref());
    let click = own.is_none_or(|event| event.name != CLICK.name);
    let shared = [click.then_some(&CLICK), Some(&DOUBLE_CLICK)];
    own.into_iter().chain(shared.into_iter().flatten().filter(move |_| known.is_some()))
}

// ── For the properties panel ────────────────────────────────────

pub fn property_rows(control: &DesignerControl) -> Vec<&'static str> {
    let place = ["X", "Y", "Width", "Height"];
    let own = own(control.kind).iter().map(|p| p.name);
    ["Name"].into_iter().chain(own).chain(place).chain(SHARED.iter().map(|p| p.name)).collect()
}

/// Names of the events and the functions connected to them.
pub fn event_rows(control: &DesignerControl) -> Vec<(&'static str, String)> {
    events(control).map(|event| (event.name, control.set_value(event.name))).collect()
}

pub fn main_event(control: &DesignerControl) -> Option<&'static str> {
    events(control).next().map(|event| event.name)
}

/// Begin of the class with the data of an event.
pub fn event_data(control: Option<&DesignerControl>, event: &str) -> &'static str {
    control.and_then(|control| events(control).find(|e| e.name == event)).map_or("", |e| e.data)
}

pub fn usual_handler(form: &str, control: Option<&DesignerControl>, event: &str) -> String {
    match control {
        Some(control) => {
            let member = events(control).find(|e| e.name == event).map_or("Event", |e| e.member);
            format!("{}_{member}", control.name)
        }
        None => format!("{form}_{}", LOAD.member),
    }
}

// ── New controls ────────────────────────────────────────────────

pub fn name_begin(kind: Control) -> &'static str {
    CLASSES.iter().find(|class| class.kind == kind).map_or("control", |class| class.name)
}

pub fn dress_new(control: &mut DesignerControl) {
    let named = matches!(
        control.kind,
        Control::Button | Control::Label | Control::LinkLabel | Control::CheckBox | Control::RadioButton | Control::GroupBox
    );
    control.text = if named { control.name.clone() } else { String::new() };
    for property in properties(control.kind).filter(|p| p.name != "Text") {
        control.set_custom_property(property.name, property.usual);
    }
}

/// The text as the program shows it, if that differs: `&` marks the letter
/// that works with Alt, `&&` is the character itself.
pub fn shown_text(doc: &DesignerDocument, control: &DesignerControl) -> Option<String> {
    let marks = matches!(control.kind.as_str(), "Button" | "Label" | "LinkLabel" | "CheckBox" | "RadioButton" | "GroupBox");
    if doc.toolkit != Toolkit::WindowsForms || !marks || !control.text.contains('&') {
        return None;
    }
    let mut out = String::new();
    let mut chars = control.text.chars();
    while let Some(c) = chars.next() {
        out.extend(if c == '&' { chars.next() } else { Some(c) });
    }
    Some(out)
}
