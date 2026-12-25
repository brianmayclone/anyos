//! Parts of an element that exist without generated content: what lies behind
//! a dialog, the hint in a text field and the marker of a list item.
//! https://www.w3.org/TR/css-pseudo-4/

use super::{ComputedStyle, Display, PseudoStyles};
use crate::css::PseudoElement;
use crate::dom::Tag;

/// The only part of this kind an element with this style can have.
pub(crate) fn of(tag: Tag, style: &ComputedStyle) -> Option<PseudoElement> {
    match tag {
        Tag::Dialog => Some(PseudoElement::Backdrop),
        Tag::Input | Tag::Textarea => Some(PseudoElement::Placeholder),
        _ if style.display == Display::ListItem => Some(PseudoElement::Marker),
        _ => None,
    }
}

/// Whether a rule makes the pseudo-element without a `content` declaration.
pub(crate) fn needs_no_content(part: PseudoElement) -> bool {
    !matches!(part, PseudoElement::Before | PseudoElement::After | PseudoElement::Unknown)
}

/// What the default style sheet says.
pub(crate) fn set_defaults(part: PseudoElement, style: &mut ComputedStyle) {
    match part {
        PseudoElement::Backdrop => {
            style.display = Display::Block;
            style.background_color = BACKDROP;
        }
        PseudoElement::Placeholder => style.color = PLACEHOLDER,
        _ => {}
    }
}

pub(crate) const BACKDROP: u32 = 0x1A00_0000;
pub(crate) const PLACEHOLDER: u32 = 0xFF75_7575;

impl PseudoStyles {
    /// The style of a part, if a rule of the page applies to it.
    pub(crate) fn part(&self, id: usize) -> Option<&ComputedStyle> {
        self.parts.get(&id).map(|style| &**style)
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::LayoutBox;
    use crate::WebView;

    fn find<'a>(bx: &'a LayoutBox, wanted: &dyn Fn(&LayoutBox) -> bool) -> Option<&'a LayoutBox> {
        if wanted(bx) {
            return Some(bx);
        }
        bx.children.iter().find_map(|child| find(child, wanted))
    }

    fn node_of(page: &WebView, id: &str) -> usize {
        let dom = page.dom().unwrap();
        (0..dom.nodes.len()).find(|&node| dom.attr(node, "id") == Some(id)).unwrap()
    }

    fn look(page: &WebView, id: &str) -> (Option<alloc::string::String>, Option<(u32, i32)>) {
        let node = node_of(page, id);
        let bx = find(page.layout_root_ref().unwrap(), &|bx| bx.node_id == Some(node) && !bx.effects.is_backdrop).unwrap();
        (bx.list_marker.clone(), bx.effects.part.map(|part| (part.color, part.font_size)))
    }

    #[test]
    fn markers_and_placeholders_take_the_rules_of_the_page() {
        let mut page = WebView::new_headless(400, 300);
        page.set_html_no_js(
            "<style>::placeholder{color:#00f;opacity:.5} #p::-webkit-input-placeholder{color:transparent}
            li{counter-increment:n} .a::marker{color:red;font-size:20px} .b li::marker{content:counter(n) ') '}
            .c::marker{content:''} p::marker{color:red}</style>
            <input id=i placeholder=x><textarea id=p placeholder=x></textarea><p id=t>x
            <ul><li id=one>x<li id=two class=a>x</ul><ul class=b><li id=three>x<li id=four class=c>x</ul>",
        );
        assert_eq!(look(&page, "i").1.unwrap().0, 0x7F0000FF);
        assert_eq!(look(&page, "p").1.unwrap().0 >> 24, 0);
        assert_eq!(look(&page, "t"), (None, None));
        assert_eq!(look(&page, "one"), (Some("\u{2022} ".into()), None));
        assert_eq!(look(&page, "two"), (Some("\u{2022} ".into()), Some((0xFFFF0000, 20))));
        assert_eq!(look(&page, "three").0.as_deref(), Some("1) "));
        assert_eq!(look(&page, "four").0.as_deref(), Some("2) "));
        page.execute_js(&["document.querySelector('.b').className = ''; document.getElementById('one').className = 'a'".into()]);
        page.relayout();
        assert_eq!(look(&page, "one").1, Some((0xFFFF0000, 20)));
        assert_eq!(look(&page, "three"), (Some("\u{2022} ".into()), None));
        assert_eq!(look(&page, "four").0, None);
    }

    #[test]
    fn dialogs_can_style_what_is_behind_them() {
        let behind = |rule: &str| {
            let mut page = WebView::new_headless(400, 300);
            page.set_html_no_js(&alloc::format!("<style>{rule}</style><dialog id=d>x</dialog>"));
            page.execute_js(&["document.getElementById('d').showModal()".into()]);
            page.relayout();
            find(page.layout_root_ref().unwrap(), &|bx| bx.effects.is_backdrop)
                .map(|bx| (bx.bg_color, bx.opacity, (bx.x, bx.y, bx.width, bx.height)))
        };
        let full = (0, 0, 400, 300);
        assert_eq!(behind(""), Some((0x1A000000, 255, full)));
        assert_eq!(behind("dialog::backdrop{width:5px;background:rgb(0 0 255/50%)}"), Some((0x800000FF, 255, full)));
        assert_eq!(behind("::backdrop{opacity:0}"), Some((0x1A000000, 0, full)));
        assert_eq!(behind("::backdrop{display:none}"), None);
    }
}
