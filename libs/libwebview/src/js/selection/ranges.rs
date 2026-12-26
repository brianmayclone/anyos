//! What a range covers, and where that is on the screen
//! (https://www.w3.org/TR/cssom-view-1/#extensions-to-the-range-interface).
use super::{element, endpoints, text_content, Vec};
use crate::js::{get_bridge, make_array, page_scroll, stuck_by, this_node_id, Fragment};
use libjs::{JsValue, Vm};

pub(super) enum Part {
    /// UTF-16 units of a text node, all of them or some.
    Text(JsValue, usize, usize),
    /// An element with everything in it.
    Element(JsValue),
}

/// What lies between the boundaries of the range `this`, in document order. Of
/// elements inside each other only the outermost one is named.
pub(super) fn parts(vm: &mut Vm) -> Vec<Part> {
    let (start, from, end, to) = endpoints(&vm.current_this);
    let mut out = Vec::new();
    // Walk the tree below the nearest ancestor that holds both boundaries.
    let mut ancestors = alloc::vec![end.clone()];
    while let Some(node) = ancestors.last().cloned() {
        let parent = element::live_parent(vm, &node);
        if !parent.is_object() || ancestors.len() > 4096 {
            break;
        }
        ancestors.push(parent);
    }
    let mut root = start.clone();
    while !ancestors.iter().any(|node| node.strict_eq(&root)) {
        root = element::live_parent(vm, &root);
        if !root.is_object() {
            return out;
        }
    }
    struct Open {
        node: JsValue,
        children: Vec<JsValue>,
        index: usize,
        /// The number of parts before an element that began inside the range.
        before: Option<usize>,
    }
    let mut active = false;
    let mut stack: Vec<Open> = Vec::new();
    let mut next = Some(root);
    loop {
        if let Some(node) = next.take() {
            if let Some(text) = text_content(vm, &node) {
                let first = node.strict_eq(&start);
                let last = node.strict_eq(&end);
                active |= first;
                if active {
                    let units = text.encode_utf16().count();
                    let hi = if last { to.min(units) } else { units };
                    let lo = if first { from.min(hi) } else { 0 };
                    out.push(Part::Text(node, lo, hi));
                }
                if last {
                    break;
                }
            } else {
                element::ensure_children(vm, &node);
                let children = match node.get_property("childNodes") {
                    JsValue::Array(list) => list.borrow().values_vec(),
                    _ => Vec::new(),
                };
                let before = (active && node.get_property("nodeType").to_number() == 1.).then_some(out.len());
                stack.push(Open { node, children, index: 0, before });
            }
        }
        let Some(open) = stack.last_mut() else { break };
        active |= open.node.strict_eq(&start) && open.index == from;
        if open.node.strict_eq(&end) && open.index == to {
            break;
        }
        match open.children.get(open.index).cloned() {
            Some(child) => {
                open.index += 1;
                next = Some(child);
            }
            None => {
                let Some(Open { node, before: Some(before), .. }) = stack.pop() else { continue };
                let mut place = 0;
                out.retain(|part| {
                    place += 1;
                    place <= before || matches!(part, Part::Text(..))
                });
                out.insert(before, Part::Element(node));
            }
        }
    }
    out
}

/// Left, top, width and height of a part, one for each line.
type Rects = Vec<[f64; 4]>;

fn rects(vm: &mut Vm) -> Rects {
    let mut out = Rects::new();
    for part in parts(vm) {
        match part {
            Part::Element(node) => {
                let get = node.get_property("getClientRects");
                if let JsValue::Array(rects) = if get.is_function() { vm.call_value(&get, &[], node) } else { JsValue::Null } {
                    out.extend(rects.borrow().values_vec().iter()
                        .map(|rect| ["left", "top", "width", "height"].map(|name| rect.get_property(name).to_number())));
                }
            }
            Part::Text(node, lo, hi) => out.extend(text_rects(vm, &node, lo, hi)),
        }
    }
    out
}

/// The lines of an inline element, if it has several.
pub(in crate::js) fn lines(vm: &mut Vm, id: i64) -> Option<Rects> {
    let scroll = page_scroll::offset(vm);
    let bridge = get_bridge(vm)?;
    let id = bridge.geometry_id(id)?;
    if bridge.geometry.displays.get(id) != Some(&crate::style::Display::Inline) || bridge.geometry.used.get(id) == Some(&true) {
        return None;
    }
    let [across, down] = crate::js::box_scroll::moved(bridge, id).map(f64::from);
    let stuck = stuck_by(&bridge.stuck, bridge.dom(), id) as f64 + down;
    let own = bridge.geometry.fragments(id);
    if !own.is_empty() {
        let place = |piece: &Fragment| {
            let [x, y, w, h] = piece.rect.map(f64::from);
            [x + across, y + stuck - if piece.fixed { 0. } else { scroll }, w, h]
        };
        return (own.len() > 1).then(|| own.iter().map(place).collect());
    }
    bridge.with_layout_dom(|dom| {
        let mut out = Rects::new();
        let mut open = alloc::vec![id];
        while let Some(id) = open.pop() {
            for fragment in bridge.geometry.fragments(id) {
                let [x, y, w, h] = fragment.rect.map(f64::from);
                let (x, y) = (x + across, y + stuck - if fragment.fixed { 0. } else { scroll });
                match out.last_mut() {
                    Some([left, top, width, height]) if y < *top + *height && *top < y + h && x + 1. >= *left => {
                        let (right, bottom) = ((*left + *width).max(x + w), (*top + *height).max(y + h));
                        *top = top.min(y);
                        (*width, *height) = (right - *left, bottom - *top);
                    }
                    _ => out.push([x, y, w, h]),
                }
            }
            open.extend(dom.nodes.get(id).into_iter().flat_map(|node| node.children.iter().rev()));
        }
        (out.len() > 1).then_some(out)
    })
}

fn text_rects(vm: &mut Vm, node: &JsValue, lo: usize, hi: usize) -> Rects {
    let text = text_content(vm, node).unwrap_or_default();
    let this = core::mem::replace(&mut vm.current_this, node.clone());
    let id = this_node_id(vm);
    vm.current_this = this;
    let scroll = page_scroll::offset(vm);
    let Some(bridge) = get_bridge(vm) else { return Rects::new() };
    bridge.update_layout();
    let mut out = Rects::new();
    if let Some(id) = bridge.geometry_id(id) {
        let [across, down] = crate::js::box_scroll::moved(bridge, id);
        let stuck = stuck_by(&bridge.stuck, bridge.dom(), id) + down;
        let (pieces, kept) = placed(&text, bridge.geometry.fragments(id));
        let width = |fragment: &Fragment, from: usize, to: usize| {
            let text = slice(&text, from, to);
            if kept { fragment.width_of(text) } else { fragment.width_of(&spaces_joined(text)) }
        };
        for (fragment, from, to) in pieces {
            let caret = lo == hi && out.is_empty() && (from..=to).contains(&lo);
            let (first, last) = (lo.max(from), hi.min(to));
            if first >= last && !caret {
                continue;
            }
            let [x, y, w, h] = fragment.rect.map(f64::from);
            let x = x + across as f64;
            let y = y + stuck as f64 - if fragment.fixed { 0. } else { scroll };
            let all = width(fragment, from, to).max(1) as f64;
            let edge = |at: usize| match at {
                at if at <= from => 0.,
                at if at >= to => w,
                at => w * width(fragment, from, at) as f64 / all,
            };
            let (left, right) = (x + edge(first), x + edge(last));
            match out.last_mut() {
                Some([start, top, width, height]) if *top == y && *height == h && left >= *start => *width = right - *start,
                _ => out.push([left, y, right - left, h]),
            }
        }
        if !out.is_empty() || bridge.layout_is_current() {
            return out;
        }
    }
    // Not laid out yet.
    let parent = vm.get_property_invoking_getter(node, "parentElement");
    let get = parent.get_property("getBoundingClientRect");
    if !get.is_function() {
        return out;
    }
    let rect = vm.call_value(&get, &[], parent.clone());
    let (before, _) = element::measure_element_text(&parent, slice(&text, 0, lo));
    let (through, height) = element::measure_element_text(&parent, slice(&text, 0, hi));
    out.push([
        rect.get_property("left").to_number() + before,
        rect.get_property("top").to_number(),
        (through - before).max(0.),
        height,
    ]);
    out
}

/// The part of a text between two UTF-16 positions.
fn slice(text: &str, from: usize, to: usize) -> &str {
    if text.is_ascii() {
        return &text[from.min(text.len())..to.min(text.len()).max(from.min(text.len()))];
    }
    let mut units = 0;
    let (mut start, mut end) = (text.len(), text.len());
    for (at, letter) in text.char_indices() {
        if units >= from {
            start = start.min(at);
        }
        if units >= to {
            end = at;
            break;
        }
        units += letter.len_utf16();
    }
    &text[start.min(end)..end]
}

/// Which UTF-16 units of its node each fragment shows. The layout may have
/// joined spaces, and dropped them at the ends of lines. Also tells whether
/// all spaces were kept.
fn placed<'a>(text: &str, fragments: &'a [Fragment]) -> (Vec<(&'a Fragment, usize, usize)>, bool) {
    let mut joined = 0;
    let mut after_space = false;
    for letter in text.chars() {
        joined += if space(letter) { usize::from(!after_space) } else { letter.len_utf8() };
        after_space = space(letter);
    }
    let kept = fragments.iter().map(|fragment| fragment.len as usize).sum::<usize>() > joined;
    let mut letters = text.chars().peekable();
    let mut unit = 0;
    let mut out = Vec::with_capacity(fragments.len());
    for fragment in fragments {
        while !fragment.spaced && letters.peek().is_some_and(|&letter| space(letter)) {
            letters.next();
            unit += 1;
        }
        let (from, mut left) = (unit, fragment.len as usize);
        while left > 0 {
            let Some(letter) = letters.next() else { break };
            unit += letter.len_utf16();
            left = left.saturating_sub(letter.len_utf8());
            while !kept && space(letter) && letters.peek().is_some_and(|&letter| space(letter)) {
                letters.next();
                unit += 1;
            }
        }
        out.push((fragment, from, unit));
    }
    (out, kept)
}

fn space(letter: char) -> bool {
    matches!(letter, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// The text as it is shown where each run of spaces counts as one.
fn spaces_joined(text: &str) -> alloc::borrow::Cow<'_, str> {
    let single = !text.contains(['\t', '\n', '\r', '\x0c']) && !text.contains("  ");
    if single {
        return text.into();
    }
    let mut after_space = false;
    text.chars().filter_map(|letter| {
        let repeated = after_space && space(letter);
        after_space = space(letter);
        (!repeated).then_some(if after_space { ' ' } else { letter })
    }).collect::<alloc::string::String>().into()
}

pub(super) fn client_rects(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    make_array(rects(vm).into_iter().map(element::rect_object).collect())
}

pub(super) fn bounding_rect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let rects = rects(vm);
    let mut seen = rects.iter().filter(|[_, _, w, h]| *w > 0. && *h > 0.);
    let Some(&first) = seen.next() else { return element::rect_object(rects.first().copied().unwrap_or_default()) };
    element::rect_object(seen.fold(first, |[x, y, w, h], &[left, top, width, height]| {
        let (right, bottom) = ((x + w).max(left + width), (y + h).max(top + height));
        let (x, y) = (x.min(left), y.min(top));
        [x, y, right - x, bottom - y]
    }))
}

#[test]
fn ranges_know_where_their_text_is() {
    // The font of the tests is half as wide as it is high.
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body style='margin:0;font:20px/30px serif'><p id=a style='margin:0;width:100px'>\n one  two\n three</p><p id=b style=margin:0>x<b>bold</b>y</p></body>");
    page.execute_js(&[alloc::string::String::from(r#"
        const show = r => [r.left, r.top, r.width].join();
        const range = document.createRange(), a = document.getElementById("a"), b = document.getElementById("b");
        const text = a.firstChild, at = (x, y) => (range.setStart(text, x), range.setEnd(text, y), [...range.getClientRects()].map(show).join("/"));
        range.selectNodeContents(a);
        console.log(show(range.getBoundingClientRect()), [...range.getClientRects()].length);
        console.log(at(2, 5), at(3, 4), at(7, 10), at(12, 15), at(7, 17));
        console.log(at(8, 8), range.toString() === "");
        range.selectNodeContents(b);
        console.log(show(range.getBoundingClientRect()), [...range.getClientRects()].length, range.toString());
        range.selectNode(b);
        console.log(show(range.getBoundingClientRect()));
        range.setStart(b, 1); range.setEnd(b, 2);
        console.log(show(range.getBoundingClientRect()), range.toString());
        b.innerHTML = "<a style='font-size:20px'>one two three four five</a>"; b.style.width = "100px";
        console.log([...b.firstChild.getClientRects()].map(show).join("/"), show(b.firstChild.getBoundingClientRect()));
    "#)]);
    assert_eq!(page.js_console(), [
        "0,5,70 2", "0,5,30 10,5,10 40,5,30 0,35,30 40,5,30/0,35,50", "50,5,0 true", "0,65,60 4 xboldy", "0,60,400", "10,65,40 bold",
        "0,65,70/0,95,100/0,125,40 0,65,100",
    ]);
}
