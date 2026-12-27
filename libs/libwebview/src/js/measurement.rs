//! Measure newly inserted or revealed subtrees before the next layout.
//! The worker borrows the document and cannot flush UI state.
use super::{element::extract_node_id_pub as node_id, DomBridge, DomMutation, JsRuntime};
use crate::{
    dom::{Dom, NodeType},
    style::{Display, PreparedStylesheets},
};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use libjs::JsValue;

#[derive(Default)]
pub(super) struct PendingLayout {
    css: Option<Arc<PreparedStylesheets>>,
    width: i32,
    height: i32,
    revision: usize,
    /// Nodes laid out for this script so far.
    nodes: usize,
    sizes: BTreeMap<i64, [i32; 2]>,
    scroll_sizes: BTreeMap<i64, [i32; 4]>,
    /// Computed styles of nodes no layout of the page has seen yet.
    styles: BTreeMap<i64, NewStyle>,
}

#[derive(Clone)]
pub(super) struct NewStyle {
    pub(super) values: super::computed::QueryStyle,
    pub(super) display: (Display, crate::style::TablePart),
    /// All custom properties that apply, the nearest definition first.
    variables: Vec<(alloc::string::String, alloc::string::String)>,
}

impl NewStyle {
    pub(super) fn variable(&self, name: &str) -> Option<alloc::string::String> {
        self.variables.iter().find(|(known, _)| known == name).map(|(_, value)| value.clone())
    }
}

impl PendingLayout {
    pub(super) fn has_sheet(&self, id: i64) -> bool {
        self.css.as_ref().is_some_and(|css| css.sheet_owners.contains(&(id as usize)))
    }

    /// The text of a linked sheet, if scripts may read it.
    pub(super) fn sheet_text(&self, id: i64) -> Option<alloc::sync::Arc<str>> {
        let texts = &self.css.as_ref()?.sheet_texts;
        texts.iter().find(|(owner, _)| *owner as i64 == id).map(|(_, text)| text.clone())
    }

    pub(super) fn new(runtime: &JsRuntime) -> Self {
        Self {
            css: runtime.measurement_css.clone(),
            width: runtime.viewport_width as i32,
            height: runtime.viewport_height as i32,
            ..Self::default()
        }
    }
}

fn target(m: &DomMutation) -> Option<i64> {
    match m {
        DomMutation::SetAttribute { node_id, .. }
        | DomMutation::RemoveAttribute { node_id, .. }
        | DomMutation::SetStyleProperty { node_id, .. } => Some(*node_id),
        _ => None,
    }
}

impl DomBridge {
    /// Computed style of an attached element that was inserted after the
    /// last layout.
    pub(super) fn new_style(&mut self, node: i64) -> Option<&NewStyle> {
        let key = self.resolve_node_id(node).map_or(node, |id| id as i64);
        if self.geometry_id(node).is_some_and(|id| id < self.geometry.controls.len()) {
            return None;
        }
        self.pending_size(node);
        self.measurement.styles.get(&key)
    }

    pub(super) fn revealed_dimension(&mut self, node: i64, name: &str) -> Option<i32> {
        let size = self.revealed_size(node)?;
        let key = self.resolve_node_id(node).map_or(node, |id| id as i64);
        let axis = usize::from(name.ends_with("Height"));
        if !name.starts_with("offset") {
            if let Some(scroll) = self.measurement.scroll_sizes.get(&key) {
                return Some(scroll[axis + 2 * usize::from(name.starts_with("scroll"))]);
            }
        }
        Some(size[axis])
    }

    pub(super) fn revealed_size(&mut self, node: i64) -> Option<[i32; 2]> {
        // Estimates for detached elements do not describe descendants of
        // display:none. Give a pending reveal the first chance to lay out.
        self.pending_size(node).or_else(|| {
            let mut id = self.resolve_node_id(node)?;
            for _ in 0..96 {
                if self.geometry.displays.get(id) == Some(&Display::None) {
                    return Some([0, 0]);
                }
                id = self.dom().nodes.get(id)?.parent?;
            }
            None
        })
    }

    fn pending_size(&mut self, node: i64) -> Option<[i32; 2]> {
        let key = self.resolve_node_id(node).map_or(node, |i| i as i64);
        let revision = self.mutations.len();
        if self.measurement.revision == revision {
            if let Some(size) = self.measurement.sizes.get(&key) {
                return Some(*size);
            }
        } else {
            self.measurement.sizes.clear();
            self.measurement.scroll_sizes.clear();
            self.measurement.styles.clear();
            self.measurement.revision = revision;
        }
        // Never allow a script to cause unbounded synchronous layout work.
        if revision == 0 || revision > 4096 || self.measurement.nodes >= 12_000 {
            return None;
        }
        if key < 0 {
            // Only attached subtrees have a CSS containing block. Recheck
            // live parent links in measure_revealed before doing any layout.
            let element = self.get_virtual(key)?;
            if element.tag.starts_with('#') {
                return None;
            }
            self.measure_revealed(key)?;
            return self.measurement.sizes.get(&key).copied();
        }
        let id = key as usize;
        let mut hidden = None;
        let mut cursor = Some(id);
        for _ in 0..96 {
            let Some(n) = cursor else { break };
            if self.geometry.displays.get(n) == Some(&Display::None) {
                hidden = Some(n)
            }
            cursor = self.dom().nodes.get(n)?.parent;
        }
        // A worker can commit a new subtree between geometry snapshots.
        // Include a newly styled root without a previous box in that case.
        let root = hidden.or_else(|| {
            (self.geometry.get(id).copied().flatten().is_none()
                && self.dom().nodes.get(id)?.parent.is_some())
            .then_some(id)
        })?;
        if cursor.is_some()
            || !self
                .mutations
                .iter()
                .any(|m| target(m).and_then(|n| self.resolve_node_id(n)) == Some(root))
        {
            return None;
        }
        self.measure_revealed(root as i64)?;
        self.measurement.sizes.get(&key).copied()
    }

    fn snapshot_type(&self, id: i64) -> Option<NodeType> {
        if let Some(real) = self.resolve_node_id(id) {
            return Some(self.dom().nodes.get(real)?.node_type.clone());
        }
        let node = self.get_virtual(id)?;
        Some(match node.tag.as_str() {
            "#text" => NodeType::Text(node.text_content.clone()),
            "#comment" => NodeType::Comment(node.text_content.clone()),
            tag => super::virtual_element_type(tag, node.attrs.clone()),
        })
    }

    pub(super) fn snapshot_parent(&self, id: i64) -> Option<i64> {
        if let Some(real) = self.resolve_node_id(id) {
            return self.dom().nodes.get(real)?.parent.map(|i| i as i64);
        }
        if let Some(wrapper) = self.element_wrappers.get(&id) {
            let parent = wrapper.get_property("parentNode");
            if !parent.is_undefined() {
                return parent.is_object().then(|| node_id(&parent));
            }
        }
        self.get_virtual(id)?.parent_id
    }

    fn snapshot_children(&self, id: i64, limit: usize) -> Option<Vec<i64>> {
        // appendChild/insertBefore first materialize childNodes and update
        // it synchronously. An existing container can therefore already hold
        // virtual children while its committed DOM is still empty.
        if let Some(wrapper) = self.element_wrappers.get(&id) {
            if let JsValue::Array(items) = wrapper.get_property("childNodes") {
                let list = items.borrow();
                return (list.elements.len() < limit).then(|| {
                    list.elements.values().map(node_id)
                        .map(|child| self.resolve_node_id(child).map_or(child, |n| n as i64))
                        .collect()
                });
            }
        }
        if let Some(real) = self.resolve_node_id(id) {
            let children = &self.dom().nodes.get(real)?.children;
            return (children.len() < limit).then(|| children.iter().map(|&i| i as i64).collect());
        }
        let children = &self.get_virtual(id)?.child_ids;
        (children.len() < limit).then(|| children.clone())
    }

    fn measure_revealed(&mut self, root: i64) -> Option<()> {
        let css = self.measurement.css.as_ref()?;
        let mut dom = Dom::new();
        dom.has_doctype = self.dom().has_doctype;
        dom.legacy_doctype = self.dom().legacy_doctype;
        let mut map = BTreeMap::new();
        // Keep the ancestry for selectors, inheritance and containing blocks.
        let mut parents = Vec::new();
        let mut parent = self.snapshot_parent(root);
        while let Some(n) = parent {
            if parents.len() >= 96 {
                return None;
            }
            parents.push(n);
            parent = self.snapshot_parent(n);
        }
        if root < 0 && parents.last() != Some(&0) {
            return None;
        }
        let mut outer = None;
        for n in parents.into_iter().rev() {
            let copy = dom.add_node(self.snapshot_type(n)?, outer);
            map.insert(n, copy);
            outer = Some(copy);
        }
        let mut stack = alloc::vec![(root, outer, 0)];
        while let Some((n, p, depth)) = stack.pop() {
            if depth > 96 || map.contains_key(&n) {
                return None;
            }
            let children =
                self.snapshot_children(n, 2048usize.saturating_sub(map.len() + stack.len()))?;
            let copy = dom.add_node(self.snapshot_type(n)?, p);
            map.insert(n, copy);
            stack.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|child| (child, Some(copy), depth + 1)),
            );
        }
        for m in &self.mutations {
            let Some(&n) = target(m)
                .map(|i| self.resolve_node_id(i).map_or(i, |n| n as i64))
                .and_then(|i| map.get(&i))
            else {
                continue;
            };
            match m {
                DomMutation::SetAttribute { name, value, .. } => dom.set_attr(n, name, value),
                DomMutation::RemoveAttribute { name, .. } => dom.remove_attr(n, name),
                DomMutation::SetStyleProperty {
                    property, value, ..
                } => {
                    let style = crate::css::update_inline_style(
                        dom.attr(n, "style").unwrap_or(""),
                        property,
                        value,
                    );
                    dom.set_attr(n, "style", &style);
                }
                _ => {}
            }
        }
        self.measurement.nodes += map.len();
        let (w, h) = (self.measurement.width, self.measurement.height);
        let mut reuse = crate::style::StyleReuse::default();
        let (styles, mut pseudo) =
            crate::style::resolve_measurement_styles(&dom, self.dom(), &map, css, w, h, &mut reuse);
        let layout =
            crate::layout::layout(&dom, &styles, &mut pseudo, w, h, &crate::ImageCache::new());
        let mut geometry = super::Geometry::default();
        geometry.measure(&mut Default::default(), &layout, &dom, &styles, (self.measurement.width, self.measurement.height));
        let start = map[&root];
        for (original, copy) in map {
            if copy >= start {
                if let Some(style) = styles.get(copy).filter(|_| matches!(dom.nodes[copy].node_type, NodeType::Element { .. })) {
                    let all = reuse.variables();
                    let mut variables = Vec::new();
                    // Names of the document itself are in its last layout.
                    let mut at = Some(copy);
                    while let Some(id) = at.filter(|&id| id >= start) {
                        for (name, _) in all.get(id).map_or(&[][..], |own| own) {
                            if variables.iter().any(|(known, _)| known == name) { continue; }
                            if let Some(value) = crate::style::custom_property_value(name, &dom, copy, all) {
                                variables.push((name.clone(), value));
                            }
                        }
                        at = dom.nodes[id].parent;
                    }
                    self.measurement.styles.insert(original, NewStyle {
                        values: super::computed::QueryStyle::new(style),
                        display: (style.display, style.table_part),
                        variables,
                    });
                }
                let [_, _, width, height] = geometry.rects[copy].unwrap_or_default();
                self.measurement.sizes.insert(original, [width, height]);
                if let Some(&size) = geometry.scroll_sizes.get(&copy) {
                    self.measurement.scroll_sizes.insert(original, size);
                }
            }
        }
        Some(())
    }
}

#[test]
fn same_turn_reveal_measures_children_before_commit() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<main><section class='off'><div></div><footer></footer></section></main>");
    page.add_stylesheet(".off{display:none}section{width:190px}section div{height:80px;padding:5px}footer{height:45px}");
    page.relayout();
    page.execute_js(&[alloc::string::String::from(
        r#"
        const panel = document.querySelector("section");
        panel.classList.remove("off");
        console.log(panel.firstChild.offsetHeight, panel.lastChild.offsetHeight, panel.offsetWidth);
        panel.firstChild.style.height = "95px";
        console.log(panel.firstChild.offsetHeight);
    "#,
    )]);
    assert_eq!(page.js_console().join(" "), "90 45 190 105");
}

#[test]
fn inserted_panel_measures_before_first_layout() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<!doctype html><body><main></main></body>");
    page.add_stylesheet("main test-panel.closed{display:none}main test-panel{position:fixed; display:block; width:700px; max-height:547px} test-panel div{height:305px}");
    page.relayout();
    page.execute_js(&[alloc::string::String::from(
        r#"
        const panel = document.createElement('test-panel');
        panel.className = 'closed';
        panel.appendChild(document.createElement('div'));
        document.querySelector('main').appendChild(panel);
    "#,
    )]);
    // The worker has committed the new subtree but the UI has not laid it out.
    page.execute_js(&[alloc::string::String::from(
        r#"
        panel.removeAttribute('class');
        panel.style.position = 'fixed';
        console.log(panel.offsetWidth, panel.getBoundingClientRect().height);
        panel.style.height = '750px';
        console.log(panel.getBoundingClientRect().width, panel.offsetHeight);
    "#,
    )]);
    assert_eq!(page.js_console().join(" "), "700 305 700 547");
}

#[test]
fn connected_virtual_subtree_measures_before_any_dom_commit() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<!doctype html><body><main></main></body>");
    page.add_stylesheet("main test-panel{position:fixed; display:block; width:700px; max-height:547px} test-panel div{height:305px}");
    page.relayout();
    page.execute_js(&[alloc::string::String::from(
        r#"
        const panel = document.createElement('test-panel');
        panel.appendChild(document.createElement('div'));
        document.querySelector('main').appendChild(panel);
        console.log(panel.offsetWidth, panel.getBoundingClientRect().height);
        panel.appendChild(document.createElement('div'));
        console.log(panel.getBoundingClientRect().width, panel.offsetHeight);
    "#,
    )]);
    assert_eq!(page.js_console().join(" "), "700 305 700 547");
}

#[test]
fn revealed_scroller_includes_same_turn_inserts_in_existing_nodes() {
    let mut page = crate::WebView::new_headless(300, 180);
    page.set_html_no_js("<main class='off'><section><footer></footer></section></main>");
    page.add_stylesheet(".off{display:none}section{width:120px;height:40px;overflow:hidden}article{width:420px;height:80px}footer{height:20px}");
    page.relayout();
    page.execute_js(&[String::from(r#"
        const pane=document.querySelector('section');
        const tile=document.createElement('article');
        pane.insertBefore(tile, document.querySelector('footer'));
        document.querySelector('main').className='';
        globalThis.dims=[pane.clientWidth,pane.scrollWidth,pane.scrollHeight].join('/');
    "#)]);
    assert_eq!(page.js_runtime.engine().vm().get_global("dims").to_js_string(), "120/420/100");
}

#[test]
fn revealed_scroller_measures_overflow_before_first_committed_frame() {
    let mut page = crate::WebView::new_headless(300, 180);
    page.set_html_no_js("<main class='off'><section><div></div></section></main>");
    page.add_stylesheet(".off{display:none}section{width:120px;height:40px;overflow:hidden}section div{width:420px;height:80px}");
    page.relayout();
    page.execute_js(&[String::from(r#"
        const pane=document.querySelector('section');
        document.querySelector('main').className='';
        globalThis.dims=[pane.clientWidth,pane.scrollWidth,pane.scrollHeight].join('/');
    "#)]);
    assert_eq!(page.js_runtime.engine().vm().get_global("dims").to_js_string(), "120/420/80");
}

#[test]
fn revealed_panel_keeps_rules_owned_outside_the_measurement_tree() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js(r#"<!doctype html><body>
        <main><p>one</p><p>two</p><p>three</p></main>
        <section style="display:none"><div></div></section>
        <style>section{position:fixed;top:0;width:100%} section div{height:72px}</style>
    </body>"#);
    page.relayout();
    page.execute_js(&[String::from(r#"
        const panel = document.querySelector("section");
        panel.style.display = "block";
        console.log(panel.offsetHeight, panel.getBoundingClientRect().height);
    "#)]);
    assert_eq!(page.js_console().join(" "), "72 72");
}

#[test]
fn hidden_table_keeps_computed_css_sizes_without_a_layout_box() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js(r#"<!doctype html><body>
        <section style="display:none"><table><tr><td>item</td></tr></table></section>
        <style>section table{width:420px;height:72px}</style>
    </body>"#);
    page.relayout();
    page.execute_js(&[String::from(r#"
        const table = document.querySelector("table");
        const style = window.getComputedStyle(table);
        console.log(style.width, style.height, table.offsetHeight, table.getBoundingClientRect().width);
    "#)]);
    assert_eq!(page.js_console().join(" "), "420px 72px 0 0");
}
