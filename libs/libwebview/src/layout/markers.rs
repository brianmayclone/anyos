//! The markers of list items: symbols, numbers and texts of the page.
//! https://www.w3.org/TR/css-lists-3/

use alloc::string::String;

use super::{font_metrics, LayoutBox};
use crate::dom::{Dom, NodeId, Tag};
use crate::style::{ComputedStyle, Display, FontSize, ListStyle, ListStylePosition, PseudoStyles};

#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Disc,
    Circle,
    Square,
    /// The triangle of `<details>`, pointing down when it is open.
    Triangle { open: bool },
    Text(String),
}

/// Where a symbol stands next to the first line, and what it takes up in the
/// line when it stands inside.
pub(crate) struct Symbol {
    pub outside: i32,
    pub top: i32,
    pub size: i32,
    pub advance: i32,
}

impl Mark {
    /// `None` for text. The proportions are those of other browsers.
    pub(crate) fn symbol(&self, font_size: FontSize, ascent: i32) -> Option<Symbol> {
        match self {
            Mark::Text(_) => None,
            Mark::Triangle { .. } => {
                let size = font_size.part(66, 100).px();
                let advance = font_size.part(106, 100).px();
                Some(Symbol { outside: -(ascent * 2 / 3) - 8, top: ascent - size, size, advance })
            }
            _ => {
                let part = ascent * 2 / 3;
                let size = ((part + 1) / 2).max(1);
                Some(Symbol { outside: -part - 7, top: 3 * (ascent - part) / 2, size, advance: size + 1 + font_size.px() })
            }
        }
    }
}

/// The marker of a list item. Only `display: list-item` makes one, whatever the
/// element is (CSS Lists 3, section 3).
pub(super) fn of(dom: &Dom, node_id: NodeId, style: &ComputedStyle, number: Option<i32>) -> Option<Mark> {
    if style.display != Display::ListItem {
        return None;
    }
    Some(match &style.list_style {
        ListStyle::None => return None,
        ListStyle::Disc => Mark::Disc,
        ListStyle::Circle => Mark::Circle,
        ListStyle::Square => Mark::Square,
        ListStyle::DisclosureOpen => Mark::Triangle { open: true },
        ListStyle::DisclosureClosed if dom.tag(node_id) == Some(Tag::Summary) => {
            if !dom.is_details_summary(node_id) {
                return None;
            }
            Mark::Triangle { open: dom.get(node_id).parent.is_some_and(|parent| dom.attr(parent, "open").is_some()) }
        }
        ListStyle::DisclosureClosed => Mark::Triangle { open: false },
        ListStyle::Text(text) if text.is_empty() => return None,
        ListStyle::Text(text) => Mark::Text(String::from(&**text)),
        numbers => {
            let mut text = String::new();
            super::counters::format(&mut text, number.unwrap_or_else(|| number_of(dom, node_id)), numbers.keyword());
            text.push_str(". ");
            Mark::Text(text)
        }
    })
}

/// The marker after the rules for `::marker`.
pub(super) fn styled(
    dom: &Dom, pseudo: &PseudoStyles, node_id: NodeId, style: &ComputedStyle, number: Option<i32>,
) -> Option<Mark> {
    let own = pseudo.part(node_id).filter(|_| style.display == Display::ListItem);
    match own.and_then(|part| part.generated.content.as_deref()) {
        Some("") => None,
        Some(text) => Some(Mark::Text(String::from(text))),
        None => of(dom, node_id, style, number),
    }
}

/// The marker as the first content of the item, for `list-style-position: inside`.
pub(super) fn inline_box(item: &LayoutBox) -> Option<LayoutBox> {
    let mark = item.list_marker.as_ref().filter(|_| item.list_marker_inside)?;
    let (color, size) = item.effects.part.map_or((item.color, item.font_size), |part| (part.color, part.font_size));
    let text = if let Mark::Text(text) = mark { text.clone() } else { String::new() };
    let mut bx = LayoutBox::new_text(text, size, item.bold, item.italic, color);
    bx.custom_font_id = item.custom_font_id;
    let (height, ascent) = font_metrics(size, bx.custom_font_id, bx.bold, bx.italic);
    bx.height = height;
    bx.width = advance(mark, size, ascent, &bx);
    if !matches!(mark, Mark::Text(_)) {
        bx.list_marker = Some(mark.clone());
        bx.list_marker_inside = true;
    }
    Some(bx)
}

fn advance(mark: &Mark, size: FontSize, ascent: i32, font: &LayoutBox) -> i32 {
    match mark {
        Mark::Text(text) => super::measure_text(text, size, font.custom_font_id, font.bold, font.italic).0,
        _ => mark.symbol(size, ascent).map_or(0, |symbol| symbol.advance),
    }
}

/// What an inside marker adds to the width of the first line.
pub(super) fn inside_width(dom: &Dom, pseudo: &PseudoStyles, node_id: NodeId, style: &ComputedStyle) -> i32 {
    if style.display != Display::ListItem || style.list_style_position != ListStylePosition::Inside {
        return 0;
    }
    let Some(mark) = styled(dom, pseudo, node_id, style, None) else { return 0 };
    let font = super::block::look(None, style);
    let size = pseudo.part(node_id).map_or(font.font_size, |part| part.font_size);
    let ascent = font_metrics(size, font.custom_font_id, font.bold, font.italic).1;
    advance(&mark, size, ascent, &font)
}

/// Counts through the items of a list: `start`, `reversed` and `value`.
/// https://html.spec.whatwg.org/multipage/grouping-content.html#ordinal-value
pub(super) struct Numbers {
    next: i32,
    step: i32,
}

impl Numbers {
    pub(super) fn new(dom: &Dom, list: NodeId) -> Self {
        let ordered = dom.tag(list) == Some(Tag::Ol);
        let reversed = ordered && dom.attr(list, "reversed").is_some();
        let start = dom.attr(list, "start").filter(|_| ordered).and_then(integer);
        let next = start.unwrap_or_else(|| {
            if !reversed {
                return 1;
            }
            dom.get(list).children.iter().filter(|&&item| dom.tag(item) == Some(Tag::Li)).count() as i32
        });
        Self { next, step: if reversed { -1 } else { 1 } }
    }

    /// The number of the next child of the list, if it is an item.
    pub(super) fn take(&mut self, dom: &Dom, child: NodeId) -> Option<i32> {
        if dom.tag(child) != Some(Tag::Li) {
            return None;
        }
        let number = dom.attr(child, "value").and_then(integer).unwrap_or(self.next);
        self.next = number.saturating_add(self.step);
        Some(number)
    }
}

fn integer(text: &str) -> Option<i32> {
    let text = text.trim_start();
    let sign = text.starts_with(['-', '+']) as usize;
    let digits = text[sign..].bytes().take_while(u8::is_ascii_digit).count();
    text[..sign + digits].parse().ok()
}

/// The number of an item without counting along with the layout.
pub(super) fn number_of(dom: &Dom, node_id: NodeId) -> i32 {
    let Some(parent) = dom.get(node_id).parent else { return 1 };
    let mut numbers = Numbers::new(dom, parent);
    for &child in &dom.get(parent).children {
        let number = numbers.take(dom, child);
        if child == node_id {
            return number.unwrap_or(1);
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::Mark;
    use crate::layout::LayoutBox;
    use crate::WebView;
    use alloc::string::String;
    use alloc::vec::Vec;

    fn page(html: &str) -> WebView {
        let mut page = WebView::new_headless(400, 600);
        page.set_html_no_js(html);
        page
    }

    fn collect(bx: &LayoutBox, out: &mut Vec<String>) {
        if let Some(mark) = bx.list_marker.as_ref().filter(|_| bx.text.is_none()) {
            out.push(match mark {
                Mark::Text(text) => text.clone(),
                other => alloc::format!("{other:?}"),
            });
        }
        bx.children.iter().for_each(|child| collect(child, out));
    }

    fn marks(html: &str) -> Vec<String> {
        let page = page(html);
        let mut out = Vec::new();
        collect(page.layout_root_ref().unwrap(), &mut out);
        out
    }

    #[test]
    fn items_count_with_start_value_and_reversed() {
        assert_eq!(marks("<ol start=-1><li>a<li>b<li>c</ol>"), ["-1. ", "0. ", "1. "]);
        assert_eq!(marks("<ol><li>a<li value=7>b<li>c</ol>"), ["1. ", "7. ", "8. "]);
        assert_eq!(marks("<ol reversed><li>a<li>b<li>c</ol>"), ["3. ", "2. ", "1. "]);
        assert_eq!(marks("<ol style='list-style:upper-roman'><li value=4>a<li value=0>b</ol>"), ["IV. ", "0. "]);
        assert_eq!(marks("<ol style='list-style-type:decimal-leading-zero'><li>a</ol>"), ["01. "]);
    }

    #[test]
    fn a_page_chooses_symbols_and_texts() {
        assert_eq!(marks("<ul style=\"list-style-type:'\u{25B8} A'\"><li>a</ul>"), ["\u{25B8} A"]);
        assert_eq!(marks("<ul style=\"list-style:inside 'x y'\"><li>a</ul>"), ["x y"]);
        assert_eq!(marks("<ul style='list-style:disclosure-closed'><li>a</ul>"), ["Triangle { open: false }"]);
        assert_eq!(marks("<ol><li style='list-style-type:disc'>a</ol>"), ["Disc"]);
        assert_eq!(marks("<ul style='list-style:square nonsense'><li>a</ul>"), ["Disc"]);
        assert_eq!(marks("<ul style='list-style:none'><li>a</ul>"), [""; 0]);
        let details = "<details><summary>a</summary></details><details open><summary>b</summary></details>";
        assert_eq!(marks(details), ["Triangle { open: false }", "Triangle { open: true }"]);
        assert_eq!(marks("<style>summary{list-style:none}</style><details><summary>a</details>"), [""; 0]);
    }

    /// Left edges of the lines' first texts, seen from the item.
    fn starts(html: &str) -> Vec<i32> {
        fn find(bx: &LayoutBox, left: i32, out: &mut Vec<i32>) {
            for child in &bx.children {
                let left = left + child.x;
                if child.text.as_deref().is_some_and(|text| text.contains('M')) {
                    out.push(left);
                }
                find(child, left, out);
            }
        }
        let page = page(html);
        let mut out = Vec::new();
        find(page.layout_root_ref().unwrap(), 0, &mut out);
        out
    }

    #[test]
    fn an_inside_marker_moves_only_the_first_line() {
        let list = |style: &str| starts(&alloc::format!(
            "<style>body,ul{{margin:0;padding:0}}</style><ul style='font-size:20px;{style}'><li>M<br>M</ul>"
        ));
        assert_eq!(list(""), [0, 0]);
        let inside = list("list-style-position:inside");
        assert!(inside[0] > 20 && inside[1] == 0, "{inside:?}");
        let centred = list("list-style-position:inside;text-align:center");
        assert_eq!((centred[0] - centred[1]) * 2, inside[0]);
    }
}
