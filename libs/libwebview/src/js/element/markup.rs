//! Serialize detached HTML using the live child links, before layout commit.
use super::{
    extract_node_id, get_bridge, node_attributes, read_all_child_ids, read_tag_name,
    read_text_content,
};
use crate::dom::{Dom, NodeType};
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libjs::{JsValue, Vm};

fn escaped(out: &mut String, text: &str, attribute: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

enum Item {
    Node(i64, bool),
    End(String),
}

/// Content whose characters are not escaped.
fn is_raw(name: &str) -> bool {
    matches!(name, "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext")
}

/// Serialize a node of the committed document (HTML spec §13.3).
pub(in crate::js) fn serialize(dom: &Dom, id: usize, out: &mut String) {
    let node = &dom.nodes[id];
    match &node.node_type {
        NodeType::Comment(text) => {
            out.push_str("<!--");
            out.push_str(text);
            out.push_str("-->");
        }
        NodeType::Text(text) => {
            let parent = node.parent.and_then(|id| dom.tag(id));
            if parent.is_some_and(|tag| is_raw(&tag.tag_name().to_ascii_lowercase())) {
                out.push_str(text);
            } else {
                escaped(out, text, false);
            }
        }
        NodeType::Element { tag, attrs } => {
            let name = dom.raw_tag_name(id).unwrap_or(tag.tag_name());
            let name = spelling(name);
            out.push('<');
            out.push_str(&name);
            let svg = crate::inline_svg::element_name(&name).is_some();
            for attr in attrs.iter().filter(|attr| !attr.name.starts_with('\0')) {
                out.push(' ');
                out.push_str(if svg { crate::inline_svg::attribute_name(&attr.name) } else { &attr.name });
                out.push_str("=\"");
                escaped(out, &attr.value, true);
                out.push('"');
            }
            out.push('>');
            if tag.is_void() {
                return;
            }
            for &child in node.children.iter().filter(|&&id| !dom.is_shadow_root(id)) {
                serialize(dom, child, out);
            }
            out.push_str("</");
            out.push_str(&name);
            out.push('>');
        }
    }
}

/// Serialize what a node contains.
pub(in crate::js) fn contents(dom: &Dom, id: usize) -> String {
    let mut out = String::new();
    for &child in dom.nodes[id].children.iter().filter(|&&id| !dom.is_shadow_root(id)) {
        serialize(dom, child, &mut out);
    }
    out
}

fn spelling(name: &str) -> String {
    crate::inline_svg::element_name(name).map_or_else(|| name.to_ascii_lowercase(), String::from)
}

/// Templates are written with their content.
fn markup_children(vm: &mut Vm, id: i64, tag: &str) -> alloc::vec::Vec<i64> {
    if tag.eq_ignore_ascii_case("template") {
        super::components::content_ids(vm, id)
    } else {
        read_all_child_ids(vm, id)
    }
}

/// innerHTML or outerHTML of a node that is not part of the committed
/// document yet, or while changes to that document are still queued.
pub(super) fn live_html(vm: &mut Vm, outer: bool) -> Option<String> {
    let root = extract_node_id(&vm.current_this);
    let bridge = get_bridge(vm)?;
    let real = bridge.resolve_node_id(root);
    if real.is_some() && bridge.mutations.is_empty() {
        return None;
    }
    if real.is_none() {
        bridge.get_virtual(root)?;
    }
    let tag = read_tag_name(vm, root);
    let mut out = String::new();
    let mut seen = BTreeSet::new();
    let mut stack: Vec<_> = if outer {
        alloc::vec![Item::Node(root, false)]
    } else {
        markup_children(vm, root, &tag)
            .into_iter()
            .rev()
            .map(|id| Item::Node(id, matches!(tag.as_str(), "STYLE" | "SCRIPT")))
            .collect()
    };
    while let Some(item) = stack.pop() {
        let (id, raw) = match item {
            Item::End(name) => {
                out.push_str("</");
                out.push_str(&name);
                out.push('>');
                continue;
            }
            Item::Node(id, raw) => (id, raw),
        };
        if !seen.insert(id) {
            continue;
        }
        let name = spelling(&read_tag_name(vm, id));
        if name == "#text" || name == "#comment" {
            let live = get_bridge(vm)?
                .element_wrappers
                .get(&id)
                .map(|node| node.get_property("__dom_prop_textContent"));
            let text = match live {
                Some(JsValue::String(value)) => value,
                _ => read_text_content(vm, id).into(),
            };
            if name == "#comment" {
                out.push_str("<!--");
                out.push_str(&text);
                out.push_str("-->");
            } else if raw {
                out.push_str(&text);
            } else {
                escaped(&mut out, &text, false);
            }
            continue;
        }
        out.push('<');
        out.push_str(&name);
        let svg = crate::inline_svg::element_name(&name).is_some();
        for (key, value) in node_attributes(vm, id) {
            out.push(' ');
            out.push_str(if svg { crate::inline_svg::attribute_name(&key) } else { &key });
            out.push_str("=\"");
            escaped(&mut out, &value, true);
            out.push('"');
        }
        out.push('>');
        if !crate::dom::Tag::from_str(&name).is_void() {
            let raw = is_raw(&name);
            let children = markup_children(vm, id, &name);
            stack.push(Item::End(name));
            stack.extend(
                children
                    .into_iter()
                    .rev()
                    .map(|id| Item::Node(id, raw)),
            );
        }
    }
    Some(out)
}

#[cfg(test)]
#[test]
fn text_areas_hold_the_text_of_their_markup() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html(r#"<title>old</title><textarea id=t>a&amp;b</textarea><script>
        const log = [], make = () => document.createElement('textarea');
        let e = make(); e.innerHTML = 'x &lt;b&gt; &uuml; a&b'; log.push(e.value, e.childNodes.length);
        e = make(); e.innerHTML = '\n<i>a</i>'; log.push(e.value.length, e.innerHTML);
        e = make(); e.textContent = 'abc'; log.push(e.value, e.defaultValue);
        e = make(); e.append('de'); log.push(e.value + e.textLength);
        e = make(); e.value = 'typed'; e.innerHTML = 'abc'; log.push(e.value, e.textContent);
        log.push(t.value); t.innerHTML = '&lt;p&gt;'; log.push(t.value, t.innerHTML);
        document.querySelector('title').innerHTML = 'A &amp; B'; log.push(document.title);
    </script>"#);
    page.eval_js_for_devtools("log.join('|')");
    assert_eq!(page.js_console().last().unwrap(), "< x <b> \u{fc} a&b|1|9|\n&lt;i&gt;a&lt;/i&gt;|abc|abc|de2|typed|abc|a&b|<p>|&lt;p&gt;|A & B");
}
