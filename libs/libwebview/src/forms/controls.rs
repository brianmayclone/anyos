//! Form controls: what the user enters, chooses and resets, and how it gets
//! into the document.
use super::*;
use super::values::{parse_value_to_packed, picked_date};

/// What a date field had before the user changed it. No markup has this name.
const DEFAULT_DATE: &str = "\0defaultdate";

pub(crate) struct EditorSelection {
    node: usize,
    control: u32,
    range: (u32, u32),
}

impl WebView {
    /// Check if a canvas click hit a submit button.  Returns the DOM node_id
    /// of the submit element, or None.
    pub fn canvas_submit_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.form_button_at(mx, doc_y, "submit");
        }
        None
    }

    /// Check if a canvas click hit a reset button.  Returns the DOM node_id
    /// of the reset element, or None.
    pub fn canvas_reset_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.form_button_at(mx, doc_y, "reset");
        }
        None
    }

    /// Check if a control is a reset button (canvas or legacy).
    pub fn is_reset_button(&self, control_id: u32) -> bool {
        self.canvas_reset_hit(control_id).is_some()
    }

    /// Check if a canvas click hit a color input. Returns the DOM node_id.
    pub fn canvas_color_input_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.renderer.hit_test_color_input_at(mx, doc_y).filter(|&id| self.interactive_target(id));
        }
        None
    }

    pub fn canvas_range_hit(&self, control_id: u32) -> Option<usize> {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) {
            return self.renderer.hit_test_range_at(mx, doc_y).filter(|&id| self.interactive_target(id));
        }
        None
    }

    /// Keep what the markup said, for resetting the form.
    fn remember_default(dom: &mut dom::Dom, node: usize, name: &str) {
        let default = alloc::format!("data-webview-default-{name}");
        if dom.attr(node, &default).is_none() {
            let value = if dom.attr(node, name).is_some() { "1" } else { "0" };
            dom.set_attr(node, &default, value);
        }
    }

    fn set_flag(dom: &mut dom::Dom, node: usize, name: &str, on: bool) {
        Self::remember_default(dom, node, name);
        if on {
            dom.set_attr(node, name, "");
        } else {
            dom.remove_attr(node, name);
        }
    }

    /// Select the entry of a list that a user picked. Group labels count as
    /// entries but cannot be chosen.
    fn choose_option(&mut self, select: usize, entry: usize) -> bool {
        let Some(dom) = self.dom_val.as_mut() else { return false };
        let mut entries = Vec::new();
        for &child in &dom.get(select).children {
            match dom.tag(child) {
                Some(dom::Tag::Option) => entries.push(Some(child)),
                Some(dom::Tag::Optgroup) => {
                    entries.push(None);
                    entries.extend(dom.get(child).children.iter().copied()
                        .filter(|&id| dom.tag(id) == Some(dom::Tag::Option)).map(Some));
                }
                _ => {}
            }
        }
        let Some(Some(chosen)) = entries.get(entry).copied() else { return false };
        if dom.attr(chosen, "disabled").is_some() {
            return false;
        }
        if dom.attr(select, "multiple").is_some() {
            let on = dom.attr(chosen, "selected").is_none();
            Self::set_flag(dom, chosen, "selected", on);
        } else {
            dom.remove_attr(select, dom::SELECT_EMPTY);
            for option in entries.into_iter().flatten() {
                Self::set_flag(dom, option, "selected", option == chosen);
            }
        }
        self.relayout();
        true
    }

    pub(crate) fn is_choice(dom: &dom::Dom, node: usize) -> bool {
        dom.tag(node) == Some(dom::Tag::Input) && dom.attr(node, "type")
            .is_some_and(|kind| kind.eq_ignore_ascii_case("checkbox") || kind.eq_ignore_ascii_case("radio"))
    }

    /// The check box or radio button that a click on `node` reaches, directly
    /// or through its label.
    pub(crate) fn choice_for(&self, node: usize) -> Option<usize> {
        self.control_for(node).filter(|&id| Self::is_choice(self.dom_val.as_ref().unwrap(), id))
    }

    /// The field a click here is for: it was hit itself or by its label.
    pub(crate) fn control_for(&self, mut node: usize) -> Option<usize> {
        use dom::Tag;
        let dom = self.dom_val.as_ref()?;
        loop {
            match dom.tag(node) {
                Some(Tag::Input) => return Some(node),
                Some(Tag::A | Tag::Button | Tag::Select | Tag::Textarea) => return None,
                Some(Tag::Label) => break,
                _ => node = dom.get(node).parent?,
            }
        }
        let control = match dom.attr(node, "for") {
            Some(id) => self.find_node_by_id(id)?,
            None => {
                let mut stack = dom.get(node).children.clone();
                stack.reverse();
                loop {
                    let next = stack.pop()?;
                    if matches!(dom.tag(next), Some(Tag::Input | Tag::Button | Tag::Select | Tag::Textarea)) {
                        break next;
                    }
                    stack.extend(dom.get(next).children.iter().rev());
                }
            }
        };
        Some(control)
    }

    /// Click a check box or radio button. It changes before the page hears
    /// of the click and changes back if the page cancels it (HTML 4.10.5.4).
    pub(crate) fn activate_choice(&mut self, node: usize, data: &js::EventData) {
        if !self.dom_val.as_ref().is_some_and(|dom| self.enabled_control(dom, node, false)) {
            return;
        }
        let Some(dom) = self.dom_val.as_mut() else { return };
        let radio = Self::is_radio(dom, node);
        let was_checked = dom.attr(node, "checked").is_some();
        let mut before = None;
        if radio {
            let name = dom.attr(node, "name").filter(|name| !name.is_empty()).map(String::from);
            let form = Self::find_form_for_node_in_dom(dom, node);
            for other in 0..dom.nodes.len() {
                if other != node && name.is_some() && Self::is_radio(dom, other)
                    && dom.attr(other, "checked").is_some() && dom.attr(other, "name") == name.as_deref()
                    && Self::find_form_for_node_in_dom(dom, other) == form
                {
                    Self::set_flag(dom, other, "checked", false);
                    before = Some(other);
                }
            }
        }
        let checked = radio || !was_checked;
        Self::set_flag(dom, node, "checked", checked);
        self.relayout();
        let allowed = self.dispatch_dom_event_and_apply(node, "click", data);
        if checked == was_checked {
            return;
        }
        if allowed {
            self.announce_change(node);
        } else if let Some(dom) = self.dom_val.as_mut() {
            Self::set_flag(dom, node, "checked", was_checked);
            if let Some(other) = before {
                Self::set_flag(dom, other, "checked", true);
            }
            self.relayout();
        }
    }

    fn announce_change(&mut self, node: usize) {
        self.dispatch_dom_event_and_apply(node, "input", &js::EventData::None);
        self.dispatch_dom_event_and_apply(node, "change", &js::EventData::None);
    }

    pub fn set_range_for_canvas(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.canvas_range_hit(control_id) else {
            return false;
        };
        let Some((mx, _doc_y)) = self.renderer.tile_hit_coords(control_id) else {
            return false;
        };
        let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id && fc.kind == FormFieldKind::Range)
        else {
            return false;
        };
        let rel_x = (mx - fc.doc_x).clamp(0, fc.doc_w.max(1));
        let pct = (rel_x as f32 / fc.doc_w.max(1) as f32).clamp(0.0, 1.0);

        {
            let Some(dom) = self.dom_val.as_mut() else {
                return false;
            };
            let min_f: f32 = dom
                .attr(node_id, "min")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            let max_f: f32 = dom
                .attr(node_id, "max")
                .and_then(|s| s.parse().ok())
                .unwrap_or(100.0);
            let default_value = String::from(dom.attr(node_id, "value").unwrap_or(""));
            let value = min_f + (max_f - min_f).max(0.0) * pct;
            let nearest_int = if value >= 0.0 {
                (value + 0.5) as i32
            } else {
                (value - 0.5) as i32
            };
            let diff = value - nearest_int as f32;
            let value_str = if diff <= 0.000_001 && diff >= -0.000_001 {
                alloc::format!("{}", nearest_int)
            } else {
                alloc::format!("{}", value)
            };
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if attrs.iter().all(|a| a.name != "data-webview-default-value") {
                    attrs.push(dom::Attr {
                        name: String::from("data-webview-default-value"),
                        value: default_value,
                    });
                }
                if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                    attr.value = value_str;
                } else {
                    attrs.push(dom::Attr {
                        name: String::from("value"),
                        value: value_str,
                    });
                }
            }
        }
        self.relayout();
        self.announce_change(node_id);
        true
    }

    pub fn set_color_for_canvas(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.canvas_color_input_hit(control_id) else {
            return false;
        };
        let Some((mx, doc_y)) = self.renderer.tile_hit_coords(control_id) else {
            return false;
        };
        let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id && fc.kind == FormFieldKind::Color)
        else {
            return false;
        };
        let rel_x = (mx - fc.doc_x).clamp(0, fc.doc_w.max(1) - 1);
        let rel_y = (doc_y - fc.doc_y).clamp(0, fc.doc_h.max(1) - 1);
        let width = fc.doc_w.max(1) as u32;
        let height = fc.doc_h.max(1) as u32;

        // Map click position onto a simple HSV picker:
        // horizontal = hue, vertical = value, saturation fixed high.
        let hue = rel_x as u32 * 360 / width;
        let value = 255u32.saturating_sub(rel_y as u32 * 155 / height);
        let saturation = 220u32;
        let color = hsv_to_rgb_u32(hue.min(359), saturation, value.max(100));
        let color_hex = color_to_hex(color);

        if let Some(dom) = self.dom_val.as_mut() {
            let default_value = String::from(dom.attr(node_id, "value").unwrap_or("#000000"));
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if attrs.iter().all(|a| a.name != "data-webview-default-value") {
                    attrs.push(dom::Attr {
                        name: String::from("data-webview-default-value"),
                        value: default_value,
                    });
                }
            }
        }
        self.set_color_input_value(node_id, &color_hex);
        true
    }

    /// Set the color value for a color input control.
    pub fn set_color_input_value(&mut self, node_id: usize, color_hex: &str) {
        if let Some(dom) = self.dom_val.as_mut() {
            if let dom::NodeType::Element { ref mut attrs, .. } = dom.get_mut(node_id).node_type {
                if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                    attr.value = String::from(color_hex);
                } else {
                    attrs.push(dom::Attr {
                        name: String::from("value"),
                        value: String::from(color_hex),
                    });
                }
            }
        }
        // Update the native control's text and background color.
        if let Some(fc) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node_id)
        {
            if fc.control_id != 0 {
                let ctrl = ui::Control::from_id(fc.control_id);
                ctrl.set_text(color_hex);
                let color = renderer::parse_color_value(color_hex);
                ctrl.set_color(color);
            }
        }
        self.relayout();
    }

    /// Reset all form controls in the form containing the given reset button.
    /// Restores each control to its initial/default value (HTML §4.10.22.3).
    pub fn reset_form(&mut self, control_id: u32) {
        let node_id = match self.canvas_reset_hit(control_id) {
            Some(n) => n,
            None => return,
        };
        let Some(dom) = self.dom_val.as_ref() else { return };
        if let Some(form) = Self::find_form_for_node_in_dom(dom, node_id) {
            self.reset_form_by_id(form);
        }
    }

    pub(crate) fn reset_form_by_id(&mut self, form_id: usize) {
        let Some(dom) = self.dom_val.as_mut() else { return };
        // Reset all form controls that are descendants of this form.
        for fc in &self.renderer.form_controls {
            if Self::find_form_for_node_in_dom(dom, fc.node_id) != Some(form_id) {
                continue;
            }

            self.js_runtime.reset_value(dom, fc.node_id);
            match fc.kind {
                FormFieldKind::TextInput | FormFieldKind::Password => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("");
                    ui::Control::from_id(fc.control_id).set_text(default_val);
                }
                FormFieldKind::Checkbox => {
                    let checked = dom
                        .attr(fc.node_id, "data-webview-default-checked")
                        .map(|s| s == "1")
                        .unwrap_or_else(|| dom.attr(fc.node_id, "checked").is_some());
                    if let dom::NodeType::Element { ref mut attrs, .. } =
                        dom.get_mut(fc.node_id).node_type
                    {
                        if checked {
                            if attrs.iter().all(|a| a.name != "checked") {
                                attrs.push(dom::Attr {
                                    name: String::from("checked"),
                                    value: String::new(),
                                });
                            }
                        } else if let Some(pos) = attrs.iter().position(|a| a.name == "checked") {
                            attrs.remove(pos);
                        }
                    }
                    if fc.control_id == 0 {
                        continue;
                    }
                    ui::Control::from_id(fc.control_id).set_state(if checked { 1 } else { 0 });
                }
                FormFieldKind::Radio => {
                    let checked = dom
                        .attr(fc.node_id, "data-webview-default-checked")
                        .map(|s| s == "1")
                        .unwrap_or_else(|| dom.attr(fc.node_id, "checked").is_some());
                    if let dom::NodeType::Element { ref mut attrs, .. } =
                        dom.get_mut(fc.node_id).node_type
                    {
                        if checked {
                            if attrs.iter().all(|a| a.name != "checked") {
                                attrs.push(dom::Attr {
                                    name: String::from("checked"),
                                    value: String::new(),
                                });
                            }
                        } else if let Some(pos) = attrs.iter().position(|a| a.name == "checked") {
                            attrs.remove(pos);
                        }
                    }
                    if fc.control_id == 0 {
                        continue;
                    }
                    ui::Control::from_id(fc.control_id).set_state(if checked { 1 } else { 0 });
                }
                FormFieldKind::Textarea => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.text_content(fc.node_id);
                    ui::Control::from_id(fc.control_id).set_text(default_val.trim());
                }
                FormFieldKind::Select => {
                    dom.remove_attr(fc.node_id, dom::SELECT_EMPTY);
                    if fc.control_id == 0 {
                        let option_nodes = dom.select_option_nodes(fc.node_id);
                        for option_id in option_nodes {
                            if let dom::NodeType::Element { ref mut attrs, .. } =
                                dom.get_mut(option_id).node_type
                            {
                                let selected = attrs
                                    .iter()
                                    .find(|a| a.name == "data-webview-default-selected")
                                    .map(|a| a.value.as_str() == "1")
                                    .unwrap_or_else(|| attrs.iter().any(|a| a.name == "selected"));
                                if selected {
                                    if attrs.iter().all(|a| a.name != "selected") {
                                        attrs.push(dom::Attr {
                                            name: String::from("selected"),
                                            value: String::new(),
                                        });
                                    }
                                } else if let Some(pos) =
                                    attrs.iter().position(|a| a.name == "selected")
                                {
                                    attrs.remove(pos);
                                }
                            }
                        }
                        continue;
                    }
                    // Reset to the initially-selected option (first with `selected` attr).
                    let mut sel_idx: u32 = 0;
                    let mut idx: u32 = 0;
                    let children = &dom.get(fc.node_id).children;
                    for &cid in children {
                        if dom.tag(cid) == Some(dom::Tag::Option) {
                            if dom.attr(cid, "selected").is_some() {
                                sel_idx = idx;
                                break;
                            }
                            idx += 1;
                        }
                    }
                    ui::Control::from_id(fc.control_id).set_state(sel_idx);
                }
                FormFieldKind::Range => {
                    if fc.control_id == 0 {
                        if let dom::NodeType::Element { ref mut attrs, .. } =
                            dom.get_mut(fc.node_id).node_type
                        {
                            let default_val = attrs
                                .iter()
                                .find(|a| a.name == "data-webview-default-value")
                                .map(|a| a.value.clone())
                                .unwrap_or_else(|| {
                                    attrs
                                        .iter()
                                        .find(|a| a.name == "value")
                                        .map(|a| a.value.clone())
                                        .unwrap_or_default()
                                });
                            if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                                attr.value = default_val;
                            } else {
                                attrs.push(dom::Attr {
                                    name: String::from("value"),
                                    value: default_val,
                                });
                            }
                        }
                        continue;
                    }
                    let min_f: f32 = dom
                        .attr(fc.node_id, "min")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0);
                    let max_f: f32 = dom
                        .attr(fc.node_id, "max")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(100.0);
                    let val_f: f32 = dom
                        .attr(fc.node_id, "value")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(50.0);
                    let pct = if max_f > min_f {
                        ((val_f - min_f) / (max_f - min_f) * 100.0) as u32
                    } else {
                        50
                    };
                    ui::Control::from_id(fc.control_id).set_state(pct.min(100));
                }
                FormFieldKind::Number => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("");
                    ui::Control::from_id(fc.control_id).set_text(default_val);
                }
                FormFieldKind::Date
                | FormFieldKind::Month
                | FormFieldKind::Week
                | FormFieldKind::Time
                | FormFieldKind::DatetimeLocal => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, DEFAULT_DATE)
                        .or(dom.attr(fc.node_id, "value")).map_or_else(String::new, String::from);
                    dom.set_attr(fc.node_id, "value", &default_val);
                    let packed = parse_value_to_packed(&default_val, fc.kind);
                    ui::Control::from_id(fc.control_id).set_state(packed);
                }
                FormFieldKind::Color => {
                    if fc.control_id == 0 {
                        if let dom::NodeType::Element { ref mut attrs, .. } =
                            dom.get_mut(fc.node_id).node_type
                        {
                            let default_val = attrs
                                .iter()
                                .find(|a| a.name == "data-webview-default-value")
                                .map(|a| a.value.clone())
                                .unwrap_or_else(|| {
                                    attrs
                                        .iter()
                                        .find(|a| a.name == "value")
                                        .map(|a| a.value.clone())
                                        .unwrap_or_else(|| String::from("#000000"))
                                });
                            if let Some(attr) = attrs.iter_mut().find(|a| a.name == "value") {
                                attr.value = default_val;
                            } else {
                                attrs.push(dom::Attr {
                                    name: String::from("value"),
                                    value: default_val,
                                });
                            }
                        }
                        continue;
                    }
                    let default_val = dom.attr(fc.node_id, "value").unwrap_or("#000000");
                    let color = renderer::parse_color_value(default_val);
                    ui::Control::from_id(fc.control_id).set_state(color);
                }
                _ => {}
            }
        }

        let _ = dom;
        self.relayout();
    }

    /// Tell the page what a user did in a native text control. The control
    /// has already handled it, so a page cannot prevent the default action.
    pub fn control_input(&mut self, control_id: u32, input: ControlInput) {
        let Some((node, kind)) = self.renderer.form_controls.iter()
            .find(|fc| fc.control_id == control_id).map(|fc| (fc.node_id, fc.kind)) else { return };
        if !self.headless && matches!(kind, FormFieldKind::TextInput | FormFieldKind::Password) {
            // An edit supersedes an older request. Snapshot the new caret
            // before input handlers read it or request another selection.
            if matches!(input, ControlInput::Text) {
                self.js_runtime.reset_input_selection(node);
            }
            if let Some((a, b)) = ui::Control::from_id(control_id).textfield_selection() {
                self.js_runtime.record_input_selection(node, a, b);
            }
        }
        match input {
            ControlInput::Focus => {
                self.dispatch_dom_event_and_apply(node, "focus", &js::EventData::MoveFocus { to: true });
            }
            ControlInput::Blur => {
                self.finish_edit(node);
                self.dispatch_dom_event_and_apply(node, "blur", &js::EventData::MoveFocus { to: false });
            }
            ControlInput::Text if kind == FormFieldKind::Select => {
                let entry = ui::Control::from_id(control_id).get_state() as usize;
                if self.choose_option(node, entry) {
                    self.announce_change(node);
                }
            }
            ControlInput::Text if matches!(kind, FormFieldKind::Range | FormFieldKind::Color | FormFieldKind::Date
                | FormFieldKind::Month | FormFieldKind::Week | FormFieldKind::Time | FormFieldKind::DatetimeLocal) => {
                // The widget also reports the release, with the same value.
                let Some(mut dom) = self.dom_val.take() else { return };
                let before = dom.attr(node, "value").map(String::from);
                self.sync_native_form_controls_into_dom(&mut dom);
                let changed = dom.attr(node, "value") != before.as_deref();
                self.dom_val = Some(dom);
                if changed {
                    self.announce_change(node);
                }
            }
            ControlInput::Text => {
                self.edited_node = Some(node);
                let key = core::mem::take(&mut self.last_key);
                let input_type = match key.as_str() {
                    "Backspace" => "deleteContentBackward",
                    "Delete" => "deleteContentForward",
                    "Enter" => "insertLineBreak",
                    _ => "insertText",
                };
                let data = (key.chars().count() == 1).then_some(key);
                self.dispatch_dom_event_and_apply(node, "input", &js::EventData::Input {
                    data, input_type: input_type.into(), is_composing: false,
                });
            }
            ControlInput::Key { down, mut data } => {
                let js::EventData::Keyboard { ref key, ref mut char_code, .. } = data else { return };
                // Submitting a single line field reports this key itself.
                if key == "Enter" && kind != FormFieldKind::Textarea {
                    return;
                }
                if down {
                    self.last_key = key.clone();
                }
                let printable = core::mem::take(char_code);
                let allowed = self.dispatch_dom_event_and_apply(node, if down { "keydown" } else { "keyup" }, &data);
                if down && allowed && printable != 0 {
                    if let js::EventData::Keyboard { char_code, which, key_code, .. } = &mut data {
                        (*char_code, *which, *key_code) = (printable, printable, printable);
                    }
                    self.dispatch_dom_event_and_apply(node, "keypress", &data);
                }
            }
        }
        if matches!(kind, FormFieldKind::TextInput | FormFieldKind::Password)
            && self.node_id_for_control(control_id) == Some(node)
        {
            self.apply_input_selection(node, control_id);
        }
    }

    fn focused_editor(&mut self) -> Option<(usize, u32)> {
        if self.headless || self.renderer.form_controls.is_empty() { return None; }
        let node = self.js_runtime.focused_element(self.dom_val.as_ref()?)?;
        let field = self.renderer.form_controls.iter().find(|fc| {
            fc.node_id == node && matches!(fc.kind, FormFieldKind::TextInput | FormFieldKind::Password)
        })?;
        ui::Control::from_id(field.control_id).has_focus().then_some((node, field.control_id))
    }

    pub(crate) fn snapshot_editor(&mut self) -> Option<EditorSelection> {
        let (node, control) = self.focused_editor()?;
        let range = ui::Control::from_id(control).textfield_selection()?;
        self.js_runtime.record_input_selection(node, range.0, range.1);
        Some(EditorSelection { node, control, range })
    }

    // Mouse selection can change while a script is running even when the
    // underlying text remains identical. Preserve the newer user action.
    pub(crate) fn check_editor_snapshot(&self, before: Option<EditorSelection>) {
        let Some(before) = before else { return };
        let control = ui::Control::from_id(before.control);
        let range = control.textfield_selection();
        if self.node_id_for_control(before.control) != Some(before.node) || !control.has_focus() {
            self.js_runtime.reset_input_selection(before.node);
        } else if range != Some(before.range) {
            self.js_runtime.reset_input_selection(before.node);
            if let Some((a, b)) = range {
                self.js_runtime.record_input_selection(before.node, a, b);
            }
        }
    }

    /// Timers can change a range without mutating the DOM or moving focus.
    /// Only the UI thread, after reattaching the document, touches the editor.
    pub(crate) fn apply_script_selection(&mut self) {
        let Some((node, id)) = self.focused_editor() else { return };
        let Some((a, b)) = self.js_runtime.take_input_selection(node) else { return };
        let control = ui::Control::from_id(id);
        // Input queued while the worker was running may have changed the
        // editor. Never apply offsets from a different value.
        let mut buf = [0u8; 8192];
        let len = control.get_text(&mut buf) as usize;
        let value = self.dom_val.as_ref().and_then(|dom| dom.attr(node, "value")).unwrap_or("");
        if buf.get(..len) == Some(value.as_bytes()) {
            control.set_textfield_selection(a, b);
        } else if let Some((start, end)) = control.textfield_selection() {
            self.js_runtime.record_input_selection(node, start, end);
        }
    }

    pub(crate) fn apply_input_selection(&self, node: usize, control_id: u32) {
        let control = ui::Control::from_id(control_id);
        if !self.headless && control.has_focus() {
            if let Some((start, end)) = self.js_runtime.take_input_selection(node) {
                control.set_textfield_selection(start, end);
            }
        }
    }

    /// Announce a completed change of a text control once.
    pub(crate) fn finish_edit(&mut self, node: usize) {
        if self.edited_node == Some(node) {
            self.edited_node = None;
            self.dispatch_dom_event_and_apply(node, "change", &js::EventData::None);
        }
    }

    /// Dispatch the keyboard events produced by pressing Enter in a native
    /// form control. Returns `true` when the default submit action may run.
    pub fn dispatch_enter_for_control(&mut self, control_id: u32) -> bool {
        let Some(node_id) = self.node_id_for_control(control_id) else {
            return true;
        };
        let data = js::EventData::Keyboard {
            key: String::from("Enter"),
            code: String::from("Enter"),
            key_code: 13,
            which: 13,
            char_code: 13,
            ctrl_key: false,
            shift_key: false,
            alt_key: false,
            meta_key: false,
            repeat: false,
            is_composing: false,
        };
        let keydown_allowed = self.dispatch_dom_event_and_apply(node_id, "keydown", &data);
        self.dispatch_dom_event_and_apply(node_id, "keypress", &data);
        self.dispatch_dom_event_and_apply(node_id, "keyup", &data);
        if keydown_allowed {
            self.finish_edit(node_id);
        }
        keydown_allowed
    }

    pub(crate) fn sync_native_form_controls_into_dom(&self, dom: &mut dom::Dom) {
        for fc in &self.renderer.form_controls {
            if fc.control_id == 0 || fc.node_id >= dom.nodes.len() {
                continue;
            }

            match fc.kind {
                FormFieldKind::TextInput
                | FormFieldKind::Password
                | FormFieldKind::Number
                | FormFieldKind::Textarea => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 8192];
                    let len = ctrl.get_text(&mut buf);
                    if let Ok(value) = core::str::from_utf8(&buf[..len as usize]) {
                        self.enter_value(dom, fc.node_id, value);
                    }
                }
                FormFieldKind::Checkbox | FormFieldKind::Radio => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        dom.set_attr(fc.node_id, "checked", "checked");
                    } else {
                        dom.remove_attr(fc.node_id, "checked");
                    }
                }
                FormFieldKind::Date | FormFieldKind::Month | FormFieldKind::Week | FormFieldKind::Time
                | FormFieldKind::DatetimeLocal => {
                    let document = String::from(dom.attr(fc.node_id, "value").unwrap_or(""));
                    let value = picked_date(ui::Control::from_id(fc.control_id).get_state(), &document, fc.kind);
                    if value != document {
                        if dom.attr(fc.node_id, DEFAULT_DATE).is_none() {
                            dom.set_attr(fc.node_id, DEFAULT_DATE, &document);
                        }
                        self.enter_value(dom, fc.node_id, &value);
                    }
                }
                FormFieldKind::Range => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let pct = ctrl.get_state() as f32 / 100.0;
                    let min_f: f32 = dom
                        .attr(fc.node_id, "min")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0);
                    let max_f: f32 = dom
                        .attr(fc.node_id, "max")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(100.0);
                    let raw = min_f + pct * (max_f - min_f);
                    let value = format_range_value(raw.min(max_f).max(min_f));
                    self.enter_value(dom, fc.node_id, &value);
                }
                FormFieldKind::Color => {
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let argb = ctrl.get_state();
                    let r = (argb >> 16) & 0xFF;
                    let g = (argb >> 8) & 0xFF;
                    let b = argb & 0xFF;
                    let mut hex = String::from("#");
                    let hex_digit = |n: u32| -> char {
                        if n < 10 {
                            (b'0' + n as u8) as char
                        } else {
                            (b'a' + (n - 10) as u8) as char
                        }
                    };
                    hex.push(hex_digit(r >> 4));
                    hex.push(hex_digit(r & 0xF));
                    hex.push(hex_digit(g >> 4));
                    hex.push(hex_digit(g & 0xF));
                    hex.push(hex_digit(b >> 4));
                    hex.push(hex_digit(b & 0xF));
                    self.enter_value(dom, fc.node_id, &hex);
                }
                _ => {}
            }
        }
    }

    /// Take over what the user entered, also for a script that assigned a
    /// value of its own before.
    pub(crate) fn enter_value(&self, dom: &mut dom::Dom, node_id: usize, value: &str) {
        if dom.attr(node_id, "value") == Some(value) {
            return;
        }
        self.js_runtime.value_entered(dom, node_id, value);
    }

    /// Check if a canvas click hit a form control (TextInput/Textarea).
    /// If so, focus the control and return true.
    /// Also handles `<label for="id">` clicks — focuses the associated control.
    pub fn focus_form_control_at_canvas(&mut self, canvas_ctrl_id: u32) -> bool {
        if let Some((mx, doc_y)) = self.renderer.tile_hit_coords(canvas_ctrl_id) {
            // Direct form control hit.
            if let Some(fc_id) = self.renderer.hit_test_form_at(mx, doc_y) {
                ui::Control::from_id(fc_id).focus();
                if let Some(node_id) = self
                    .renderer
                    .form_controls
                    .iter()
                    .find(|fc| fc.control_id == fc_id)
                    .map(|fc| fc.node_id)
                {
                    self.set_focused_node(Some(node_id), true);
                }
                return true;
            }

            // Label-for-control: check if we hit a <label for="..."> and focus
            // the referenced form control (HTML §4.10.4).
            if let Some(dom) = self.dom_val.as_ref() {
                if let Some(hit_node) = self.hit_test_node_document(mx, doc_y) {
                    // Walk up from hit node to find an ancestor <label>.
                    let mut cur = Some(hit_node);
                    while let Some(nid) = cur {
                        if dom.tag(nid) == Some(dom::Tag::Label) {
                            if let Some(for_id) = dom.attr(nid, "for") {
                                // Find the form control with matching id attribute.
                                if let Some(target_node) = self.find_node_by_id(for_id) {
                                    if let Some(fc) = self
                                        .renderer
                                        .form_controls
                                        .iter()
                                        .find(|fc| fc.node_id == target_node)
                                    {
                                        if fc.control_id != 0 {
                                            ui::Control::from_id(fc.control_id).focus();
                                            self.set_focused_node(Some(target_node), true);
                                            return true;
                                        }
                                    }
                                }
                            } else {
                                // Implicit label association: <label> wrapping a control.
                                // Find the first form control descendant.
                                if let Some(fc) = self.find_first_control_in_label(nid) {
                                    if fc.control_id != 0 {
                                        ui::Control::from_id(fc.control_id).focus();
                                        self.set_focused_node(Some(fc.node_id), true);
                                        return true;
                                    }
                                }
                            }
                            break;
                        }
                        cur = dom.get(nid).parent;
                    }
                }
            }
        }
        false
    }

    /// Find the first form control that is a descendant of a <label> node.
    /// Used for implicit label association (HTML §4.10.4).
    fn find_first_control_in_label(&self, label_node: usize) -> Option<&renderer::FormControl> {
        let dom = self.dom_val.as_ref()?;
        // BFS through label's children.
        let mut stack = dom.get(label_node).children.clone();
        while let Some(nid) = stack.pop() {
            if let Some(fc) = self
                .renderer
                .form_controls
                .iter()
                .find(|fc| fc.node_id == nid)
            {
                return Some(fc);
            }
            let children = &dom.get(nid).children;
            for &child in children.iter().rev() {
                stack.push(child);
            }
        }
        None
    }

    /// Read the text content of a form control by its control_id.
    pub fn get_form_control_text(&self, control_id: u32) -> String {
        let ctrl = ui::Control::from_id(control_id);
        let mut buf = [0u8; 4096];
        let len = ctrl.get_text(&mut buf);
        String::from(core::str::from_utf8(&buf[..len as usize]).unwrap_or(""))
    }

    /// Set the text content of a form control by its control_id.
    pub fn set_form_control_text(&self, control_id: u32, text: &str) {
        ui::Control::from_id(control_id).set_text(text);
    }

    pub fn node_id_for_control(&self, control_id: u32) -> Option<usize> {
        self.renderer
            .form_controls
            .iter()
            .find(|fc| fc.control_id == control_id)
            .map(|fc| fc.node_id)
    }

    pub(crate) fn select_node_for_option(dom: &dom::Dom, option_id: usize) -> Option<usize> {
        let parent = dom.get(option_id).parent?;
        if dom.tag(parent) == Some(dom::Tag::Select) {
            return Some(parent);
        }
        if dom.tag(parent) == Some(dom::Tag::Optgroup) {
            let grandparent = dom.get(parent).parent?;
            if dom.tag(grandparent) == Some(dom::Tag::Select) {
                return Some(grandparent);
            }
        }
        None
    }

    pub(crate) fn selected_index_for_select(dom: &dom::Dom, select_id: usize) -> i32 {
        let mut selected_idx = -1;
        let mut opt_count = 0i32;
        let mut first_enabled_idx = -1;
        let children = dom.get(select_id).children.clone();
        for cid in children {
            if dom.tag(cid) == Some(dom::Tag::Optgroup) {
                opt_count += 1;
                let group_children = dom.get(cid).children.clone();
                for gcid in group_children {
                    if dom.tag(gcid) != Some(dom::Tag::Option) {
                        continue;
                    }
                    if dom.attr(gcid, "disabled").is_none() && first_enabled_idx < 0 {
                        first_enabled_idx = opt_count;
                    }
                    if dom.attr(gcid, "selected").is_some() && selected_idx < 0 {
                        selected_idx = opt_count;
                    }
                    opt_count += 1;
                }
            } else if dom.tag(cid) == Some(dom::Tag::Option) {
                if dom.attr(cid, "disabled").is_none() && first_enabled_idx < 0 {
                    first_enabled_idx = opt_count;
                }
                if dom.attr(cid, "selected").is_some() && selected_idx < 0 {
                    selected_idx = opt_count;
                }
                opt_count += 1;
            }
        }
        if selected_idx >= 0 {
            selected_idx
        } else if dom.attr(select_id, dom::SELECT_EMPTY).is_some() {
            -1
        } else if first_enabled_idx >= 0 {
            first_enabled_idx
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::WebView;

    #[test]
    fn native_choice_replaces_script_selection_even_for_duplicate_values() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<select id=route><option value=a>North</option>\
             <option value=b>East</option><option value=b>West</option></select>",
        );
        page.execute_js(&[r#"
            const menu = document.getElementById('route');
            const items = menu.options;
            function report(type) {
                const picked = menu.selectedOptions;
                console.log(type, menu.value, menu.selectedIndex, picked.length, picked[0].label,
                    items[0].selected, items[1].selected, items[2].selected);
            }
            menu.addEventListener('input', () => report('input'));
            menu.addEventListener('change', () => report('change'));
            menu.selectedIndex = 1;
            report('script');
        "#.into()]);

        let node = page.find_node_by_id("route").unwrap();
        for entry in [2, 0] {
            assert!(page.choose_option(node, entry));
            page.announce_change(node);
        }
        assert_eq!(
            page.js_console().join("\n"),
            "script b 1 1 East false true false\n\
             input b 2 1 West false false true\n\
             change b 2 1 West false false true\n\
             input a 0 1 North true false false\n\
             change a 0 1 North true false false"
        );
    }

    #[test]
    fn removed_native_option_does_not_restore_an_earlier_script_selection() {
        for preset in ["menu.value = 'b';", "menu.selectedIndex = -1;"] {
            check_removal(preset);
        }
    }

    fn check_removal(preset: &str) {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<select id=route><option disabled>Choose</option><option value=a>North</option>\
             <option value=b>East</option><option value=c>West</option></select>",
        );
        page.execute_js(&[r#"
            const menu = document.getElementById('route');
            PRESET
            menu.addEventListener('change', () => menu.options[3].remove());
        "#.replace("PRESET", preset)]);
        let node = page.find_node_by_id("route").unwrap();
        assert!(page.choose_option(node, 3));
        page.announce_change(node);
        page.execute_js(&[r#"
            console.log(menu.length, menu.selectedIndex, menu.value, menu.selectedOptions[0].label);
            menu.selectedIndex = -1;
            console.log(menu.selectedIndex, menu.selectedOptions.length);
        "#.into()]);
        assert_eq!(page.js_console().join("\n"), "3 1 a North\n-1 0");
    }

    fn assert_required(page: &WebView, node: usize, valid: bool) {
        let state = crate::dom::validate_form_control(page.dom_val.as_ref().unwrap(), node);
        assert_eq!(state.value_missing, !valid);
        assert_eq!(state.is_valid(), valid);
    }

    #[test]
    fn required_select_tracks_script_and_native_changes_before_events_finish() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<form><select required id=route><option value=''>Choose</option>\
             <option value=a>North</option><option value=b>East</option></select></form>",
        );
        let node = page.find_node_by_id("route").unwrap();
        assert_required(&page, node, false);
        page.execute_js(&[r#"
            const menu = document.getElementById('route');
            function report() {
                const valid = menu.matches(':valid');
                console.log(menu.selectedIndex, valid, menu.checkValidity());
                if (menu.closest('form').matches(':invalid') === valid) console.log('form mismatch');
            }
            report();
            menu.value = 'b';
            report();
            menu.addEventListener('change', report);
        "#.into()]);
        assert_required(&page, node, true);
        page.execute_js(&["menu.selectedIndex = 0; report();".into()]);
        assert_required(&page, node, false);
        page.execute_js(&["menu.selectedIndex = 2; report();".into()]);
        assert_required(&page, node, true);
        for entry in [1, 0] {
            assert!(page.choose_option(node, entry));
            assert_required(&page, node, entry == 1);
            page.announce_change(node);
        }
        assert_eq!(
            page.js_console().join("|"),
            "0 false false|2 true true|0 false false|2 true true|1 true true|0 false false"
        );
    }

    #[test]
    fn required_select_distinguishes_explicit_clear_and_listbox_selection() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<select required id=route><option value=a>North</option></select>\
             <select required size=2 id=list><option value=''>None</option>\
             <option value=b>East</option></select>",
        );
        let route = page.find_node_by_id("route").unwrap();
        let list = page.find_node_by_id("list").unwrap();
        assert_required(&page, route, true);
        assert_required(&page, list, false);
        page.execute_js(&[r#"
            const menu = document.getElementById('route'), box = document.getElementById('list');
            function report(s) {
                console.log(s.selectedIndex, s.matches(':valid'), s.checkValidity());
            }
            report(menu);
            menu.selectedIndex = -1;
            report(menu);
            report(box);
            box.selectedIndex = 1;
            report(box);
        "#.into()]);
        assert_required(&page, route, false);
        assert_required(&page, list, true);
        assert_eq!(
            page.js_console().join("|"),
            "0 true true|-1 false false|-1 false false|1 true true"
        );
    }

    #[test]
    fn required_select_uses_the_same_fallback_when_hidden_or_cleared() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<form><select required name=edition id=route style='display:none'>\
             <option disabled value=''>Choose</option><option value=a>North</option>\
             <option value=''>None</option></select>\
             <fieldset disabled><select required id=off><option value=''>Choose</option></select></fieldset>\
             <button id=send>Send</button></form>",
        );
        let route = page.find_node_by_id("route").unwrap();
        let send = page.find_node_by_id("send").unwrap();
        assert_required(&page, page.find_node_by_id("off").unwrap(), true);
        assert_required(&page, route, true);
        assert_eq!(page.collect_form_data_for_node(send), [("edition".into(), "a".into())]);
        page.execute_js(&[r#"
            const s = document.getElementById('route');
            s.selectedIndex = 2;
            console.log(s.checkValidity(), s.matches(':valid'));
        "#.into()]);
        assert_required(&page, route, true);
        assert_eq!(page.js_console().join(""), "true true");
        assert_eq!(page.collect_form_data_for_node(send), [("edition".into(), "".into())]);
        page.execute_js(&["s.selectedIndex = -1;".into()]);
        assert_required(&page, route, false);
        assert!(page.collect_form_data_for_node(send).is_empty());
    }

    #[test]
    fn required_select_can_be_cleared_before_it_is_attached() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js("<main></main>");
        page.execute_js(&[r#"
            const s = document.createElement('select');
            s.setAttribute('required', '');
            const item = document.createElement('option');
            item.value = 'a';
            s.appendChild(item);
            s.selectedIndex = -1;
            console.log(s.selectedIndex, s.checkValidity(), s.matches(':invalid'));
            s.selectedIndex = 0;
            console.log(s.selectedIndex, s.checkValidity(), s.matches(':valid'));
        "#.into()]);
        assert_eq!(page.js_console().join("|"), "-1 false true|0 true true");
    }

    #[test]
    fn required_select_falls_back_when_scripts_supply_options_after_clearing() {
        for clear in ["menu.value = 'x';", "menu.selectedIndex = -1;"] {
            for fill in [
                "menu.innerHTML = '<option value=a>A</option><option value=b>B</option>';",
                "for (const value of ['a','b']) {
                    const item = document.createElement('option');
                    item.value = value;
                    item.textContent = value;
                    menu.appendChild(item);
                }",
            ] {
                let mut page = WebView::new_headless(400, 300);
                page.set_html_no_js("<form><select name=r required id=route></select></form>");
                let route = page.find_node_by_id("route").unwrap();
                page.execute_js(&[alloc::format!(
                    "const menu = document.getElementById('route'); {clear}"
                )]);
                assert_required(&page, route, false);
                page.execute_js(&[alloc::format!(
                    "{fill} function report() {{
                        console.log(menu.length, menu.selectedIndex, '[' + menu.value + ']',
                            menu.checkValidity(), menu.matches(':valid'));
                    }} report();"
                )]);
                page.execute_js(&["report();".into()]);
                let selected = "2 0 [a] true true";
                assert_eq!(page.js_console(), &[selected, selected], "{clear} {fill}");
                assert_required(&page, route, true);
                assert_eq!(page.collect_form_data_for_node(route), [("r".into(), "a".into())]);

                page.execute_js(&["menu.selectedIndex = -1;".into()]);
                page.execute_js(&[r#"
                    menu.options[0].textContent = 'New';
                    report();
                    menu.options[1].setAttribute('label', 'Other');
                    report();
                "#.into()]);
                let empty = "2 -1 [] false false";
                assert_eq!(page.js_console(), &[selected, selected, empty, empty]);
                assert_required(&page, route, false);
                assert!(page.collect_form_data_for_node(route).is_empty());
            }
        }
    }

    #[test]
    fn required_select_reconsiders_cleared_choice_after_group_insert_and_removal() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<form><select name=r required id=route><optgroup id=group label=Routes>\
             <option value=b>B</option></optgroup></select></form>",
        );
        let route = page.find_node_by_id("route").unwrap();
        page.execute_js(&[r#"
            const menu = document.getElementById('route'), group = document.getElementById('group');
            menu.selectedIndex = -1;
            const first = document.createElement('option');
            first.value = 'a';
            group.insertBefore(first, menu.options[0]);
            console.log(menu.length, menu.selectedIndex, menu.value);
        "#.into()]);
        assert_eq!(page.js_console().join("|"), "2 0 a");
        assert_required(&page, route, true);
        assert_eq!(page.collect_form_data_for_node(route), [("r".into(), "a".into())]);
        page.execute_js(&[r#"
            menu.selectedIndex = -1;
            menu.options[0].remove();
            console.log(menu.length, menu.selectedIndex, menu.value);
        "#.into()]);
        assert_eq!(page.js_console().join("|"), "2 0 a|1 0 b");
        assert_required(&page, route, true);
        assert_eq!(page.collect_form_data_for_node(route), [("r".into(), "b".into())]);
    }
}
