//! Images as scripts see them: `complete`, natural sizes and, for a canvas,
//! their pixels.
use super::*;

/// What scripts know about a source.
#[derive(Clone, Default)]
pub(crate) struct Picture {
    /// Zero for a source that failed.
    pub size: (u32, u32),
    /// The image cache of the page owns them and may drop them.
    pub pixels: alloc::sync::Weak<Vec<u32>>,
    /// Redirects led to another origin than that of the source.
    pub other_origin: bool,
}

pub(super) type Pictures = Rc<RefCell<BTreeMap<String, Picture>>>;

/// An `img` element that can be painted on a canvas.
pub(super) enum Drawable {
    /// There is no source yet, or it is still loading.
    Pending,
    Broken,
    Ready {
        pixels: alloc::sync::Arc<Vec<u32>>,
        /// Size of the pixels, then the natural size in CSS pixels.
        size: (u32, u32),
        natural: (u32, u32),
        /// Scripts may not read what is painted from it.
        foreign: bool,
    },
}

/// https://html.spec.whatwg.org/#check-the-usability-of-the-image-argument
pub(super) fn drawable(vm: &mut Vm, image: &JsValue) -> Drawable {
    let Some((url, decoded)) = selected(vm, image) else { return Drawable::Pending };
    let Some(natural) = decoded else { return Drawable::Pending };
    let picture = get_bridge(vm).and_then(|bridge| bridge.pictures.borrow().get(&url).cloned());
    let Some(picture) = picture else { return Drawable::Pending };
    if picture.size == (0, 0) {
        return Drawable::Broken;
    }
    let Some(pixels) = picture.pixels.upgrade().filter(|pixels| !pixels.is_empty()) else { return Drawable::Pending };
    // A base element can point elsewhere, so ask for the document itself.
    let page = get_bridge(vm).map(|bridge| bridge.history.borrow().url.clone()).unwrap_or_default();
    let own = url.starts_with("data:") || url.starts_with("blob:")
        || element::live_frame::same_origin(&page, &super::http::resolve_request_url(vm, &url));
    Drawable::Ready { pixels, size: picture.size, natural, foreign: !own || picture.other_origin }
}

pub(super) fn install(prototype: &JsValue) {
    let JsValue::Object(object) = prototype else { return };
    let mut object = object.borrow_mut();
    let list: [(&str, fn(&mut Vm, &[JsValue]) -> JsValue); 4] = [
        ("complete", |vm, _| {
            let source = selected(vm, &vm.current_this.clone());
            JsValue::Bool(source.is_none_or(|(_, size)| size.is_some()))
        }),
        ("currentSrc", |vm, _| {
            let address = selected(vm, &vm.current_this.clone()).map(|(url, _)| super::http::resolve_request_url(vm, &url)).unwrap_or_default();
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
    let size = selected(vm, &vm.current_this.clone()).and_then(|(_, size)| size).unwrap_or_default();
    JsValue::Number(side(size) as f64)
}

fn size(vm: &mut Vm, url: &str) -> Option<(u32, u32)> {
    Some(get_bridge(vm)?.pictures.borrow().get(url)?.size)
}

/// The source the page loads for this element, None without any.
fn selected(vm: &mut Vm, image: &JsValue) -> Option<(String, Option<(u32, u32)>)> {
    let id = image.get_property("__nodeId").to_number() as i64;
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
                // One decoded URL can serve several elements at different densities.
                let decoded = bridge.pictures.borrow().get(picked.url).map(|picture| picture.size);
                let css = |px| if px == 0 { 0 } else { picked.css_px(px) as u32 };
                return Some((picked.url.into(), decoded.map(|(w, h)| (css(w), css(h)))));
            }
        }
    }
    let url = source.or_else(|| attribute(vm, "srcset"))?;
    let decoded = size(vm, &url);
    Some((url, decoded))
}

#[test]
fn natural_dimensions_use_each_images_selected_density() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body><img src=a.png><img srcset='a.png 2x'><img srcset='bad.png 2x'></body>");
    page.execute_js(&["window.show = () => console.log([...document.images].map(i => [i.complete, i.naturalWidth, i.naturalHeight]).join('|')); show()".into()]);
    page.add_image("a.png", alloc::vec![0xff00_0000; 24], 6, 4);
    page.image_finished("a.png");
    page.image_finished("bad.png");
    page.execute_js(&["show()".into()]);
    assert_eq!(page.js_console().join("\n"),
        "false,0,0|false,0,0|false,0,0\ntrue,6,4|true,3,2|true,0,0");
}
