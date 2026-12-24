//! `innerText`: the text of an element as it is rendered
//! (HTML, 3.2.7: the innerText and outerText properties).
use alloc::{string::String, vec::Vec};

use super::super::{get_bridge, this_node_id, Geometry};
use crate::{
    dom::{Dom, NodeType, Tag},
    style::{Display, TextTransform, Visibility, WhiteSpace},
};
use libjs::{JsValue, Vm};

/// None if the element has no box, and its `textContent` counts instead.
pub(super) fn rendered(vm: &mut Vm) -> Option<String> {
    let node = this_node_id(vm);
    let bridge = get_bridge(vm)?;
    bridge.update_layout();
    let id = bridge.geometry_id(node)?;
    let geometry = &bridge.geometry;
    bridge.with_layout_dom(|dom| {
        let mut above = Some(id);
        while let Some(at) = above {
            if geometry.displays.get(at).is_none_or(|display| *display == Display::None) {
                return None;
            }
            above = dom.nodes.get(at)?.parent;
        }
        let mut lines = Lines::default();
        collect(dom, geometry, id, &mut lines);
        Some(lines.text)
    })
}

/// Children that show `text`: every line break becomes a `br`.
pub(super) fn nodes(vm: &mut Vm, text: &str) -> Vec<JsValue> {
    let mut nodes = Vec::new();
    for (index, line) in text.replace("\r\n", "\n").split(['\n', '\r']).enumerate() {
        if index > 0 {
            nodes.push(super::super::document::doc_create_element(vm, &[JsValue::String("br".into())]));
        }
        if !line.is_empty() {
            nodes.push(super::super::document::doc_create_text_node(vm, &[JsValue::String(line.into())]));
        }
    }
    nodes
}

#[derive(Default)]
struct Lines {
    text: String,
    /// Line breaks that are due before the next text.
    breaks: usize,
    /// A collapsed space is due before the next text.
    space: bool,
}

impl Lines {
    fn settle(&mut self) {
        if self.breaks > 0 {
            let count = if self.text.is_empty() { 0 } else { self.breaks };
            self.text.extend(core::iter::repeat_n('\n', count));
        } else if self.space && !self.text.is_empty() && !self.text.ends_with(['\n', '\t', ' ']) {
            self.text.push(' ');
        }
        (self.breaks, self.space) = (0, false);
    }

    fn block(&mut self, breaks: usize) {
        self.breaks = self.breaks.max(breaks);
        self.space = false;
    }

    /// A forced break, or the gap between cells.
    fn gap(&mut self, gap: char) {
        self.space = false;
        self.settle();
        self.text.push(gap);
    }

    fn push(&mut self, text: &str, spaces: WhiteSpace) {
        for c in text.chars() {
            let kept = match spaces {
                WhiteSpace::Pre | WhiteSpace::PreWrap => true,
                WhiteSpace::PreLine => c == '\n',
                _ => false,
            };
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c') && !kept {
                self.space = true;
                continue;
            }
            if c == '\n' {
                self.space = false;
            }
            self.settle();
            self.text.push(c);
        }
    }
}

fn collect(dom: &Dom, geometry: &Geometry, id: usize, lines: &mut Lines) {
    let Some(tag) = dom.tag(id) else { return };
    let display = geometry.displays.get(id).copied().unwrap_or(Display::None);
    if display == Display::None || matches!(tag, Tag::Textarea | Tag::Iframe | Tag::Video | Tag::Audio | Tag::Canvas
        | Tag::Script | Tag::Style | Tag::Template | Tag::Svg)
    {
        return;
    }
    let style = geometry.controls.get(id);
    let outside = style.is_some_and(|style| style.is_blockified());
    let block = outside || matches!(display, Display::Block | Display::ListItem | Display::Flex | Display::Grid | Display::FlowRoot);
    let breaks = if tag == Tag::P { 2 } else { usize::from(block) };
    if breaks > 0 {
        lines.block(breaks);
    }
    let (visible, spaces, transform) = style.map_or(
        (Visibility::Visible, WhiteSpace::Normal, TextTransform::None), |style| style.text_rules());
    for &child in &dom.nodes[id].children {
        match &dom.nodes[child].node_type {
            NodeType::Text(text) if visible == Visibility::Visible => match transform {
                TextTransform::None => lines.push(text, spaces),
                _ => lines.push(&crate::layout::apply_text_transform(text, transform), spaces),
            },
            NodeType::Element { .. } => collect(dom, geometry, child, lines),
            _ => {}
        }
    }
    if tag == Tag::Br {
        lines.gap('\n');
    }
    if matches!(display, Display::TableCell | Display::TableRow) && follows(dom, geometry, id, display) {
        lines.gap(if display == Display::TableCell { '\t' } else { '\n' });
    }
    if breaks > 0 {
        lines.block(breaks);
    }
}

/// Whether another cell of the row, or another row of the table, comes after.
fn follows(dom: &Dom, geometry: &Geometry, id: usize, display: Display) -> bool {
    let later = |id: usize| {
        let siblings = dom.nodes[id].parent.map_or(&[][..], |parent| &dom.nodes[parent].children[..]);
        let at = siblings.iter().position(|&node| node == id).map_or(siblings.len(), |at| at + 1);
        siblings[at..].iter().any(|&node| dom.tag(node).is_some()
            && geometry.displays.get(node).is_some_and(|display| *display != Display::None))
    };
    later(id) || display == Display::TableRow
        && dom.nodes[id].parent.is_some_and(|group| matches!(dom.tag(group), Some(Tag::Thead | Tag::Tbody | Tag::Tfoot)) && later(group))
}

#[cfg(all(test, feature = "host"))]
mod tests {
    #[test]
    fn inner_text_is_what_the_page_shows() {
        let mut page = crate::WebView::new_headless(400, 300);
        page.set_html_no_js("<div id=a>  Hallo <b> du </b>\n <script>var x;</script><style>b{color:red}</style><i style='display:none'>weg</i>\
            <i style='visibility:hidden'>nein <u style='visibility:visible'>doch</u></i></div>\
            <div id=b><p>eins<p>zwei<br>drei</p>vier<div>fünf</div></div><pre id=c>a  b\n c</pre>\
            <table id=d><tr><td>1<td>2<tr><td>3<td>4</table><p id=e style='text-transform:uppercase'>groß</p>\
            <p id=f style='display:none'>nur <script>x</script>da</p><p id=g></p>");
        page.execute_js(&[r#"
            const el = id => document.getElementById(id), show = id => console.log(id, JSON.stringify(el(id).innerText));
            for (const id of 'abcdef') show(id);
            el('g').innerText = 'x\ny <b>'; console.log(el('g').innerHTML, el('g').childNodes.length); show('g');
            const free = document.createElement('div'); free.innerHTML = 'a <b>c</b>'; console.log(free.innerText);
            el('g').innerText = null; console.log(el('g').childNodes.length);
        "#.into()]);
        assert_eq!(page.js_console(), [
            r#"a "Hallo du doch""#, r#"b "eins\n\nzwei\ndrei\n\nvier\nfünf""#, r#"c "a  b\n c""#, r#"d "1\t2\n3\t4""#,
            r#"e "GROSS""#, r#"f "nur xda""#, "x<br>y &lt;b&gt; 3", r#"g "x\ny <b>""#, "a c", "0",
        ]);
    }
}
