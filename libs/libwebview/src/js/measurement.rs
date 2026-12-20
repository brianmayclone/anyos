//! Measure a previously hidden subtree between a visibility change and the
//! next layout. The worker borrows the document and cannot flush UI state.
use super::{DomBridge, DomMutation, JsRuntime};
use crate::{
    dom::Dom,
    style::{Display, PreparedStylesheets},
};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};

#[derive(Default)]
pub(super) struct PendingLayout {
    css: Option<Arc<PreparedStylesheets>>,
    width: i32,
    height: i32,
    revision: usize,
    passes: usize,
    sizes: BTreeMap<usize, [i32; 2]>,
}

impl PendingLayout {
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
    pub(super) fn revealed_size(&mut self, node: i64) -> Option<[i32; 2]> {
        let id = self.resolve_node_id(node)?;
        let revision = self.mutations.len();
        if self.measurement.revision == revision {
            if let Some(size) = self.measurement.sizes.get(&id) {
                return Some(*size);
            }
        } else {
            self.measurement.sizes.clear();
            self.measurement.revision = revision;
        }
        // Never allow a script to cause unbounded synchronous layout work.
        if revision == 0 || revision > 4096 || self.measurement.passes >= 4 {
            return None;
        }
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
        self.measurement.passes += 1;
        self.measure_revealed(root)?;
        self.measurement.sizes.get(&id).copied()
    }

    fn measure_revealed(&mut self, root: usize) -> Option<()> {
        let css = self.measurement.css.as_ref()?;
        let source = self.dom();
        let mut dom = Dom::new();
        dom.has_doctype = source.has_doctype;
        let mut map = BTreeMap::new();
        // Keep the ancestry for selectors, inheritance and containing blocks.
        let mut parents = Vec::new();
        let mut parent = source.get(root).parent;
        while let Some(n) = parent {
            parents.push(n);
            parent = source.get(n).parent;
        }
        let mut outer = None;
        for n in parents.into_iter().rev() {
            let copy = dom.add_node(source.get(n).node_type.clone(), outer);
            map.insert(n, copy);
            outer = Some(copy);
        }
        let mut stack = alloc::vec![(root, outer, 0)];
        while let Some((n, p, depth)) = stack.pop() {
            let original = source.nodes.get(n)?;
            if depth > 96 || map.len() + stack.len() + original.children.len() >= 2048 {
                return None;
            }
            let copy = dom.add_node(original.node_type.clone(), p);
            map.insert(n, copy);
            stack.extend(
                original
                    .children
                    .iter()
                    .rev()
                    .map(|&child| (child, Some(copy), depth + 1)),
            );
        }
        for m in &self.mutations {
            let Some(&n) = target(m)
                .and_then(|i| self.resolve_node_id(i))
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
        let (w, h) = (self.measurement.width, self.measurement.height);
        let (styles, mut pseudo) =
            crate::style::resolve_styles_prepared(&dom, css, w, h, &mut Vec::new());
        let layout =
            crate::layout::layout(&dom, &styles, &mut pseudo, w, h, &crate::ImageCache::new());
        let mut sizes = alloc::vec![[0,0];dom.nodes.len()];
        let mut boxes = alloc::vec![&layout];
        while let Some(b) = boxes.pop() {
            if let Some(slot) = b.node_id.and_then(|i| sizes.get_mut(i)) {
                *slot = [b.width.max(0), b.height.max(0)];
            }
            boxes.extend(b.children.iter().rev());
        }
        let start = map[&root];
        for (original, copy) in map {
            if copy >= start {
                self.measurement.sizes.insert(original, sizes[copy]);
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
