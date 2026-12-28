//! Sizes and positions of elements (CSSOM View).

use super::*;

/// Prefer the last committed layout over the fallback for detached elements.
pub(in crate::js) fn committed_rect(vm: &mut Vm, node_id: i64) -> Option<[i32; 4]> {
    let [x, y, w, h] = laid_out_rect(vm, node_id)?;
    let bridge = get_bridge(vm)?;
    let [across, down] = crate::js::box_scroll::moved(bridge, bridge.geometry_id(node_id)?);
    Some([x + across, y + down, w, h])
}

/// The same without what the script scrolled since the layout.
pub(in crate::js) fn laid_out_rect(vm: &mut Vm, node_id: i64) -> Option<[i32; 4]> {
    let bridge = get_bridge(vm)?;
    bridge.update_layout();
    let id = bridge.geometry_id(node_id)?;
    let [x, y, w, h] = bridge.geometry.get(id).copied().flatten()?;
    Some([x, y + crate::js::stuck_by(&bridge.stuck, bridge.dom(), id), w, h])
}

pub(super) fn detached_text_size(el: &JsValue) -> Option<(f64, f64)> {
    if el.get_property("tagName").to_js_string() != "SPAN" {
        return None;
    }
    let text = el.get_property("firstChild").get_property("__dom_prop_textContent");
    let JsValue::String(text) = text else { return None };
    if text.is_empty() { return None; }
    Some(measure_element_text(el,&text))
}

pub(in crate::js) fn measure_element_text(el:&JsValue, text:&str) -> (f64,f64) {
    // Font properties inherit independently, including measurements made
    // before a newly attached span has appeared in a layout snapshot.
    let mut node = el.clone();
    let mut size = None;
    let mut family = String::new();
    for _ in 0..64 {
        let style = inline_style::cached(&node);
        if size.is_none() {
            if let JsValue::String(value) = style.get_property("fontSize") {
                size = value.trim().trim_end_matches("px").parse::<i32>().ok();
            }
        }
        if family.is_empty() {
            if let JsValue::String(value) = style.get_property("fontFamily") {
                family = value.into();
            }
        }
        if size.is_some() && !family.is_empty() {
            break;
        }
        node = node.get_property("parentElement");
        if !matches!(node, JsValue::Object(_)) {
            break;
        }
    }
    let size = size.unwrap_or(16).clamp(1, 512);
    let font = crate::lookup_web_font_variant(&family, 400, false)
        .unwrap_or_else(|| if family.contains("monospace") { 4 } else { 0 });
    let (w, h) = crate::layout::measure_text(&text, crate::style::FontSize::pixels(size), font, false, false);
    (w as f64, h as f64)
}

/// The root element stands for the viewport (CSSOM View §6): its client
/// size is that of the viewport, its scroll size covers at least that.
pub(super) fn root_dimension(vm: &mut Vm, node: i64, name: &str) -> Option<i32> {
    let bridge = get_bridge(vm)?;
    let id = bridge.resolve_node_id(node)?;
    if bridge.dom().tag(id) != Some(crate::dom::Tag::Html) || bridge.dom().nodes[id].parent.is_some() {
        return None;
    }
    bridge.geometry.get(id).copied().flatten()?;
    let (extent, page_width) = (bridge.geometry.extent, bridge.geometry.page_width);
    let horizontal = name.ends_with("Width");
    // The layout viewport excludes a classic scrollbar.
    let view = if horizontal { page_width } else {
        vm.get_global("window").get_property("innerHeight").to_number() as i32
    };
    if name.starts_with("client") {
        return Some(view);
    }
    let content = extent[usize::from(!horizontal)];
    Some(view.max(content))
}

pub(super) fn el_dimension(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let width = name.ends_with("Width");
    if let Some(bridge) = get_bridge(vm) {
        bridge.update_layout();
    }
    if !name.starts_with("offset") {
        let node = this_node_id(vm);
        if let Some(size) = root_dimension(vm, node, &name) {
            return JsValue::Number(size as f64);
        }
        if let Some(sizes) = get_bridge(vm).and_then(|b| b.geometry.scroll_sizes.get(&b.geometry_id(node)?)) {
            let axis = usize::from(!width) + 2 * usize::from(name.starts_with("scroll"));
            return JsValue::Number(sizes[axis] as f64);
        }
    }
    if get_bridge(vm).is_some_and(|bridge| bridge.layout_is_current()) {
        let size = committed_rect(vm, this_node_id(vm)).map_or(0, |[_, _, w, h]| if width { w } else { h });
        return JsValue::Number(size as f64);
    }
    // Measuring a run of glyphs commonly happens in the very same script
    // turn as setting textContent. That change is not in the last layout.
    if let Some((w, h)) = detached_text_size(&vm.current_this) {
        return JsValue::Number(if width { w } else { h });
    }
    if let Some([_, _, w, h]) = committed_rect(vm, this_node_id(vm)) {
        return JsValue::Number(if width { w } else { h } as f64);
    }
    let node_id = this_node_id(vm);
    if let Some(value) = get_bridge(vm).and_then(|b| b.revealed_dimension(node_id, &name)) {
        return JsValue::Number(value as f64);
    }
    // Detached nodes have no layout. Keep the rough size scripts relied on.
    let fallback = vm.current_this.get_property(&name);
    if !fallback.is_undefined() || node_id == -9999 {
        return fallback;
    }
    let tag = read_tag_name(vm, node_id);
    let text = |value| if let JsValue::String(s) = value { s } else { String::new().into() };
    let class = text(read_attribute(vm, node_id, "class"));
    let kind = text(read_attribute(vm, node_id, "type"));
    let children = read_child_ids(vm, node_id).len();
    let (w, h) = estimate_box_size(vm, node_id, &tag, &class, children, &kind);
    let size = if width { w } else { h };
    JsValue::Number(if name.starts_with("client") { size.saturating_sub(2) } else { size } as f64)
}

/// CSSOM View, 7: the box that `offsetTop` and `offsetLeft` refer to.
pub(super) fn offset_parent(bridge: &crate::js::DomBridge, id: usize) -> Option<usize> {
    use crate::{dom::Tag, style::Position};
    let geometry = &bridge.geometry;
    let position = |id: usize| geometry.controls.get(id).map_or(Position::Static, |style| style.position());
    if position(id) == Position::Fixed || geometry.get(id).copied().flatten().is_none() {
        return None;
    }
    bridge.with_layout_dom(|dom| {
        if dom.tag(id) == Some(Tag::Body) {
            return None;
        }
        let mut parent = dom.nodes.get(id)?.parent;
        while let Some(above) = parent {
            let table = matches!(dom.tag(above), Some(Tag::Td | Tag::Th | Tag::Table));
            if dom.tag(above) == Some(Tag::Body)
                || geometry.controls.get(above).is_some_and(|style| style.holds_absolute())
                || table && position(id) == Position::Static
            {
                return Some(above).filter(|_| dom.nodes[above].parent.is_some());
            }
            parent = dom.nodes[above].parent;
        }
        None
    })
}

pub(super) fn el_offset(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    use crate::{dom::Tag, style::{Display, Position}};
    let name = vm.current_property_name.clone();
    let node = this_node_id(vm);
    let wants_parent = name == "offsetParent";
    let nothing = if wants_parent { JsValue::Null } else { JsValue::Number(0.0) };
    let Some([x, y, _, _]) = laid_out_rect(vm, node) else { return nothing };
    let horizontal = name.ends_with("Left");
    let axis = |(left, top): (i32, i32)| if horizontal { left } else { top };
    let Some(bridge) = get_bridge(vm) else { return nothing };
    let Some(id) = bridge.geometry_id(node) else { return nothing };
    let geometry = &bridge.geometry;
    let border = |id: usize| geometry.controls.get(id).map_or(0, |style| axis(style.border_start()));
    if name.starts_with("client") {
        let inline = geometry.displays.get(id) == Some(&Display::Inline)
            && !geometry.controls.get(id).is_some_and(|style| style.is_blockified());
        return JsValue::Number(if inline { 0 } else { border(id) } as f64);
    }
    let parent = offset_parent(bridge, id);
    if wants_parent {
        return match parent.map(|parent| bridge.script_id(parent)) {
            Some(parent) => make_element(vm, parent),
            None => JsValue::Null,
        };
    }
    // The place in the contents counts, wherever they are scrolled to.
    let unscrolled = |id: usize| { let [x, y] = crate::js::box_scroll::known(bridge, id); axis((x, y)) };
    // Offsets from a static body count from the start of the page.
    let origin = parent.filter(|&parent| {
        geometry.controls.get(parent).is_some_and(|style| style.holds_absolute())
            || bridge.with_layout_dom(|dom| dom.tag(parent) != Some(Tag::Body))
    }).and_then(|parent| {
        let [x, y, _, _] = geometry.get(parent).copied().flatten()?;
        Some(axis((x, y)) + border(parent) + unscrolled(parent))
    });
    JsValue::Number((axis((x, y)) + unscrolled(id) - origin.unwrap_or(0)) as f64)
}

pub(super) fn el_get_bounding_rect(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    let (top, left, width, height) = if let Some([x, y, w, h]) = committed_rect(vm, id) {
        // Client coordinates start at the visible part of the page.
        let scroll = if crate::js::page_scroll::is_fixed(vm, id) { 0. } else { crate::js::page_scroll::offset(vm) };
        let [x, y, w, h] = crate::js::transformed::rect(vm, id).unwrap_or([x, y, w, h].map(f64::from));
        (y - scroll, x, w, h)
    } else if get_bridge(vm).is_some_and(|bridge| bridge.layout_is_current()) {
        (0.0, 0.0, 0.0, 0.0)
    } else if let Some((w, h)) = detached_text_size(&vm.current_this) {
        (0.0, 0.0, w, h)
    } else if let Some([w, h]) = {
        let id = this_node_id(vm);
        get_bridge(vm).and_then(|b| b.revealed_size(id))
    } {
        (0.0, 0.0, w as f64, h as f64)
    } else if vm.current_this.is_object() {
        let mut size = |name: &str| {
            let saved = core::mem::replace(&mut vm.current_property_name, name.into());
            let value = el_dimension(vm, &[]).to_number();
            vm.current_property_name = saved;
            if value.is_nan() { 0.0 } else { value }
        };
        let (width, height) = (size("offsetWidth"), size("offsetHeight"));
        let offset = |name| match vm.current_this.get_property(name) {
            JsValue::Number(n) => n,
            _ => 0.0,
        };
        (offset("offsetTop"), offset("offsetLeft"), width, height)
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };
    rect_object([left, top, width, height])
}

pub(in crate::js) fn rect_object([left, top, width, height]: [f64; 4]) -> JsValue {
    let rect = JsValue::new_object();
    rect.set_property(String::from("top"), JsValue::Number(top));
    rect.set_property(String::from("left"), JsValue::Number(left));
    rect.set_property(String::from("bottom"), JsValue::Number(top + height));
    rect.set_property(String::from("right"), JsValue::Number(left + width));
    rect.set_property(String::from("width"), JsValue::Number(width));
    rect.set_property(String::from("height"), JsValue::Number(height));
    rect.set_property(String::from("x"), JsValue::Number(left));
    rect.set_property(String::from("y"), JsValue::Number(top));
    rect
}

pub(super) fn el_get_client_rects(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let rect = el_get_bounding_rect(vm,args);
    let id = this_node_id(vm);
    let turned = crate::js::transformed::rect(vm, id).is_some();
    if turned {
        return make_array(alloc::vec![rect]);
    }
    if let Some(lines) = crate::js::selection::lines(vm, id) {
        return make_array(lines.into_iter().map(rect_object).collect());
    }
    if rect.get_property("height").to_number() > 0. || rect.get_property("width").to_number() > 0. {
        make_array(alloc::vec![rect])
    } else {
        make_array(Vec::new())
    }
}
