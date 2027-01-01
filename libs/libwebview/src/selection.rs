//! Text that the user has selected.
use super::*;

impl WebView {
    /// Currently selected text, if any.
    pub fn selected_text(&self) -> Option<String> {
        self.renderer.selected_text()
    }

    pub fn has_selection(&self) -> bool {
        self.renderer.selection().is_some()
    }

    /// Drop the current selection and repaint the affected tiles.
    pub fn clear_selection(&mut self) {
        self.selection_drag = None;
        if self.renderer.set_selection(None) {
            self.repaint_from_cached_layout();
        }
    }

    /// Select the whole document.
    pub fn select_all(&mut self) {
        let h = self.total_height_val.max(1);
        let w = self.paint_width.max(1);
        let sel = renderer::TextSelectionPoints { ax: 0, ay: -1, fx: w, fy: h };
        if self.renderer.set_selection_points(sel) {
            self.repaint_from_cached_layout();
        }
    }

    /// Whether the user can select the text of an element
    /// (https://www.w3.org/TR/css-ui-4/#content-selection).
    pub(crate) fn is_selectable(&self, mut id: usize) -> bool {
        let Some(dom) = self.dom_val.as_ref() else { return true };
        loop {
            match self.resolved_styles_cache.get(id).map(|style| style.user_select) {
                Some(style::UserSelectVal::None) => return false,
                Some(style::UserSelectVal::Text | style::UserSelectVal::All) => return true,
                _ if dom.tag(id) == Some(dom::Tag::Button) => return false,
                _ => {}
            }
            let Some(parent) = dom.nodes.get(id).and_then(|node| node.parent) else { return true };
            id = parent;
        }
    }

    pub(crate) fn selection_press(&mut self, x: i32, doc_y: i32, selectable: bool) {
        let now = self.input_time.take().unwrap_or_else(anyos_std::sys::uptime_ms);
        let (t, lx, ly, n) = self.last_press;
        let again = n > 0 && now.wrapping_sub(t) < 500 && near((lx, ly), (x, doc_y));
        let count = if again { n.saturating_add(1) } else { 1 };
        self.last_press = (now, x, doc_y, count);
        if !selectable {
            self.selection_drag = None;
            return;
        }
        // Third element: true once the pointer was dragged. Selecting a word
        // by pressing twice still is a click for the page.
        self.selection_drag = Some((x, doc_y, false));
        let changed = if count >= 2 {
            self.renderer.select_unit_at(x, doc_y, count)
        } else {
            self.renderer.set_selection(None)
        };
        if changed {
            self.repaint_from_cached_layout();
        }
    }

    /// Extend the drag selection to the pointer. Returns true if a
    /// selection drag is in progress.
    pub(crate) fn selection_drag_to(&mut self, x: i32, doc_y: i32) -> bool {
        let Some((ax, ay, _)) = self.selection_drag else { return false };
        if (x - ax).abs() < 4 && (doc_y - ay).abs() < 4 {
            return true;
        }
        self.selection_drag = Some((ax, ay, true));
        let sel = renderer::TextSelectionPoints { ax, ay, fx: x, fy: doc_y };
        if self.renderer.set_selection_points(sel) {
            self.repaint_from_cached_layout();
        }
        true
    }

    /// Finish a drag. Returns true when the gesture selected text
    /// (so it must not also activate a link or button).
    pub(crate) fn selection_release(&mut self) -> bool {
        let moved = self.selection_drag.take().is_some_and(|(_, _, m)| m);
        moved && self.renderer.selection().is_some()
    }
}

impl WebView {
    /// Canvas downs carry the pressed buttons. A release always reports zero,
    /// so a second button makes the end of a primary gesture ambiguous.
    pub fn primary_pointer_target(
        &mut self, x: i32, y: i32, scroll: i32, buttons: u32, time: u32,
    ) -> Option<usize> {
        let mouse = self.js_runtime.mouse_pointer.get();
        match buttons {
            1 => {
                self.set_press_time(time);
                self.mouse_button_click_target(x, y, scroll, true)
            }
            0 if mouse.pressed => self.mouse_button_click_target(x, y, scroll, false),
            _ => {
                self.cancel_primary_pointer(x, y, scroll);
                None
            }
        }
    }

    /// Discard incomplete gestures on focus loss or a gap in input.
    pub fn cancel_primary_pointer(&mut self, x: i32, y: i32, scroll: i32) {
        let mouse = self.js_runtime.mouse_pointer.get();
        if !mouse.pressed {
            return;
        }
        let target = mouse.capture.or(self.selector_state.active_node);
        self.js_runtime.mouse_pointer.set(js::MousePointer::default());
        self.selection_release();
        self.last_press = (0, 0, 0, 0);
        self.set_active_node(None);
        if let Some(id) = target {
            let at = hover::MouseAt { x, y, scroll, pressed: false, clicks: 0 };
            self.dispatch_mouse_event_if_listened(id, "pointercancel", &at.pointer(false, None));
        }
    }
}
