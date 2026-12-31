//! Sequential keyboard focus within the current document.
mod radio;
pub(crate) use radio::RadioFocus;

use super::{
    dom::{Dom, Tag},
    hover,
    js::EventData,
    style::Visibility,
    WebView,
};
use alloc::{string::String, vec::Vec};

fn priority(dom: &Dom, id: usize, disabled_group: bool) -> Option<i32> {
    let tag = dom.tag(id)?;
    let field = matches!(tag, Tag::Input | Tag::Button | Tag::Select | Tag::Textarea);
    if field && (disabled_group || dom.attr(id, "disabled").is_some()) {
        return None;
    }
    if tag == Tag::Input
        && dom
            .attr(id, "type")
            .is_some_and(|s| s.eq_ignore_ascii_case("hidden"))
    {
        return None;
    }
    let natural = field || tag == Tag::Summary || tag == Tag::A && dom.attr(id, "href").is_some();
    let index = dom
        .attr(id, "tabindex")
        .and_then(|s| s.trim().parse::<i32>().ok())
        .or(natural.then_some(0))?;
    Some(index)
}

impl WebView {
    /// A native focus change can interrupt a key press before its release.
    pub fn cancel_space_press(&mut self) {
        self.space_target = None;
    }

    /// Opt in before creating tiles. The embedder must handle the boundary
    /// reported by dispatch_canvas_key to keep its own controls reachable.
    pub fn enable_tab_navigation(&mut self) {
        self.renderer.tab_navigation = true;
    }

    /// Multiline editors and completion widgets handle Tab themselves.
    pub fn captures_tab(&self, control: u32) -> bool {
        self.renderer
            .form_controls
            .iter()
            .any(|field| field.control_id == control && field.captures_tab)
    }

    fn focus_candidates(&self, dom: &Dom) -> Vec<(i32, usize)> {
        let mut order = Vec::new();
        let mut stack = alloc::vec![(dom.active_modal().unwrap_or(0), false)];
        while let Some((id, disabled)) = stack.pop() {
            if dom.attr(id, "inert").is_some()
                || dom.attr(id, "hidden").is_some()
                || matches!(dom.tag(id), Some(Tag::Template | Tag::Datalist))
            {
                continue;
            }
            if let Some(index) = priority(dom, id, disabled) {
                if self
                    .js_runtime
                    .geometry
                    .get(id)
                    .is_some_and(Option::is_some)
                    && self
                        .resolved_style_ref(id)
                        .is_some_and(|s| s.visibility == Visibility::Visible)
                {
                    order.push((index, id));
                }
            }
            let children = &dom.get(id).children;
            let group = dom.tag(id) == Some(Tag::Fieldset) && dom.attr(id, "disabled").is_some();
            let legend = if group {
                children
                    .iter()
                    .copied()
                    .find(|&child| dom.tag(child) == Some(Tag::Legend))
            } else {
                None
            };
            for &child in children.iter().rev() {
                stack.push((child, disabled || group && Some(child) != legend));
            }
        }
        order
    }

    /// Route input from a focused rendering canvas to the page's active
    /// element. Native form widgets handle their own keyboard events.
    /// Returns true if Tab should move into the surrounding application.
    pub fn dispatch_canvas_key(&mut self, down: bool, mut data: EventData) -> bool {
        let space = matches!(data, EventData::Keyboard { key_code: 32, .. });
        let pressed = if space {
            self.space_target.take()
        } else {
            None
        };
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        let tab = down
            && (self.headless || self.renderer.tab_navigation)
            && matches!(
                data,
                EventData::Keyboard {
                    key_code: 9,
                    ctrl_key: false,
                    alt_key: false,
                    meta_key: false,
                    is_composing: false,
                    ..
                }
            );
        if tab {
            self.js_runtime.prepare_window(dom, &self.current_url);
        }
        let Some(target) = self.js_runtime.keyboard_target(dom) else {
            return false;
        };
        let EventData::Keyboard {
            ref mut char_code, ..
        } = data
        else {
            return false;
        };
        let before = self.js_runtime.focused_element(dom);
        let printable = core::mem::take(char_code);
        let event = if down { "keydown" } else { "keyup" };
        let mut allowed = self.dispatch_dom_event_and_apply(target, event, &data);
        if tab && !allowed {
            self.sync_tab_focus();
            return false;
        }
        if tab {
            return self.advance_tab(
                target,
                matches!(
                    data,
                    EventData::Keyboard {
                        shift_key: true,
                        ..
                    }
                ),
            );
        }
        if down && allowed && self.dom_val.as_ref().is_some_and(|dom| Self::is_radio(dom, target)) {
            if let EventData::Keyboard {
                key_code: code @ 37..=40, ctrl_key: false, alt_key: false,
                meta_key: false, is_composing: false, ..
            } = data {
                self.radio_arrow(target, code <= 38);
            }
        }
        let activate = matches!(
            data,
            EventData::Keyboard {
                key_code: 13 | 32,
                is_composing: false,
                alt_key: false,
                ctrl_key: false,
                meta_key: false,
                ..
            }
        );
        let mut redirected = false;
        if down && allowed && printable != 0 {
            if let EventData::Keyboard {
                char_code,
                which,
                key_code,
                ..
            } = &mut data
            {
                *char_code = printable;
                *which = printable;
                *key_code = printable;
            }
            // A keydown listener can hand typing to a search field. The
            // original canvas saw the key, so the native editor did not.
            let press = self
                .dom_val
                .as_ref()
                .and_then(|dom| self.js_runtime.keyboard_target(dom));
            redirected = press != Some(target);
            if let Some(node) = press {
                allowed = self.dispatch_dom_event_and_apply(node, "keypress", &data);
                if allowed
                    && redirected
                    && matches!(
                        data,
                        EventData::Keyboard {
                            ctrl_key: false,
                            alt_key: false,
                            meta_key: false,
                            is_composing: false,
                            ..
                        }
                    )
                {
                    if let Some(ch) = char::from_u32(printable).filter(|c| !c.is_control()) {
                        self.insert_redirected_char(node, ch);
                    }
                }
            }
        }
        if !redirected && allowed && activate && self.keyboard_activatable(target, space) {
            if down && space {
                self.space_target = Some(target);
            } else if (down && !space) || (!down && space && pressed == Some(target)) {
                self.activate_key_target(target);
            }
        }
        let after = self
            .dom_val
            .as_ref()
            .and_then(|dom| self.js_runtime.focused_element(dom));
        if redirected || after != before {
            self.cancel_space_press();
            self.sync_tab_focus();
        } else if down && allowed && printable == 0 {
            if let EventData::Keyboard {
                key_code: code @ (35 | 36), ctrl_key: false, alt_key: false,
                shift_key: false, meta_key: false, is_composing: false, ..
            } = data {
                self.scroll_to_edge(target, code == 35);
            }
        }
        false
    }

    pub(crate) fn dom_focus(&mut self) -> Option<usize> {
        self.dom_val.as_ref().and_then(|dom| self.js_runtime.focused_element(dom))
    }

    /// The handler may redirect or clear focus even if it cancels the click.
    pub(crate) fn sync_click_focus(&mut self, previous: Option<usize>) {
        let focused = self.dom_focus();
        if previous != focused {
            self.set_focused_node(focused, false);
            if let Some(node) = focused.filter(|_| !self.headless) {
                self.focus_keyboard_control(node);
            }
        }
    }

    pub(crate) fn press_control(&self, mut node: usize) -> Option<usize> {
        let dom = self.dom_val.as_ref()?;
        loop {
            let item = dom.nodes.get(node)?;
            if Self::is_choice(dom, node) || Self::is_push_button(dom, node) {
                return Some(node);
            }
            if matches!(dom.tag(node), Some(Tag::A | Tag::Input | Tag::Select | Tag::Textarea)) {
                return None;
            }
            node = item.parent?;
        }
    }

    /// Recheck the target after pointer and mouse listeners have run.
    pub(crate) fn focus_pressed_control(&mut self, node: usize) {
        if self.press_control(node) == Some(node)
            && self.dom_val.as_ref().is_some_and(|dom| self.enabled_target(dom, node))
            && !self.focused_key_target(node)
        {
            self.dispatch_dom_event_and_apply(node, "focus", &EventData::MoveFocus { to: true });
        }
    }

    fn focused_key_target(&mut self, target: usize) -> bool {
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        self.js_runtime.focused_element(dom) == Some(target)
            && self.enabled_target(dom, target)
            && self
                .js_runtime
                .geometry
                .get(target)
                .is_some_and(Option::is_some)
            && self
                .resolved_style_ref(target)
                .is_some_and(|s| s.visibility == Visibility::Visible)
    }

    fn editable_key_target(&mut self, node: usize) -> bool {
        use super::layout::{controls, FormFieldKind};
        self.focused_key_target(node)
            && self.dom_val.as_ref().is_some_and(|dom| {
                dom.tag(node) == Some(Tag::Input)
                    && dom.attr(node, "readonly").is_none()
                    && dom.attr(node, "list").is_none()
                    && matches!(
                        controls::kind(dom, node),
                        Some(FormFieldKind::TextInput | FormFieldKind::Password)
                    )
            })
    }

    fn insert_redirected_char(&mut self, node: usize, ch: char) {
        use super::{ui, ControlInput};
        if !self.editable_key_target(node) {
            return;
        }
        let edit = EventData::Input {
            data: Some(String::from(ch)),
            input_type: "insertText".into(),
            is_composing: false,
        };
        if !self.dispatch_dom_event_and_apply(node, "beforeinput", &edit)
            || !self.editable_key_target(node)
            || self.headless
        {
            return;
        }
        // Resolve the control only after script has finished changing the DOM.
        self.sync_tab_focus();
        let Some(field) = self
            .renderer
            .form_controls
            .iter()
            .find(|fc| fc.node_id == node)
        else {
            return;
        };
        let id = field.control_id;
        let control = ui::Control::from_id(id);
        if control.has_focus() && control.insert_textfield_char(ch) {
            self.last_key = String::from(ch);
            self.control_input(id, ControlInput::Text);
        }
    }

    fn keyboard_activatable(&mut self, target: usize, space: bool) -> bool {
        if !self.focused_key_target(target) {
            return false;
        }
        let Some(dom) = self.dom_val.as_ref() else {
            return false;
        };
        if dom.tag(target) == Some(Tag::A) {
            return !space && dom.attr(target, "href").is_some();
        }
        if Self::is_radio(dom, target) && dom.attr(target, "checked").is_some() {
            return false;
        }
        Self::is_push_button(dom, target) || (space && Self::is_choice(dom, target))
    }

    fn is_push_button(dom: &Dom, target: usize) -> bool {
        dom.tag(target) == Some(Tag::Button)
            || dom.tag(target) == Some(Tag::Input)
                && dom.attr(target, "type").is_some_and(|kind| {
                    ["button", "submit", "reset", "image"]
                        .iter()
                        .any(|ty| kind.eq_ignore_ascii_case(ty))
                })
    }

    fn enabled_target(&self, dom: &Dom, target: usize) -> bool {
        self.enabled_control(dom, target, true)
    }

    // Labels can toggle a hidden control without giving it focus.
    pub(crate) fn enabled_control(&self, dom: &Dom, target: usize, require_visible: bool) -> bool {
        let field = matches!(dom.tag(target), Some(Tag::Input | Tag::Button));
        if !self.interactive_target(target) || (field && dom.attr(target, "disabled").is_some()) {
            return false;
        }
        let mut id = target;
        loop {
            if (require_visible && dom.attr(id, "hidden").is_some()) || dom.attr(id, "inert").is_some() {
                return false;
            }
            let Some(parent) = dom.get(id).parent else {
                return id == 0;
            };
            if field
                && dom.tag(parent) == Some(Tag::Fieldset)
                && dom.attr(parent, "disabled").is_some()
                && dom
                    .get(parent)
                    .children
                    .iter()
                    .find(|&&c| dom.tag(c) == Some(Tag::Legend))
                    != Some(&id)
            {
                return false;
            }
            id = parent;
        }
    }

    fn activate_key_target(&mut self, target: usize) {
        // Keep mouse click counts independent. Never hit-test coordinates
        // after a listener has changed the layout or closed a dialog.
        let at = hover::MouseAt {
            x: 0,
            y: 0,
            scroll: 0,
            pressed: false,
            clicks: 0,
        };
        if !self.click_once(Some(target), at) {
            return;
        }
        let Some(dom) = self.dom_val.as_ref() else {
            return;
        };
        if !self.enabled_target(dom, target) {
            return;
        }
        if dom.tag(target) == Some(Tag::A) {
            if self.js_runtime.pending_navigation_requests.is_empty() {
                if let Some(url) = self.link_url_for_node(target) {
                    let request = super::js::PendingNavigationRequest {
                        url: url.into(),
                        replace: false,
                        download: self.link_download_for_node(target),
                    };
                    self.js_runtime.pending_navigation_requests.push(request);
                }
            }
            return;
        }
        let Some(form) = Self::find_form_for_node_in_dom(dom, target) else {
            return;
        };
        if self.node_is_submit_button(target) {
            if self.dispatch_submit_for_node(target)
                && self.dom_val.as_ref().is_some_and(|dom| {
                    Self::find_form_for_node_in_dom(dom, target) == Some(form)
                        && self.enabled_target(dom, target)
                })
            {
                self.js_runtime
                    .mutations
                    .push(super::js::DomMutation::FormSubmit {
                        form_node_id: target,
                    });
            }
        } else if dom
            .attr(target, "type")
            .is_some_and(|ty| ty.eq_ignore_ascii_case("reset"))
            && self.dispatch_dom_event_and_apply(form, "reset", &EventData::None)
        {
            self.reset_form_by_id(form);
        }
    }

    fn advance_tab(&mut self, from: usize, reverse: bool) -> bool {
        // A change listener may remove or disable the following control.
        self.finish_edit(from);
        self.complete_deferred_layout();
        let Some(dom) = self.dom_val.as_ref() else {
            return true;
        };
        let mut order = self.focus_candidates(dom);
        // An arrow may have focused a radio excluded from sequential
        // navigation. Keep its tree position as the starting point only.
        order.retain(|&(index, id)| index >= 0 || id == from);
        order.sort_by_key(|&(index, _)| (index <= 0, index.max(0)));
        if reverse {
            order.reverse();
        }
        if let Some(next) = radio::next_stop(dom, &order, from) {
            self.dispatch_dom_event_and_apply(next, "focus", &EventData::MoveFocus { to: true });
        } else {
            self.dispatch_dom_event_and_apply(from, "blur", &EventData::MoveFocus { to: false });
        }
        self.sync_tab_focus()
    }

    /// A handler can move focus even when it cancels the default action.
    fn sync_tab_focus(&mut self) -> bool {
        let focused = self
            .dom_val
            .as_ref()
            .and_then(|dom| self.js_runtime.focused_element(dom));
        self.set_focused_node(focused, true);
        let Some(node) = focused else { return true };
        if !self.headless {
            self.focus_keyboard_control(node);
        }
        false
    }

    fn focus_keyboard_control(&self, node: usize) {
        use super::{layout::FormFieldKind, ui};
        let native = self.renderer.form_controls.iter().find(|fc| {
            fc.node_id == node
                && matches!(
                    fc.kind,
                    FormFieldKind::TextInput
                        | FormFieldKind::Password
                        | FormFieldKind::Number
                        | FormFieldKind::Textarea
                        | FormFieldKind::Date
                        | FormFieldKind::Month
                        | FormFieldKind::Week
                        | FormFieldKind::Time
                        | FormFieldKind::DatetimeLocal
                )
        });
        if let Some(field) = native {
            let control = ui::Control::from_id(field.control_id);
            if !control.has_focus() {
                control.focus();
            }
            // Native focus selects all. Restore the page's requested caret
            // only after that operation, including on cancelled keydown.
            if matches!(
                field.kind,
                FormFieldKind::TextInput | FormFieldKind::Password
            ) {
                self.apply_input_selection(node, field.control_id);
            }
        } else {
            let tiles = self.tile_canvas_ids();
            if !tiles.iter().any(|&id| ui::Control::from_id(id).has_focus()) {
                if let Some(&id) = tiles.first() {
                    ui::Control::from_id(id).focus();
                }
            }
        }
    }
}
