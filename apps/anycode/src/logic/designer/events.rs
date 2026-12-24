//! Events of a form and the functions behind them.
use super::*;

/// The text that begins the event handler in its file.
pub fn handler_signature(designer_file_path: &str, handler: &str) -> String {
    if windows_forms::is_form_file(designer_file_path) {
        return windows_forms::signature(handler);
    }
    match infer_target(designer_file_path) {
        UiCodeTarget::Rust => format!("pub fn {handler}("),
        UiCodeTarget::Node => format!("function {handler}("),
    }
}

/// The event that matters most for a control, for a double click on it.
pub fn main_event(control: &DesignerControl) -> Option<&'static str> {
    let kind = control.kind.as_str();
    if is_button(kind) {
        return Some("OnClick");
    }
    ["OnChanged", "OnClick", "OnSubmit", "OnDoubleClick"]
        .into_iter()
        .find(|event| supports_event(control, event))
}

pub fn supports_event(control: &DesignerControl, event: &str) -> bool {
    event_hook_method(control.kind.as_str(), event).is_some()
}

pub fn ensure_named_event_handler(
    designer_file_path: &str,
    handler: &str,
) -> Result<String, &'static str> {
    if !is_valid_control_name(handler) {
        return Err("Event handler must be a valid function name");
    }
    let events_path = events_file_for_designer(designer_file_path);
    let mut data = anyos_std::fs::read_to_string(&events_path).unwrap_or_default();
    if !data.contains(&handler_signature(designer_file_path, handler)) {
        if !data.ends_with('\n') {
            data.push('\n');
        }
        data.push_str(&match infer_target(designer_file_path) {
            UiCodeTarget::Rust => event_handler_rs(handler),
            UiCodeTarget::Node => format!(
                "\nfunction {handler}() {{\n  \n}}\n\nmodule.exports.{handler} = {handler};\n"
            ),
        });
        anyos_std::fs::write_bytes(&events_path, data.as_bytes())
            .map_err(|_| "Could not update event handler")?;
    }
    Ok(events_path)
}

pub(super) fn ensure_event_stubs(events_path: &str, doc: &DesignerDocument) -> Result<(), &'static str> {
    let mut data = anyos_std::fs::read_to_string(events_path).unwrap_or_default();
    let mut changed = false;
    for control in &doc.controls {
        for (_event_name, handler) in event_handler_bindings(control) {
            let signature = format!("pub fn {}(", handler);
            if data.contains(&signature) {
                continue;
            }
            if !data.ends_with('\n') {
                data.push('\n');
            }
            data.push_str(&event_handler_rs(&handler));
            changed = true;
        }
    }
    if changed {
        anyos_std::fs::write_bytes(events_path, data.as_bytes())
            .map_err(|_| "Could not update event handlers")?;
    }
    Ok(())
}

pub(super) fn ensure_event_stubs_js(events_path: &str, doc: &DesignerDocument) -> Result<(), &'static str> {
    let mut data = anyos_std::fs::read_to_string(events_path).unwrap_or_default();
    let mut changed = false;
    for control in &doc.controls {
        for (_event_name, handler) in event_handler_bindings(control) {
            let signature = format!("function {}()", handler);
            if !data.contains(&signature) {
                if !data.ends_with('\n') {
                    data.push('\n');
                }
                data.push_str(&format!(
                    "\nfunction {}() {{\n  // TODO: handle event\n}}\n",
                    handler
                ));
                changed = true;
            }

            let export_line = format!("module.exports.{} = {};", handler, handler);
            if !data.contains(&export_line) {
                if !data.ends_with('\n') {
                    data.push('\n');
                }
                data.push_str(&format!("\n{}\n", export_line));
                changed = true;
            }
        }
    }
    if changed {
        anyos_std::fs::write_bytes(events_path, data.as_bytes())
            .map_err(|_| "Could not update event handlers")?;
    }
    Ok(())
}

/// Through `ui` the handler reaches every control of the form.
pub(super) fn event_handler_rs(handler: &str) -> String {
    format!("\npub fn {handler}(ui: &super::designer::FormUi) {{\n    \n}}\n")
}

pub(super) fn event_handler_bindings(control: &DesignerControl) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let has_explicit_on_click = control
        .properties
        .iter()
        .any(|property| same_property(&property.name, "OnClick") && !property.value.is_empty());
    // Other controls can be clicked, too, but few forms want that.
    if !has_explicit_on_click && is_button(control.kind.as_str()) {
        out.push((String::from("OnClick"), control.property_value("OnClick")));
    }
    for property in &control.properties {
        if !is_control_event(&property.name) || property.value.is_empty() {
            continue;
        }
        if event_hook_method(control.kind.as_str(), &property.name).is_none() {
            continue;
        }
        if out.iter().any(|(_, handler)| handler == &property.value) {
            continue;
        }
        out.push((property.name.clone(), property.value.clone()));
    }
    out
}

pub(super) fn is_control_event(name: &str) -> bool {
    CONTROL_EVENTS
        .iter()
        .any(|event| normalized_property(event) == normalized_property(name))
}

pub(super) fn event_hook_method(kind: &str, event_name: &str) -> Option<&'static str> {
    match normalized_property(event_name) {
        "onclick" => match kind {
            "Button" | "IconButton" | "ImageButton" | "LinkLabel" | "PlainButton" | "Label"
            | "Tag" | "Canvas" => Some("on_click"),
            _ => None,
        },
        "ondoubleclick" => match kind {
            "TabBar" => Some("on_double_click"),
            _ => None,
        },
        "onchanged" => match kind {
            "TextField" | "TextArea" | "SearchField" | "AutoCompleteTextField" => {
                Some("on_text_changed")
            }
            "TextEditor" => Some("on_text_changed"),
            "ListBox" | "TreeView" | "DataGrid" | "TableView" | "ComboBox" | "DropDown"
            | "RadioGroup" => Some("on_selection_changed"),
            "SegmentedControl" | "TabBar" => Some("on_active_changed"),
            "CheckBox" | "RadioButton" | "Toggle" => Some("on_checked_changed"),
            "Slider" | "Stepper" => Some("on_value_changed"),
            "DatePicker" | "DateTimePicker" | "TimePicker" => Some("on_changed"),
            "ColorWell" => Some("on_color_selected"),
            _ => None,
        },
        "onsubmit" => match kind {
            "TextField" | "SearchField" | "AutoCompleteTextField" | "DataGrid" => Some("on_submit"),
            "TreeView" => Some("on_enter"),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn js_event_hook_method(kind: &str, event_name: &str) -> Option<&'static str> {
    event_hook_method(kind, event_name).map(|method| match method {
        "on_click" => "onClick",
        "on_double_click" => "onDoubleClick",
        "on_text_changed" => "onTextChanged",
        "on_selection_changed" => "onSelectionChanged",
        "on_active_changed" => "onActiveChanged",
        "on_checked_changed" => "onCheckedChanged",
        "on_value_changed" => "onValueChanged",
        "on_changed" => "onChanged",
        "on_color_selected" => "onColorSelected",
        "on_submit" => "onSubmit",
        "on_enter" => "onEnter",
        _ => method,
    })
}
