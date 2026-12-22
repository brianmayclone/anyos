//! Serialize detached HTML using the live child links, before layout commit.
use super::{
    extract_node_id, get_bridge, node_attributes, read_all_child_ids, read_tag_name,
    read_text_content,
};
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use libjs::{JsValue, Vm};

fn escaped(out: &mut String, text: &str, attribute: bool) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
}

enum Item {
    Node(i64, bool),
    End(String),
}

pub(super) fn detached_inner_html(vm: &mut Vm) -> Option<String> {
    let root = extract_node_id(&vm.current_this);
    if root >= 0 {
        return None;
    }
    let bridge = get_bridge(vm)?;
    if bridge.resolve_node_id(root).is_some() {
        return None;
    }
    match bridge.get_virtual(root)?.tag.as_str() {
        "TEMPLATE" | "STYLE" | "SCRIPT" | "TITLE" | "TEXTAREA" => return None,
        _ => {}
    }
    let mut out = String::new();
    let mut seen = BTreeSet::new();
    let mut stack: Vec<_> = read_all_child_ids(vm, root)
        .into_iter()
        .rev()
        .map(|id| Item::Node(id, false))
        .collect();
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
        let name = read_tag_name(vm, id).to_ascii_lowercase();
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
        for (key, value) in node_attributes(vm, id) {
            out.push(' ');
            out.push_str(&key);
            out.push_str("=\"");
            escaped(&mut out, &value, true);
            out.push('"');
        }
        out.push('>');
        if !crate::dom::Tag::from_str(&name).is_void() {
            let raw = matches!(
                name.as_str(),
                "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext"
            );
            stack.push(Item::End(name));
            stack.extend(
                read_all_child_ids(vm, id)
                    .into_iter()
                    .rev()
                    .map(|id| Item::Node(id, raw)),
            );
        }
    }
    Some(out)
}
