//! References of drawings to elements outside of them.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Dom, NodeType, Tag};

/// Most bytes that a drawing takes over from others.
const LIMIT: usize = 256 * 1024;

/// `use` elements, paints, masks and clips may name an element of any other
/// drawing in the same tree. A rasterizer sees a single drawing, so it gets a
/// copy of what the drawing refers to. The index of names is made for the
/// first such reference.
pub struct LocalSvgRoots<'a> {
    dom: &'a Dom,
    names: Option<BTreeMap<&'a str, Vec<usize>>>,
}

impl<'a> LocalSvgRoots<'a> {
    pub fn new(dom: &'a Dom) -> Self {
        Self { dom, names: None }
    }

    pub fn prepare(&mut self, node: usize, mut inner: String) -> String {
        let mut wanted = references(&inner);
        if wanted.is_empty() {
            return inner;
        }
        let mut copies = String::new();
        let mut next = 0;
        while next < wanted.len() {
            let name = core::mem::take(&mut wanted[next]);
            next += 1;
            if defines(&inner, &name) || defines(&copies, &name) {
                continue;
            }
            // Copies of what holds the drawing itself would never end.
            let Some(target) = self.find(node, &name).filter(|&target| !self.holds(target, node)) else { continue };
            let copy = self.copy(target);
            if copy.len() > LIMIT - copies.len() {
                continue;
            }
            let inside = references(&copy);
            if inside.iter().any(|name| self.find(node, name).is_some_and(|target| self.holds(target, node))) {
                continue;
            }
            for name in inside {
                if !wanted.contains(&name) {
                    wanted.push(name);
                }
            }
            copies.push_str(&copy);
        }
        if !copies.is_empty() {
            inner.insert_str(0, &alloc::format!("<defs>{copies}</defs>"));
        }
        inner
    }

    /// The first element with this name in the tree of `node`. Shadow trees
    /// have names of their own.
    fn find(&mut self, node: usize, name: &str) -> Option<usize> {
        let dom = self.dom;
        let names = self.names.get_or_insert_with(|| {
            let mut names: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
            for id in 0..dom.nodes.len() {
                if let Some(name) = dom.attr(id, "id").filter(|name| !name.is_empty()) {
                    names.entry(name).or_default().push(id);
                }
            }
            names
        });
        let tree = tree_of(dom, node);
        names.get(name)?.iter().copied().find(|&id| tree_of(dom, id) == tree)
    }

    fn holds(&self, outer: usize, inner: usize) -> bool {
        core::iter::successors(Some(inner), |&id| self.dom.nodes.get(id)?.parent).any(|id| id == outer)
    }

    fn copy(&self, target: usize) -> String {
        let dom = self.dom;
        let mut out = String::new();
        let numbered = super::holds_text(dom, target, 0);
        if dom.tag(target) != Some(Tag::Svg) {
            super::write_xml(dom, target, &mut out, 0, numbered);
            return out;
        }
        // A whole drawing takes the size of the place where it is used.
        out.push_str("<symbol");
        if let NodeType::Element { attrs, .. } = &dom.nodes[target].node_type {
            for attr in attrs {
                if ["id", "class", "fill", "stroke", "style", "viewbox"].iter().any(|name| attr.name.eq_ignore_ascii_case(name)) {
                    out.push(' ');
                    out.push_str(super::attribute_name(&attr.name));
                    out.push_str("=\"");
                    super::escape_xml(&attr.value, &mut out);
                    out.push('"');
                }
            }
        }
        out.push('>');
        for &child in &dom.nodes[target].children {
            super::write_xml(dom, child, &mut out, 0, numbered);
        }
        out.push_str("</symbol>");
        out
    }
}

/// The shadow root above a node, or the topmost node.
fn tree_of(dom: &Dom, node: usize) -> usize {
    let mut id = node;
    while !dom.is_shadow_root(id) {
        match dom.nodes[id].parent {
            Some(parent) => id = parent,
            None => break,
        }
    }
    id
}

fn defines(markup: &str, name: &str) -> bool {
    markup.contains(&alloc::format!(" id=\"{name}\""))
}

/// Names in `href="#name"` and `url(#name)`, each once.
fn references(markup: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (at, _) in markup.match_indices('#') {
        let (before, rest) = (&markup[..at], &markup[at + 1..]);
        let before = before.strip_suffix("&quot;").unwrap_or(before.trim_end_matches(['\'', '"', ' ']));
        let end = if before.ends_with("url(") {
            rest.find([')', '\'', '"', '&', ' '])
        } else if before.ends_with("href=") {
            rest.find('"')
        } else {
            continue;
        };
        let name = &rest[..end.unwrap_or(0)];
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(String::from(name));
        }
    }
    names
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use crate::WebView;

    fn prepared(view: &WebView, id: &str) -> String {
        let dom = view.dom().unwrap();
        let node = (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap();
        LocalSvgRoots::new(dom).prepare(node, super::super::inner_markup(dom, node).unwrap())
    }

    #[test]
    fn any_element_of_another_drawing_can_be_used() {
        let mut view = WebView::new_headless(400, 200);
        view.set_html_no_js(r##"<svg style="display:none"><defs><linearGradient id="g"><stop stop-color="red"/></linearGradient>
            <symbol id="s" viewBox="0 0 9 9"><use href="#p"/></symbol><path id="p" d="M0 0h9" fill="url(#g)"/></defs></svg>
            <svg id="a"><use href="#s"/></svg><svg id="b"><use xlink:href="#p"/></svg><svg id="c"><rect fill="url('#g')"/></svg>
            <svg id="d"><use href="#d"/><use href="#none"/></svg><svg id="e"><path id="p"/><use href="#p"/></svg>"##);
        let a = prepared(&view, "a");
        assert!(a.contains("<symbol id=\"s\" viewBox=") && a.contains("<path id=\"p\"") && a.contains("<linearGradient id=\"g\""), "{a}");
        assert!(a.ends_with("</defs><use href=\"#s\"/>"), "{a}");
        assert!(!prepared(&view, "b").contains("<symbol"));
        assert!(prepared(&view, "c").starts_with("<defs><linearGradient"));
        for own in ["d", "e"] {
            assert!(!prepared(&view, own).contains("<defs>"), "{own}");
        }
    }

    #[test]
    fn references_are_found_in_attributes_and_styles() {
        let found = references(r##"<a href="#x y"/><b fill="#fff" style="mask:url(&quot;#m&quot;);clip-path:url( #c )" xlink:href="#x y"/><i href="p#q"/>"##);
        assert_eq!(found, ["x y", "m", "c"]);
    }
}
