//! Load state of images as scripts see it: `complete` and natural sizes.
use super::*;

/// Decoded size per source, zero for a source that failed.
pub(super) type Sizes = Rc<RefCell<BTreeMap<String, (u32, u32)>>>;

pub(super) fn install(prototype: &JsValue) {
    let JsValue::Object(object) = prototype else { return };
    let mut object = object.borrow_mut();
    let list: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue); 4] = [
        ("complete", |vm, _| {
            let source = selected(vm);
            JsValue::Bool(source.is_none_or(|url| size(vm, &url).is_some()))
        }),
        ("currentSrc", |vm, _| {
            let address = selected(vm).map(|url| super::http::resolve_request_url(vm, &url)).unwrap_or_default();
            JsValue::String(address.into())
        }),
        ("naturalWidth", |vm, _| natural(vm, |size| size.0)),
        ("naturalHeight", |vm, _| natural(vm, |size| size.1)),
    ];
    for (name, get) in list {
        object.properties.insert(name.into(), libjs::value::Property::accessor(Some(native_fn(name, get)), None));
    }
}

fn natural(vm: &mut Vm, side: fn((u32, u32)) -> u32) -> JsValue {
    let size = selected(vm).and_then(|url| size(vm, &url)).unwrap_or_default();
    JsValue::Number(side(size) as f64)
}

fn size(vm: &mut Vm, url: &str) -> Option<(u32, u32)> {
    get_bridge(vm)?.image_sizes.borrow().get(url).copied()
}

/// The source the page loads for this element, None without any.
fn selected(vm: &mut Vm) -> Option<String> {
    let id = vm.current_this.get_property("__nodeId").to_number() as i64;
    let attribute = |vm: &mut Vm, name: &str| match live_attribute(vm, id, name) {
        JsValue::String(value) if !value.trim().is_empty() => Some(String::from(value.as_str())),
        _ => None,
    };
    let source = attribute(vm, "src");
    let choice = attribute(vm, "srcset").is_some() || source.is_none();
    let bridge = get_bridge(vm)?;
    if let Some(node) = bridge.resolve_node_id(id) {
        let dom = bridge.dom();
        // The committed document knows the candidate of srcset and picture,
        // unless this script turn assigned another src.
        let settled = node < dom.nodes.len() && dom.attr(node, "src") == source.as_deref();
        if settled || choice {
            if let Some(picked) = (node < dom.nodes.len()).then(|| dom.requested_image_source(node)).flatten() {
                return Some(picked.url.into());
            }
        }
    }
    source.or_else(|| attribute(vm, "srcset"))
}
