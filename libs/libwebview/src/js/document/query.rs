//! Tree-order lookup against committed DOM nodes and pending script edits.
use super::super::lists::{self, List};
use super::{element, get_bridge, selector, Dom, DomMutation, JsValue, Tag, Vec, Vm};
use alloc::collections::BTreeMap;

pub(super) enum Query<'a> {
    Id(&'a str),
    Classes(&'a str),
    Tag(&'a str),
    Name(&'a str),
    Css(selector::Selector<'a>),
}

impl<'a> Query<'a> {
    /// Only unescaped, single-component CSS selectors share this path.
    pub(super) fn simple(selector: &'a str) -> Option<Self> {
        let s = selector.trim();
        let (query, value) = match s.as_bytes().first()? {
            b'#' => (Self::Id(&s[1..]), &s[1..]),
            b'.' => (Self::Classes(&s[1..]), &s[1..]),
            _ => (Self::Tag(s), s),
        };
        if !value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            || !value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            return None;
        }
        Some(query)
    }

    /// None after raising a SyntaxError.
    pub(super) fn parse(vm: &mut Vm, selector: &'a str) -> Option<Self> {
        match Self::simple(selector) {
            Some(query) => Some(query),
            None => element::parse_selector(vm, selector).map(Self::Css),
        }
    }

    fn attribute(&self) -> Option<&'static str> {
        match self {
            Self::Id(_) => Some("id"),
            Self::Classes(_) => Some("class"),
            Self::Name(_) => Some("name"),
            Self::Tag(_) | Self::Css(_) => None,
        }
    }

    fn matches_value(&self, value: &str) -> bool {
        match self {
            Self::Id(id) => !id.is_empty() && *id == value,
            Self::Name(name) => *name == value,
            Self::Classes(classes) => {
                let mut tokens = classes.split_ascii_whitespace().peekable();
                tokens.peek().is_some()
                    && tokens.all(|c| value.split_ascii_whitespace().any(|v| v == c))
            }
            Self::Tag(tag) => *tag == "*" || value.eq_ignore_ascii_case(tag),
            Self::Css(_) => false,
        }
    }

    fn matches(&self, dom: &Dom, node: usize, scratch: &selector::Query) -> bool {
        match self {
            Self::Tag("*") => dom.tag(node).is_some(),
            Self::Css(css) => css.matches(dom, node, scratch),
            Self::Tag(tag) => dom.has_tag_name(node, tag),
            _ => self
                .attribute()
                .and_then(|a| dom.attr(node, a))
                .is_some_and(|v| self.matches_value(v)),
        }
    }

    pub(super) fn document(&self, vm: &mut Vm, all: bool) -> JsValue {
        self.run(vm, all, None)
    }

    pub(super) fn fragment(&self, vm: &mut Vm) -> JsValue {
        let root = vm.current_this.clone();
        element::ensure_children(vm, &root);
        let JsValue::Array(children) = root.get_property("childNodes") else {
            return JsValue::Null;
        };
        let stack = children
            .borrow()
            .elements
            .values()
            .rev()
            .map(|child| (element::extract_node_id_pub(child), None))
            .collect();
        self.run(vm, false, Some(stack))
    }

    fn run(&self, vm: &mut Vm, all: bool, roots: Option<Vec<(i64, Option<i64>)>>) -> JsValue {
        let mut results = Vec::new();
        if let Some(bridge) = get_bridge(vm) {
            self.visit(bridge, roots, |node| {
                results.push(node);
                all
            });
        }
        if all {
            let nodes = results.into_iter().map(|n| element::make_element(vm, n)).collect();
            let list = match self {
                Self::Tag(_) | Self::Classes(_) => List::Collection,
                _ => List::Nodes,
            };
            lists::make(vm, list, nodes)
        } else {
            results
                .first()
                .map_or(JsValue::Null, |&node| element::make_element(vm, node))
        }
    }

    /// The JS thread does not own the layout DOM. Its live child collections
    /// already reflect inserts and moves. Overlay pending attribute writes and
    /// parent links, without cloning untouched subtrees or creating wrappers.
    pub(super) fn visit(
        &self,
        bridge: &super::super::DomBridge,
        roots: Option<Vec<(i64, Option<i64>)>>,
        mut emit: impl FnMut(i64) -> bool,
    ) {
        let dom = bridge.dom();
        let scratch = selector::Query::live(bridge, 0);
        let mut matches = BTreeMap::new();
        let mut parents = BTreeMap::new();
        let mut cleared = BTreeMap::new();
        let attr = self.attribute();
        for (index, change) in bridge.mutations.iter().enumerate() {
            match change {
                DomMutation::SetAttribute {
                    node_id,
                    name,
                    value,
                } if attr.is_some_and(|a| name.eq_ignore_ascii_case(a)) => {
                    matches.insert(*node_id, self.matches_value(value));
                }
                DomMutation::RemoveAttribute { node_id, name }
                    if attr.is_some_and(|a| name.eq_ignore_ascii_case(a)) =>
                {
                    matches.insert(*node_id, false);
                }
                DomMutation::AppendChild {
                    parent_id,
                    child_id,
                }
                | DomMutation::InsertBefore {
                    parent_id,
                    new_child_id: child_id,
                    ..
                } => {
                    parents.insert(*child_id, (Some(*parent_id), index));
                }
                DomMutation::ReplaceChild {
                    parent_id,
                    new_child_id,
                    old_child_id,
                } => {
                    parents.insert(*old_child_id, (None, index));
                    parents.insert(*new_child_id, (Some(*parent_id), index));
                }
                DomMutation::RemoveNode { node_id }
                | DomMutation::RemoveChild {
                    child_id: node_id, ..
                }
                | DomMutation::SetOuterHTML { node_id, .. } => {
                    parents.insert(*node_id, (None, index));
                }
                DomMutation::SetTextContent { node_id, .. }
                | DomMutation::SetInnerHTML { node_id, .. } => {
                    cleared.insert(*node_id, index);
                }
                _ => {}
            }
        }
        if roots.is_none() && matches.is_empty() && parents.is_empty() && cleared.is_empty() {
            for node in selector::document_order(dom) {
                if self.matches(dom, node, &scratch) && !emit(node as i64) {
                    break;
                }
            }
            return;
        }
        let mut stack = roots.unwrap_or_else(|| alloc::vec![(0, None)]);
        // Do not loop indefinitely if a malformed pending move created a cycle.
        let mut budget = dom.nodes.len() + bridge.virtual_nodes.len();
        while let Some((node, parent)) = stack.pop() {
            if let Some(parent) = parent {
                if let Some((target, moved)) = parents.get(&node) {
                    if *target != Some(parent) || cleared.get(&parent).is_some_and(|i| i > moved) {
                        continue;
                    }
                } else if cleared.contains_key(&parent) {
                    continue;
                }
            }
            if budget == 0 {
                break;
            }
            let (current, template) = if let Some(real) = bridge.resolve_node_id(node) {
                if real >= dom.nodes.len()
                    || dom.tag(real).is_none()
                    || dom.attr(real, element::components::SHADOW).is_some()
                {
                    continue;
                }
                (
                    match self {
                        Self::Css(css) => css.matches_live(bridge, node, &scratch),
                        _ => self.matches(dom, real, &scratch),
                    },
                    dom.tag(real) == Some(Tag::Template),
                )
            } else if let Some(v) = bridge.get_virtual(node) {
                if v.tag.starts_with('#')
                    || v.attrs
                        .iter()
                        .any(|(name, _)| name == element::components::SHADOW)
                {
                    continue;
                }
                let found = match attr {
                    Some(a) => v.attrs.iter().any(|(name, value)| {
                        name.eq_ignore_ascii_case(a) && self.matches_value(value)
                    }),
                    None => match self {
                        Self::Css(css) => css.matches_live(bridge, node, &scratch),
                        _ => self.matches_value(&v.tag),
                    },
                };
                (found, v.tag.eq_ignore_ascii_case("template"))
            } else {
                continue;
            };
            // Text nodes created during this turn need not have entries in
            // the virtual arena. Count only actual element visits.
            budget -= 1;
            if matches.get(&node).copied().unwrap_or(current) && !emit(node) {
                return;
            }
            if template {
                continue;
            }
            if let Some(handle) = bridge.element_wrappers.get(&node) {
                if let JsValue::Array(children) = handle.get_property("childNodes") {
                    stack.extend(
                        children
                            .borrow()
                            .elements
                            .values()
                            .rev()
                            .map(|child| (element::extract_node_id_pub(child), Some(node))),
                    );
                    continue;
                }
            }
            if let Some(real) = bridge.resolve_node_id(node) {
                stack.extend(
                    dom.get(real)
                        .children
                        .iter()
                        .rev()
                        .map(|&child| (child as i64, Some(node))),
                );
            } else if let Some(v) = bridge.get_virtual(node) {
                stack.extend(v.child_ids.iter().rev().map(|&child| (child, Some(node))));
            }
        }
    }
}

// Keep this lazy. A page may compare values to document.all thousands of
// times without ever needing an element wrapper or a tree traversal.
pub(super) fn document_all() -> JsValue {
    use super::{native_fn, Property};
    let collection = JsValue::new_object();
    if let JsValue::Object(o) = &collection {
        let mut o = o.borrow_mut();
        o.internal_tag = Some(libjs::value::HTML_DDA_TAG.into());
        o.properties.insert("length".into(), Property::accessor(
            Some(native_fn("get length", all_length)), None,
        ));
        o.set_hidden("item".into(), native_fn("item", all_item));
        o.set_hidden("namedItem".into(), native_fn("namedItem", all_named));
        o.set_hidden("\0index".into(), native_fn("get index", |vm, _| {
            let Ok(index) = vm.current_property_name.parse() else { return JsValue::Undefined };
            all_index(vm, index).unwrap_or(JsValue::Undefined)
        }));
    }
    collection
}

fn all_length(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let mut count = 0usize;
    if let Some(bridge) = get_bridge(vm) {
        Query::Tag("*").visit(bridge, None, |_| {
            count += 1;
            true
        });
    }
    JsValue::Number(count as f64)
}

fn all_index(vm: &mut Vm, mut index: usize) -> Option<JsValue> {
    let mut found = None;
    Query::Tag("*").visit(get_bridge(vm)?, None, |id| {
        if index == 0 {
            found = Some(id);
            return false;
        }
        index -= 1;
        true
    });
    found.map(|id| element::make_element(vm, id))
}

fn all_item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(value) = args.first() else { return JsValue::Null };
    let key = value.to_js_string();
    if let Ok(index) = key.parse::<u32>() {
        if index != u32::MAX && alloc::format!("{index}") == key {
            return all_index(vm, index as usize).unwrap_or(JsValue::Null);
        }
    }
    all_named(vm, args)
}

fn all_named(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = super::arg_string(vm, args, 0);
    if name.is_empty() {
        return JsValue::Null;
    }
    let item = Query::Id(&name).document(vm, false);
    if item.is_nullish() {
        Query::Name(&name).document(vm, false)
    } else {
        item
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn legacy_collection_is_falsy_but_distinct_from_missing_values() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main id='results'></main>");
    page.execute_js(&[alloc::string::String::from(r#"
        const all = document.all;
        console.log(typeof all, !all, all == null, undefined == all,
            all !== undefined, all !== null, all === document.all);
        const count = all.length;
        const el = document.createElement('span');
        document.querySelector("main").appendChild(el);
        console.log(all.length === count + 1, all.item(count) === el,
                    all[count] === el, all.namedItem("results") === el.parentNode);
    "#)]);
    assert_eq!(page.js_console().join(" "), "undefined true true true true true true true true true true");
}

#[test]
fn document_selector_chains_observe_subtree_insertion_and_removal() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const root = document.querySelector('main');
        const list = document.createElement('ul');
        list.id = 'list';
        list.innerHTML = '<li>First</li><li>Second</li>';
        console.log(document.querySelectorAll('#list li').length);
        root.appendChild(list);
        const items = document.querySelectorAll('#list li');
        console.log(items.length, document.querySelector('#list > li') === list.firstChild,
                    items.length && items[1].textContent);
        root.removeChild(list);
        console.log(items.length, document.querySelector('#list li') === null);
    "#)]);
    assert_eq!(page.js_console().join(" "), "0 2 true Second 2 true");
}

#[test]
fn compound_document_queries_track_attribute_edits_before_commit() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main><article id='entry' class='pending' hidden></article></main>");
    page.execute_js(&[String::from(r#"
        const node = document.querySelector('#entry');
        node.setAttribute('class', 'ready');
        node.removeAttribute('hidden');
        const q = 'article#entry.ready:not([hidden])';
        console.log(document.querySelector(q) === node, node.matches(q),
                    document.querySelectorAll('#entry.pending').length,
                    document.querySelector('main').querySelector(q) === node);
        node.setAttribute('hidden', '');
        console.log(document.querySelector(q) === null);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true 0 true true");
}
