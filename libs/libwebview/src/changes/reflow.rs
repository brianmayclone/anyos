//! Laying out only the parts of a page around a change.
use super::*;

impl WebView {
    fn mutation_target_node_id(mutation: &js::DomMutation) -> Option<usize> {
        match mutation {
            js::DomMutation::SetAttribute { node_id, .. }
            | js::DomMutation::RemoveAttribute { node_id, .. }
            | js::DomMutation::SetTextContent { node_id, .. }
            | js::DomMutation::SetInnerHTML { node_id, .. }
            | js::DomMutation::SetOuterHTML { node_id, .. }
            | js::DomMutation::SetStyleProperty { node_id, .. }
            | js::DomMutation::RemoveNode { node_id } => usize::try_from(*node_id).ok(),
            js::DomMutation::SetScrollTop { node_id, .. }
            | js::DomMutation::SetScrollLeft { node_id, .. } => usize::try_from(*node_id).ok(),
            _ => None,
        }
    }

    fn mutation_allows_incremental_layout(mutation: &js::DomMutation) -> bool {
        matches!(
            mutation,
            js::DomMutation::SetAttribute { .. }
                | js::DomMutation::RemoveAttribute { .. }
                | js::DomMutation::SetTextContent { .. }
                | js::DomMutation::SetStyleProperty { .. }
                | js::DomMutation::SetInnerHTML { .. }
                | js::DomMutation::SetOuterHTML { .. }
                | js::DomMutation::RemoveNode { .. }
        )
    }

    fn mutation_requires_parent_rebuild(mutation: &js::DomMutation) -> bool {
        matches!(
            mutation,
            js::DomMutation::SetInnerHTML { .. }
            | js::DomMutation::SetOuterHTML { .. }
            | js::DomMutation::RemoveNode { .. }
        )
    }

    fn node_supports_incremental_layout(style: &style::ComputedStyle) -> bool {
        style.float == FloatVal::None
            && !matches!(style.position, Position::Absolute | Position::Fixed)
            && matches!(
                style.display,
                Display::Block
                    | Display::FlowRoot
                    | Display::Flex
                    | Display::InlineFlex
                    | Display::Grid
                    | Display::InlineGrid
                    | Display::ListItem
            )
    }

    fn nearest_incremental_reflow_candidate(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        node_id: usize,
    ) -> Option<(usize, usize)> {
        if node_id >= dom.nodes.len() {
            return None;
        }
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if id < styles.len() && Self::node_supports_incremental_layout(&styles[id]) {
                let parent = dom.nodes.get(id).and_then(|n| n.parent)?;
                if Self::parent_supports_incremental_child_reflow(dom, styles, parent) {
                    return Some((id, parent));
                }
            }
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
        None
    }

    pub(crate) fn build_incremental_relayout_plan(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        mutations: &[js::DomMutation],
    ) -> Option<IncrementalRelayoutPlan> {
        // Every target looks at all children of its parent. After many
        // changes a pass over the page, which keeps what is unchanged, is
        // cheaper. Boxes in a shadow tree do not follow the document's order.
        if mutations.len() > 64 || (0..dom.nodes.len()).any(|id| dom.is_shadow_root(id)) {
            return None;
        }
        let mut single_target = None;
        let mut single_parent = None;
        let mut target_nodes = Vec::new();
        let mut rebuild_parent_children = false;

        for mutation in mutations {
            if !Self::mutation_allows_incremental_layout(mutation) {
                return None;
            }
            let node_id = Self::mutation_target_node_id(mutation)?;
            let (candidate, parent) =
                Self::nearest_incremental_reflow_candidate(dom, styles, node_id)?;
            match (single_target, single_parent) {
                (Some(existing_target), Some(existing_parent))
                    if existing_target != candidate || existing_parent != parent =>
                {
                    if existing_parent != parent {
                        return None;
                    }
                }
                (None, None) => {
                    single_target = Some(candidate);
                    single_parent = Some(parent);
                }
                _ => {}
            }
            if !target_nodes.contains(&candidate) {
                target_nodes.push(candidate);
            }
            if Self::mutation_requires_parent_rebuild(mutation) {
                rebuild_parent_children = true;
            }
        }

        let parent_node = single_parent?;
        // A local rebuild places children inside an already positioned
        // parent. The first block can move the body itself by collapsing
        // its margin, and only the normal flow pass knows whether to drop
        // a UA margin in quirks mode. A structural rebuild visits it too.
        if dom.tag(parent_node) == Some(dom::Tag::Body) {
            let first = dom.get(parent_node).children.iter()
                .find(|&&child| styles[child].display != Display::None);
            if rebuild_parent_children || first.is_some_and(|id| target_nodes.contains(id)) {
                return None;
            }
        }

        Some(IncrementalRelayoutPlan {
            parent_node,
            target_nodes,
            rebuild_parent_children,
        })
    }

    fn parent_supports_incremental_child_reflow(
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        parent_node: usize,
    ) -> bool {
        if parent_node >= styles.len() {
            return false;
        }
        let parent_style = &styles[parent_node];
        if !matches!(
            parent_style.display,
            Display::Block | Display::FlowRoot | Display::ListItem
        ) {
            return false;
        }
        dom.get(parent_node).children.iter().all(|&child| {
            if child >= styles.len() {
                return false;
            }
            let st = &styles[child];
            st.display == Display::None
                || (Self::node_supports_incremental_layout(st) && st.display != Display::Contents)
        })
    }

    // A block rebuild only knows the parent dimensions. Fixed descendants
    // need the viewport alignment pass from a page layout, even when their
    // wrapper is in flow. Inspect the new boxes since a mutation may have
    // just inserted the overlay and subtree flags have not been computed yet.
    fn needs_viewport_alignment(bx: &LayoutBox) -> bool {
        bx.is_fixed || bx.children.iter().any(Self::needs_viewport_alignment)
    }

    // The local reflow path assumes the previous layout child participates
    // in block flow and the structural rebuild only iterates DOM children.
    // Generated boxes break both assumptions. Let the normal block pass
    // position them, even if a class change just removed the pseudo style.
    fn needs_generated_child_layout(
        parent: &LayoutBox,
        id: usize,
        pseudo: &style::PseudoStyles,
    ) -> bool {
        pseudo.before.get(id).is_some_and(Option::is_some)
            || pseudo.after.get(id).is_some_and(Option::is_some)
            || parent.children.iter().any(|b| b.is_out_of_flow || b.is_fixed)
    }

    fn reflow_target_child_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
        target_node: usize,
    ) -> bool {
        if Self::needs_generated_child_layout(parent_box, parent_node, pseudo_styles)
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let Some(target_index) = parent_box
            .children
            .iter()
            .position(|child| child.node_id == Some(target_node))
        else {
            return false;
        };

        let content_width = parent_box.width
            - parent_box.padding.left
            - parent_box.padding.right
            - parent_box.border_left_width
            - parent_box.border_right_width;
        if content_width <= 0 {
            return false;
        }

        let old_child = &parent_box.children[target_index];
        let old_flow_extent = old_child.y + old_child.height + old_child.margin.bottom;
        let mut new_child = layout::block::build_block(
            dom,
            styles,
            pseudo_styles,
            target_node,
            content_width,
            &self.images,
            self.page_width,
            parent_box.height,
        );
        if Self::needs_viewport_alignment(&new_child) {
            return false;
        }
        if !self.scroll_offsets.is_empty() {
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut new_child);
        }

        let parent_style = &styles[parent_node];
        let base_x = parent_box.border_left_width + parent_box.padding.left;
        new_child.x = base_x + new_child.margin.left;
        let total_child_w = new_child.width + new_child.margin.left + new_child.margin.right;
        if parent_style.text_align == TextAlignVal::Center {
            if total_child_w < content_width {
                new_child.x = base_x + (content_width - total_child_w) / 2;
            }
        } else if parent_style.text_align == TextAlignVal::Right {
            if total_child_w < content_width {
                new_child.x = base_x + content_width - total_child_w;
            }
        }

        new_child.y = if target_index == 0 {
            parent_box.border_top_width + parent_box.padding.top + new_child.margin.top
        } else {
            let prev = &parent_box.children[target_index - 1];
            let collapsed = core::cmp::max(prev.margin.bottom, new_child.margin.top);
            prev.y + prev.height + collapsed
        };

        let new_flow_extent = new_child.y + new_child.height + new_child.margin.bottom;
        let delta = new_flow_extent - old_flow_extent;
        parent_box.children[target_index] = new_child;

        if delta != 0 {
            for sibling in parent_box.children.iter_mut().skip(target_index + 1) {
                if sibling.is_fixed || sibling.is_out_of_flow {
                    continue;
                }
                sibling.y += delta;
            }
            parent_box.height = (parent_box.height + delta).max(1);
        }

        true
    }

    fn reflow_target_children_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
        target_nodes: &[usize],
    ) -> bool {
        if target_nodes.is_empty()
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let mut targets: Vec<(usize, usize)> = Vec::new();
        for &target_node in target_nodes {
            let Some(index) = parent_box
                .children
                .iter()
                .position(|child| child.node_id == Some(target_node))
            else {
                return false;
            };
            targets.push((index, target_node));
        }
        targets.sort_by_key(|(index, _)| *index);

        let mut changed = false;
        for (_, target_node) in targets {
            if self.reflow_target_child_in_parent(
                dom,
                styles,
                pseudo_styles,
                parent_box,
                parent_node,
                target_node,
            ) {
                changed = true;
            } else {
                return false;
            }
        }
        changed
    }

    fn relayout_child_box_in_parent(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &LayoutBox,
        parent_node: usize,
        child_node: usize,
        prev_sibling: Option<&LayoutBox>,
    ) -> Option<LayoutBox> {
        if child_node >= styles.len() {
            return None;
        }
        let child_style = &styles[child_node];
        if matches!(child_style.display, Display::None | Display::Contents) {
            return None;
        }

        let content_width = parent_box.width
            - parent_box.padding.left
            - parent_box.padding.right
            - parent_box.border_left_width
            - parent_box.border_right_width;
        if content_width <= 0 {
            return None;
        }

        let mut child = layout::block::build_block(
            dom,
            styles,
            pseudo_styles,
            child_node,
            content_width,
            &self.images,
            self.page_width,
            parent_box.height,
        );
        if !self.scroll_offsets.is_empty() {
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut child);
        }

        let parent_style = &styles[parent_node];
        let base_x = parent_box.border_left_width + parent_box.padding.left;
        child.x = base_x + child.margin.left;
        let total_child_w = child.width + child.margin.left + child.margin.right;
        if parent_style.text_align == TextAlignVal::Center {
            if total_child_w < content_width {
                child.x = base_x + (content_width - total_child_w) / 2;
            }
        } else if parent_style.text_align == TextAlignVal::Right {
            if total_child_w < content_width {
                child.x = base_x + content_width - total_child_w;
            }
        }

        child.y = if let Some(prev) = prev_sibling {
            let collapsed = core::cmp::max(prev.margin.bottom, child.margin.top);
            prev.y + prev.height + collapsed
        } else {
            parent_box.border_top_width + parent_box.padding.top + child.margin.top
        };

        Some(child)
    }

    fn rebuild_parent_children_in_place(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        parent_box: &mut LayoutBox,
        parent_node: usize,
    ) -> bool {
        if Self::needs_generated_child_layout(parent_box, parent_node, pseudo_styles)
            || !Self::parent_supports_incremental_child_reflow(dom, styles, parent_node)
        {
            return false;
        }

        let old_children_bottom = parent_box
            .children
            .last()
            .map(|child| child.y + child.height + child.margin.bottom)
            .unwrap_or(parent_box.border_top_width + parent_box.padding.top);
        let min_tail = parent_box.border_bottom_width + parent_box.padding.bottom;
        let noncontent_tail = (parent_box.height - old_children_bottom).max(min_tail);

        let mut new_children = Vec::new();
        for &child_node in &dom.get(parent_node).children {
            let prev = new_children.last();
            if let Some(child) = self.relayout_child_box_in_parent(
                dom,
                styles,
                pseudo_styles,
                parent_box,
                parent_node,
                child_node,
                prev,
            ) {
                if Self::needs_viewport_alignment(&child) {
                    return false;
                }
                new_children.push(child);
            }
        }

        let new_children_bottom = new_children
            .last()
            .map(|child| child.y + child.height + child.margin.bottom)
            .unwrap_or(parent_box.border_top_width + parent_box.padding.top);
        parent_box.children = new_children.into();
        parent_box.height = (new_children_bottom + noncontent_tail).max(1);
        true
    }

    fn apply_incremental_layout_for_node_in_box(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        bx: &mut LayoutBox,
        target_node: usize,
    ) -> bool {
        let target_parent = dom.nodes.get(target_node).and_then(|n| n.parent);
        if let Some(parent_node) = target_parent {
            if bx.node_id == Some(parent_node)
                && self.reflow_target_child_in_parent(
                    dom,
                    styles,
                    pseudo_styles,
                    bx,
                    parent_node,
                    target_node,
                )
            {
                return true;
            }
        }

        for child in &mut bx.children {
            if self.apply_incremental_layout_for_node_in_box(
                dom,
                styles,
                pseudo_styles,
                child,
                target_node,
            ) {
                return true;
            }
        }
        false
    }

    fn apply_incremental_layout_for_targets_in_box(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        bx: &mut LayoutBox,
        parent_node: usize,
        target_nodes: &[usize],
        rebuild_parent_children: bool,
    ) -> bool {
        if bx.node_id == Some(parent_node) {
            if rebuild_parent_children
                && self.rebuild_parent_children_in_place(
                    dom,
                    styles,
                    pseudo_styles,
                    bx,
                    parent_node,
                )
            {
                return true;
            }
            if self.reflow_target_children_in_parent(
                dom,
                styles,
                pseudo_styles,
                bx,
                parent_node,
                target_nodes,
            ) {
                return true;
            }
        }

        for child in &mut bx.children {
            if self.apply_incremental_layout_for_targets_in_box(
                dom,
                styles,
                pseudo_styles,
                child,
                parent_node,
                target_nodes,
                rebuild_parent_children,
            ) {
                return true;
            }
        }
        false
    }

    pub(crate) fn apply_incremental_layout_for_node(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        target_node: usize,
    ) -> bool {
        let Some(mut root) = self.layout_root.take() else {
            return false;
        };

        if !self.apply_incremental_layout_for_node_in_box(
            dom,
            styles,
            pseudo_styles,
            &mut root,
            target_node,
        ) {
            self.layout_root = Some(root);
            return false;
        }

        layout::compute_subtree_bottom(&mut root, None);
        let height = document_height(dom, styles, &root, self.viewport_height);
        if self.available_page_width(dom, styles, height) != self.page_width {
            // A gutter change invalidates every line, not just this subtree.
            self.layout_root = Some(root);
            return false;
        }
        self.paint_width = document_paint_width(dom, styles, &root, self.page_width);
        self.total_height_val = normalize_document_height(height, self.viewport_height);
        self.layout_root = Some(root);
        self.refresh_render_surface_for_layout(dom, styles);
        true
    }

    pub(crate) fn apply_incremental_relayout_plan(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo_styles: &style::PseudoStyles,
        plan: &IncrementalRelayoutPlan,
    ) -> bool {
        let Some(mut root) = self.layout_root.take() else {
            return false;
        };

        if !self.apply_incremental_layout_for_targets_in_box(
            dom,
            styles,
            pseudo_styles,
            &mut root,
            plan.parent_node,
            &plan.target_nodes,
            plan.rebuild_parent_children,
        ) {
            self.layout_root = Some(root);
            return false;
        }

        layout::compute_subtree_bottom(&mut root, None);
        let height = document_height(dom, styles, &root, self.viewport_height);
        if self.available_page_width(dom, styles, height) != self.page_width {
            // A gutter change invalidates every line, not just this subtree.
            self.layout_root = Some(root);
            return false;
        }
        self.paint_width = document_paint_width(dom, styles, &root, self.page_width);
        self.total_height_val = normalize_document_height(height, self.viewport_height);
        self.layout_root = Some(root);
        self.refresh_render_surface_for_layout(dom, styles);
        true
    }

    pub(crate) fn refresh_render_surface_for_layout(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
    ) {
        let bg_color = resolve_root_background_color(dom, styles, self.base_background);
        if !self.headless {
            self.color_page(bg_color);
        }
        self.bg_color_cached = bg_color;
        let doc_w = self.paint_width.max(1) as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        if !self.headless {
            self.content_view.set_size(doc_w, doc_h);
        }

        let Some(root) = self.layout_root.as_ref() else {
            return;
        };

        // A local subtree replacement may have moved following siblings.
        let mut altered = self.altered_nodes();
        // Only animations put other values on top of the cached ones.
        let known = self.since_cascade().filter(|_| {
            !altered.is_empty() || core::ptr::eq(styles, self.resolved_styles_cache.as_slice())
        });
        altered.extend_from_slice(known.unwrap_or_default());
        let basis = js::StyleBasis::new(&self.style_reuse, known.is_some(), altered);
        self.js_runtime.page_width = self.page_width;
        self.js_runtime.update_geometry(root, dom, styles, basis, self.style_reuse.variables(), &self.resolved_pseudo_styles, self.prepared_stylesheets.clone());

        #[cfg(feature = "host")]
        if libjs::debug_flag!("SURF_DEBUG_RENDER_REFRESH") {
            eprintln!(
                "[libwebview] refresh render surface: doc={}x{} root_h={}",
                doc_w, doc_h, root.height
            );
        }

        self.render_cached_geometry();
    }

    pub(crate) fn render_cached_geometry(&mut self) {
        let Some(root) = self.layout_root.as_ref() else { return };
        let doc_w = self.paint_width.max(1) as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        let bg_color = self.bg_color_cached;
        // Cached-style relayouts can change geometry, so a paint-only refresh
        // would reuse a stale display list and stale tile commands. Rebuild the
        // render surface from the new layout tree instead, around the user's
        // current scroll position (this path only runs for re-layouts).
        let max_scroll = (doc_h as i32).saturating_sub(self.viewport_height as i32).max(0);
        let render_scroll_y = self.scroll_state_y().clamp(0, max_scroll);
        self.shown_scroll_y = render_scroll_y;
        self.js_runtime.set_stuck(root.follow_view(render_scroll_y, self.viewport_height as i32).stuck);
        self.renderer.clear();
        self.pending_tiles = self.renderer.render(
            root,
            &self.content_view,
            &self.images,
            doc_w,
            doc_h,
            self.viewport_height,
            render_scroll_y,
            bg_color,
            self.link_cb,
            self.link_cb_ud,
            self.submit_cb,
            self.submit_cb_ud,
            true,
        );
        self.last_render_scroll_y = render_scroll_y;
    }
}
