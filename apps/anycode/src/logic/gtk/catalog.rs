//! The widgets the designer offers, with their properties and signals.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    Text,
    Number,
    Switch,
    Choice(&'static [&'static str]),
}

/// Name, kind of value, and what GTK uses if the file says nothing.
pub type Property = (&'static str, Value, &'static str);

pub struct Class {
    pub name: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub group: &'static str,
    pub properties: &'static [Property],
    /// The most important one first.
    pub signals: &'static [&'static str],
    /// Written into a new widget.
    pub start: &'static [(&'static str, &'static str)],
}

const ORIENTATION: Property = ("orientation", Value::Choice(&["horizontal", "vertical"]), "horizontal");
const LABEL: Property = ("label", Value::Text, "");
const ALIGN: Value = Value::Choice(&["fill", "start", "center", "end"]);

const LOWER: Property = ("adjustment/lower", Value::Text, "0");
const UPPER: Property = ("adjustment/upper", Value::Text, "0");
const STEP: Property = ("adjustment/step-increment", Value::Text, "0");
const VALUE: Property = ("adjustment/value", Value::Text, "0");
/// Without a range GTK knows only the zero.
const RANGE: &[(&str, &str)] = &[("adjustment/upper", "100"), ("adjustment/step-increment", "1")];

/// What every widget has.
pub const COMMON: &[Property] = &[
    ("halign", ALIGN, "fill"),
    ("valign", ALIGN, "fill"),
    ("hexpand", Value::Switch, "false"),
    ("vexpand", Value::Switch, "false"),
    ("margin-top", Value::Number, "0"),
    ("margin-bottom", Value::Number, "0"),
    ("margin-start", Value::Number, "0"),
    ("margin-end", Value::Number, "0"),
    ("width-request", Value::Number, "-1"),
    ("height-request", Value::Number, "-1"),
    ("tooltip-text", Value::Text, ""),
    ("sensitive", Value::Switch, "true"),
    ("visible", Value::Switch, "true"),
];

const WINDOW: &[Property] = &[
    ("title", Value::Text, ""),
    ("default-width", Value::Number, "-1"),
    ("default-height", Value::Number, "-1"),
    ("resizable", Value::Switch, "true"),
    ("modal", Value::Switch, "false"),
];

const fn class(
    name: &'static str,
    title: &'static str,
    icon: &'static str,
    group: &'static str,
    properties: &'static [Property],
    signals: &'static [&'static str],
    start: &'static [(&'static str, &'static str)],
) -> Class {
    Class { name, title, icon, group, properties, signals, start }
}

/// Classes without a group are known, but not offered.
pub const CLASSES: &[Class] = &[
    class("GtkWindow", "Window", "app-window", "", WINDOW, &["close-request"], &[]),
    class("GtkApplicationWindow", "Window", "app-window", "", WINDOW, &["close-request"], &[]),
    class("GtkBox", "Box", "layout-list", "Layout",
        &[ORIENTATION, ("spacing", Value::Number, "0"), ("homogeneous", Value::Switch, "false")], &[],
        &[("orientation", "vertical"), ("spacing", "12")]),
    class("GtkGrid", "Grid", "layout-grid", "Layout",
        &[("column-spacing", Value::Number, "0"), ("row-spacing", Value::Number, "0"),
          ("column-homogeneous", Value::Switch, "false"), ("row-homogeneous", Value::Switch, "false")], &[],
        &[("column-spacing", "12"), ("row-spacing", "12")]),
    class("GtkFrame", "Frame", "square", "Layout", &[LABEL], &[], &[("label", "Frame")]),
    class("GtkScrolledWindow", "Scroll Area", "arrows-vertical", "Layout",
        &[("min-content-width", Value::Number, "-1"), ("min-content-height", Value::Number, "-1"), ("has-frame", Value::Switch, "false")], &[],
        &[("vexpand", "true")]),
    class("GtkSeparator", "Separator", "minus", "Layout", &[ORIENTATION], &[], &[]),
    class("GtkLabel", "Label", "typography", "Display",
        &[LABEL, ("wrap", Value::Switch, "false"), ("selectable", Value::Switch, "false"), ("xalign", Value::Text, "0.5")], &[],
        &[("label", "Label")]),
    class("GtkImage", "Image", "photo", "Display",
        &[("icon-name", Value::Text, ""), ("pixel-size", Value::Number, "-1"), ("file", Value::Text, "")], &[],
        &[("icon-name", "image-x-generic"), ("pixel-size", "48")]),
    class("GtkProgressBar", "Progress Bar", "progress", "Display",
        &[("fraction", Value::Text, "0"), ("show-text", Value::Switch, "false"), ("text", Value::Text, "")], &[], &[("fraction", "0.4")]),
    class("GtkSpinner", "Spinner", "loader-2", "Display", &[("spinning", Value::Switch, "false")], &[], &[("spinning", "true")]),
    class("GtkButton", "Button", "click", "Input",
        &[LABEL, ("icon-name", Value::Text, ""), ("has-frame", Value::Switch, "true")], &["clicked"], &[("label", "Button")]),
    class("GtkToggleButton", "Toggle Button", "toggle-left", "Input",
        &[LABEL, ("active", Value::Switch, "false")], &["toggled", "clicked"], &[("label", "Toggle")]),
    class("GtkCheckButton", "Check Box", "checkbox", "Input",
        &[LABEL, ("active", Value::Switch, "false")], &["toggled"], &[("label", "Check box")]),
    class("GtkSwitch", "Switch", "toggle-right", "Input",
        &[("active", Value::Switch, "false")], &["state-set"], &[("halign", "start"), ("valign", "center")]),
    class("GtkEntry", "Text Field", "forms", "Input",
        &[("text", Value::Text, ""), ("placeholder-text", Value::Text, ""), ("visibility", Value::Switch, "true"), ("editable", Value::Switch, "true")],
        &["changed", "activate"], &[]),
    class("GtkSearchEntry", "Search Field", "search", "Input",
        &[("placeholder-text", Value::Text, "")], &["search-changed", "activate"], &[]),
    class("GtkTextView", "Text Area", "align-left", "Input",
        &[("wrap-mode", Value::Choice(&["none", "char", "word", "word-char"]), "none"), ("editable", Value::Switch, "true"), ("monospace", Value::Switch, "false")],
        &[], &[("vexpand", "true"), ("wrap-mode", "word")]),
    class("GtkScale", "Slider", "adjustments-horizontal", "Input",
        &[LOWER, UPPER, STEP, VALUE, ORIENTATION, ("draw-value", Value::Switch, "false")], &["value-changed"], RANGE),
    class("GtkSpinButton", "Number Field", "number", "Input",
        &[LOWER, UPPER, STEP, VALUE, ("digits", Value::Number, "0")], &["value-changed"], RANGE),
    class("GtkDropDown", "Drop-down", "select", "Input",
        &[("items", Value::Text, "")], &["notify::selected"], &[("items", "First|Second")]),
    class("GtkListBox", "List", "list", "Input",
        &[("selection-mode", Value::Choice(&["none", "single", "browse", "multiple"]), "single"), ("show-separators", Value::Switch, "false")],
        &["row-activated", "row-selected"], &[("vexpand", "true")]),
    class("GtkLevelBar", "Level", "battery-2", "Display", &[("value", Value::Text, "0")], &[], &[("value", "0.6")]),
];

pub const GROUPS: [&str; 3] = ["Layout", "Display", "Input"];

pub fn find(name: &str) -> Option<&'static Class> {
    CLASSES.iter().find(|c| c.name == name)
}

/// What the user sees for a class, also for unknown ones.
pub fn title(name: &str) -> &str {
    find(name).map_or(name.strip_prefix("Gtk").unwrap_or(name), |c| c.title)
}

/// Its own properties first.
pub fn properties(name: &str) -> impl Iterator<Item = &'static Property> {
    find(name).map_or(&[][..], |c| c.properties).iter().chain(COMMON)
}

/// Whether the text fits the property; an empty one takes it out.
pub fn accepts(property: &Property, text: &str) -> bool {
    match (property.1, property.0) {
        _ if text.is_empty() => true,
        (Value::Text, "fraction" | "value" | "xalign") => text.parse::<f32>().is_ok_and(|v| (0.0..=1.0).contains(&v)),
        (Value::Text, name) if name.starts_with("adjustment/") => text.parse::<f32>().is_ok_and(f32::is_finite),
        (Value::Text, _) => true,
        (Value::Number, _) => text.parse::<i32>().is_ok_and(|v| (-1..=32767).contains(&v)),
        (Value::Switch, _) => matches!(text, "true" | "false"),
        (Value::Choice(all), _) => all.contains(&text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_values_fit() {
        for class in CLASSES {
            for (name, value) in class.start {
                let property = properties(class.name).find(|p| p.0 == *name);
                assert!(property.is_some_and(|p| accepts(p, value)), "{} {name}", class.name);
            }
            for p in properties(class.name) {
                assert!(accepts(p, p.2), "{} {}", class.name, p.0);
            }
            assert!(class.group.is_empty() || GROUPS.contains(&class.group));
        }
    }
}
