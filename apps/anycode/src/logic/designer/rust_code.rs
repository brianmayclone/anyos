//! The Rust code of a form.
use super::*;

impl DesignerDocument {
    pub fn designer_rs(&self) -> String {
        let struct_name = format!("{}Ui", self.form_name);
        let mut out = String::from(
            "// Made by the form designer, which overwrites changes.\n#![allow(dead_code)]\nuse libanyui_client as ui;\n\n#[derive(Clone, Copy)]\n",
        );
        out.push_str(&format!("pub struct {} {{\n", struct_name));
        out.push_str("    pub root: ui::View,\n");
        for control in &self.controls {
            out.push_str(&format!(
                "    pub {}: ui::{},\n",
                control.name,
                rust_control_type(&control.kind)
            ));
        }
        out.push_str("}\n\n");
        out.push_str(&format!("impl {} {{\n", struct_name));
        out.push_str("    pub fn build() -> Self {\n");
        out.push_str("        let root = ui::View::new();\n");
        out.push_str(&format!(
            "        root.set_size({}, {});\n",
            self.width, self.height
        ));
        out.push_str("        let tc = ui::theme::colors();\n");
        out.push_str(&format!(
            "        root.set_color({});\n",
            rust_color_code(&self.background, "tc.window_bg")
        ));
        for control in &self.controls {
            out.push_str(&control_constructor(control));
            out.push_str(&format!(
                "        {}.set_position({}, {});\n",
                control.name, control.x, control.y
            ));
            out.push_str(&format!(
                "        {}.set_size({}, {});\n",
                control.name, control.width, control.height
            ));
            out.push_str(&control_layout_code(control));
        }
        for control in &self.controls {
            if control.parent_name().is_some_and(|parent_name| {
                self.controls
                    .iter()
                    .find(|candidate| candidate.name == parent_name)
                    .map(|candidate| is_paged_kind(&candidate.kind))
                    .unwrap_or(false)
            }) {
                continue;
            }
            if let Some(parent_name) = control.parent_name().filter(|parent_name| {
                self.controls
                    .iter()
                    .find(|candidate| candidate.name == *parent_name)
                    .map(|candidate| is_addable_container_kind(&candidate.kind))
                    .unwrap_or(false)
            }) {
                out.push_str(&format!(
                    "        {}.add(&{});\n",
                    parent_name, control.name
                ));
            } else {
                out.push_str(&format!("        root.add(&{});\n", control.name));
            }
            if is_paged_kind(&control.kind) && self.has_paged_children(&control.name) {
                out.push_str(&self.paged_panels_code(control));
            }
        }
        for control in &self.controls {
            let Some(parent_name) = control.parent_name() else {
                continue;
            };
            let Some(parent) = self
                .controls
                .iter()
                .find(|candidate| candidate.name == parent_name)
            else {
                continue;
            };
            if is_paged_kind(&parent.kind) {
                out.push_str(&format!(
                    "        {}.add(&{});\n",
                    paged_panel_name(parent_name, control.page_index()),
                    control.name
                ));
            }
        }
        for control in &self.controls {
            if is_paged_kind(&control.kind) && self.has_paged_children(&control.name) {
                out.push_str(&self.paged_connect_code(control));
            }
        }
        out.push_str("        Self {\n            root,\n");
        for control in &self.controls {
            out.push_str(&format!("            {},\n", control.name));
        }
        out.push_str("        }\n    }\n}\n");
        // Event handlers do not need to know the name of the form.
        out.push_str(&format!("\npub type FormUi = {};\n", struct_name));
        out
    }

    pub fn codebehind_rs(&self) -> String {
        let struct_name = &self.form_name;
        let ui_struct = format!("{}Ui", self.form_name);
        let mut out = String::from("// Made by the form designer, which overwrites changes. Your code goes to events.rs.\n");
        if !self.on_load.is_empty() || self.controls.iter().any(|c| !event_handler_bindings(c).is_empty()) {
            out.push_str("use super::events;\n");
        }
        out.push_str(&format!("use super::designer::{};\n\n", ui_struct));
        out.push_str(&format!("pub struct {} {{\n", struct_name));
        out.push_str(&format!("    pub ui: {},\n", ui_struct));
        out.push_str("}\n\n");
        out.push_str(&format!("impl {} {{\n", struct_name));
        out.push_str("    pub fn new() -> Self {\n");
        out.push_str(&format!("        let ui = {}::build();\n", ui_struct));
        for control in &self.controls {
            for (event_name, handler) in event_handler_bindings(control) {
                if let Some(method) = event_hook_method(control.kind.as_str(), &event_name) {
                    out.push_str(&format!(
                        "        ui.{}.{}(move |_| events::{}(&ui));\n",
                        control.name, method, handler
                    ));
                }
            }
        }
        if !self.on_load.is_empty() {
            out.push_str(&format!("        events::{}(&ui);\n", self.on_load));
        }
        out.push_str("        Self { ui }\n    }\n\n");
        out.push_str("    pub fn root(&self) -> &libanyui_client::View {\n");
        out.push_str("        &self.ui.root\n");
        out.push_str("    }\n");
        out.push_str("}\n");
        out
    }

    pub fn events_rs(&self) -> String {
        let mut out = String::from("// What happens when somebody uses the form.\n");
        if !self.on_load.is_empty() {
            out.push_str(&event_handler_rs(&self.on_load));
        }
        for control in &self.controls {
            for (_event_name, handler) in event_handler_bindings(control) {
                out.push_str(&event_handler_rs(&handler));
            }
        }
        out
    }

    pub fn module_rs(&self) -> String {
        format!("mod designer;\n#[allow(unused_variables)]\nmod events;\nmod view;\n\npub use view::{};\n", self.form_name)
    }

    pub(super) fn has_paged_children(&self, parent_name: &str) -> bool {
        self.controls
            .iter()
            .any(|control| control.parent_name() == Some(parent_name))
    }

    pub(super) fn paged_panels_code(&self, control: &DesignerControl) -> String {
        let page_count = self.page_count_for_paged_control(control);
        let mut out = String::new();
        for page_index in 0..page_count {
            let panel_name = paged_panel_name(&control.name, page_index);
            out.push_str(&format!("        let {} = ui::View::new();\n", panel_name));
            out.push_str(&format!(
                "        {}.set_position({}, {});\n",
                panel_name,
                control.x,
                control.y + paged_content_offset_y(control)
            ));
            out.push_str(&format!(
                "        {}.set_size({}, {});\n",
                panel_name,
                control.width,
                paged_content_height(control)
            ));
            out.push_str(&format!(
                "        {}.set_color(tc.window_bg);\n",
                panel_name
            ));
            out.push_str(&anchor_code(&panel_name, control.sides()));
            if let Some(parent_name) = control.parent_name().filter(|parent_name| {
                self.controls
                    .iter()
                    .find(|candidate| candidate.name == *parent_name)
                    .map(|candidate| is_addable_container_kind(&candidate.kind))
                    .unwrap_or(false)
            }) {
                out.push_str(&format!("        {}.add(&{});\n", parent_name, panel_name));
            } else {
                out.push_str(&format!("        root.add(&{});\n", panel_name));
            }
        }
        out
    }

    pub(super) fn paged_connect_code(&self, control: &DesignerControl) -> String {
        let page_count = self.page_count_for_paged_control(control);
        let mut refs = String::new();
        for page_index in 0..page_count {
            if page_index > 0 {
                refs.push_str(", ");
            }
            refs.push_str("&");
            refs.push_str(&paged_panel_name(&control.name, page_index));
        }
        format!("        {}.connect_panels(&[{}]);\n", control.name, refs)
    }
}

pub(super) fn rust_control_type(kind: &DesignerControlKind) -> &'static str {
    match kind {
        DesignerControlKind::Alert => "Alert",
        DesignerControlKind::AutoCompleteTextField => "AutoCompleteTextField",
        DesignerControlKind::Badge => "Badge",
        DesignerControlKind::Button => "Button",
        DesignerControlKind::Canvas => "Canvas",
        DesignerControlKind::Card => "Card",
        DesignerControlKind::Label => "Label",
        DesignerControlKind::LinkLabel => "LinkLabel",
        DesignerControlKind::PlainButton => "PlainButton",
        DesignerControlKind::TextField => "TextField",
        DesignerControlKind::TextArea => "TextArea",
        DesignerControlKind::TextEditor => "TextEditor",
        DesignerControlKind::SearchField => "SearchField",
        DesignerControlKind::CheckBox => "Checkbox",
        DesignerControlKind::RadioButton => "RadioButton",
        DesignerControlKind::RadioGroup => "RadioGroup",
        DesignerControlKind::ComboBox => "ComboBox",
        DesignerControlKind::DropDown => "DropDown",
        DesignerControlKind::ListBox => "ListBox",
        DesignerControlKind::TreeView => "TreeView",
        DesignerControlKind::DataGrid => "DataGrid",
        DesignerControlKind::TableView => "TableView",
        DesignerControlKind::ColorWell => "ColorWell",
        DesignerControlKind::DatePicker => "DatePicker",
        DesignerControlKind::DateTimePicker => "DateTimePicker",
        DesignerControlKind::TimePicker => "TimePicker",
        DesignerControlKind::Divider => "Divider",
        DesignerControlKind::Expander => "Expander",
        DesignerControlKind::FlowPanel => "FlowPanel",
        DesignerControlKind::GroupBox => "GroupBox",
        DesignerControlKind::IconButton => "IconButton",
        DesignerControlKind::ImageButton => "ImageButton",
        DesignerControlKind::ImageView => "ImageView",
        DesignerControlKind::NavigationBar => "NavigationBar",
        DesignerControlKind::Panel => "View",
        DesignerControlKind::ProgressBar => "ProgressBar",
        DesignerControlKind::ScrollView => "ScrollView",
        DesignerControlKind::SegmentedControl => "SegmentedControl",
        DesignerControlKind::Slider => "Slider",
        DesignerControlKind::Spinner => "Spinner",
        DesignerControlKind::SplitView => "SplitView",
        DesignerControlKind::StackPanel => "StackPanel",
        DesignerControlKind::StatusIndicator => "StatusIndicator",
        DesignerControlKind::Stepper => "Stepper",
        DesignerControlKind::TabBar => "TabBar",
        DesignerControlKind::TableLayout => "TableLayout",
        DesignerControlKind::Tag => "Tag",
        DesignerControlKind::Toggle => "Toggle",
        DesignerControlKind::Toolbar => "Toolbar",
        DesignerControlKind::Tooltip => "Tooltip",
    }
}

pub(super) fn columns_code(control: &DesignerControl) -> String {
    let columns: Vec<String> = control
        .property_value("Columns")
        .split('|')
        .filter(|title| !title.trim().is_empty())
        .map(|title| format!("ui::ColumnDef::new(\"{}\")", escape(title.trim())))
        .collect();
    columns.join(", ")
}

pub(super) fn control_constructor(control: &DesignerControl) -> String {
    match &control.kind {
        DesignerControlKind::ComboBox
        | DesignerControlKind::DatePicker
        | DesignerControlKind::DateTimePicker
        | DesignerControlKind::FlowPanel
        | DesignerControlKind::RadioGroup
        | DesignerControlKind::ScrollView
        | DesignerControlKind::Spinner
        | DesignerControlKind::SplitView
        | DesignerControlKind::Stepper
        | DesignerControlKind::TableView
        | DesignerControlKind::TimePicker
        | DesignerControlKind::Toolbar => format!(
            "        let {} = ui::{}::new();\n",
            control.name,
            rust_control_type(&control.kind)
        ),
        DesignerControlKind::AutoCompleteTextField
        | DesignerControlKind::SearchField
        | DesignerControlKind::TextArea
        | DesignerControlKind::TextField => {
            let mut out = format!(
                "        let {} = ui::{}::new();\n",
                control.name,
                rust_control_type(&control.kind)
            );
            if !control.text.is_empty() {
                out.push_str(&format!(
                    "        {}.set_text(\"{}\");\n",
                    control.name,
                    escape(&control.text)
                ));
            }
            out
        }
        DesignerControlKind::Canvas
        | DesignerControlKind::ImageButton
        | DesignerControlKind::ImageView
        | DesignerControlKind::TextEditor
        | DesignerControlKind::TreeView => format!(
            "        let {} = ui::{}::new({}, {});\n",
            control.name,
            rust_control_type(&control.kind),
            control.width,
            control.height
        ),
        DesignerControlKind::ProgressBar | DesignerControlKind::Slider => {
            format!(
                "        let {} = ui::{}::new(0);\n",
                control.name,
                rust_control_type(&control.kind)
            )
        }
        DesignerControlKind::Toggle => {
            format!("        let {} = ui::Toggle::new(false);\n", control.name)
        }
        DesignerControlKind::StackPanel => {
            format!("        let {} = ui::StackPanel::new(0);\n", control.name)
        }
        DesignerControlKind::TableLayout => {
            format!("        let {} = ui::TableLayout::new(2);\n", control.name)
        }
        DesignerControlKind::Panel => format!("        let {} = ui::View::new();\n", control.name),
        DesignerControlKind::Card
        | DesignerControlKind::ColorWell
        | DesignerControlKind::Divider => format!(
            "        let {} = ui::{}::new();\n",
            control.name,
            rust_control_type(&control.kind)
        ),
        DesignerControlKind::DataGrid => format!(
            "        let {0} = ui::DataGrid::new({1}, {2});\n        {0}.set_columns(&[{3}]);\n",
            control.name, control.width, control.height, columns_code(control)
        ),
        DesignerControlKind::DropDown
        | DesignerControlKind::ListBox
        | DesignerControlKind::SegmentedControl
        | DesignerControlKind::TabBar => {
            let items = choice_items(control);
            let items = if items.is_empty() {
                String::from("Item 1|Item 2")
            } else {
                escape(&items)
            };
            format!(
                "        let {} = ui::{}::new(\"{}\");\n",
                control.name,
                rust_control_type(&control.kind),
                items
            )
        }
        _ => format!(
            "        let {} = ui::{}::new(\"{}\");\n",
            control.name,
            rust_control_type(&control.kind),
            escape(&control.text)
        ),
    }
}

/// Left and top is what a control does anyway.
pub(super) fn anchor_code(name: &str, sides: u32) -> String {
    use crate::logic::designer_arrange::{side_names, LEFT, TOP};
    if sides == LEFT | TOP {
        return String::new();
    }
    let names: Vec<String> = side_names(sides).map(|side| format!("ui::ANCHOR_{}", side.to_ascii_uppercase())).collect();
    let sides = if names.is_empty() { String::from("0") } else { names.join(" | ") };
    format!("        {}.set_anchor({});\n", name, sides)
}

pub(super) fn control_layout_code(control: &DesignerControl) -> String {
    let mut out = anchor_code(&control.name, own_sides(control));
    for property in &control.properties {
        match normalized_property(&property.name) {
            "dock" => {
                out.push_str(&format!(
                    "        {}.set_dock({});\n",
                    control.name,
                    dock_code(&property.value)
                ));
            }
            "margin" => {
                let (l, t, r, b) = parse_box_edges(&property.value);
                out.push_str(&format!(
                    "        {}.set_margin({}, {}, {}, {});\n",
                    control.name, l, t, r, b
                ));
            }
            "padding" => {
                let (l, t, r, b) = parse_box_edges(&property.value);
                out.push_str(&format!(
                    "        {}.set_padding({}, {}, {}, {});\n",
                    control.name, l, t, r, b
                ));
            }
            "orientation" if supports_orientation(&control.kind) => {
                out.push_str(&format!(
                    "        {}.set_orientation({});\n",
                    control.name,
                    orientation_code(&property.value)
                ));
            }
            "selected_index" | "active_page" => {
                let state = parse_u32(&property.value).unwrap_or(0);
                out.push_str(&format!("        {}.set_state({});\n", control.name, state));
            }
            "value" => {
                let state = parse_u32(&property.value).unwrap_or(0);
                out.push_str(&format!("        {}.set_state({});\n", control.name, state));
            }
            "checked" => {
                let state = if parse_boolish(&property.value).unwrap_or(false) {
                    1
                } else {
                    0
                };
                out.push_str(&format!("        {}.set_state({});\n", control.name, state));
            }
            "enabled" => out.push_str(&format!(
                "        {}.set_enabled({});\n",
                control.name,
                rust_bool_code(&property.value, true)
            )),
            "visible" => out.push_str(&format!(
                "        {}.set_visible({});\n",
                control.name,
                rust_bool_code(&property.value, true)
            )),
            "tooltip" if !property.value.is_empty() => out.push_str(&format!(
                "        {}.set_tooltip(\"{}\");\n",
                control.name,
                escape(&property.value)
            )),
            "font_size" => {
                let size = parse_u32(&property.value).unwrap_or(14);
                out.push_str(&format!(
                    "        {}.set_font_size({});\n",
                    control.name, size
                ));
            }
            "text_color" => out.push_str(&format!(
                "        {}.set_text_color({});\n",
                control.name,
                rust_color_code(&property.value, "0xFFFFFFFF")
            )),
            "background_color" => out.push_str(&format!(
                "        {}.set_color({});\n",
                control.name,
                rust_color_code(&property.value, "0x00000000")
            )),
            "placeholder" if !property.value.is_empty() => {
                if matches!(control.kind, DesignerControlKind::ComboBox) {
                    out.push_str(&format!(
                        "        {}.set_combobox_placeholder(\"{}\");\n",
                        control.name,
                        escape(&property.value)
                    ));
                } else {
                    out.push_str(&format!(
                        "        {}.set_textfield_placeholder(\"{}\");\n",
                        control.name,
                        escape(&property.value)
                    ));
                }
            }
            "text_align" => out.push_str(&format!(
                "        {}.set_text_align({});\n",
                control.name,
                align_code(&property.value)
            )),
            "font_weight" => out.push_str(&format!(
                "        {}.set_font({});\n",
                control.name,
                property.value.eq_ignore_ascii_case("Bold") as u32
            )),
            "read_only" => {
                let value = rust_bool_code(&property.value, false);
                if matches!(control.kind, DesignerControlKind::TextArea) {
                    out.push_str(&format!(
                        "        {}.set_textarea_read_only({});\n",
                        control.name, value
                    ));
                } else {
                    out.push_str(&format!(
                        "        {}.set_textfield_read_only({});\n",
                        control.name, value
                    ));
                }
            }
            "password" => out.push_str(&format!(
                "        {}.set_textfield_password_mode({});\n",
                control.name,
                rust_bool_code(&property.value, false)
            )),
            "max_length" => {
                let value = parse_u32(&property.value).unwrap_or(0);
                if matches!(control.kind, DesignerControlKind::TextArea) {
                    out.push_str(&format!(
                        "        {}.set_textarea_max_length({});\n",
                        control.name, value
                    ));
                } else {
                    out.push_str(&format!(
                        "        {}.set_textfield_max_length({});\n",
                        control.name, value
                    ));
                }
            }
            "items" if !property.value.is_empty() => {
                if matches!(control.kind, DesignerControlKind::ComboBox) {
                    out.push_str(&format!(
                        "        {}.set_combobox_items(\"{}\");\n",
                        control.name,
                        escape(&property.value)
                    ));
                } else {
                    out.push_str(&format!(
                        "        {}.set_text(\"{}\");\n",
                        control.name,
                        escape(&property.value)
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn align_code(value: &str) -> &'static str {
    match value {
        "Center" => "ui::TEXT_ALIGN_CENTER",
        "Right" => "ui::TEXT_ALIGN_RIGHT",
        _ => "ui::TEXT_ALIGN_LEFT",
    }
}

pub(super) fn dock_code(value: &str) -> &'static str {
    match normalized_layout_value(value) {
        "top" => "ui::DOCK_TOP",
        "bottom" => "ui::DOCK_BOTTOM",
        "left" => "ui::DOCK_LEFT",
        "right" => "ui::DOCK_RIGHT",
        "fill" => "ui::DOCK_FILL",
        _ => "ui::DOCK_NONE",
    }
}

pub(super) fn orientation_code(value: &str) -> &'static str {
    match normalized_layout_value(value) {
        "horizontal" => "ui::ORIENTATION_HORIZONTAL",
        _ => "ui::ORIENTATION_VERTICAL",
    }
}

pub(super) fn rust_bool_code(value: &str, default: bool) -> &'static str {
    if parse_boolish(value).unwrap_or(default) {
        "true"
    } else {
        "false"
    }
}

pub(super) fn rust_color_code(value: &str, default: &str) -> String {
    color_hex(value)
        .map(|hex| format!("0x{}", hex))
        .unwrap_or_else(|| String::from(default))
}
