//! Words that go on in the next element, as in `un<b>break</b>able`. A line
//! cannot end inside of them, so they count as a whole for the smallest width
//! of a box (CSS Sizing 3, section 5.1).
use super::{breaks, measure_text_fine, shown_text, whole_pixels, letter_spacing_fine, PseudoStyles};
use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{ComputedStyle, Display, FloatVal, FontStyleVal, Position, WhiteSpace};
use alloc::{string::String, vec::Vec};

/// The widest of these words below `node`, 0 without any. Other words are not
/// looked at.
pub(super) fn widest_word(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, node: NodeId) -> i32 {
    // Texts can also follow each other, with a comment between them.
    let parts = pseudo.children(dom, node).iter().filter(|&&id| match &dom.nodes[id].node_type {
        NodeType::Text(_) => true,
        NodeType::Comment(_) => false,
        NodeType::Element { .. } => is_inline(dom, &styles[id], id),
    });
    if parts.take(2).count() < 2 && !pseudo.children(dom, node).iter().any(|&id| dom.tag(id).is_some()) {
        return 0;
    }
    let mut words = Words { dom, styles, pseudo, open: Vec::new(), edges: 0, lead: 0, last: None, widest: 0 };
    words.visit(node, 0);
    words.end();
    words.widest
}

fn is_inline(dom: &Dom, style: &ComputedStyle, id: NodeId) -> bool {
    style.display == Display::Inline && style.generated.content_url.is_none()
        && !matches!(dom.tag(id), Some(Tag::Br | Tag::Img | Tag::Svg | Tag::Canvas | Tag::Video | Tag::Iframe
            | Tag::Input | Tag::Textarea | Tag::Select | Tag::Button))
        && !dom.has_tag_name(id, "wbr")
}

struct Words<'a> {
    dom: &'a Dom,
    styles: &'a [ComputedStyle],
    pseudo: &'a PseudoStyles,
    /// The parts of the word that has not ended yet, with their text nodes.
    open: Vec<(String, NodeId)>,
    /// Margins, borders and padding inside of it.
    edges: i32,
    /// The same of elements that began after the last text.
    lead: i32,
    last: Option<char>,
    widest: i32,
}

impl Words<'_> {
    fn visit(&mut self, node: NodeId, depth: usize) {
        for &id in self.pseudo.children(self.dom, node) {
            let style = &self.styles[id];
            if style.display == Display::None || style.float != FloatVal::None
                || matches!(style.position, Position::Absolute | Position::Fixed)
            {
                continue;
            }
            match &self.dom.nodes[id].node_type {
                NodeType::Comment(_) => {}
                NodeType::Text(text) => self.text(id, text),
                NodeType::Element { .. } if depth < 64 && is_inline(self.dom, style, id) => {
                    self.lead += style.margin_left + style.border_left.width + style.padding_left;
                    self.generated(self.pseudo.before.get(id));
                    self.visit(id, depth + 1);
                    self.generated(self.pseudo.after.get(id));
                    if !self.open.is_empty() {
                        self.edges += style.margin_right + style.border_right.width + style.padding_right;
                    }
                }
                NodeType::Element { .. } => self.end(),
            }
        }
    }

    fn generated<T>(&mut self, made: Option<&Option<T>>) {
        if made.is_some_and(Option::is_some) {
            self.end();
        }
    }

    fn text(&mut self, id: NodeId, text: &str) {
        let style = &self.styles[id];
        // Lines end anywhere in such text, or only where it says so.
        if super::long_words::breaks_anywhere(style)
            || matches!(style.white_space, WhiteSpace::Nowrap | WhiteSpace::Pre)
        {
            return self.end();
        }
        let text = shown_text(text, style);
        let text: &str = &text;
        let (Some(first), Some(last)) = (text.chars().next(), text.chars().next_back()) else { return };
        if first.is_ascii_whitespace() || self.last.is_some_and(|before| breaks::may_break(before, first)) {
            self.end();
        }
        let mut words = text.split_ascii_whitespace();
        let Some(word) = words.next() else { return };
        let mut parts = breaks::parts(word);
        if let Some(part) = parts.next() {
            self.edges += core::mem::take(&mut self.lead);
            self.open.push((part.into(), id));
        }
        let rest = words.next_back().map(|word| breaks::parts(word).last()).unwrap_or_else(|| parts.last());
        if let Some(part) = rest {
            self.end();
            self.open.push((part.into(), id));
        }
        self.last = Some(last);
        if last.is_ascii_whitespace() {
            self.end();
        }
    }

    /// A line may end here.
    fn end(&mut self) {
        if self.open.len() > 1 {
            let fine: i32 = self.open.iter().map(|(part, id)| self.width(part, &self.styles[*id])).sum();
            self.widest = self.widest.max(whole_pixels(fine).saturating_add(self.edges));
        }
        self.open.clear();
        (self.edges, self.last) = (0, None);
    }

    fn width(&self, part: &str, style: &ComputedStyle) -> i32 {
        let italic = matches!(style.font_style, FontStyleVal::Italic);
        let font = style.font_family.as_ref()
            .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic)).unwrap_or(0);
        measure_text_fine(part, style.font_size, font, style.font_weight.is_bold(), italic).0
            + letter_spacing_fine(style.letter_spacing, part)
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    #[test]
    fn a_word_across_elements_counts_as_a_whole() {
        // Each byte is 10 pixels wide.
        for (html, expected) in [
            ("ab<b>cdef</b>gh", 80), ("ab <b>cdef</b>gh", 60), ("ab<b> cdef</b> gh", 40), ("ab<b>&nbsp;</b>cd", 60),
            ("ab<!-- -->cd", 40), ("ab<br>cd<i>e</i>", 30), ("a-<b>bcd</b>", 30), ("ab<b style='padding:0 5px'>cd</b>e", 60),
            ("one ab<b>c</b><i>d</i> two", 40), ("ab<b style='display:inline-block'>cd</b>", 20), ("日<b>本</b>", 30),
            ("ab<wbr>cd", 20), ("ab<b>c d</b>efg", 40), ("ab<b style=float:left>c</b>de", 40),
        ] {
            let mut page = crate::WebView::new_headless(900, 500);
            page.set_html_no_js(&alloc::format!(
                "<body style='margin:0;font:20px/30px serif'><div id=box style='width:min-content'>{html}</div></body>"));
            let id = { let dom = page.dom().unwrap(); (0..dom.nodes.len()).find(|&id| dom.attr(id, "id") == Some("box")).unwrap() };
            assert_eq!(page.node_bounds(id).unwrap().2, expected, "{html}");
        }
    }
}
