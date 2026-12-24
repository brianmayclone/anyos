//! The controls a form can hold: names, properties, sizes.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum DesignerControlKind {
    Alert,
    AutoCompleteTextField,
    Badge,
    Button,
    Canvas,
    Card,
    Label,
    LinkLabel,
    PlainButton,
    TextField,
    TextArea,
    TextEditor,
    SearchField,
    CheckBox,
    RadioButton,
    RadioGroup,
    ComboBox,
    DropDown,
    ListBox,
    TreeView,
    DataGrid,
    TableView,
    ColorWell,
    DatePicker,
    DateTimePicker,
    TimePicker,
    Divider,
    Expander,
    FlowPanel,
    GroupBox,
    IconButton,
    ImageButton,
    ImageView,
    NavigationBar,
    Panel,
    ProgressBar,
    ScrollView,
    SegmentedControl,
    Slider,
    Spinner,
    SplitView,
    StackPanel,
    StatusIndicator,
    Stepper,
    TabBar,
    TableLayout,
    Tag,
    Toggle,
    Toolbar,
    Tooltip,
}

/// Every control has these; they follow its own ones.
pub(super) const PLACE_PROPERTIES: &[&str] =
    &["X", "Y", "Width", "Height", "Anchor", "Dock", "Margin", "Enabled", "Visible", "Tooltip"];

pub(super) const TEXTUAL_PROPERTIES: &[&str] = &["Text", "FontSize", "TextColor", "BackgroundColor"];
pub(super) const LABEL_PROPERTIES: &[&str] =
    &["Text", "TextAlign", "FontSize", "FontWeight", "TextColor", "BackgroundColor"];
pub(super) const TEXT_INPUT_PROPERTIES: &[&str] = &["Text", "Placeholder", "ReadOnly", "Password", "MaxLength"];
pub(super) const TEXT_AREA_PROPERTIES: &[&str] = &["Text", "ReadOnly", "MaxLength"];
pub(super) const CHOICE_PROPERTIES: &[&str] = &["Items", "SelectedIndex"];
pub(super) const PAGED_PROPERTIES: &[&str] = &["Items", "ActivePage", "PageHeight"];
pub(super) const CONTAINER_PROPERTIES: &[&str] = &["Padding", "BackgroundColor"];
pub(super) const TITLED_CONTAINER_PROPERTIES: &[&str] = &["Text", "Padding", "BackgroundColor"];
pub(super) const CONTROL_EVENTS: &[&str] = &["OnClick", "OnDoubleClick", "OnChanged", "OnSubmit"];

impl DesignerControlKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Alert => "Alert",
            Self::AutoCompleteTextField => "AutoCompleteTextField",
            Self::Badge => "Badge",
            Self::Button => "Button",
            Self::Canvas => "Canvas",
            Self::Card => "Card",
            Self::Label => "Label",
            Self::LinkLabel => "LinkLabel",
            Self::PlainButton => "PlainButton",
            Self::TextField => "TextField",
            Self::TextArea => "TextArea",
            Self::TextEditor => "TextEditor",
            Self::SearchField => "SearchField",
            Self::CheckBox => "CheckBox",
            Self::RadioButton => "RadioButton",
            Self::RadioGroup => "RadioGroup",
            Self::ComboBox => "ComboBox",
            Self::DropDown => "DropDown",
            Self::ListBox => "ListBox",
            Self::TreeView => "TreeView",
            Self::DataGrid => "DataGrid",
            Self::TableView => "TableView",
            Self::ColorWell => "ColorWell",
            Self::DatePicker => "DatePicker",
            Self::DateTimePicker => "DateTimePicker",
            Self::TimePicker => "TimePicker",
            Self::Divider => "Divider",
            Self::Expander => "Expander",
            Self::FlowPanel => "FlowPanel",
            Self::GroupBox => "GroupBox",
            Self::IconButton => "IconButton",
            Self::ImageButton => "ImageButton",
            Self::ImageView => "ImageView",
            Self::NavigationBar => "NavigationBar",
            Self::Panel => "Panel",
            Self::ProgressBar => "ProgressBar",
            Self::ScrollView => "ScrollView",
            Self::SegmentedControl => "SegmentedControl",
            Self::Slider => "Slider",
            Self::Spinner => "Spinner",
            Self::SplitView => "SplitView",
            Self::StackPanel => "StackPanel",
            Self::StatusIndicator => "StatusIndicator",
            Self::Stepper => "Stepper",
            Self::TabBar => "TabBar",
            Self::TableLayout => "TableLayout",
            Self::Tag => "Tag",
            Self::Toggle => "Toggle",
            Self::Toolbar => "Toolbar",
            Self::Tooltip => "Tooltip",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "Alert" => Self::Alert,
            "AutoCompleteTextField" => Self::AutoCompleteTextField,
            "Badge" => Self::Badge,
            "Button" => Self::Button,
            "Canvas" => Self::Canvas,
            "Card" => Self::Card,
            "Label" => Self::Label,
            "LinkLabel" => Self::LinkLabel,
            "PlainButton" => Self::PlainButton,
            "TextField" => Self::TextField,
            "TextArea" => Self::TextArea,
            "TextEditor" => Self::TextEditor,
            "SearchField" => Self::SearchField,
            "CheckBox" => Self::CheckBox,
            "RadioButton" => Self::RadioButton,
            "RadioGroup" => Self::RadioGroup,
            "ComboBox" => Self::ComboBox,
            "DropDown" => Self::DropDown,
            "ListBox" => Self::ListBox,
            "TreeView" => Self::TreeView,
            "DataGrid" => Self::DataGrid,
            "TableView" => Self::TableView,
            "ColorWell" => Self::ColorWell,
            "DatePicker" => Self::DatePicker,
            "DateTimePicker" => Self::DateTimePicker,
            "TimePicker" => Self::TimePicker,
            "Divider" => Self::Divider,
            "Expander" => Self::Expander,
            "FlowPanel" => Self::FlowPanel,
            "GroupBox" => Self::GroupBox,
            "IconButton" => Self::IconButton,
            "ImageButton" => Self::ImageButton,
            "ImageView" => Self::ImageView,
            "NavigationBar" => Self::NavigationBar,
            "Panel" => Self::Panel,
            "ProgressBar" => Self::ProgressBar,
            "ScrollView" => Self::ScrollView,
            "SegmentedControl" => Self::SegmentedControl,
            "Slider" => Self::Slider,
            "Spinner" => Self::Spinner,
            "SplitView" => Self::SplitView,
            "StackPanel" => Self::StackPanel,
            "StatusIndicator" => Self::StatusIndicator,
            "Stepper" => Self::Stepper,
            "TabBar" => Self::TabBar,
            "TableLayout" => Self::TableLayout,
            "Tag" => Self::Tag,
            "Toggle" => Self::Toggle,
            "Toolbar" => Self::Toolbar,
            "Tooltip" => Self::Tooltip,
            _ => Self::Button,
        }
    }

    /// What makes this kind special, without the place every control has.
    pub fn property_names(&self) -> &'static [&'static str] {
        match self {
            Self::Alert
            | Self::Badge
            | Self::Button
            | Self::IconButton
            | Self::LinkLabel
            | Self::NavigationBar
            | Self::PlainButton
            | Self::StatusIndicator
            | Self::Tag
            | Self::Tooltip => TEXTUAL_PROPERTIES,
            Self::Label => LABEL_PROPERTIES,
            Self::AutoCompleteTextField | Self::SearchField => &["Text", "Placeholder"],
            Self::TextField => TEXT_INPUT_PROPERTIES,
            Self::TextArea => TEXT_AREA_PROPERTIES,
            Self::TextEditor => &["Text"],
            Self::CheckBox | Self::RadioButton => &["Text", "Checked"],
            Self::Toggle => &["Checked"],
            Self::ComboBox => &["Items", "SelectedIndex", "Placeholder"],
            Self::DropDown | Self::ListBox | Self::RadioGroup => CHOICE_PROPERTIES,
            Self::DatePicker | Self::DateTimePicker | Self::TimePicker | Self::Spinner | Self::TableView
            | Self::TreeView | Self::ImageButton => &[],
            Self::SegmentedControl | Self::TabBar => PAGED_PROPERTIES,
            Self::DataGrid => &["Columns"],
            Self::ProgressBar | Self::Slider | Self::Stepper => &["Value"],
            Self::ColorWell => &[],
            Self::Canvas | Self::ImageView | Self::Divider => &["BackgroundColor"],
            Self::StackPanel => &["Orientation", "Padding", "BackgroundColor"],
            Self::SplitView => &["Orientation"],
            Self::Expander | Self::GroupBox => TITLED_CONTAINER_PROPERTIES,
            Self::Card | Self::FlowPanel | Self::Panel | Self::ScrollView | Self::TableLayout
            | Self::Toolbar => CONTAINER_PROPERTIES,
        }
    }
}

pub(super) fn is_button(kind: &str) -> bool {
    matches!(
        kind,
        "Button" | "IconButton" | "ImageButton" | "LinkLabel" | "PlainButton"
    )
}

pub fn default_control_base_name(kind_name: &str) -> &'static str {
    match kind_name {
        "Alert" => "alert",
        "AutoCompleteTextField" => "auto_complete",
        "Badge" => "badge",
        "Button" => "button",
        "Canvas" => "canvas",
        "Card" => "card",
        "CheckBox" => "check_box",
        "ColorWell" => "color_well",
        "ComboBox" => "combo_box",
        "DataGrid" => "data_grid",
        "DatePicker" => "date_picker",
        "DateTimePicker" => "date_time_picker",
        "Divider" => "divider",
        "DropDown" => "drop_down",
        "Expander" => "expander",
        "FlowPanel" => "flow_panel",
        "GroupBox" => "group_box",
        "IconButton" => "icon_button",
        "ImageButton" => "image_button",
        "ImageView" => "image_view",
        "Label" => "label",
        "LinkLabel" => "link_label",
        "ListBox" => "list_box",
        "NavigationBar" => "navigation_bar",
        "Panel" => "panel",
        "PlainButton" => "plain_button",
        "ProgressBar" => "progress_bar",
        "RadioButton" => "radio_button",
        "RadioGroup" => "radio_group",
        "ScrollView" => "scroll_view",
        "SearchField" => "search_field",
        "SegmentedControl" => "segmented",
        "Slider" => "slider",
        "Spinner" => "spinner",
        "SplitView" => "split_view",
        "StackPanel" => "stack_panel",
        "StatusIndicator" => "status",
        "Stepper" => "stepper",
        "TabBar" => "tab_bar",
        "TableLayout" => "table_layout",
        "TableView" => "table_view",
        "Tag" => "tag",
        "TextArea" => "text_area",
        "TextEditor" => "text_editor",
        "TextField" => "text_field",
        "TimePicker" => "time_picker",
        "Toggle" => "toggle",
        "Toolbar" => "toolbar",
        "Tooltip" => "tooltip",
        _ => "control",
    }
}

pub fn default_control_size(kind: &DesignerControlKind) -> (u32, u32) {
    match kind {
        DesignerControlKind::Badge
        | DesignerControlKind::Button
        | DesignerControlKind::IconButton
        | DesignerControlKind::ImageButton
        | DesignerControlKind::PlainButton
        | DesignerControlKind::Tag => (104, 30),
        DesignerControlKind::CheckBox
        | DesignerControlKind::RadioButton
        | DesignerControlKind::StatusIndicator
        | DesignerControlKind::Toggle => (132, 26),
        DesignerControlKind::Label
        | DesignerControlKind::LinkLabel
        | DesignerControlKind::Tooltip => (160, 24),
        DesignerControlKind::TextArea | DesignerControlKind::TextEditor => (240, 96),
        DesignerControlKind::DataGrid
        | DesignerControlKind::TableView
        | DesignerControlKind::TreeView => (260, 150),
        DesignerControlKind::Canvas
        | DesignerControlKind::Card
        | DesignerControlKind::FlowPanel
        | DesignerControlKind::GroupBox
        | DesignerControlKind::ImageView
        | DesignerControlKind::Panel
        | DesignerControlKind::ScrollView
        | DesignerControlKind::SplitView
        | DesignerControlKind::StackPanel
        | DesignerControlKind::TableLayout => (240, 140),
        DesignerControlKind::Divider => (180, 1),
        DesignerControlKind::NavigationBar | DesignerControlKind::Toolbar => (320, 36),
        DesignerControlKind::ProgressBar | DesignerControlKind::Slider => (180, 24),
        DesignerControlKind::Spinner => (32, 32),
        _ => (180, 30),
    }
}

pub(super) fn default_control_text(kind: &DesignerControlKind, name: &str) -> String {
    match kind {
        DesignerControlKind::Button
        | DesignerControlKind::CheckBox
        | DesignerControlKind::Label
        | DesignerControlKind::LinkLabel
        | DesignerControlKind::PlainButton
        | DesignerControlKind::RadioButton
        | DesignerControlKind::Tag
        | DesignerControlKind::Toggle => String::from(kind.as_str()),
        DesignerControlKind::DropDown
        | DesignerControlKind::ListBox
        | DesignerControlKind::RadioGroup
        | DesignerControlKind::SegmentedControl
        | DesignerControlKind::TabBar => String::from("Item 1|Item 2"),
        DesignerControlKind::Alert
        | DesignerControlKind::Badge
        | DesignerControlKind::Expander
        | DesignerControlKind::GroupBox
        | DesignerControlKind::IconButton
        | DesignerControlKind::NavigationBar
        | DesignerControlKind::StatusIndicator
        | DesignerControlKind::Tooltip => String::from(name),
        _ => String::new(),
    }
}

pub(super) fn supports_orientation(kind: &DesignerControlKind) -> bool {
    matches!(
        kind,
        DesignerControlKind::SplitView | DesignerControlKind::StackPanel
    )
}

pub fn is_paged_kind(kind: &DesignerControlKind) -> bool {
    matches!(
        kind,
        DesignerControlKind::SegmentedControl | DesignerControlKind::TabBar
    )
}

/// Controls can be put into it.
pub fn holds_controls(kind: &DesignerControlKind) -> bool {
    is_paged_kind(kind) || is_addable_container_kind(kind)
}

pub fn is_addable_container_kind(kind: &DesignerControlKind) -> bool {
    matches!(
        kind,
        DesignerControlKind::Card
            | DesignerControlKind::Expander
            | DesignerControlKind::FlowPanel
            | DesignerControlKind::GroupBox
            | DesignerControlKind::Panel
            | DesignerControlKind::ScrollView
            | DesignerControlKind::SplitView
            | DesignerControlKind::StackPanel
            | DesignerControlKind::TableLayout
    )
}

pub(super) fn default_property_value(kind: &DesignerControlKind, property_name: &str) -> String {
    match normalized_property(property_name) {
        "enabled" | "visible" => String::from("true"),
        "anchor" => String::from("Left, Top"),
        "columns" => String::from("Name|Value"),
        "text_align" => String::from("Left"),
        "font_weight" => String::from("Normal"),
        "font_size" => String::from("14"),
        "checked" | "read_only" | "password" => String::from("false"),
        "value" | "max_length" => String::from("0"),
        "dock" => String::from("None"),
        "padding" if matches!(kind, DesignerControlKind::GroupBox | DesignerControlKind::Expander) => String::from("10"),
        "padding" | "margin" => String::from("0"),
        "orientation" if supports_orientation(kind) => String::from("Vertical"),
        "selected_index" | "active_page" => String::from("0"),
        "page_height" if is_paged_kind(kind) => String::from("220"),
        "items"
            if matches!(
                kind,
                DesignerControlKind::DropDown
                    | DesignerControlKind::ListBox
                    | DesignerControlKind::RadioGroup
                    | DesignerControlKind::SegmentedControl
                    | DesignerControlKind::TabBar
            ) =>
        {
            String::from("Item 1|Item 2")
        }
        _ => String::new(),
    }
}
