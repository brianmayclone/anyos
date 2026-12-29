//! Sequential keyboard focus within the current document.
use super::{
    dom::{Dom, Tag},
    hover,
    js::EventData,
    style::Visibility,
    WebView,
};
use alloc::vec::Vec;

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
    (index >= 0).then_some(index)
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
        self.renderer.form_controls.iter().any(|field| {
            field.control_id == control && field.captures_tab
        })
    }

    fn tab_order(&self, dom: &Dom) -> Vec<(i32, usize)> {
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
        order.sort_by_key(|&(index, _)| (index == 0, index));
        order
    }

    /// Route input from a focused rendering canvas to the page's active
    /// element. Native form widgets handle their own keyboard events.
    /// Returns true if Tab should move into the surrounding application.
    pub fn dispatch_canvas_key(&mut self, down: bool, mut data: EventData) -> bool {
        let space = matches!(data, EventData::Keyboard { key_code: 32, .. });
        let pressed = if space { self.space_target.take() } else { None };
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
        let printable = core::mem::take(char_code);
        let event = if down { "keydown" } else { "keyup" };
        let allowed = self.dispatch_dom_event_and_apply(target, event, &data);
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
        // A release can arrive alone after native focus or a queued Tab changed.
        let choice = space && allowed && self.dom_val.as_ref().is_some_and(|dom| {
            Self::is_choice(dom, target) && self.js_runtime.focused_element(dom) == Some(target)
        });
        if down && choice {
            self.space_target = Some(target);
        }
        if !down && choice && pressed == Some(target) {
            self.activate_choice(
                target,
                &hover::MouseAt {
                    x: 0,
                    y: 0,
                    scroll: 0,
                    pressed: false,
                    clicks: 0,
                }
                .mouse(None),
            );
        }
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
            self.dispatch_dom_event_and_apply(target, "keypress", &data);
        }
        false
    }

    fn advance_tab(&mut self, from: usize, reverse: bool) -> bool {
        // A change listener may remove or disable the following control.
        self.finish_edit(from);
        self.complete_deferred_layout();
        let Some(dom) = self.dom_val.as_ref() else {
            return true;
        };
        let mut order = self.tab_order(dom);
        if reverse {
            order.reverse();
        }
        let pos = order
            .iter()
            .position(|&(_, id)| id == from)
            .map_or(0, |p| p + 1);
        if let Some(&(_, next)) = order.get(pos) {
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
                )
        });
        if let Some(field) = native {
            let control = ui::Control::from_id(field.control_id);
            if !control.has_focus() {
                control.focus();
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
