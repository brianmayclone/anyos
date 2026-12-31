//! Changes that scripts made to the document, on their way to the picture.
use super::*;

impl WebView {
    /// The nodes that `apply_style_mutations_to_cached_styles` looks at.
    pub(crate) fn directly_set(mutations: &[js::DomMutation]) -> Vec<usize> {
        mutations.iter().filter_map(|mutation| match mutation {
            js::DomMutation::SetStyleProperty { node_id, .. } => usize::try_from(*node_id).ok(),
            _ => None,
        }).collect()
    }

    pub(crate) fn apply_style_mutations_to_cached_styles(
        dom: &dom::Dom,
        styles: &mut [style::ComputedStyle],
        mutations: &[js::DomMutation],
    ) {
        let root_fs = styles.first().map(|s| s.font_size).unwrap_or(style::FontSize::MEDIUM);
        for mutation in mutations {
            let js::DomMutation::SetStyleProperty {
                node_id,
                property,
                value,
            } = mutation
            else {
                continue;
            };
            if !Self::style_property_can_reuse_cached_styles(property) {
                continue;
            }
            let Ok(node_id) = usize::try_from(*node_id) else {
                continue;
            };
            if node_id >= styles.len() {
                continue;
            }
            let parent_fs = dom.nodes[node_id]
                .parent
                .and_then(|pid| styles.get(pid))
                .map(|s| s.font_size)
                .unwrap_or(root_fs);
            let parent_style = dom.nodes[node_id]
                .parent
                .and_then(|pid| styles.get(pid))
                .cloned();
            let decls = crate::css::parse_inline_style(&alloc::format!("{}: {}", property, value));
            for decl in &decls {
                style::apply_declaration(
                    &mut styles[node_id],
                    decl,
                    parent_style.as_ref(),
                    parent_fs,
                    root_fs,
                );
            }
            styles[node_id].finish_borders();
        }
    }

    // A dialog inserted beyond the progressive style or layout budget may
    // itself prevent scrolling. Complete the document before the next paint.
    fn inserted_dialog(&self, dom: &dom::Dom, first_new: usize, changes: &[js::DomMutation]) -> bool {
        let promoted = changes.iter().filter_map(|m| match m {
            js::DomMutation::SetAttribute { node_id, name, .. } if name == "role" || name == "open" => {
                self.js_runtime.resolve_style_node(*node_id).filter(|id| *id < first_new)
            }
            _ => None,
        });
        (first_new..dom.nodes.len()).chain(promoted).any(|id| {
            let dialog = dom.attr(id, "role").is_some_and(|role| {
                role.eq_ignore_ascii_case("dialog") || role.eq_ignore_ascii_case("alertdialog")
            }) || (dom.tag(id) == Some(dom::Tag::Dialog) && dom.attr(id, "open").is_some());
            if !dialog || dom.attr(id, "hidden").is_some() {
                return false;
            }
            let mut current = id;
            while let Some(parent) = dom.get(current).parent {
                if dom.tag(parent) == Some(dom::Tag::Template) {
                    return false;
                }
                current = parent;
            }
            current == 0
        })
    }

    // JS builds subtrees at the arena tail, even when mounting them near the
    // start of the page. A progressive cascade limited to the parser prefix
    // would otherwise leave them display:none until the next scroll upgrade.
    fn mounted_outside_cascade(
        &self, dom: &dom::Dom, first_new: usize, changes: &[js::DomMutation],
    ) -> bool {
        use js::DomMutation::*;
        let Some(limit) = self.style_budget_for_document(dom) else { return false };
        // Also cover a detached subtree assembled during an earlier event.
        let moved = changes.iter().filter_map(|change| {
            let id = match change {
                AppendChild { child_id, .. } => child_id,
                InsertBefore { new_child_id, .. } | ReplaceChild { new_child_id, .. } => new_child_id,
                _ => return None,
            };
            self.js_runtime.resolve_style_node(*id).filter(|&id| id >= limit && id < first_new)
        });
        (first_new.max(limit)..dom.nodes.len()).chain(moved).any(|id| {
            let Some(parent) = dom.get(id).parent else { return false };
            if parent >= limit || self.node_bounds(parent).is_none() {
                return false;
            }
            match &dom.get(id).node_type {
                dom::NodeType::Comment(_) => false,
                dom::NodeType::Text(text) => !text.trim().is_empty(),
                dom::NodeType::Element { tag, .. } => !matches!(
                    tag, dom::Tag::Script | dom::Tag::Style | dom::Tag::Link
                        | dom::Tag::Meta | dom::Tag::Template
                ),
            }
        })
    }

    pub(crate) fn flush_pending_mutations(&mut self, dom: &mut dom::Dom) -> MutationImpact {
        self.title_dirty |= self.js_runtime.mutations.iter().any(|change| matches!(change,
            js::DomMutation::SetTextContent { .. } | js::DomMutation::AppendChild { .. }
            | js::DomMutation::RemoveChild { .. } | js::DomMutation::RemoveNode { .. }
            | js::DomMutation::ReplaceChild { .. } | js::DomMutation::InsertBefore { .. }
            | js::DomMutation::SetInnerHTML { .. } | js::DomMutation::SetOuterHTML { .. }
        ));
        // A stylesheet may have arrived in the same event batch as a
        // scroll or paint-only script write. A mutation-local fast path
        // would consume the layout request before CSS image discovery.
        let sheets_changed = self.prepared_stylesheets.is_none() || self.inline_sheets_dirty;
        let impact = if sheets_changed {
            MutationImpact::LayoutRestyle
        } else {
            self.classify_pending_mutations(dom)
        };
        let mut pending_mutations = self.js_runtime.mutations.clone();
        if impact == MutationImpact::None {
            let id_map = self.js_runtime.apply_mutations(dom);
            Self::repair_detached_iframes(dom, &pending_mutations, &id_map);
            self.sync_dom_value_mutations_into_native_controls(dom, &pending_mutations, &id_map);
            return MutationImpact::None;
        }

        if impact != MutationImpact::Paint {
            self.invalidate_image_usage_cache();
        }
        let first_new = dom.nodes.len();
        let id_map = self.js_runtime.apply_mutations(dom);
        self.extract_scroll_offsets(dom, &pending_mutations);
        let impact = if self.deferred_full_layout_pending && self.inserted_dialog(dom, first_new, &pending_mutations) {
            self.clear_deferred_layout_state();
            MutationImpact::LayoutRestyle
        } else if self.mounted_outside_cascade(dom, first_new, &pending_mutations) {
            // Styles are indexed by arena ID. Retain the pixel layout budget
            // while resolving through the newly mounted descendant IDs.
            self.deferred_style_node_budget = dom.nodes.len();
            MutationImpact::LayoutRestyle
        } else {
            impact
        };
        for m in &mut pending_mutations {
            let style_id = match m {
                js::DomMutation::SetStyleProperty { node_id, .. } => {
                    let real = self.js_runtime.resolve_style_node(*node_id);
                    if let Some(real) = real {
                        // Paint and layout both address real, committed nodes.
                        *node_id = real as i64;
                    }
                    real
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.trim().eq_ignore_ascii_case("style") =>
                {
                    self.js_runtime.resolve_style_node(*node_id)
                }
                _ => continue,
            };
            if let Some(real) = style_id {
                if let Some(entry) = self.inline_style_cache.get_mut(real) {
                    *entry = None;
                }
            } else {
                self.inline_style_cache.clear();
            }
        }
        Self::repair_detached_iframes(dom, &pending_mutations, &id_map);
        self.sync_dom_value_mutations_into_native_controls(dom, &pending_mutations, &id_map);
        self.measured = self.js_runtime.take_measured(first_new);
        let impact = self.with_transitions(impact, &pending_mutations);

        match impact {
            MutationImpact::LayoutReuseStyles => {
                if self.can_reuse_cached_styles_for_mutations(dom, &pending_mutations) {
                    if self.paint_script_frame(dom, &pending_mutations) {
                        return impact;
                    }
                    self.do_layout_and_render_with_cached_styles(dom, Some(&pending_mutations));
                } else {
                    self.do_layout_and_render(dom, Some(&pending_mutations));
                }
            }
            MutationImpact::LayoutRestyle => {
                if Self::mutations_may_change_stylesheets(&pending_mutations) {
                    self.inline_sheets_dirty = true;
                }
                let incremental = self.prepared_stylesheets.is_some() && !self.inline_sheets_dirty;
                self.do_layout_and_render(dom, incremental.then_some(pending_mutations.as_slice()));
            }
            MutationImpact::Paint => {
                if self.paint_script_frame(dom, &pending_mutations) {
                    return impact;
                }
                if let Some(root) = self.layout_root.as_mut() {
                    Self::apply_scroll_offsets_to_layout(&self.scroll_offsets, root);
                    Self::apply_paint_only_mutations_to_layout(&pending_mutations, root);
                    if pending_mutations.iter().any(|m| matches!(m,
                        js::DomMutation::SetStyleProperty { property, .. }
                            if property.eq_ignore_ascii_case("opacity")))
                    {
                        self.renderer.sync_control_opacity(root);
                    }
                    Self::apply_form_state_mutations_to_layout(dom, &pending_mutations, root);
                    if pending_mutations.iter().any(|m| matches!(m,
                        js::DomMutation::SetScrollTop { .. } | js::DomMutation::SetScrollLeft { .. }))
                    {
                        self.js_runtime.page_width = self.page_width;
                        self.js_runtime.move_geometry(root, dom, &self.resolved_styles_cache);
                    }
                }

                if !self.refresh_paint_mutation_tiles(dom, &pending_mutations) {
                    self.repaint_from_cached_layout();
                }
            }
            MutationImpact::None => {}
        }

        impact
    }

    fn sync_dom_value_mutations_into_native_controls(
        &self,
        dom: &dom::Dom,
        mutations: &[js::DomMutation],
        id_map: &alloc::collections::BTreeMap<i64, usize>,
    ) {
        fn resolve_id(id: i64, id_map: &alloc::collections::BTreeMap<i64, usize>) -> Option<usize> {
            if id >= 0 {
                Some(id as usize)
            } else {
                id_map.get(&id).copied()
            }
        }

        for mutation in mutations {
            match mutation {
                js::DomMutation::SetAttribute {
                    node_id,
                    name,
                    value,
                } if name.eq_ignore_ascii_case("value") => {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(
                            fc.kind,
                            FormFieldKind::TextInput
                                | FormFieldKind::Password
                                | FormFieldKind::Number
                                | FormFieldKind::Textarea
                        ) {
                            // Setting the same text would move the cursor.
                            let control = ui::Control::from_id(fc.control_id);
                            let mut shown = [0u8; 8192];
                            let length = control.get_text(&mut shown) as usize;
                            if shown.get(..length) != Some(value.as_bytes()) {
                                control.set_text(value);
                            }
                        } else if matches!(
                            fc.kind,
                            FormFieldKind::Date
                                | FormFieldKind::Month
                                | FormFieldKind::Week
                                | FormFieldKind::Time
                                | FormFieldKind::DatetimeLocal
                        ) {
                            ui::Control::from_id(fc.control_id).set_state(forms::values::parse_value_to_packed(value, fc.kind));
                        }
                    }
                }
                js::DomMutation::SetTextContent { node_id, text } => {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    if !matches!(dom.tag(real_id), Some(dom::Tag::Textarea)) {
                        continue;
                    }
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(fc.kind, FormFieldKind::Textarea) {
                            ui::Control::from_id(fc.control_id).set_text(text);
                        }
                    }
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.eq_ignore_ascii_case("checked") =>
                {
                    let Some(real_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    let checked = dom.attr(real_id, "checked").is_some();
                    for fc in &self.renderer.form_controls {
                        if fc.node_id != real_id || fc.control_id == 0 {
                            continue;
                        }
                        if matches!(fc.kind, FormFieldKind::Checkbox | FormFieldKind::Radio) {
                            ui::Control::from_id(fc.control_id).set_state(if checked {
                                1
                            } else {
                                0
                            });
                        }
                    }
                }
                js::DomMutation::SetAttribute { node_id, name, .. }
                | js::DomMutation::RemoveAttribute { node_id, name }
                    if name.eq_ignore_ascii_case("selected") =>
                {
                    let Some(option_id) = resolve_id(*node_id, id_map) else {
                        continue;
                    };
                    let Some(select_id) = Self::select_node_for_option(dom, option_id) else {
                        continue;
                    };
                    let selected_idx =
                        Self::selected_index_for_select(dom, select_id).max(0) as u32;
                    for fc in &self.renderer.form_controls {
                        if fc.node_id == select_id
                            && fc.kind == FormFieldKind::Select
                            && fc.control_id != 0
                        {
                            ui::Control::from_id(fc.control_id).set_state(selected_idx);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
