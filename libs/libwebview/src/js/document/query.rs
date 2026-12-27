//! Tree-order lookup against committed DOM nodes and pending script edits.
use super::super::lists::{self, List};
use super::selector::Key;
use super::{element, get_bridge, selector, Dom, JsValue, Tag, Vec, Vm};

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

    /// Names that lead to every element this finds, or None if any may match.
    fn keys(&self) -> Option<Vec<Key<'_>>> {
        match self {
            Self::Id(id) => Some(alloc::vec![Key::Id(id)]),
            Self::Classes(classes) => Some(classes.split_ascii_whitespace().next().map(Key::Class).into_iter().collect()),
            Self::Css(css) => css.keys(),
            Self::Name(name) => Some(alloc::vec![Key::Attribute("name", name)]),
            Self::Tag("*") => None,
            Self::Tag(tag) => Some(alloc::vec![Key::Tag(tag)]),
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

    /// The one element of the document that matches, or none. The outer None
    /// asks for a walk through the tree, which knows the order of several.
    fn only(&self, bridge: &super::super::DomBridge, scratch: &selector::Query) -> Option<Option<i64>> {
        const MANY: usize = 64;
        let (dom, pending, keys) = (bridge.dom(), &scratch.pending, self.keys()?);
        if keys.iter().map(|key| key.count(dom)).sum::<usize>() > MANY {
            return None;
        }
        // The document stays as it is during a turn. Only the nodes with
        // queued attributes can have other names than at its start.
        let mut nodes: Vec<usize> = keys.iter().flat_map(|key| key.nodes(dom)).chain(pending.changed()).collect();
        nodes.sort_unstable();
        nodes.dedup();
        // The committed node of a virtual one is among those above.
        // A script that keeps making new contents leaves more behind than a
        // walk through the document would see. A look at one of them takes
        // much less time than a step of that walk.
        let created = bridge.virtual_nodes.open(&bridge.real_node_ids, (dom.nodes.len() / 8).max(2048), |node| {
            keys.iter().any(|key| key.is_on(node))
        })?;
        if nodes.len() + created.len() > MANY {
            return None;
        }
        let mut found = None;
        for node in nodes.into_iter().map(|node| node as i64).chain(created) {
            if self.matches_now(bridge, node, scratch) && Self::in_document(bridge, pending, node)? {
                if found.is_some() {
                    return None;
                }
                found = Some(node);
            }
        }
        Some(found)
    }

    /// Match a node that may be new or have changed attributes.
    fn matches_now(&self, bridge: &super::super::DomBridge, node: i64, scratch: &selector::Query) -> bool {
        if let Self::Css(css) = self {
            return css.matches_live(bridge, node, scratch);
        }
        let dom = bridge.dom();
        match (bridge.resolve_node_id(node), self.attribute()) {
            (Some(real), Some(name)) => dom.tag(real).is_some()
                && scratch.pending.attr(dom, real, name).is_some_and(|value| self.matches_value(value)),
            (Some(real), None) => self.matches(dom, real, scratch),
            (None, attribute) => bridge.get_virtual(node).is_some_and(|own| match attribute {
                Some(name) => own.attrs.iter()
                    .any(|(known, value)| known.eq_ignore_ascii_case(name) && self.matches_value(value)),
                None => self.matches_value(&own.tag),
            }),
        }
    }

    /// Whether a walk from the document's root arrives at this node. None if
    /// the recorded changes do not tell.
    pub(super) fn in_document(bridge: &super::super::DomBridge, pending: &selector::Pending, node: i64) -> Option<bool> {
        let dom = bridge.dom();
        if pending.renamed {
            return None;
        }
        let mut at = node;
        for _ in 0..=dom.nodes.len() + bridge.virtual_nodes.len() {
            if at == 0 {
                return Some(true);
            }
            let real = bridge.resolve_node_id(at);
            let parent = match (pending.parents.get(&at), real) {
                (Some((None, _)), _) => return Some(false),
                (Some((Some(parent), moved)), _) => {
                    if pending.cleared.get(parent).is_some_and(|i| i > moved) {
                        return Some(false);
                    }
                    *parent
                }
                (None, Some(real)) => {
                    let Some(parent) = dom.nodes.get(real)?.parent else { return Some(false) };
                    if pending.cleared.contains_key(&(parent as i64)) {
                        return Some(false);
                    }
                    parent as i64
                }
                (None, None) => return None,
            };
            // Shadow trees and the contents of templates are not part of it.
            let hidden = match real {
                Some(real) => dom.is_shadow_root(real),
                None => bridge.get_virtual(at)?.attrs.iter().any(|(name, _)| name == element::components::SHADOW),
            };
            let inert = match bridge.resolve_node_id(parent) {
                Some(real) => dom.tag(real) == Some(Tag::Template),
                None => bridge.get_virtual(parent)?.tag.eq_ignore_ascii_case("template"),
            };
            if hidden || inert {
                return Some(false);
            }
            at = parent;
        }
        None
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
        let scratch = selector::Query::live(bridge, 0);
        let pending = scratch.pending.clone();
        if roots.is_none() && !pending.is_in_place() {
            let known = self.only(bridge, &scratch);
            #[cfg(test)]
            if let Some(found) = known {
                let mut all = Vec::new();
                self.walk(bridge, &scratch, None, |node| { all.push(node); true });
                assert_eq!(Vec::from_iter(found), all);
            }
            if let Some(found) = known {
                if let Some(node) = found {
                    emit(node);
                }
                return;
            }
        }
        self.walk(bridge, &scratch, roots, emit);
    }

    fn walk(
        &self,
        bridge: &super::super::DomBridge,
        scratch: &selector::Query,
        roots: Option<Vec<(i64, Option<i64>)>>,
        mut emit: impl FnMut(i64) -> bool,
    ) {
        let dom = bridge.dom();
        let pending = &scratch.pending;
        let (parents, cleared) = (&pending.parents, &pending.cleared);
        let attr = self.attribute();
        if roots.is_none() && pending.is_in_place() {
            let matches = |node: usize| match attr {
                Some(name) => dom.tag(node).is_some()
                    && pending.attr(dom, node, name).is_some_and(|value| self.matches_value(value)),
                None => self.matches(dom, node, scratch),
            };
            let changed: Vec<usize> = pending.changed().collect();
            let found = selector::find_along(dom, 0, self.keys(), &changed, matches);
            #[cfg(test)]
            let mut everywhere = selector::document_order(dom).filter(|&node| matches(node));
            for node in found {
                #[cfg(test)]
                assert_eq!(everywhere.next(), Some(node));
                if !emit(node as i64) {
                    return;
                }
            }
            #[cfg(test)]
            assert_eq!(everywhere.next(), None);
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
                    || dom.is_shadow_root(real)
                {
                    continue;
                }
                (
                    match self {
                        Self::Css(css) => css.matches_live(bridge, node, scratch),
                        _ => match attr {
                            Some(name) => pending.attr(dom, real, name).is_some_and(|value| self.matches_value(value)),
                            None => self.matches(dom, real, scratch),
                        },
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
                        Self::Css(css) => css.matches_live(bridge, node, scratch),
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
            if current && !emit(node) {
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
        crate::js::lists::iterate_by_index(&mut o, "HTMLAllCollection");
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

#[test]
fn ids_follow_the_changes_of_a_script() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main><p id=a>1</p><p id=b>2</p><p id=b>3</p><p>4</p></main>");
    page.execute_js(&[String::from(r#"
        const at = id => { const e = document.getElementById(id); return e && e.textContent };
        const p = document.querySelectorAll('p');
        console.log(at('a'), at('b'), at('c'), at(''));
        p[0].id = 'c'; p[3].id = 'a';
        console.log(at('a'), at('b'), at('c'));
        p[1].remove(); p[3].removeAttribute('id');
        console.log(at('a'), at('b'));
        const n = document.createElement('p'); n.id = 'a'; n.textContent = 'new';
        console.log(at('a')); p[2].before(n); console.log(at('a'));
        p[2].id = 'a'; console.log(at('a')); n.remove(); console.log(at('a'), at('b'));
    "#)]);
    page.execute_js(&[String::from("console.log(at('a'), at('b'), at('c'))")]);
    assert_eq!(page.js_console().join(" "), "1 2 null null 4 2 1 null 3 null new new 3 null 3 null 1");
}

/// Each callback sees what the ones before it changed, although the page
/// only takes over the changes after the whole round.
#[test]
fn callbacks_of_one_round_see_earlier_changes() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html(r#"<p id=old class=a>x</p><div id=box></div><script>
        const log = [], find = id => !!document.getElementById(id);
        setTimeout(() => {
            const made = document.createElement('i');
            made.id = 'made'; made.textContent = 'new';
            box.append(made); old.className = 'b'; old.id = 'other';
            Promise.resolve().then(() => log.push('reaction'));
        });
        setTimeout(() => {
            log.push(find('made'), find('old'), find('other'), document.querySelector('.b') !== null, box.innerHTML,
                box.childNodes.length, document.querySelectorAll('i').length);
            made.remove();
        });
        setTimeout(() => log.push(find('made'), box.childNodes.length));
    </script>"#);
    for _ in 0..4 {
        page.run_timers_with_budget(16, 8);
    }
    page.eval_js_for_devtools("log.join() + ' ' + find('made') + box.childNodes.length");
    assert_eq!(page.js_console().last().unwrap(),
        "< reaction,true,false,true,true,<i id=\"made\">new</i>,1,1,false,0 false0");
}
