//! The first letter of a block with a style of its own,
//! https://www.w3.org/TR/css-pseudo-4/#first-letter-pseudo
use alloc::{collections::BTreeMap, string::String, sync::Arc};

use super::{block, resolve_margins};
use crate::dom::{Dom, NodeId, NodeType, Tag};
use crate::style::{ComputedStyle, Display, FloatVal, Position, PseudoStyles, TextTransform};
use crate::ImageCache;

/// The letter at the start of a text.
#[derive(Clone, PartialEq)]
pub(crate) struct Letter {
    /// Holds the letter as generated content.
    pub(super) style: Arc<ComputedStyle>,
    /// Bytes of the text up to the end of the letter.
    end: usize,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Letters {
    /// By block, with the element whose values they inherit.
    pub(crate) styles: BTreeMap<NodeId, (NodeId, Arc<ComputedStyle>)>,
    /// By text.
    pub(super) shown: BTreeMap<NodeId, Letter>,
}

/// Punctuation without dashes and connectors.
fn is_mark(c: char) -> bool {
    match c {
        '!'..='#' | '%'..='*' | ',' | '.' | '/' | ':' | ';' | '?' | '@' | '['..=']' | '{' | '}' => true,
        '\u{a1}' | '\u{a7}' | '\u{ab}' | '\u{b6}' | '\u{b7}' | '\u{bb}' | '\u{bf}' => true,
        '\u{2016}'..='\u{2027}' | '\u{2030}'..='\u{203e}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' => true,
        _ => false,
    }
}

fn opens(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '\u{201a}' | '\u{201e}' | '\u{3008}' | '\u{300a}' | '\u{300c}' | '\u{300e}' | '\u{3010}')
}

/// Where the first letter is, with the punctuation next to it.
fn range(text: &str) -> Option<(usize, usize)> {
    let start = text.find(|c: char| !c.is_ascii_whitespace())?;
    let mut end = start;
    let mut rest = text[start..].chars().peekable();
    while let Some(c) = rest.next_if(|&c| is_mark(c)) {
        end += c.len_utf8();
    }
    if let Some(c) = rest.next_if(|c| !c.is_whitespace()) {
        end += c.len_utf8();
        while let Some(c) = rest.next_if(|&c| matches!(c, '\u{300}'..='\u{36f}' | '\u{fe00}'..='\u{fe0f}') || is_mark(c) && !opens(c)) {
            end += c.len_utf8();
        }
    }
    (end > start).then_some((start, end))
}

enum Search {
    Found(NodeId),
    Nothing,
    /// Something else stands first.
    Other,
}

fn search(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId) -> Search {
    let generated = |made: &[Option<Arc<ComputedStyle>>]| made.get(id).and_then(Option::as_deref)
        .is_some_and(|made| block::generates_box(made) && made.generated.content.as_deref() != Some(""));
    if generated(&pseudo.before) {
        return Search::Other;
    }
    for &child in &dom.nodes[id].children {
        let Some(style) = styles.get(child) else { continue };
        match &dom.nodes[child].node_type {
            NodeType::Comment(_) => continue,
            NodeType::Text(text) if text.bytes().all(super::is_ascii_ws) => continue,
            NodeType::Text(_) => return Search::Found(child),
            NodeType::Element { tag, .. } => {
                if style.display == Display::None || style.float != FloatVal::None
                    || matches!(style.position, Position::Absolute | Position::Fixed)
                {
                    continue;
                }
                let flows = matches!(style.display, Display::Inline | Display::Block | Display::FlowRoot | Display::Contents);
                if !flows || matches!(tag, Tag::Img | Tag::Br | Tag::Svg | Tag::Input | Tag::Canvas | Tag::Video | Tag::Iframe | Tag::Textarea) {
                    return Search::Other;
                }
            }
        }
        match search(dom, styles, pseudo, child) {
            Search::Nothing => {}
            found => return found,
        }
    }
    if generated(&pseudo.after) { Search::Other } else { Search::Nothing }
}

/// The text that starts with the first letter of a block.
fn text_of(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId) -> Option<NodeId> {
    if !matches!(styles[id].display, Display::Block | Display::FlowRoot | Display::InlineBlock) {
        return None;
    }
    match search(dom, styles, pseudo, id) {
        Search::Found(text) => Some(text),
        _ => None,
    }
}

/// The innermost element around the first letter of a block, or the block.
pub(crate) fn parent_of(dom: &Dom, styles: &[ComputedStyle], pseudo: &PseudoStyles, id: NodeId) -> NodeId {
    text_of(dom, styles, pseudo, id).and_then(|text| dom.nodes[text].parent).unwrap_or(id)
}

/// Find the letters for the styles, after each style pass.
pub(crate) fn find_all(dom: &Dom, styles: &[ComputedStyle], pseudo: &mut PseudoStyles) {
    if pseudo.letters.styles.is_empty() && pseudo.letters.shown.is_empty() {
        return;
    }
    let mut shown = BTreeMap::<NodeId, (NodeId, Letter)>::new();
    for (&id, (_, style)) in pseudo.letters.styles.iter().filter(|(&id, _)| id < styles.len()) {
        let Some(node) = text_of(dom, styles, pseudo, id) else { continue };
        // The style of the inner block goes first.
        let inside = |outer: NodeId| core::iter::successors(dom.nodes[id].parent, |&id| dom.nodes[id].parent).any(|id| id == outer);
        if shown.get(&node).is_some_and(|&(other, _)| !inside(other)) {
            continue;
        }
        let NodeType::Text(text) = &dom.nodes[node].node_type else { continue };
        let Some((start, end)) = range(text) else { continue };
        let mut style = ComputedStyle::clone(style);
        let letter = &text[start..end];
        style.generated.content = Some(match style.text_transform {
            TextTransform::None => String::from(letter),
            transform => super::apply_text_transform(letter, transform),
        });
        let sides = [&style.border_top, &style.border_right, &style.border_bottom, &style.border_left];
        let framed = sides.iter().any(|side| side.width > 0)
            || [style.padding_top, style.padding_right, style.padding_bottom, style.padding_left] != [0; 4];
        style.display = if style.float != FloatVal::None || framed { Display::InlineBlock } else { Display::Inline };
        shown.insert(node, (id, Letter { style: Arc::new(style), end }));
    }
    pseudo.letters.shown = shown.into_iter().map(|(node, (_, letter))| (node, letter)).collect();
}

impl Letters {
    /// The letter of a text and what follows it.
    pub(super) fn split<'a>(&'a self, node: NodeId, text: &'a str) -> Option<(&'a ComputedStyle, &'a str)> {
        let letter = self.shown.get(&node)?;
        Some((&letter.style, text.get(letter.end..)?))
    }

    /// The style of a letter that floats.
    pub(super) fn floating(&self, node: NodeId) -> Option<&ComputedStyle> {
        self.shown.get(&node).map(|letter| &*letter.style).filter(|style| style.float != FloatVal::None)
    }

    /// How much wider the letter makes its text.
    pub(super) fn extra_width(&self, node: NodeId, style: &ComputedStyle, images: &ImageCache, viewport_w: i32) -> i32 {
        let Some(letter) = self.shown.get(&node) else { return 0 };
        let own = outer_width(&letter.style, 0, images, viewport_w);
        let mut plain = ComputedStyle::clone(style);
        plain.generated.content = letter.style.generated.content.clone();
        plain.display = Display::Inline;
        own - super::inline::generated_text_width(&plain, 0, images, viewport_w)
    }
}

pub(super) fn outer_width(style: &ComputedStyle, available: i32, images: &ImageCache, viewport_w: i32) -> i32 {
    if style.display == Display::Inline {
        return super::inline::generated_text_width(style, available, images, viewport_w);
    }
    let (_, right, _, left) = resolve_margins(style, available);
    block::generated_outer_width(style, available, images, viewport_w) + left + right
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::range;
    use crate::WebView;

    #[test]
    fn a_letter_takes_its_punctuation_along() {
        for (text, wanted) in [("Es war", "E"), ("  \n„Rede“", "„R"), ("» Mit", "»"), ("A. B", "A."), ("a(b", "a"), ("-x", "-"), ("Änderung", "Ä"), ("\u{41}\u{30a}b", "\u{41}\u{30a}")] {
            let (start, end) = range(text).unwrap();
            assert_eq!(&text[start..end], wanted);
        }
        assert!(range(" \n").is_none());
    }

    #[test]
    fn a_first_letter_looks_like_the_text_around_it() {
        let mut view = WebView::new_headless(500, 400);
        view.set_html_no_js("<!doctype html><style>p::first-letter{color:red}b{font-size:30px}</style><p>one</p><p><b>two</b></p><p>three</p>");
        let sizes: alloc::vec::Vec<i32> = view.resolved_pseudo_styles.letters.shown.values().map(|letter| letter.style.font_size.px()).collect();
        assert_eq!(sizes, [16, 30, 16]);
    }

    #[test]
    fn a_first_letter_has_its_own_box() {
        let mut view = WebView::new_headless(500, 400);
        view.set_html("<!doctype html><style>body{margin:0;width:200px;font:16px/20px sans-serif}p{margin:0}\
            #a::first-letter{float:left;font-size:60px;line-height:60px;margin-right:4px}.b::first-letter{font-size:40px;line-height:44px}</style>\
            <p id=a>Es war einmal ein Haus im Wald und dort <i id=i>wohnte</i> niemand mehr seit Jahren</p><p id=c>Text</p><p id=d class=b><!-- --><b>Text</b></p><div id=e class=b><p>Text</p></div>\
            <script>var o=[],h=function(e){return Math.round(e.getBoundingClientRect().height)};</script>");
        let mut run = |script: &str| {
            view.eval_js_for_devtools(script);
            view.tick(20);
        };
        run("o.push(h(a)>=60,h(c),h(d),h(e));c.className='b'");
        run("o.push(h(c)==h(d));c.className=''");
        run("o.push(h(c));d.lastElementChild.firstChild.data=' '");
        run("o.push(h(d));console.log('L'+o.join())");
        let log = view.js_console().iter().rev().find_map(|line| line.split_once('L').map(|(_, rest)| alloc::string::String::from(rest))).unwrap();
        assert_eq!(log, "true,20,44,44,true,20,0");
    }
}
