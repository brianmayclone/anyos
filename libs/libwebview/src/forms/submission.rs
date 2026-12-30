//! Sending a form: which one, where to, and its entries.
use super::*;

impl WebView {
    /// Dispatch a cancelable `submit` event for the form containing `node_id`.
    pub fn dispatch_submit_for_node(&mut self, node_id: usize) -> bool {
        let Some(form_id) = self.find_form_for_node(node_id) else {
            return true;
        };
        let submitter = self.node_is_submit_button(node_id);
        if self.submission_method(form_id, node_id).eq_ignore_ascii_case("dialog") {
            self.dispatch_dom_event_and_apply(form_id, "submit", &js::EventData::DialogSubmit {
                submitter: submitter.then_some(node_id as i64),
            });
            return false;
        }
        self.dispatch_dom_event_and_apply(form_id, "submit", &js::EventData::Submit {
            submitter: submitter.then_some(node_id as i64),
        })
    }

    /// Dispatch a cancelable `submit` event for the form containing a control.
    pub fn dispatch_submit_for_control(&mut self, control_id: u32) -> bool {
        let node_id = self
            .canvas_submit_hit(control_id)
            .or_else(|| self.node_id_for_control(control_id));
        let Some(node_id) = node_id else {
            return true;
        };
        self.dispatch_submit_for_node(node_id)
    }

    fn submission_method(&self, form_id: usize, node_id: usize) -> &str {
        let Some(dom) = self.dom_val.as_ref() else { return "GET" };
        if self.node_is_submit_button(node_id) {
            if let Some(method) = dom.attr(node_id, "formmethod") {
                return method;
            }
        }
        dom.attr(form_id, "method").unwrap_or("GET")
    }

    /// A named child browsing context can receive a form even when its
    /// element has no layout box. Resolve names in document order.
    pub fn form_target_frame(&self, node: usize) -> Option<usize> {
        let dom = self.dom()?;
        let form = self.find_form_for_node(node)?;
        let button = self.node_is_submit_button(node);
        let name = dom.attr(node, "formtarget").filter(|_| button)
            .or_else(|| dom.attr(form, "target"))?;
        if name.is_empty() || name.starts_with('_') {
            return None;
        }
        let mut stack = alloc::vec![0];
        while let Some(id) = stack.pop() {
            if dom.tag(id) == Some(dom::Tag::Iframe) && dom.attr(id, "name") == Some(name) {
                return Some(id);
            }
            if dom.tag(id) != Some(dom::Tag::Template) && !dom.is_shadow_root(id) {
                stack.extend(dom.get(id).children.iter().rev().copied());
            }
        }
        None
    }

    /// Find the form action URL, method, and enctype for a submit button identified by DOM node_id.
    /// Returns (action, method, enctype).
    pub fn form_action_for_node(&self, node_id: usize) -> Option<(String, String, String)> {
        let dom = self.dom_val.as_ref()?;
        let id = self.find_form_for_node(node_id)?;
        // A button may bring its own address and format.
        let own = |name: &str| dom.attr(node_id, name).filter(|value| !value.is_empty() && self.node_is_submit_button(node_id));
        let action = own("formaction").or(dom.attr(id, "action")).unwrap_or("");
        let method = self.submission_method(id, node_id);
        // No network action exists, even for a dialog form with no ancestor dialog.
        if method.eq_ignore_ascii_case("dialog") {
            return None;
        }
        let enctype = own("formenctype").or(dom.attr(id, "enctype"))
            .unwrap_or("application/x-www-form-urlencoded");
        return Some((
            String::from(action),
            method.to_ascii_uppercase(),
            String::from(enctype),
        ));
    }

    fn find_form_for_node(&self, node_id: usize) -> Option<usize> {
        let dom = self.dom_val.as_ref()?;
        Self::find_form_for_node_in_dom(dom, node_id)
    }

    pub(crate) fn find_form_for_node_in_dom(dom: &dom::Dom, node_id: usize) -> Option<usize> {
        if let Some(form_attr) = dom.attr(node_id, "form") {
            // An explicit association supersedes ancestry even if it is invalid.
            if form_attr.is_empty() {
                return None;
            }
            return (0..dom.nodes.len())
                .find(|&id| dom.attr(id, "id") == Some(form_attr))
                .filter(|&id| dom.tag(id) == Some(dom::Tag::Form));
        }

        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if dom.tag(id) == Some(dom::Tag::Form) {
                return Some(id);
            }
            cur = dom.get(id).parent;
        }
        None
    }

    /// Collect form data for a form containing the given DOM node_id.
    /// Used for canvas-based submit hit regions.
    pub fn collect_form_data_for_node(&self, node_id: usize) -> Vec<(String, String)> {
        self.form_entries(node_id).into_iter().map(|(name, value, _)| (name, value)).collect()
    }

    /// The entries of the form this element belongs to. A file field has the
    /// name of its file as value, and its own number.
    pub(crate) fn form_entries(&self, node_id: usize) -> Vec<(String, String, Option<usize>)> {
        let dom = match self.dom_val.as_ref() {
            Some(d) => d,
            None => return Vec::new(),
        };

        let form_id = match Self::find_form_for_node_in_dom(dom, node_id) {
            Some(id) => id,
            None => return Vec::new(),
        };

        // A hidden input may have no layout box. Walk the document in tree
        // order (including external form owners), consulting native widgets
        // only for live edited values. Detached nodes are absent from this walk.
        let controls: BTreeMap<_, _> = self
            .renderer
            .form_controls
            .iter()
            .map(|fc| (fc.node_id, fc))
            .collect();
        let mut data = Vec::new();
        let mut files = Vec::new();
        let mut stack = alloc::vec![0];
        while let Some(id) = stack.pop() {
            let tag = dom.tag(id);
            if matches!(tag, Some(dom::Tag::Template | dom::Tag::Datalist)) {
                continue;
            }
            let children = &dom.get(id).children;
            if tag == Some(dom::Tag::Fieldset) && dom.attr(id, "disabled").is_some() {
                // Only the first legend is exempt from a fieldset's disabled state.
                if let Some(&legend) = children
                    .iter()
                    .find(|&&c| dom.tag(c) == Some(dom::Tag::Legend))
                {
                    stack.push(legend);
                }
                continue;
            }
            stack.extend(children.iter().rev().copied());
            if !matches!(
                tag,
                Some(dom::Tag::Input | dom::Tag::Button | dom::Tag::Textarea | dom::Tag::Select)
            ) {
                continue;
            }
            let name = dom.attr(id, "name").unwrap_or("");
            if name.is_empty()
                || dom.attr(id, "disabled").is_some()
                || Self::find_form_for_node_in_dom(dom, id) != Some(form_id)
            {
                continue;
            }
            let kind = dom.attr(id, "type").unwrap_or("");
            if file_input::is_file_input(dom, id) {
                files.push((data.len(), id));
                data.push((String::from(name), String::from(dom.attr(id, "value").unwrap_or(""))));
                continue;
            }
            let is_hidden = tag == Some(dom::Tag::Input) && kind.eq_ignore_ascii_case("hidden");
            let is_submitter = id == node_id
                && (tag == Some(dom::Tag::Button)
                    || (tag == Some(dom::Tag::Input) && kind.eq_ignore_ascii_case("submit")));
            if is_hidden || is_submitter {
                data.push((
                    String::from(name),
                    String::from(dom.attr(id, "value").unwrap_or("")),
                ));
                continue;
            }
            if tag == Some(dom::Tag::Select) && dom.attr(id, "multiple").is_none()
                && controls.get(&id).is_none_or(|fc| fc.control_id == 0)
            {
                let choice = dom::single_selection(id, |n, key| dom.attr(n, key),
                    &dom.select_option_nodes(id), |n| dom.get(n).parent);
                if let Some(option) = choice {
                    let group = dom.get(option).parent.filter(|&p| p != id);
                    if dom.attr(option, "disabled").is_none() && !group.is_some_and(|p| dom.attr(p, "disabled").is_some()) {
                        let value = dom.attr(option, "value").map_or_else(|| String::from(dom.text_content(option).trim()), String::from);
                        data.push((String::from(name), value));
                    }
                }
                continue;
            }
            let Some(fc) = controls.get(&id) else {
                // Not on the page, for example display:none. It counts all the same.
                let value = match tag {
                    Some(dom::Tag::Button) => None,
                    Some(dom::Tag::Select) => {
                        let options = dom.select_option_nodes(id);
                        options.iter().find(|&&option| dom.attr(option, "selected").is_some()).or(options.first())
                            .map(|&option| dom.attr(option, "value").map_or_else(|| String::from(dom.text_content(option).trim()), String::from))
                    }
                    Some(dom::Tag::Textarea) => Some(dom.attr(id, "value").map_or_else(|| dom.text_content(id), String::from)),
                    _ if Self::is_choice(dom, id) => dom.attr(id, "checked").map(|_| dom.attr(id, "value").unwrap_or("on").into()),
                    _ if ["submit", "button", "reset", "image"].iter().any(|own| kind.eq_ignore_ascii_case(own)) => None,
                    _ => Some(dom.attr(id, "value").unwrap_or("").into()),
                };
                data.extend(value.map(|value| (String::from(name), value)));
                continue;
            };

            match fc.kind {
                FormFieldKind::TextInput | FormFieldKind::Password | FormFieldKind::Number => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 2048];
                    let len = ctrl.get_text(&mut buf);
                    let val = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
                    data.push((String::from(name), String::from(val)));
                }
                FormFieldKind::Date | FormFieldKind::Month | FormFieldKind::Week => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    // DatePicker stores packed u32: unpack to ISO date string.
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let val = format_packed_date(packed, fc.kind);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Time => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let val = format_packed_time(packed);
                    data.push((String::from(name), val));
                }
                FormFieldKind::DatetimeLocal => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let packed = ctrl.get_state();
                    let date_part = format_packed_date(packed, FormFieldKind::Date);
                    let time_part = format_packed_time(packed);
                    let mut val = date_part;
                    val.push('T');
                    val.push_str(&time_part);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Color => {
                    if fc.control_id == 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("#000000");
                        data.push((String::from(name), String::from(val)));
                        continue;
                    }
                    // ColorWell stores the color as u32 ARGB via get_state().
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
                    data.push((String::from(name), hex));
                }
                FormFieldKind::Checkbox => {
                    if fc.control_id == 0 {
                        let checked = dom.attr(fc.node_id, "checked").is_some();
                        if checked {
                            let val = dom.attr(fc.node_id, "value").unwrap_or("on");
                            data.push((String::from(name), String::from(val)));
                        }
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("on");
                        data.push((String::from(name), String::from(val)));
                    }
                }
                FormFieldKind::Radio => {
                    if fc.control_id == 0 {
                        let checked = dom.attr(fc.node_id, "checked").is_some();
                        if checked {
                            let val = dom.attr(fc.node_id, "value").unwrap_or("");
                            data.push((String::from(name), String::from(val)));
                        }
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    if ctrl.get_state() != 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("");
                        data.push((String::from(name), String::from(val)));
                    }
                }
                FormFieldKind::Textarea => {
                    if fc.control_id == 0 {
                        continue;
                    }
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let mut buf = [0u8; 8192];
                    let len = ctrl.get_text(&mut buf);
                    let val = core::str::from_utf8(&buf[..len as usize]).unwrap_or("");
                    data.push((String::from(name), String::from(val)));
                }
                FormFieldKind::Select => {
                    if fc.control_id == 0 {
                        let option_nodes = dom.select_option_nodes(fc.node_id);
                        let mut selected_value = None;
                        for option_id in option_nodes {
                            if dom.attr(option_id, "selected").is_some() {
                                let txt = dom.text_content(option_id);
                                let val = dom.attr(option_id, "value").unwrap_or(txt.trim());
                                selected_value = Some(String::from(val));
                                break;
                            }
                        }
                        let val = selected_value.unwrap_or_default();
                        data.push((String::from(name), val));
                        continue;
                    }
                    // Get selected index from the native DropDown widget.
                    let ctrl = ui::Control::from_id(fc.control_id);
                    let sel_idx = ctrl.get_state() as usize;
                    let val = self.select_option_value(dom, fc.node_id, sel_idx);
                    data.push((String::from(name), val));
                }
                FormFieldKind::Range => {
                    if fc.control_id == 0 {
                        let val = dom.attr(fc.node_id, "value").unwrap_or("50");
                        data.push((String::from(name), String::from(val)));
                        continue;
                    }
                    // Slider state is 0..100. Map back to min..max range.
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
                    let step_f: f32 = dom
                        .attr(fc.node_id, "step")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(1.0);
                    let raw = min_f + pct * (max_f - min_f);
                    let snapped = if step_f > 0.0 {
                        let steps = (raw - min_f) / step_f;
                        let rounded_steps = if steps >= 0.0 {
                            (steps + 0.5) as i32
                        } else {
                            (steps - 0.5) as i32
                        } as f32;
                        (rounded_steps * step_f + min_f).min(max_f).max(min_f)
                    } else {
                        raw
                    };
                    let val = format_range_value(snapped);
                    data.push((String::from(name), val));
                }
                _ => {}
            }
        }

        let mut entries: Vec<_> = data.into_iter().map(|(name, value)| (name, value, None)).collect();
        for (at, id) in files {
            entries[at].2 = Some(id);
        }
        entries
    }

    /// Look up the value of the nth `<option>` within a `<select>` node.
    /// Walks the DOM children (including `<optgroup>` wrappers).
    fn select_option_value(&self, dom: &dom::Dom, select_node: usize, idx: usize) -> String {
        let mut count = 0usize;
        let children = &dom.get(select_node).children;
        for &cid in children {
            if dom.tag(cid) == Some(dom::Tag::Optgroup) {
                // Optgroup label entry.
                if count == idx {
                    return String::new(); // optgroup separator has no value
                }
                count += 1;
                let group_children = &dom.get(cid).children;
                for &gcid in group_children {
                    if dom.tag(gcid) == Some(dom::Tag::Option) {
                        if count == idx {
                            let txt = dom.text_content(gcid);
                            let val = dom.attr(gcid, "value").unwrap_or(txt.trim());
                            return String::from(val);
                        }
                        count += 1;
                    }
                }
            } else if dom.tag(cid) == Some(dom::Tag::Option) {
                if count == idx {
                    let txt = dom.text_content(cid);
                    let val = dom.attr(cid, "value").unwrap_or(txt.trim());
                    return String::from(val);
                }
                count += 1;
            }
        }
        String::new()
    }
}
