//! Scrolling of elements (CSSOM View, 5 and 6): `scrollTop`, `scrollLeft`,
//! `scrollTo()`, `scrollBy()`, `scrollIntoView()`, and where the contents are.
//!
//! The view owns the real offsets. A script sees its own requests at once,
//! they reach the view as mutations. `page_scroll` handles the page itself.
use super::*;
use crate::{dom::Tag, layout::flat::Slots, style::{OverflowVal, Position}};

/// Offsets of an element, kept with its wrapper.
const LEFT: &str = "__scrollLeft";
const TOP: &str = "__scrollTop";

/// The element stands for the page (CSSOM View, 5: the scrolling element). In
/// standards mode the body does so if the page takes over its overflow.
fn is_page(bridge: &DomBridge, node: i64) -> bool {
    let Some(id) = bridge.geometry_id(node) else { return false };
    bridge.with_layout_dom(|dom| match dom.tag(id) {
        Some(Tag::Html) => dom.nodes[id].parent.is_none(),
        Some(Tag::Body) => {
            let scrolls = |id: usize| bridge.geometry.controls.get(id).is_some_and(|style| !style.shows_overflow());
            dom.quirks() || scrolls(id) && dom.nodes[id].parent.is_some_and(scrolls)
        }
        _ => false,
    })
}

fn kept(element: &JsValue, key: &str) -> f64 {
    match element.get_property(key) {
        JsValue::Number(value) => value,
        _ => 0.,
    }
}

/// [left, top] as the script sees them.
fn offsets(vm: &mut Vm, element: &JsValue) -> [f64; 2] {
    let id = element::extract_node_id_pub(element);
    if get_bridge(vm).is_some_and(|bridge| is_page(bridge, id)) {
        return [0., page_scroll::offset(vm)];
    }
    [kept(element, LEFT), kept(element, TOP)]
}

/// The view shows the contents at another place.
pub(super) fn keep(element: &JsValue, [left, top]: [f64; 2]) {
    element.set_hidden_property(LEFT.into(), JsValue::Number(left));
    element.set_hidden_property(TOP.into(), JsValue::Number(top));
}

/// How far the contents can be scrolled. None if there is no layout to tell.
fn limits(bridge: &DomBridge, node: i64) -> Option<[f64; 2]> {
    if !bridge.layout_is_current() {
        return None;
    }
    let id = bridge.geometry_id(node)?;
    let style = bridge.geometry.controls.get(id)?;
    if style.shows_overflow() || bridge.geometry.get(id).copied().flatten().is_none() {
        return Some([0.; 2]);
    }
    let [width, height, across, down] = bridge.geometry.scroll_sizes.get(&id).copied().unwrap_or_default();
    Some([(across - width).max(0) as f64, (down - height).max(0) as f64])
}

/// Scroll to the given offsets, one for each axis. Without a wish of the
/// script the style decides whether it takes time.
fn scroll(vm: &mut Vm, element: &JsValue, to: [Option<f64>; 2], smooth: Option<bool>) {
    let node = element::extract_node_id_pub(element);
    let to = to.map(|value| value.map(|value| if value.is_finite() { value } else { 0. }));
    let Some(bridge) = get_bridge(vm) else { return };
    // The start is always within the contents, and what is there stays there.
    let now = [kept(element, LEFT), kept(element, TOP)];
    if now != [0.; 2] || to.iter().flatten().any(|&value| value > 0.) {
        bridge.update_layout();
    }
    if is_page(bridge, node) {
        if let Some(top) = to[1] {
            page_scroll::request(vm, top, smooth);
        }
        return;
    }
    let limit = limits(bridge, node);
    let smooth = smooth.unwrap_or_else(|| bridge.geometry_id(node)
        .and_then(|id| bridge.geometry.controls.get(id)).is_some_and(|style| style.scrolls_smoothly()));
    let mut wanted = now;
    for axis in 0..2 {
        if let Some(value) = to[axis] {
            wanted[axis] = value.min(limit.map_or(f64::INFINITY, |limit| limit[axis])).max(0.);
        }
    }
    if wanted == now {
        return;
    }
    let Some(bridge) = get_bridge(vm) else { return };
    let [left, top] = wanted.map(|value| value as i32);
    bridge.mutations.push(DomMutation::SetScrollLeft { node_id: node, value: left, smooth: Some(smooth) });
    bridge.mutations.push(DomMutation::SetScrollTop { node_id: node, value: top, smooth: Some(smooth) });
    if !smooth {
        let wishes = &mut bridge.forced.scrolled;
        wishes.retain(|(known, _)| *known != node);
        wishes.push((node, [left, top]));
        keep(element, wanted);
    }
}

pub(super) fn get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let axis = usize::from(vm.current_property_name.ends_with("Top"));
    let element = vm.current_this.clone();
    let value = offsets(vm, &element)[axis];
    if value > 0. {
        // Contents that became shorter end earlier.
        let node = element::extract_node_id_pub(&element);
        let Some(bridge) = get_bridge(vm) else { return JsValue::Number(value) };
        bridge.update_layout();
        if !is_page(bridge, node) && limits(bridge, node).is_some_and(|limit| limit[axis] < value) {
            let mut to = [None; 2];
            to[axis] = Some(value);
            scroll(vm, &element, to, Some(false));
            return JsValue::Number(offsets(vm, &element)[axis]);
        }
    }
    JsValue::Number(value)
}

pub(super) fn set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = Some(args.first().map_or(f64::NAN, JsValue::to_number));
    let to = if vm.current_property_name.ends_with("Top") { [None, value] } else { [value, None] };
    let element = vm.current_this.clone();
    scroll(vm, &element, to, None);
    JsValue::Undefined
}

/// The arguments of `scrollTo()` and `scrollBy()`.
fn target(vm: &mut Vm, args: &[JsValue]) -> ([Option<f64>; 2], Option<bool>) {
    match args {
        [options @ JsValue::Object(_), ..] => {
            let mut read = |name: &str| {
                let value = vm.get_property_invoking_getter(options, name);
                (!value.is_undefined()).then(|| value.to_number())
            };
            ([read("left"), read("top")], behavior(vm, options))
        }
        [x, y, ..] => ([Some(x.to_number()), Some(y.to_number())], None),
        _ => ([None; 2], None),
    }
}

fn behavior(vm: &mut Vm, options: &JsValue) -> Option<bool> {
    match vm.get_property_invoking_getter(options, "behavior").to_js_string().as_str() {
        "smooth" => Some(true),
        "instant" => Some(false),
        _ => None,
    }
}

pub(super) fn to(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (to, smooth) = target(vm, args);
    let element = vm.current_this.clone();
    scroll(vm, &element, to, smooth);
    JsValue::Undefined
}

pub(super) fn by(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (by, smooth) = target(vm, args);
    let element = vm.current_this.clone();
    let now = offsets(vm, &element);
    let to = [0, 1].map(|axis| by[axis].filter(|by| by.is_finite()).map(|by| now[axis] + by));
    scroll(vm, &element, to, smooth);
    JsValue::Undefined
}

/// How far to scroll for a part of the contents to show at the wanted place
/// (CSSOM View, 6.1: determine the scroll-into-view position).
pub(super) fn distance(place: &str, start: f64, size: f64, view: f64, room: f64) -> f64 {
    let (first, last) = (start - view, start + size - view - room);
    match place {
        "center" => (first + last) / 2.,
        "end" => last,
        "nearest" if (first < 0.) == (last > 0.) => 0.,
        "nearest" if (first < 0.) == (size < room) => first,
        "nearest" => last,
        _ => first,
    }
}

/// `element.scrollIntoView(alignToTop | {block, inline, behavior})`.
pub(super) fn into_view(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (mut block, mut inline, mut smooth) = (String::from("start"), String::from("nearest"), None);
    match args.first() {
        Some(JsValue::Bool(false)) => block = String::from("end"),
        Some(options @ JsValue::Object(_)) => {
            for (name, place) in [("block", &mut block), ("inline", &mut inline)] {
                if let JsValue::String(text) = vm.get_property_invoking_getter(options, name) {
                    *place = text.into();
                }
            }
            smooth = behavior(vm, options);
        }
        _ => {}
    }
    let node = this_node_id(vm);
    reveal(vm, node, &block, &inline, smooth)
}

pub(super) fn reveal(vm: &mut Vm, node: i64, block: &str, inline: &str, smooth: Option<bool>) -> JsValue {
    let Some([mut x, mut y, width, height]) = element::committed_rect(vm, node).map(|rect| rect.map(f64::from)) else {
        return JsValue::Undefined;
    };
    let mut scrollers = Vec::new();
    if let Some((bridge, id)) = get_bridge(vm).and_then(|bridge| { let id = bridge.geometry_id(node)?; Some((bridge, id)) }) {
        around(bridge, id, |above| {
            if bridge.geometry.controls.get(above).is_some_and(|style| !style.shows_overflow()) {
                scrollers.push(bridge.script_id(above));
            }
        });
    }
    let mut fixed = page_scroll::is_fixed(vm, node);
    for above in scrollers {
        let Some([left, top, _, _]) = element::committed_rect(vm, above) else { continue };
        let Some(bridge) = get_bridge(vm) else { break };
        let Some(limit) = limits(bridge, above).filter(|limit| *limit != [0.; 2] && !is_page(bridge, above)) else { continue };
        let Some(id) = bridge.geometry_id(above) else { continue };
        let border = bridge.geometry.controls.get(id).map_or((0, 0), |style| style.border_start());
        let Some(&[across, down, _, _]) = bridge.geometry.scroll_sizes.get(&id) else { continue };
        let element = element::make_element(vm, above);
        let now = [kept(&element, LEFT), kept(&element, TOP)];
        let by = [
            distance(inline, x, width, (left + border.0) as f64, across as f64),
            distance(block, y, height, (top + border.1) as f64, down as f64),
        ];
        let to = [0, 1].map(|axis| (now[axis] + by[axis]).min(limit[axis]).max(0.));
        scroll(vm, &element, to.map(Some), smooth);
        x -= to[0] - now[0];
        y -= to[1] - now[1];
        fixed |= page_scroll::is_fixed(vm, above);
    }
    if !fixed {
        page_scroll::show_part(vm, block, y, height, smooth);
    }
    JsValue::Undefined
}

/// The elements whose scrolling moves a node, from the inside out.
fn around(bridge: &DomBridge, id: usize, mut visit: impl FnMut(usize)) {
    let style = |id: usize| bridge.geometry.controls.get(id);
    bridge.with_layout_dom(|dom| {
        let mut node = id;
        loop {
            let position = style(node).filter(|_| dom.tag(node).is_some()).map_or(Position::Static, |style| style.position());
            if position == Position::Fixed {
                return;
            }
            let mut parent = Slots::parent_of(dom, node);
            if position == Position::Absolute {
                while let Some(above) = parent.filter(|&above| !style(above).is_some_and(|style| style.holds_absolute())) {
                    parent = Slots::parent_of(dom, above);
                }
            }
            let Some(above) = parent else { return };
            visit(above);
            node = above;
        }
    });
}

/// What the script scrolled since the last layout, as a distance for a node
/// of `geometry`.
pub(super) fn moved(bridge: &DomBridge, id: usize) -> [i32; 2] {
    let mut by = [0; 2];
    if bridge.forced.scrolled.is_empty() {
        return by;
    }
    around(bridge, id, |above| {
        let wish = bridge.forced.scrolled.iter().find(|(node, _)| bridge.geometry_id(*node) == Some(above));
        if let Some((_, wish)) = wish {
            let known = bridge.geometry.scrolled.get(&above).copied().unwrap_or_default();
            by = [by[0] + known[0] - wish[0], by[1] + known[1] - wish[1]];
        }
    });
    by
}

/// How far the layout moved a node by scrolling the elements around it.
pub(super) fn known(bridge: &DomBridge, id: usize) -> [i32; 2] {
    let mut by = [0; 2];
    if !bridge.geometry.scrolled.is_empty() {
        around(bridge, id, |above| {
            let known = bridge.geometry.scrolled.get(&above).copied().unwrap_or_default();
            by = [by[0] + known[0], by[1] + known[1]];
        });
    }
    by
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "<!DOCTYPE html><style>body{margin:0}.s{height:100px;width:200px;overflow:auto;border:3px solid;padding:7px}\
        .s div{width:500px}i{display:block;height:20px}</style><div id=a class=s><div id=aw></div></div>\
        <div id=b class=s style='position:relative'><div id=bw></div><u id=abs style='position:absolute;top:50px;left:20px;height:9px'></u></div>\
        <div id=d class=s style='overflow:visible'><div id=dw></div></div>";
    const START: &str = "const rows = (e, n) => { e.innerHTML = '<i></i>'.repeat(n) }; for (const e of [aw, bw, dw]) rows(e, 40);\
        const at = e => { const r = e.getBoundingClientRect(); return r.x + ',' + r.y }; const row = aw.children[5];";

    fn page(script: &str) -> crate::WebView {
        let mut page = crate::WebView::new_headless(800, 600);
        page.set_html_no_js(PAGE);
        page.execute_js(&[String::from(START)]);
        page.relayout();
        page.execute_js(&[String::from(script)]);
        page
    }

    // The expected values are those of the standard, checked with Chrome.
    #[test]
    fn a_script_sees_its_own_scrolling_at_once() {
        let page = page("const log = (...v) => console.log(v.join(' '));\
            log(at(row), row.offsetTop); a.scrollTop = 50; a.scrollLeft = 30; log(a.scrollTop, a.scrollLeft, at(row), row.offsetTop);\
            a.scrollTop = 1e6; log(a.scrollTop, a.scrollHeight - a.clientHeight); a.scrollTop = -5; log(a.scrollTop);\
            a.scrollTop = 'abc'; log(a.scrollTop); a.scrollTo(10, 40); log(a.scrollTop, a.scrollLeft, at(row));\
            a.scrollTo({top: 60}); a.scrollBy(5, 5); a.scrollBy({top: -15}); log(a.scrollTop, a.scrollLeft);\
            d.scrollTop = 20; log(d.scrollTop); b.scrollTop = 30; log(at(abs), abs.offsetTop, bw.children[2].offsetTop);\
            aw.children[30].scrollIntoView({block: 'nearest'}); log(a.scrollTop, at(aw.children[30]))");
        assert_eq!(page.js_console(), ["10,110 110", "50 30 -20,60 110", "700 700", "0", "0", "40 10 0,70", "50 15", "0",
            "23,143 50 47", "513 -5,97"]);
    }

    #[test]
    fn new_and_shorter_contents_scroll_like_others() {
        let mut page = page("window.c = document.createElement('div'); c.className = 's'; rows(c, 30); a.before(c); c.scrollTop = 90; a.scrollTop = 400;");
        page.relayout();
        let mut ask = |script: &str| {
            page.execute_js(&[alloc::format!("console.log({script})")]);
            page.relayout();
            page.js_console().last().cloned().unwrap()
        };
        assert_eq!(ask("[c.scrollTop, at(c.children[6]), c.children[6].offsetTop].join(' ')"), "90 10,40 130");
        assert_eq!(ask("(rows(c, 7), 1)"), "1");
        // The view noticed it as well.
        assert_eq!(ask("[c.scrollTop, at(c.children[6]), a.scrollTop].join(' ')"), "40 10,90 400");
        assert_eq!(ask("(rows(c, 1), c.scrollTop)"), "0");
    }
}
