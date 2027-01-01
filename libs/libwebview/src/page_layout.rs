//! Styles and layout of the whole page.
use super::*;

impl WebView {
    fn resolved_style_cache_matches_dom(&self, dom: &dom::Dom) -> bool {
        self.resolved_styles_cache.len() == dom.nodes.len()
            && self.resolved_pseudo_styles.before.len() == dom.nodes.len()
            && self.resolved_pseudo_styles.after.len() == dom.nodes.len()
            && self.resolved_styles_viewport_width == self.viewport_width
            && self.resolved_styles_viewport_height == self.viewport_height
            && self.resolved_selector_state == self.selector_state
            && !self.style_reuse.misses_fonts()
    }

    pub(crate) fn can_reuse_cached_styles_for_full_relayout(&self, dom: &dom::Dom) -> bool {
        !self.inline_sheets_dirty
            && !self.keyframes_dirty
            && self.resolved_style_cache_matches_dom(dom)
    }

    fn update_resolved_style_cache(
        &mut self,
        styles: &Arc<Vec<style::ComputedStyle>>,
        pseudo_styles: &style::PseudoStyles,
        old_images: Option<Vec<(usize, String)>>,
    ) {
        if self.image_usage_cache_valid
            && !old_images.is_some_and(|old| {
                old.iter().map(|(id, url)| (*id, url.as_str())).eq(Self::generated_image_sources(styles, pseudo_styles))
            })
        {
            self.invalidate_image_usage_cache();
        }
        self.resolved_styles_cache = Arc::clone(styles);
        self.set_directly = None;
        self.resolved_pseudo_styles.clone_from(pseudo_styles);
        self.resolved_styles_viewport_width = self.viewport_width;
        self.resolved_styles_viewport_height = self.viewport_height;
        self.resolved_selector_state = self.selector_state;
    }

    fn rebuild_keyframes_if_dirty(&mut self) {
        if !self.keyframes_dirty {
            return;
        }
        self.keyframes = self.ordered_sheets(self.viewport_width, self.viewport_height as i32)
            .into_iter().flat_map(|sheet| sheet.keyframes.iter().cloned()).collect();
        self.keyframes_dirty = false;
    }

    /// Nodes with values that `apply_animation_overrides_to_styles` sets.
    pub(crate) fn altered_nodes(&self) -> Vec<usize> {
        let completed = self.js_runtime.completed_animations.iter().map(|(node, _, _)| *node);
        completed.chain(self.anim_overrides.iter().chain(&self.running_values).map(|(node, _)| *node))
            .chain(self.animated_styles.passed.iter().copied()).collect()
    }

    /// The cached styles get other values for these nodes, call before.
    pub(crate) fn note_direct(&mut self, nodes: impl Iterator<Item = usize>) {
        if self.style_reuse.holds(&self.resolved_styles_cache) {
            self.set_directly = Some((self.style_reuse.last_pass().0, Vec::new()));
        }
        if let Some((_, known)) = &mut self.set_directly {
            for node in nodes {
                if !known.contains(&node) {
                    known.push(node);
                }
            }
        }
    }

    /// Where the cached styles differ from those of the last cascade, None if
    /// that is not known.
    pub(crate) fn since_cascade(&self) -> Option<&[usize]> {
        if self.style_reuse.holds(&self.resolved_styles_cache) {
            return Some(&[]);
        }
        let (pass, nodes) = self.set_directly.as_ref()?;
        (*pass == self.style_reuse.last_pass().0).then_some(nodes)
    }

    fn apply_animation_overrides_to_styles(
        &mut self,
        d: &dom::Dom,
        styles: &mut Arc<Vec<style::ComputedStyle>>,
        generated: &mut style::PseudoStyles,
    ) {
        self.running_values = if self.anim_overrides.is_empty() {
            self.js_runtime.running_values(&self.keyframes, &self.resolved_styles_cache)
        } else {
            Vec::new()
        };
        let held = self.js_runtime.completed_animations.iter().map(|(id, _, ds)| (*id, ds));
        self.svg_motion.update(d, held.chain(self.anim_overrides.iter().chain(&self.running_values).map(|(id, ds)| (*id, ds))));
        if self.anim_overrides.is_empty() && self.running_values.is_empty()
            && self.js_runtime.completed_animations.is_empty()
        {
            self.animated_styles = Default::default();
            return;
        }
        let pass = if self.style_reuse.holds(styles) { self.style_reuse.last_pass().0 } else { 0 };
        let mut kept = core::mem::take(&mut self.animated_styles);
        kept.follow(styles, pass, self.style_reuse.last_pass().1);
        kept.altered = self.altered_nodes();
        #[cfg(test)]
        assert!(kept.styles == *styles, "kept styles differ from the cascade");
        self.apply_overrides(d, Arc::make_mut(&mut kept.styles).as_mut_slice(), &mut kept.passed);
        kept.pass_to_generated(generated);
        *styles = Arc::clone(&kept.styles);
        self.animated_styles = kept;
    }

    fn apply_overrides(&self, d: &dom::Dom, styles: &mut [style::ComputedStyle], passed: &mut Vec<usize>) {
        let root_fs = if !styles.is_empty() {
            styles[0].font_size
        } else {
            style::FontSize::MEDIUM
        };
        let completed = self.js_runtime.completed_animations.iter()
            .map(|(node, _, declarations)| (node, declarations));
        for (node_id, decls) in completed.chain(self.anim_overrides.iter().chain(&self.running_values).map(|(id, ds)| (id, ds))) {
            if *node_id < styles.len() {
                let parent_style = d
                    .nodes
                    .get(*node_id)
                    .and_then(|n| n.parent)
                    .and_then(|pid| styles.get(pid))
                    .cloned();
                let parent_fs = {
                    let pid = d.nodes.get(*node_id).and_then(|n| n.parent).unwrap_or(0);
                    if pid < styles.len() {
                        styles[pid].font_size
                    } else {
                        root_fs
                    }
                };
                let before = animated_styles::Inherited::of(&styles[*node_id]);
                for decl in decls {
                    style::apply_declaration(
                        &mut styles[*node_id],
                        decl,
                        parent_style.as_ref(),
                        parent_fs,
                        root_fs,
                    );
                }
                styles[*node_id].finish_borders();
                before.pass_on(d, *node_id, styles, passed);
            }
        }
    }

    pub(crate) fn do_layout_and_render_with_cached_styles(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.lay_out_with_cached_styles(d, incremental_mutations);
        if self.containers_differ(0) {
            self.do_layout_and_render(d, None);
        }
    }

    fn lay_out_with_cached_styles(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.layouts += 1;
        let anchors = self.note_anchors(d);
        self.lay_out_again(d, incremental_mutations);
        self.hold_anchors(d, anchors);
    }

    fn lay_out_again(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.js_runtime.withdraw_seed();
        activate_fonts(ActiveFonts {
            page: self.web_fonts.clone(),
            system: self.system_fonts.clone(),
        });
        if !self.resolved_style_cache_matches_dom(d) {
            self.lay_out_rounds(d, incremental_mutations, true);
            return;
        }

        if let Some(mutations) = incremental_mutations {
            let has_style_mutations = mutations
                .iter()
                .any(|m| matches!(m, js::DomMutation::SetStyleProperty { .. }));

            if !has_style_mutations {
                if let Some(plan) =
                    Self::build_incremental_relayout_plan(d, &self.resolved_styles_cache, mutations)
                {
                    let mut styles = self.resolved_styles_cache.clone();
                    let mut pseudo_styles = self.resolved_pseudo_styles.clone();
                    self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);
                    if plan.target_nodes.len() == 1 {
                        let target_node = plan.target_nodes[0];
                        if self.apply_incremental_layout_for_node(
                            d,
                            &styles,
                            &pseudo_styles,
                            target_node,
                        ) {
                            debug_surf!(
                                "[webview] incremental relayout reused cached styles for subtree {}",
                                target_node
                            );
                            return;
                        }
                    } else if self.apply_incremental_relayout_plan(
                        d,
                        &styles,
                        &pseudo_styles,
                        &plan,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused cached styles for parent {} ({} children, rebuild={})",
                            plan.parent_node,
                            plan.target_nodes.len(),
                            plan.rebuild_parent_children
                        );
                        return;
                    }
                }
            } else {
                let direct = Self::directly_set(mutations);
                let mut styles = self.resolved_styles_cache.clone();
                let mut pseudo_styles = self.resolved_pseudo_styles.clone();
                Self::apply_style_mutations_to_cached_styles(d, Arc::make_mut(&mut styles).as_mut_slice(), mutations);
                if let Some(plan) = Self::build_incremental_relayout_plan(d, &styles, mutations) {
                    // First, because the new layout already refreshes the
                    // values that scripts ask for.
                    self.note_direct(direct.into_iter());
                    self.resolved_styles_cache = styles.clone();
                    let mut shown = styles;
                    self.apply_animation_overrides_to_styles(d, &mut shown, &mut pseudo_styles);
                    if plan.target_nodes.len() == 1 {
                        let target_node = plan.target_nodes[0];
                        if self.apply_incremental_layout_for_node(
                            d,
                            &shown,
                            &pseudo_styles,
                            target_node,
                        ) {
                            debug_surf!(
                                "[webview] incremental relayout reused cached styles for subtree {} after local style update",
                                target_node
                            );
                            return;
                        }
                    } else if self.apply_incremental_relayout_plan(
                        d,
                        &shown,
                        &pseudo_styles,
                        &plan,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused cached styles for parent {} after local style update ({} children, rebuild={})",
                            plan.parent_node,
                            plan.target_nodes.len(),
                            plan.rebuild_parent_children
                        );
                        return;
                    }
                }
            }
        }

        let mut styles = self.resolved_styles_cache.clone();
        if let Some(mutations) = incremental_mutations {
            Self::apply_style_mutations_to_cached_styles(
                d,
                Arc::make_mut(&mut styles).as_mut_slice(),
                mutations,
            );
        }
        let mut pseudo_styles = self.resolved_pseudo_styles.clone();
        if let Some(mutations) = incremental_mutations {
            // Only values changed, no generated content.
            self.note_direct(Self::directly_set(mutations).into_iter());
            self.resolved_styles_cache = Arc::clone(&styles);
        }
        self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);

        self.layout_root = None;
        let layout_budget = self.layout_budget_for_document(d);
        let style_budget = self.style_budget_for_document(d);
        if style_budget.is_none() {
            let mut reuse = self.take_layout_reuse();
            // The styles of the last cascade, with values set by scripts.
            let (pass, _) = self.style_reuse.last_pass();
            let known = if self.since_cascade().is_some() { pass } else { 0 };
            let mut altered = self.altered_nodes();
            altered.extend_from_slice(self.since_cascade().unwrap_or_default());
            reuse.begin(d, &self.images, known, known, core::iter::empty(), altered,
                Self::generated_image_sources(&styles, &pseudo_styles));
            pseudo_styles.reuse.put(reuse);
        } else {
            self.layout_reuse = None;
        }
        let mut root = self.layout_page(
            d, &styles, &mut pseudo_styles, layout_budget, style_budget,
        );
        self.layout_reuse = pseudo_styles.reuse.take().map(|reuse| Arc::new(*reuse));
        if !self.scroll_offsets.is_empty() {
            if layout_budget.is_none() && style_budget.is_none() {
                self.limit_scroll_offsets(&root);
            }
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut root);
        }
        let raw_height = document_height(d, &styles, &root, self.viewport_height);
        self.total_height_val = normalize_document_height(raw_height, self.viewport_height);
        self.layout_root = Some(root);
        self.deferred_full_layout_pending = Self::budgeted_layout_still_truncated(
            raw_height,
            layout_budget,
            style_budget,
            d.nodes.len(),
        );
        if !self.deferred_full_layout_pending {
            self.clear_deferred_layout_state();
        }
        self.refresh_render_surface_for_layout(d, &styles);
    }

    /// Internal: collect stylesheets, resolve styles, layout, and render controls.
    pub(crate) fn do_layout_and_render(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
    ) {
        self.layout_document(d, incremental_mutations, true);
    }

    pub(crate) fn layout_document(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
    ) {
        self.layouts += 1;
        let anchors = self.note_anchors(d);
        self.lay_out_rounds(d, incremental_mutations, paint);
        self.hold_anchors(d, anchors);
    }

    fn lay_out_rounds(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
    ) {
        let shown = self.layout_root.is_some();
        let dom_only_first_render = self.dom_only_initial_render_pending
            && self.layout_root.is_none()
            && self.total_height_val == 0;
        // Rules can depend on sizes that only the layout tells. Each round
        // can change the sizes of containers inside others.
        let mut mutations = incremental_mutations;
        for round in 0..4 {
            if self.layout_round(d, mutations, paint, round, shown, dom_only_first_render) {
                break;
            }
            mutations = None;
        }
    }

    /// Width of a page scrollbar where this view has any.
    pub(crate) fn gutter(&self) -> i32 {
        if (!self.headless || self.scroll_gutter) && self.viewport_height > 4 { scroll_metrics::BAR_EXTENT as i32 } else { 0 }
    }

    /// Synchronous geometry reads require current styles and layout. The
    /// child document may perform many such reads before the next composite.
    pub(crate) fn available_page_width(&self, dom: &dom::Dom, styles: &[style::ComputedStyle], height: i32) -> i32 {
        let always = || viewport_style(dom, styles).is_some_and(|s| matches!(s.overflow_y, style::OverflowVal::Scroll));
        if self.gutter() > 0 && (height > self.viewport_height as i32 || always()) {
            (self.viewport_width - self.gutter()).max(1)
        } else {
            self.viewport_width.max(1)
        }
    }

    /// Keep window dimensions stable for resize checks and media queries.
    /// Reuse the last gutter on long pages. Only a change in vertical
    /// overflow requires a second layout, and neither pass paints here.
    fn layout_page(
        &mut self,
        dom: &dom::Dom,
        styles: &[style::ComputedStyle],
        pseudo: &mut style::PseudoStyles,
        layout_budget: Option<i32>,
        style_budget: Option<usize>,
    ) -> LayoutBox {
        let layout = |width, pseudo: &mut style::PseudoStyles| {
            layout::layout_with_budget(
                dom, styles, pseudo, width, self.viewport_height as i32,
                &self.images, layout_budget, style_budget,
            )
        };
        let mut root = layout(self.page_width, pseudo);
        let width = self.available_page_width(dom, styles, document_height(dom, styles, &root, self.viewport_height));
        if width != self.page_width {
            self.page_width = width;
            drop(root);
            root = layout(width, pseudo);
        }
        // Propagate the child root background to the whole frame canvas,
        // even if the body is shorter. Paint translucent colors only once.
        if let Some(canvas) = &mut self.renderer.frame_canvas {
            let color = core::mem::take(&mut root.bg_color);
            let alpha = color >> 24;
            let channel = |shift: u32| ((color >> shift & 255) * alpha + 127) / 255;
            *canvas = (alpha << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0);
        }
        self.paint_width = document_paint_width(dom, styles, &root, width);
        root
    }

    /// Whether the styles of this layout went by wrong sizes of containers.
    fn containers_differ(&mut self, round: u32) -> bool {
        let Some(root) = &self.layout_root else { return false };
        Arc::make_mut(&mut self.style_reuse).measure_containers(root) && round < 3
    }

    /// Returns false if the styles have to be computed again.
    fn layout_round(
        &mut self,
        d: &dom::Dom,
        incremental_mutations: Option<&[js::DomMutation]>,
        paint: bool,
        round: u32,
        had_existing_layout: bool,
        dom_only_first_render: bool,
    ) -> bool {
        activate_fonts(ActiveFonts {
            page: self.web_fonts.clone(),
            system: self.system_fonts.clone(),
        });
        debug_surf!(
            "[webview] do_layout_and_render: {} DOM nodes",
            d.nodes.len()
        );
        // Re-layouts of an already-shown document (progressive budget
        // upgrades, JS mutations, animations) must render around the user's
        // current scroll position. Rendering at 0 left the visible region
        // without any tiles — the whole viewport flashed white until the
        // scroll path slowly re-rasterized it.
        self.ensure_initial_progressive_budget(d);

        // ── Stylesheet pipeline — parse once, reuse on every relayout ────────────
        //
        // `self.default_sheet` is parsed once in `default_stylesheet()`.
        // `self.external_sheets` are parsed once each in `add_stylesheet()`.
        // Only inline `<style>` blocks are re-parsed here because they live in the
        // mutable DOM and may be altered by JS mutations; they are typically tiny.
        //
        // This eliminates the catastrophic O(images × CSS-bytes) re-parse cost
        // visible in logs as repeated 150 KB parses per image load.

        // Phase A: Parse inline <style> blocks — cached across relayouts.
        // Only re-parsed when dirty (new page via set_html, or JS mutations).
        // No script runs now. As the only owner, the cascade can change its
        // results in place.
        self.js_runtime.withdraw_seed();
        if self.inline_sheets_dirty {
            self.prime_inline_stylesheets_from_dom(d);
        }
        debug_surf!(
            "[webview] total stylesheets: {} (1 default + {} external + {} inline)",
            1 + self.external_sheets.len() + self.inline_sheets.len(),
            self.external_sheets.len(),
            self.inline_sheets.len()
        );

        // Phase B: Resolve styles using zero-copy references to pre-parsed sheets.
        let vw = self.viewport_width;
        let vh = if self.viewport_height > 0 {
            self.viewport_height as i32
        } else {
            self.viewport_width
        };
        debug_surf!("[webview] resolve_styles start ({} nodes)", d.nodes.len());
        let style_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let style_start = std::time::Instant::now();
        if self.prepared_stylesheets.is_none() {
            let mut known = core::mem::take(&mut self.sheet_cache);
            let prepared = style::PreparedStylesheets::prepare_for(
                &mut known, &self.ordered_sheets(vw, vh), vw, vh, crate::css::Medium::Screen, self.scale_percent,
            );
            self.sheet_cache = known;
            self.prepared_stylesheets = Some(Arc::new(prepared));
        }
        let shown = self.take_shown_styles();
        let prepared = self.prepared_stylesheets.as_ref().unwrap();
        // Styling only the start of a long page pays off for its first
        // picture. A second pass would repeat it without reusing anything.
        if self.deferred_full_layout_pending && self.layout_root.is_some() {
            self.deferred_style_node_budget = d.nodes.len();
        }
        let style_budget = self.style_budget_for_document(d);
        let old_images = self.image_usage_cache_valid
            .then(|| self.generated_image_urls().map(|(id, url)| (id, String::from(url))).collect::<Vec<_>>());
        // The cascade changes the previous styles in place if it is their
        // only owner. Otherwise it leaves them in `style_reuse`.
        if style_budget.is_none() && self.style_reuse.holds(&self.prev_styles) {
            self.prev_styles = Arc::default();
            self.resolved_styles_cache = Arc::default();
        }
        let (styles, mut pseudo_styles) = if let Some(node_budget) = style_budget {
            style::resolve_styles_prepared_budgeted_with_state(
                d,
                prepared,
                vw,
                vh,
                &mut self.inline_style_cache,
                node_budget,
                &self.selector_state,
            )
        } else {
            style::resolve_styles_reusing(
                d,
                prepared,
                vw,
                vh,
                &mut self.inline_style_cache,
                &self.selector_state,
                Arc::make_mut(&mut self.style_reuse),
            )
        };
        // The layout pass, transition history, and relayout cache all read
        // the same base cascade. Only mutation/animation overlays need a copy.
        let mut styles = Arc::new(styles);
        if style_budget.is_none() && self.prev_styles.is_empty() {
            self.prev_styles = self.style_reuse.previous();
        }
        if style_budget.is_none() {
            Arc::make_mut(&mut self.style_reuse).keep(&styles);
        } else {
            Arc::make_mut(&mut self.style_reuse).clear();
            self.layout_reuse = None;
        }
        let _style_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(style_start_ms);
        #[cfg(feature = "host")]
        let style_us = style_start.elapsed().as_micros();
        debug_surf!(
            "[webview] resolve_styles done: {} styles elapsed={}ms style_budget={}",
            styles.len(),
            _style_elapsed_ms,
            style_budget.unwrap_or(0)
        );

        // Collect @keyframes blocks from all stylesheets so the animation
        // tick loop can look them up by name.  Only rebuild when sheets change.
        self.rebuild_keyframes_if_dirty();

        // Register new @keyframe animations for nodes that request them.
        self.js_runtime.start_animations(d, &styles);

        // Detect CSS property changes and start transitions. Later rounds only
        // correct what was never seen.
        match self.style_reuse.replaced() {
            _ if round > 0 => {}
            Some(replaced) if style_budget.is_none() => {
                shown.start_transitions(&mut self.js_runtime, d, Some(replaced), &styles, &styles)
            }
            _ => shown.start_transitions(&mut self.js_runtime, d, None, &self.prev_styles, &styles),
        }
        // Save a snapshot of resolved styles *before* animation overrides
        // so transition detection compares the base styles next time.
        self.prev_styles = Arc::clone(&styles);

        // The first pass styles only the start of the page, whose numbers do
        // not depend on what follows.
        layout::counters::resolve(d, &styles, &mut pseudo_styles);

        // Keep the computed styles that were actually resolved, even for a
        // budgeted first pass. Unresolved slots are display:none placeholders,
        // so cache length by itself does not imply a complete cascade.
        self.update_resolved_style_cache(&styles, &pseudo_styles, old_images);

        // Cache the cascade before applying ephemeral animation values.
        // Subsequent frames can now reuse computed styles safely.
        self.apply_animation_overrides_to_styles(d, &mut styles, &mut pseudo_styles);

        #[cfg(feature = "debug_surf")]
        debug_surf!(
            "[webview]   RSP=0x{:X} heap=0x{:X}",
            debug_rsp(),
            debug_heap_pos()
        );

        let body_id = d.find_body().unwrap_or(0);
        if let Some(mutations) = incremental_mutations {
            if let Some(plan) = Self::build_incremental_relayout_plan(d, &styles, mutations) {
                if plan.target_nodes.len() == 1 {
                    let target_node = plan.target_nodes[0];
                    if self.apply_incremental_layout_for_node(
                        d,
                        &styles,
                        &pseudo_styles,
                        target_node,
                    ) {
                        debug_surf!(
                            "[webview] incremental relayout reused subtree {}",
                            target_node
                        );
                        return !self.containers_differ(round);
                    }
                } else if self.apply_incremental_relayout_plan(d, &styles, &pseudo_styles, &plan) {
                    debug_surf!(
                        "[webview] incremental relayout reused parent {} for {} children (rebuild={})",
                        plan.parent_node,
                        plan.target_nodes.len(),
                        plan.rebuild_parent_children
                    );
                    return !self.containers_differ(round);
                }
            }
        }

        // Drop old layout tree before allocating the new one — avoids holding
        // two full trees in memory simultaneously (can save several MB on complex pages).
        self.layout_root = None;

        // Layout.
        debug_surf!(
            "[webview] layout start (viewport_width={})",
            self.viewport_width
        );
        let layout_budget = self.layout_budget_for_document(d);
        let layout_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let layout_start = std::time::Instant::now();
        if style_budget.is_none() {
            let mut reuse = self.take_layout_reuse();
            let (pass, replaced) = self.style_reuse.last_pass();
            let previous = if replaced.is_some() { pass - 1 } else { 0 };
            let restyled = replaced.unwrap_or_default().iter().map(|(id, _)| *id);
            reuse.begin(d, &self.images, previous, pass, restyled, self.altered_nodes(),
                Self::generated_image_sources(&styles, &pseudo_styles));
            pseudo_styles.reuse.put(reuse);
        } else {
            self.layout_reuse = None;
        }
        let mut root = self.layout_page(
            d, &styles, &mut pseudo_styles, layout_budget, style_budget,
        );
        self.layout_reuse = pseudo_styles.reuse.take().map(|reuse| Arc::new(*reuse));
        if style_budget.is_none() && Arc::make_mut(&mut self.style_reuse).measure_containers(&root) && round < 3 {
            return false;
        }
        // Apply JS scroll offsets (element.scrollTop/scrollLeft) to layout boxes.
        if !self.scroll_offsets.is_empty() {
            if layout_budget.is_none() && style_budget.is_none() {
                self.limit_scroll_offsets(&root);
            }
            Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, &mut root);
        }
        let raw_height = document_height(d, &styles, &root, self.viewport_height);
        self.total_height_val = normalize_document_height(raw_height, self.viewport_height);
        self.deferred_full_layout_pending = Self::budgeted_layout_still_truncated(
            raw_height,
            layout_budget,
            style_budget,
            d.nodes.len(),
        );
        if !self.deferred_full_layout_pending {
            self.clear_deferred_layout_state();
        }
        let _layout_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(layout_start_ms);
        #[cfg(feature = "host")]
        let layout_us = layout_start.elapsed().as_micros();
        #[cfg(feature = "debug_surf")]
        {
            let box_count = count_layout_boxes(&root);
            debug_surf!(
                "[webview] layout done: {} boxes, height={} elapsed={}ms",
                box_count,
                self.total_height_val,
                _layout_elapsed_ms
            );
            debug_surf!(
                "[webview] deferred budgets: pending={} style_budget={} layout_budget={}px",
                self.deferred_full_layout_pending,
                self.deferred_style_node_budget,
                self.deferred_layout_budget_px
            );
            debug_surf!(
                "[webview]   RSP=0x{:X} heap=0x{:X}",
                debug_rsp(),
                debug_heap_pos()
            );
        }

        if !paint {
            debug_assert!(self.headless);
            self.bg_color_cached = resolve_root_background_color(d, &styles, self.base_background);
            let basis = js::StyleBasis::new(&self.style_reuse, style_budget.is_none(), self.altered_nodes());
            self.js_runtime.page_width = self.page_width;
            self.js_runtime.update_geometry(&root, d, &styles, basis, self.style_reuse.variables(), &pseudo_styles, self.prepared_stylesheets.clone());
            self.layout_root = Some(root);
            return true;
        }

        // Soft-clear: reset hit regions and mark form controls for GC.
        // Canvas and form controls persist across relayouts.
        self.renderer.clear();

        // Sync content view background to the propagated root/html background.
        let bg_color = resolve_root_background_color(d, &styles, self.base_background);
        if !self.headless {
            self.color_page(bg_color);
        }

        // Set content view height to document height.
        let doc_w = self.paint_width as u32;
        let doc_h = (self.total_height_val as u32).max(1);
        if !self.headless {
            self.content_view.set_size(doc_w, doc_h);
        }

        // Cache the resolved root background for scroll re-renders.
        self.bg_color_cached = bg_color;

        // Render into canvas + update form controls.
        // Initial page render starts at scroll_y=0; re-layouts render at the
        // current scroll offset so the visible rows are repainted first.
        let max_scroll = (doc_h as i32).saturating_sub(self.viewport_height as i32).max(0);
        let render_scroll_y = if had_existing_layout {
            self.scroll_state_y().clamp(0, max_scroll)
        } else {
            0
        };
        debug_surf!("[webview] renderer start");
        self.shown_scroll_y = render_scroll_y;
        self.js_runtime.set_stuck(root.follow_view(render_scroll_y, self.viewport_height as i32).stuck);
        let render_start_ms = anyos_std::sys::uptime_ms();
        #[cfg(feature = "host")]
        let paint_start = std::time::Instant::now();
        self.pending_tiles = self.renderer.render(
            &root,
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
            !dom_only_first_render,
        );
        let _render_elapsed_ms = anyos_std::sys::uptime_ms().wrapping_sub(render_start_ms);
        #[cfg(feature = "host")]
        {
            self.full_render_us = [style_us, layout_us, paint_start.elapsed().as_micros()];
        #[cfg(feature = "host")]
        if std::env::var_os("LIBWEBVIEW_TIMING").is_some() {
            let mut connected = 0;
            let mut stack = alloc::vec![0usize];
            while let Some(id) = stack.pop() {
                connected += 1;
                stack.extend(d.nodes.get(id).iter().flat_map(|n| n.children.iter().copied()));
            }
            std::eprintln!("[webview] full render us={:?} nodes={} connected={}",
                self.full_render_us, d.nodes.len(), connected);
        }
        }
        debug_surf!(
            "[webview] renderer done: pending_tiles={} elapsed={}ms",
            self.pending_tiles,
            _render_elapsed_ms
        );
        self.last_render_scroll_y = render_scroll_y;
        self.dom_only_initial_render_pending = false;
        debug_surf!(
            "[webview] renderer done: {} form_controls",
            self.renderer.control_count()
        );
        #[cfg(feature = "debug_surf")]
        debug_surf!(
            "[webview]   RSP=0x{:X} heap=0x{:X}",
            debug_rsp(),
            debug_heap_pos()
        );

        let basis = js::StyleBasis::new(&self.style_reuse, style_budget.is_none(), self.altered_nodes());
        self.js_runtime.page_width = self.page_width;
        self.js_runtime.update_geometry(&root, d, &styles, basis, self.style_reuse.variables(), &pseudo_styles, self.prepared_stylesheets.clone());
        // Cache layout tree for scroll re-renders (no relayout needed on scroll).
        self.layout_root = Some(root);
        self.publish_fonts();
        true
    }
}
