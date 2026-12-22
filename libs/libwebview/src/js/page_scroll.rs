//! Scrolling the page itself (CSSOM View, 4 and 6): the offsets a script
//! reads, the requests it makes and the scroll event.
//!
//! The view owns the real position. A request changes the visible offsets
//! at once and reaches the view as a mutation of the root element.
use super::*;

pub(super) fn offset(vm: &mut Vm) -> f64 {
    let y = vm.get_global("window").get_property("scrollY").to_number();
    if y.is_nan() { 0. } else { y }
}

fn show(vm: &mut Vm, y: f64) {
    let window = vm.get_global("window");
    for name in ["scrollY", "pageYOffset"] {
        window.set_property(name.into(), JsValue::Number(y));
    }
    let document = vm.get_global("document");
    let root = vm.get_property_invoking_getter(&document, "documentElement");
    root.set_hidden_property("scrollTop".into(), JsValue::Number(y));
}

fn request(vm: &mut Vm, y: f64, smooth: Option<bool>) {
    if y.is_nan() {
        return;
    }
    let document = vm.get_global("document");
    let root = vm.get_property_invoking_getter(&document, "documentElement");
    let id = element::extract_node_id_pub(&root);
    let height = vm.get_property_invoking_getter(&root, "scrollHeight").to_number();
    let view = vm.get_global("window").get_property("innerHeight").to_number();
    let y = y.min((height - view).max(0.)).max(0.);
    if smooth != Some(true) {
        show(vm, y);
    }
    let Some(bridge) = get_bridge(vm) else { return };
    if let Some(node_id) = bridge.resolve_node_id(id) {
        bridge.mutations.push(DomMutation::SetScrollTop { node_id, value: y as i32, smooth });
    }
}

/// `scrollTo(x, y)` and `scrollTo({top, left, behavior})`.
pub(super) fn to(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    scroll(vm, args, false)
}

pub(super) fn by(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    scroll(vm, args, true)
}

fn scroll(vm: &mut Vm, args: &[JsValue], relative: bool) -> JsValue {
    let (top, smooth) = match args {
        [options @ JsValue::Object(_), ..] => {
            let top = vm.get_property_invoking_getter(options, "top");
            let behavior = vm.get_property_invoking_getter(options, "behavior").to_js_string();
            (top, Some(behavior == "smooth"))
        }
        [_, y, ..] => (y.clone(), Some(false)),
        _ => return JsValue::Undefined,
    };
    if !top.is_undefined() {
        let base = if relative { offset(vm) } else { 0. };
        request(vm, base + top.to_number(), smooth);
    }
    JsValue::Undefined
}

/// `element.scrollIntoView(alignToTop | {block, behavior})`, for the page.
pub(super) fn into_view(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut smooth = None;
    let mut block = String::from("start");
    match args.first() {
        Some(JsValue::Bool(false)) => block = String::from("end"),
        Some(options @ JsValue::Object(_)) => {
            if let JsValue::String(text) = vm.get_property_invoking_getter(options, "block") {
                block = text.into();
            }
            smooth = Some(vm.get_property_invoking_getter(options, "behavior").to_js_string() == "smooth");
        }
        _ => {}
    }
    let id = this_node_id(vm);
    let Some([_, top, _, height]) = element::committed_rect(vm, id) else { return JsValue::Undefined };
    if is_fixed(vm, id) {
        return JsValue::Undefined;
    }
    let (top, height) = (top as f64, height as f64);
    let view = vm.get_global("window").get_property("innerHeight").to_number();
    let now = offset(vm);
    let y = match block.as_str() {
        "center" => top + (height - view) / 2.,
        "end" => top + height - view,
        "nearest" if top >= now && top + height <= now + view => return JsValue::Undefined,
        "nearest" if (top < now) != (height > view) => top,
        "nearest" => top + height - view,
        _ => top,
    };
    request(vm, y, smooth);
    JsValue::Undefined
}

/// Follow a fragment (HTML, 7.4.6.4). Unknown names leave the page alone.
pub(super) fn to_fragment(vm: &mut Vm, fragment: &str) {
    let name = crate::fragment::decode(fragment);
    let found = get_bridge(vm).and_then(|bridge| crate::fragment::target(bridge.dom(), &name));
    let top = match found {
        Some(id) => element::committed_rect(vm, id as i64).map(|rect| rect[1]),
        None => crate::fragment::is_top(&name).then_some(0),
    };
    if let Some(top) = top {
        request(vm, top as f64, None);
    }
}

/// Boxes that stay in place while the page scrolls.
pub(super) fn is_fixed(vm: &mut Vm, id: i64) -> bool {
    get_bridge(vm).is_some_and(|bridge| {
        bridge.geometry_id(id).is_some_and(|id| bridge.geometry.fixed.get(id) == Some(&true))
    })
}

impl JsRuntime {
    /// The view shows the page at another offset.
    pub(crate) fn page_scrolled(&mut self, y: i32) {
        if self.page_scroll != y {
            self.page_scroll = y;
            self.page_scroll_pending = true;
        }
        self.intersection_scroll(y);
    }

    pub(super) fn deliver_page_scroll(&mut self, dom: &Dom) -> bool {
        if !core::mem::take(&mut self.page_scroll_pending) {
            return false;
        }
        let y = self.page_scroll as f64;
        self.run_with_dom(dom, |engine| {
            show(engine.vm(), y);
            ready::deliver(engine.vm(), "scroll");
            JsValue::Undefined
        });
        true
    }
}
