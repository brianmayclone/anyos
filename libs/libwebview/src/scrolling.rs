//! Areas of a page that scroll by themselves.
use super::*;

impl WebView {
    /// Home and End belong to the nearest scrolling area around the focus.
    pub(crate) fn scroll_to_edge(&mut self, target: usize, end: bool) {
        use dom::Tag;
        let Some(dom) = self.dom_val.as_ref() else { return };
        if self.js_runtime.keyboard_target(dom) != Some(target) {
            return;
        }
        let modal = dom.active_modal();
        let mut node = Some(target);
        let mut pane = None;
        let mut inherit_editing = true;
        while let Some(id) = node {
            if matches!(dom.tag(id), Some(Tag::Input | Tag::Textarea | Tag::Select)) {
                return;
            }
            if inherit_editing {
                if let Some(value) = dom.attr(id, "contenteditable") {
                    if value.is_empty() || value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("plaintext-only") {
                        return;
                    }
                    inherit_editing = !value.eq_ignore_ascii_case("false");
                }
            }
            if pane.is_none() && !matches!(dom.tag(id), Some(Tag::Html | Tag::Body))
                && self.resolved_styles_cache.get(id).is_some_and(|s| {
                    matches!(s.overflow_y, style::OverflowVal::Auto | style::OverflowVal::Scroll)
                })
            {
                if let Some(bx) = self.layout_root.as_ref().and_then(|root| overflow_box(root, id)) {
                    if bx.scroll_limit() > 0 {
                        pane = Some((id, bx.scroll_limit(), bx.scroll_left));
                    }
                }
            }
            if modal == Some(id) {
                break;
            }
            node = dom.get(id).parent;
        }
        if let Some((id, limit, left)) = pane {
            self.cancel_smooth_scroll(id);
            self.set_scroll_offsets_for_node(id, if end { limit } else { 0 }, left);
            self.refresh_overflow_positions();
        } else if modal.is_none() {
            if end {
                self.complete_deferred_layout();
            }
            if self.total_height() > self.viewport_height() as i32 {
                // The host clamps the request to the current viewport.
                self.page_scroll_request = Some(if end { i32::MAX } else { 0 });
            }
        }
    }

    /// Scroll the innermost vertical overflow region on the hit path. Only
    /// the topmost element participates, so a dialog shields the page below.
    pub fn scroll_overflow_at(&mut self, x: i32, y: i32, pixels: i32) -> bool {
        let Some(root) = self.layout_root.as_ref() else { return false };
        let Some(hit_test::Hit { node: hit, scrollers, .. }) = hit_test::hit_test(root, x, y) else {
            return false;
        };
        if self.mouse_target(Some(hit)).is_some_and(|hit| self.dispatch_frame_scroll(hit, x, y, pixels)) {
            return true;
        }
        let Some(root) = self.layout_root.as_ref() else { return false };
        for id in scrollers {
            let scrollable = self.resolved_styles_cache.get(id).is_some_and(|s| {
                matches!(s.overflow_y, style::OverflowVal::Auto | style::OverflowVal::Scroll)
            });
            if scrollable {
                if let Some(bx) = overflow_box(root, id) {
                    let top = bx.scroll_top.saturating_add(pixels).clamp(0, bx.scroll_limit());
                    if top != bx.scroll_top {
                        let left = bx.scroll_left;
                        self.cancel_smooth_scroll(id);
                        self.set_scroll_offsets_for_node(id, top, left);
                        self.refresh_overflow_positions();
                        return true;
                    }
                }
            }
        }
        false
    }

    // Child coordinates in the display list and control hit regions both
    // change on scroll. Rebuild them without recomputing layout or styles.
    pub(crate) fn refresh_overflow_positions(&mut self) {
        let Some(root) = self.layout_root.as_mut() else { return };
        Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, root);
        if let Some(dom) = self.dom_val.as_ref() {
            self.js_runtime.page_width = self.page_width;
            self.js_runtime.move_geometry(root, dom, &self.resolved_styles_cache);
        }
        self.render_cached_geometry();
    }

    pub(crate) fn current_scroll_offsets_for_node(&self, node_id: usize) -> (i32, i32) {
        self.scroll_offsets
            .iter()
            .find(|(id, _, _)| *id == node_id)
            .map(|(_, top, left)| (*top, *left))
            .unwrap_or((0, 0))
    }

    fn node_uses_smooth_scroll(&self, node_id: usize) -> bool {
        self.resolved_styles_cache
            .get(node_id)
            .map(|style| style.scroll_behavior == style::ScrollBehaviorVal::Smooth)
            .unwrap_or(false)
    }

    pub(crate) fn set_scroll_offsets_for_node(&mut self, node_id: usize, top: i32, left: i32) {
        let (top, left) = (top.max(0), left.max(0));
        if self.current_scroll_offsets_for_node(node_id) == (top, left) {
            return;
        }
        self.js_runtime.record_scroll(node_id, top, left);
        if let Some(entry) = self
            .scroll_offsets
            .iter_mut()
            .find(|(id, _, _)| *id == node_id)
        {
            entry.1 = top.max(0);
            entry.2 = left.max(0);
        } else {
            self.scroll_offsets.push((node_id, top.max(0), left.max(0)));
        }
    }

    fn cancel_smooth_scroll(&mut self, node_id: usize) {
        self.smooth_scrolls
            .retain(|scroll| scroll.node_id != node_id);
    }

    fn start_or_update_smooth_scroll(&mut self, node_id: usize, target_top: i32, target_left: i32) {
        let (start_top, start_left) = self.current_scroll_offsets_for_node(node_id);
        if let Some(existing) = self
            .smooth_scrolls
            .iter_mut()
            .find(|scroll| scroll.node_id == node_id)
        {
            existing.start_top = start_top;
            existing.start_left = start_left;
            existing.target_top = target_top.max(0);
            existing.target_left = target_left.max(0);
            existing.elapsed_ms = 0;
            return;
        }
        self.smooth_scrolls.push(PendingSmoothScroll {
            node_id,
            start_top,
            start_left,
            target_top: target_top.max(0),
            target_left: target_left.max(0),
            elapsed_ms: 0,
            duration_ms: 220,
        });
    }

    /// Extract scroll offset mutations from the pending mutation list and merge
    /// them into `self.scroll_offsets`, optionally scheduling smooth scrolling.
    /// Comes after `apply_mutations`, so that new elements have their number.
    pub(crate) fn extract_scroll_offsets(&mut self, dom: &dom::Dom, mutations: &[js::DomMutation]) {
        #[derive(Clone, Copy)]
        struct ScrollRequest {
            node_id: i64,
            top: Option<i32>,
            left: Option<i32>,
            smooth: Option<bool>,
        }

        let mut requests: Vec<ScrollRequest> = Vec::new();
        for m in mutations {
            match m {
                js::DomMutation::SetScrollTop {
                    node_id,
                    value,
                    smooth,
                } => {
                    if let Some(req) = requests.iter_mut().find(|req| req.node_id == *node_id) {
                        req.top = Some(*value);
                        if smooth.is_some() {
                            req.smooth = *smooth;
                        }
                    } else {
                        requests.push(ScrollRequest {
                            node_id: *node_id,
                            top: Some(*value),
                            left: None,
                            smooth: *smooth,
                        });
                    }
                }
                js::DomMutation::SetScrollLeft {
                    node_id,
                    value,
                    smooth,
                } => {
                    if let Some(req) = requests.iter_mut().find(|req| req.node_id == *node_id) {
                        req.left = Some(*value);
                        if smooth.is_some() {
                            req.smooth = *smooth;
                        }
                    } else {
                        requests.push(ScrollRequest {
                            node_id: *node_id,
                            top: None,
                            left: Some(*value),
                            smooth: *smooth,
                        });
                    }
                }
                _ => {}
            }
        }

        for req in requests {
            let Some(node) = self.js_runtime.resolve_style_node(req.node_id) else { continue };
            // The page scrolls in its view, not as a box of its own.
            if node < dom.nodes.len() && matches!(dom.tag(node), Some(dom::Tag::Html | dom::Tag::Body)) {
                self.page_scroll_request = req.top.or(self.page_scroll_request);
                continue;
            }
            let (current_top, current_left) = self.current_scroll_offsets_for_node(node);
            let target_top = req.top.unwrap_or(current_top).max(0);
            let target_left = req.left.unwrap_or(current_left).max(0);
            let use_smooth = req
                .smooth
                .unwrap_or_else(|| self.node_uses_smooth_scroll(node));
            if use_smooth && (target_top != current_top || target_left != current_left) {
                self.start_or_update_smooth_scroll(node, target_top, target_left);
            } else {
                self.cancel_smooth_scroll(node);
                self.set_scroll_offsets_for_node(node, target_top, target_left);
            }
        }
    }

    /// Contents that became shorter cannot stay scrolled as far as before.
    pub(crate) fn limit_scroll_offsets(&mut self, root: &layout::LayoutBox) {
        let beyond: Vec<_> = self.scroll_offsets.iter().filter(|(_, top, _)| *top > 0).filter_map(|&(id, top, left)| {
            let limit = overflow_box(root, id)?.scroll_limit();
            (top > limit).then_some((id, limit, left))
        }).collect();
        for (id, top, left) in beyond {
            self.set_scroll_offsets_for_node(id, top, left);
        }
    }

    /// Recursively apply stored scroll offsets to LayoutBoxes that match node IDs.
    pub(crate) fn apply_scroll_offsets_to_layout(offsets: &[(usize, i32, i32)], root: &mut layout::LayoutBox) {
        let offset = |bx: &layout::LayoutBox| {
            let id = bx.node_id.filter(|_| bx.overflow_hidden)?;
            offsets.iter().find(|(node, _, _)| *node == id).map(|&(_, top, left)| (top, left))
        };
        layout::change(root, |bx| offset(bx).is_some_and(|offset| offset != (bx.scroll_top, bx.scroll_left)), |bx| {
            if let Some((top, left)) = offset(bx) {
                (bx.scroll_top, bx.scroll_left) = (top, left);
            }
        });
    }

    pub(crate) fn advance_smooth_scrolls(&mut self, delta_ms: u64) -> bool {
        if self.smooth_scrolls.is_empty() {
            return false;
        }

        let step_ms = delta_ms.min(u32::MAX as u64) as u32;
        let mut changed = false;
        let mut updates: Vec<(usize, i32, i32)> = Vec::new();
        for idx in (0..self.smooth_scrolls.len()).rev() {
            let scroll = &mut self.smooth_scrolls[idx];
            scroll.elapsed_ms = scroll.elapsed_ms.saturating_add(step_ms);
            let duration = scroll.duration_ms.max(1);
            let t =
                (scroll.elapsed_ms.min(duration) as i32 * 10000 / duration as i32).clamp(0, 10000);
            let eased = style::apply_timing(style::TimingFunction::EaseInOut, t);
            let top = scroll.start_top
                + (((scroll.target_top - scroll.start_top) as i64 * eased as i64) / 10000) as i32;
            let left = scroll.start_left
                + (((scroll.target_left - scroll.start_left) as i64 * eased as i64) / 10000) as i32;
            updates.push((scroll.node_id, top, left));
            changed = true;
            if scroll.elapsed_ms >= duration {
                updates.push((scroll.node_id, scroll.target_top, scroll.target_left));
                self.smooth_scrolls.swap_remove(idx);
            }
        }

        if changed {
            for (node_id, top, left) in updates {
                self.set_scroll_offsets_for_node(node_id, top, left);
            }
            self.refresh_overflow_positions();
        }
        changed
    }
}
