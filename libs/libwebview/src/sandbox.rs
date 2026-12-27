//! The `sandbox` attribute of embedded pages.
//! https://html.spec.whatwg.org/multipage/browsers.html#sandboxing

use crate::dom::{Dom, NodeId};

/// Whether the page in this frame may run scripts.
///
/// A sandbox without `allow-same-origin` gives the page an origin nobody
/// shares. We have no such origin yet, so scripts would reach the storage and
/// the server of the real one. They stay off then.
pub fn runs_scripts(dom: &Dom, frame: NodeId) -> bool {
    allows(dom, frame, "allow-scripts") && allows(dom, frame, "allow-same-origin")
}

/// Whether an address in this frame may lead to a file to keep.
pub fn saves_files(dom: &Dom, frame: NodeId) -> bool {
    allows(dom, frame, "allow-downloads")
}

fn allows(dom: &Dom, frame: NodeId, wanted: &str) -> bool {
    dom.attr(frame, "sandbox")
        .is_none_or(|flags| flags.split_ascii_whitespace().any(|flag| flag.eq_ignore_ascii_case(wanted)))
}

#[test]
fn scripts_need_both_permissions() {
    for (attribute, expected) in [
        ("", true),
        ("sandbox", false),
        ("sandbox=allow-scripts", false),
        ("sandbox='allow-same-origin allow-forms'", false),
        ("sandbox='allow-forms\nALLOW-Scripts  allow-same-origin'", true),
        ("sandbox='allow-scripts,allow-same-origin'", false),
    ] {
        let dom = crate::html::parse(&alloc::format!("<iframe {attribute}></iframe>"));
        let frame = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(crate::dom::Tag::Iframe)).unwrap();
        assert_eq!(runs_scripts(&dom, frame), expected, "{attribute}");
        assert_eq!(saves_files(&dom, frame), attribute.is_empty(), "{attribute}");
    }
}
