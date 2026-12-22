//! The indicated part of a document (HTML, 7.4.6.4).
use crate::dom::{Dom, NodeId, Tag};
use alloc::{string::String, vec::Vec};

/// Percent-decode the text behind `#`.
pub(crate) fn decode(fragment: &str) -> String {
    let bytes = fragment.strip_prefix('#').unwrap_or(fragment).as_bytes();
    let digit = |at: usize| bytes.get(at).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, _, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn is_top(name: &str) -> bool {
    name.is_empty() || name.eq_ignore_ascii_case("top")
}

pub(crate) fn target(dom: &Dom, name: &str) -> Option<NodeId> {
    if name.is_empty() {
        return None;
    }
    let find = |attribute: &str, anchor: bool| {
        (0..dom.nodes.len()).find(|&id| {
            dom.tag(id).is_some_and(|tag| !anchor || tag == Tag::A) && dom.attr(id, attribute) == Some(name)
        })
    };
    find("id", false).or_else(|| find("name", true))
}
