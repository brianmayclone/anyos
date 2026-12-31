//! Changes that scripts made, on their way into the document.
use super::*;

impl JsRuntime {
    /// Replacing markup detaches an entire subtree. Drop the cache's
    /// ownership of those wrappers together, then restore entries that
    /// remain reachable (e.g. references in scripts or pending events).
    /// The detached DOM nodes themselves remain valid for reinsertion.
    fn release_replaced_wrappers(&mut self, dom: &Dom, roots: &[usize]) {
        if roots.is_empty() || self.element_wrappers.is_empty() {
            return;
        }
        let mut pending = roots.to_vec();
        let mut released = Vec::new();
        let mut remaining = dom.nodes.len();
        while let Some(id) = pending.pop() {
            if remaining == 0 {
                break;
            }
            remaining -= 1;
            if let Some(node) = dom.nodes.get(id) {
                pending.extend_from_slice(&node.children);
            }
            if let Some(JsValue::Object(wrapper)) = self.element_wrappers.remove(&(id as i64)) {
                released.push((id as i64, Rc::downgrade(&wrapper)));
            }
        }
        for (id, weak) in released {
            if let Some(wrapper) = weak.upgrade() {
                self.element_wrappers.insert(id, JsValue::Object(wrapper));
            }
        }
    }

    /// Apply recorded mutations to the real DOM.
    /// Returns a map from virtual_id → real NodeId for newly created elements.
    pub fn apply_mutations(&mut self, dom: &mut Dom) -> BTreeMap<i64, usize> {
        self.document_changed();
        let mut mutations = core::mem::take(&mut self.mutations);
        let mut host_side_effects: Vec<DomMutation> = mutations
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    DomMutation::SetCookie { .. }
                        | DomMutation::FormSubmit { .. }
                        | DomMutation::FormReset { .. }
                        | DomMutation::ChooseFiles { .. }
                )
            })
            .cloned()
            .collect();
        let mut id_map: BTreeMap<i64, usize> = BTreeMap::new();
        let first_new = dom.nodes.len();
        let mut changed_images = Vec::new();

        for m in &mut mutations {
            let is_comment = matches!(m, DomMutation::CreateComment { .. });
            match m {
                DomMutation::CreateElement { virtual_id, tag } => {
                    // From here on the attributes are read from the document.
                    let attrs = self.virtual_nodes.find_mut(*virtual_id).map(|node| core::mem::take(&mut node.attrs));
                    let node = virtual_element_type(tag, attrs.unwrap_or_default());
                    let real_id = dom.add_node(node, None);
                    id_map.insert(*virtual_id, real_id);
                    self.real_node_ids.insert(*virtual_id, real_id);
                }
                DomMutation::CreateTextNode { virtual_id, text }
                | DomMutation::CreateComment { virtual_id, text } => {
                    let text = core::mem::take(text);
                    let kind = if is_comment { NodeType::Comment(text) } else { NodeType::Text(text) };
                    let real_id = dom.add_node(kind, None);
                    id_map.insert(*virtual_id, real_id);
                    self.real_node_ids.insert(*virtual_id, real_id);
                }
                _ => {}
            }
        }

        // Forms and fields may have been made in the same turn.
        host_side_effects.retain_mut(|effect| match effect {
            DomMutation::FormSubmit { form_node_id: node }
            | DomMutation::FormReset { form_node_id: node }
            | DomMutation::ChooseFiles { node_id: node } => {
                match resolve_id(*node as i64, &id_map, &self.real_node_ids) {
                    Some(real) => *node = real,
                    None => return false,
                }
                true
            }
            _ => true,
        });

        // A virtual element becomes a real arena node at commit. Keep its
        // object identity and update the dispatch ID, including any listeners
        // installed by the creating script before the DOM was flushed.
        if !self.canvases.borrow().is_empty() {
            let mut store=self.canvases.borrow_mut();
            for (&virtual_id, &real_id) in &id_map {
                if let Some(canvas) = store.remove(&virtual_id) {
                    store.insert(real_id as i64, canvas);
                }
            }
        }
        if !id_map.is_empty() {
            self.media.borrow_mut().nodes_committed(&id_map);
        }
        for (&virtual_id, &real_id) in &id_map {
            if let Some(JsValue::Object(element)) = self.element_wrappers.remove(&virtual_id) {
                {
                    let mut obj = element.borrow_mut();
                    obj.set_hook_data = real_id as *mut u8;
                    element::put(&mut obj, "__nodeId", JsValue::Number(real_id as f64));
                }
                self.element_wrappers.insert(real_id as i64, JsValue::Object(element));
            }
        }
        for listener in &mut self.event_listeners {
            if let Some(offset) = (usize::MAX - 2).checked_sub(listener.node_id) {
                if let Ok(index) = i64::try_from(offset) {
                    if let Some(id) = id_map.get(&(-1 - index)) {
                        listener.node_id = *id;
                    }
                }
            }
        }

        for m in &mutations {
            match m {
                DomMutation::CreateElement { .. } | DomMutation::CreateTextNode { .. } | DomMutation::CreateComment { .. } => {}
                DomMutation::RememberRadioFocus { node_id } => {
                    if let Some(id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        dom.radio_focus.remember(dom, id);
                    }
                }
                DomMutation::PromoteDialog { node_id } => {
                    if let Some(id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if dom.tag(id) == Some(crate::dom::Tag::Dialog) && dom.attr(id, "open").is_some() {
                            dom.modal_dialogs.retain(|&other| other != id);
                            dom.modal_dialogs.push(id);
                        }
                    }
                }
                DomMutation::SetAttribute {
                    node_id,
                    name,
                    value,
                } => {
                    if debug_class_mutations_enabled()
                        && name.eq_ignore_ascii_case("class")
                        && (debug_all_class_mutations_enabled()
                            || value.contains("max-w-7xl")
                            || value.contains("text-center")
                            || value.contains("relative mx-auto")
                            || value.contains("max-w-4xl"))
                    {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-debug] apply SetAttribute class node_id={} value={}",
                            node_id, value
                        );
                    }
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if real_id < first_new && self.invalidate_image_outcome(real_id, name) {
                            changed_images.push(real_id);
                        }
                        dom.set_attr(real_id, name, value);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            if let Some((_, existing)) =
                                vn.attrs.iter_mut().find(|(k, _)| k == name)
                            {
                                *existing = value.clone();
                            } else {
                                vn.attrs.push((name.clone(), value.clone()));
                            }
                        }
                    }
                }
                DomMutation::RemoveAttribute { node_id, name } => {
                    if debug_class_mutations_enabled() && name.eq_ignore_ascii_case("class") {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-debug] apply RemoveAttribute class node_id={}",
                            node_id
                        );
                    }
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if real_id < first_new && self.invalidate_image_outcome(real_id, name) {
                            changed_images.push(real_id);
                        }
                        dom.remove_attr(real_id, name);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            vn.attrs.retain(|(k, _)| k != name);
                        }
                    }
                }
                DomMutation::StyleSheetChanged => {}
                DomMutation::SetTextContent { node_id, text } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        if let Some(node) = dom.nodes.get(real_id) {
                            self.release_replaced_wrappers(dom, &node.children);
                        }
                        dom.set_text(real_id, text);
                    } else if *node_id < 0 {
                        if let Some(vn) = self.virtual_nodes.find_mut(*node_id)
                        {
                            vn.text_content = text.clone();
                        }
                    }
                }
                DomMutation::AppendChild {
                    parent_id,
                    child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_child = resolve_id(*child_id, &id_map, &self.real_node_ids);
                    if debug_dom_apply_enabled() {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-apply] AppendChild parent={} child={} -> parent={:?} child={:?}",
                            parent_id, child_id, real_parent, real_child
                        );
                    }
                    if let (Some(p), Some(c)) = (real_parent, real_child) {
                        dom.append_child(p, c);
                    }
                }
                DomMutation::RemoveChild {
                    parent_id,
                    child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_child = resolve_id(*child_id, &id_map, &self.real_node_ids);
                    if let (Some(p), Some(c)) = (real_parent, real_child) {
                        dom.remove_child(p, c);
                    }
                }
                DomMutation::InsertBefore {
                    parent_id,
                    new_child_id,
                    ref_child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_new = resolve_id(*new_child_id, &id_map, &self.real_node_ids);
                    let real_ref = resolve_id(*ref_child_id, &id_map, &self.real_node_ids);
                    if debug_dom_apply_enabled() {
                        #[cfg(feature = "host")]
                        eprintln!(
                            "[js-dom-apply] InsertBefore parent={} new={} ref={} -> parent={:?} new={:?} ref={:?}",
                            parent_id, new_child_id, ref_child_id, real_parent, real_new, real_ref
                        );
                    }
                    if let (Some(p), Some(n)) = (real_parent, real_new) {
                        if let Some(r) = real_ref {
                            dom.insert_before(p, n, r);
                        } else {
                            dom.append_child(p, n);
                        }
                    }
                }
                DomMutation::ReplaceChild {
                    parent_id,
                    new_child_id,
                    old_child_id,
                } => {
                    let real_parent = resolve_id(*parent_id, &id_map, &self.real_node_ids);
                    let real_new = resolve_id(*new_child_id, &id_map, &self.real_node_ids);
                    let real_old = resolve_id(*old_child_id, &id_map, &self.real_node_ids);
                    if let (Some(p), Some(n), Some(o)) = (real_parent, real_new, real_old) {
                        if n != o && dom.get(o).parent == Some(p) {
                            dom.insert_before(p, n, o);
                            // A cyclic insertion is rejected by the DOM. Keep
                            // the original node when the move did not happen.
                            if dom.get(n).parent == Some(p) {
                                dom.remove_child(p, o);
                            }
                        }
                    }
                }
                DomMutation::RemoveNode { node_id } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        // Remove from parent.
                        if let Some(pid) = dom.nodes.get(real_id).and_then(|n| n.parent) {
                            dom.remove_child(pid, real_id);
                        }
                    }
                }
                DomMutation::SetInnerHTML { node_id, html } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        // Remove old children.
                        let children: Vec<usize> = dom
                            .nodes
                            .get(real_id)
                            .map(|n| n.children.clone())
                            .unwrap_or_default();
                        if let Some(JsValue::Object(parent)) = self.element_wrappers.get(&(real_id as i64)) {
                            element::defer_children(&mut parent.borrow_mut());
                        }
                        self.release_replaced_wrappers(dom, &children);
                        for cid in children {
                            dom.remove_child(real_id, cid);
                        }
                        // Parse HTML fragment and adopt new children.
                        if !html.is_empty() {
                            let fragment = crate::html::parse_fragment(html);
                            dom.adopt_children_from(real_id, &fragment);
                        }
                    }
                }
                DomMutation::SetOuterHTML { node_id, html } => {
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        let Some(parent_id) = dom.nodes.get(real_id).and_then(|n| n.parent) else {
                            continue;
                        };
                        // Position of the node among its siblings.
                        let pos = dom
                            .nodes
                            .get(parent_id)
                            .and_then(|p| p.children.iter().position(|&c| c == real_id));
                        self.release_replaced_wrappers(dom, &[real_id]);
                        dom.remove_child(parent_id, real_id);
                        if !html.is_empty() {
                            let fragment = crate::html::parse_fragment(html);
                            let before_len =
                                dom.nodes.get(parent_id).map(|p| p.children.len()).unwrap_or(0);
                            dom.adopt_children_from(parent_id, &fragment);
                            // adopt_children_from appends; move the new nodes to
                            // the original position to preserve sibling order.
                            if let (Some(pos), Some(parent)) =
                                (pos, dom.nodes.get_mut(parent_id))
                            {
                                let appended: Vec<usize> =
                                    parent.children.split_off(before_len);
                                for (offset, cid) in appended.into_iter().enumerate() {
                                    let insert_at =
                                        (pos + offset).min(parent.children.len());
                                    parent.children.insert(insert_at, cid);
                                }
                            }
                        }
                    }
                }
                DomMutation::SetStyleProperty {
                    node_id,
                    property,
                    value,
                } => {
                    // Store style as a `style` attribute for now.
                    if let Some(real_id) = resolve_id(*node_id, &id_map, &self.real_node_ids) {
                        let existing = dom.attr(real_id, "style").unwrap_or("");
                        let new_style = crate::css::update_inline_style(existing, property, value);
                        dom.set_attr(real_id, "style", &new_style);
                    }
                }
                DomMutation::SetCookie { .. } => {
                    // Cookie mutations do not modify the DOM tree.
                    // The host application (e.g. surf) reads these via
                    // `take_mutations()` and updates its cookie jar.
                }
                DomMutation::SetScrollTop { .. } | DomMutation::SetScrollLeft { .. } => {
                    // Scroll offset mutations do not modify the DOM tree.
                    // They are consumed by WebView::apply_scroll_offsets()
                    // and applied to LayoutBox.scroll_top/scroll_left before rendering.
                }
                DomMutation::FormSubmit { .. } | DomMutation::FormReset { .. } | DomMutation::ChooseFiles { .. } => {
                    // Form actions do not modify the DOM tree.
                    // They are consumed by WebView::drain_form_submits/resets().
                }
            }
        }
        // The DOM maintains parent links on each operation. Replaying earlier
        // appends here would resurrect children removed by a later textContent,
        // innerHTML or replaceChildren in the same commit.
        for id in changed_images.into_iter().chain(first_new..dom.nodes.len()) {
            if dom.tag(id) != Some(crate::dom::Tag::Img) && !dom.has_tag_name(id, "a-img") {
                continue;
            }
            dom.blob_sources.remove(&id);
            if let Some(src) = dom.requested_image_source(id) {
                if src.url.starts_with("blob:") && self.has_image_blob(src.url) {
                    let url = String::from(src.url);
                    dom.blob_sources.insert(id, url);
                }
            }
        }
        if dom.html_clicks {
            let written = mutations.iter().filter_map(|change| match change {
                DomMutation::SetAttribute { node_id, name, .. } if handler_attributes::is_handler(name) =>
                    resolve_id(*node_id, &id_map, &self.real_node_ids),
                _ => None,
            }).collect::<Vec<_>>();
            self.adopt_handler_attributes(dom, written.into_iter().chain(first_new..dom.nodes.len()));
        }
        self.mutations.extend(host_side_effects);
        id_map
    }
}
