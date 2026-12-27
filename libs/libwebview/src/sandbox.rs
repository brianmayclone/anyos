//! The `sandbox` attribute of embedded pages.
//! https://html.spec.whatwg.org/multipage/browsers.html#sandboxing

use crate::dom::{Dom, NodeId};

/// Whether the page in this frame may run scripts.
///
/// A sandbox without `allow-same-origin` gives the page an origin nobody
/// shares. We have no such origin yet, so scripts would reach the storage and
/// the server of the real one. They stay off then.
pub fn runs_scripts(dom: &Dom, frame: NodeId) -> bool {
    dom.attr(frame, "sandbox").is_none_or(|flags| {
        let allows = |wanted: &str| flags.split_ascii_whitespace().any(|flag| flag.eq_ignore_ascii_case(wanted));
        allows("allow-scripts") && allows("allow-same-origin")
    })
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
    }
}
