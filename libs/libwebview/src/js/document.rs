//! Native document host object.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libjs::value::{JsArray, JsObject, Property};
use libjs::vm::native_fn;
use libjs::vm::native_promise;
use libjs::JsValue;
use libjs::Vm;

use crate::dom::{Dom, NodeType, Tag};

use super::element;
use super::element::refresh_element_children_metadata;
use super::selector;
use super::{
    arg_string, dom_property_hook, get_bridge, make_array, DomMutation, PendingNavigationRequest,
    VirtualNode,
};

pub fn populate_document_prototype(proto: &JsValue) {
    proto.set_property("getElementsByName".into(), native_fn("getElementsByName", doc_get_elements_by_name));
    proto.set_property(
        String::from("querySelector"),
        native_fn("querySelector", doc_query_selector),
    );
    proto.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", doc_query_selector_all),
    );
    proto.set_property(
        String::from("getElementById"),
        native_fn("getElementById", doc_get_element_by_id),
    );
    proto.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", doc_get_elements_by_tag_name),
    );
    proto.set_property(
        String::from("getElementsByClassName"),
        native_fn("getElementsByClassName", doc_get_elements_by_class_name),
    );
    proto.set_property(
        String::from("createElement"),
        native_fn("createElement", doc_create_element),
    );
    proto.set_property(
        String::from("createElementNS"),
        native_fn("createElementNS", doc_create_element_ns),
    );
    // ── Native methods ──
    proto.set_property("elementFromPoint".into(), native_fn("elementFromPoint", doc_element_from_point));
    proto.set_property("getSelection".into(), native_fn("getSelection", super::selection::get_selection));
    proto.set_property("hasFocus".into(), native_fn("hasFocus", |vm, _| {
        JsValue::Bool(!vm.current_this.get_property("hidden").to_boolean())
    }));
    proto.set_property(
        String::from("createTextNode"),
        native_fn("createTextNode", doc_create_text_node),
    );
    proto.set_property("importNode".into(),native_fn("importNode",element::components::import_node));
    proto.set_property(
        String::from("createDocumentFragment"),
        native_fn("createDocumentFragment", doc_create_document_fragment),
    );
    proto.set_property(
        String::from("createComment"),
        native_fn("createComment", doc_create_comment),
    );
    proto.set_property(
        String::from("createEvent"),
        native_fn("createEvent", doc_create_event),
    );
    // createTreeWalker / createRange stubs (used by React hydration).
    proto.set_property(
        String::from("createTreeWalker"),
        native_fn("createTreeWalker", doc_create_tree_walker),
    );
    proto.set_property(
        String::from("createRange"),
        native_fn("createRange", super::selection::create_range),
    );
    proto.set_property(String::from("write"), native_fn("write", doc_write));
    proto.set_property(String::from("writeln"), native_fn("writeln", doc_writeln));
}

// ═══════════════════════════════════════════════════════════
// URL parsing helper
// ═══════════════════════════════════════════════════════════

/// Parse a URL string into its Location object fields.
/// Returns `(protocol, hostname, host, port, pathname, search, hash, origin)`.
pub(super) fn parse_location_fields(
    url: &str,
) -> (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
) {
    let mut s = url;

    // protocol (scheme + colon, e.g. "https:")
    let (protocol, after_scheme) = if let Some(pos) = s.find("://") {
        let proto = String::from(&s[..pos + 1]); // "http:" or "https:"
        (proto, &s[pos + 3..])
    } else {
        (String::from("http:"), s)
    };
    s = after_scheme;

    // hostname (and optional port after ':')
    let (host_port, path_etc) = if let Some(pos) = s.find('/') {
        (&s[..pos], &s[pos..])
    } else {
        (s, "/")
    };

    let (hostname, port) = if let Some(pos) = host_port.rfind(':') {
        // Only treat as port if it looks numeric
        let maybe_port = &host_port[pos + 1..];
        if maybe_port.bytes().all(|b| b.is_ascii_digit()) {
            (String::from(&host_port[..pos]), String::from(maybe_port))
        } else {
            (String::from(host_port), String::new())
        }
    } else {
        (String::from(host_port), String::new())
    };

    // hash
    let (path_search, hash) = if let Some(pos) = path_etc.find('#') {
        (&path_etc[..pos], String::from(&path_etc[pos..]))
    } else {
        (path_etc, String::new())
    };

    // search (query string)
    let (pathname, search) = if let Some(pos) = path_search.find('?') {
        (
            String::from(&path_search[..pos]),
            String::from(&path_search[pos..]),
        )
    } else {
        (String::from(path_search), String::new())
    };

    let host = if port.is_empty() {
        hostname.clone()
    } else {
        alloc::format!("{}:{}", hostname, port)
    };

    // origin = protocol + "//" + hostname (+ port if non-standard)
    let mut origin = protocol.clone();
    origin.push_str("//");
    origin.push_str(&hostname);
    if !port.is_empty() {
        let is_default =
            (protocol == "http:" && port == "80") || (protocol == "https:" && port == "443");
        if !is_default {
            origin.push(':');
            origin.push_str(&port);
        }
    }

    (
        protocol, hostname, host, port, pathname, search, hash, origin,
    )
}

// ═══════════════════════════════════════════════════════════
// Document cookie write hook
// ═══════════════════════════════════════════════════════════

/// Property-write hook installed on the document JsObject.
/// Intercepts `document.cookie = "name=value"` writes and records them as
/// `DomMutation::SetCookie` so the host application (e.g. surf) can update
/// its cookie jar.
fn doc_property_hook(_data: *mut u8, key: &str, value: &libjs::JsValue) {
    if key != "cookie" {
        return;
    }
    let mutations = unsafe {
        let Some(target) = super::hook_target() else { return };
        &mut (*target).mutations
    };
    mutations.push(DomMutation::SetCookie {
        value: value.to_js_string(),
    });
}

fn queue_navigation(vm: &mut Vm, url: String, replace: bool) -> JsValue {
    if url.is_empty() || url == "undefined" {
        return JsValue::Undefined;
    }
    if let Some(bridge) = get_bridge(vm) {
        bridge
            .pending_navigation_requests
            .push(PendingNavigationRequest { url, replace });
    }
    JsValue::Undefined
}

fn navigate_location(vm: &mut Vm, raw: String, replace: bool) -> JsValue {
    // Hash routers often initialize by replacing the current fragment.
    // Re-fetching this URL destroys the app that just mounted and can make
    // asset URLs resolve against the fragment rather than the path.
    let location = vm.get_global("window").get_property("location");
    let current = location.get_property("href").to_js_string();
    let base = current.split('#').next().unwrap_or("");
    let url = if raw.starts_with('#') {
        alloc::format!("{base}{raw}")
    } else {
        raw
    };
    if url.split('#').next() == Some(base) && (url.contains('#') || current.contains('#')) {
        if current == url {
            return JsValue::Undefined;
        }
        super::window::update_location_object(&location, &url);
        vm.get_global("document").set_property("URL".into(), JsValue::String(url.clone()));
        if let Some(bridge) = get_bridge(vm) {
            let id = bridge.next_timer_id;
            bridge.next_timer_id += 1;
            super::push_pending_timer(&mut bridge.timers, super::PendingTimer {
                id,
                callback: native_fn("hashchange", deliver_hashchange),
                this_arg: JsValue::Undefined,
                args: alloc::vec![JsValue::String(current), JsValue::String(url)],
                delay_ms: 0,
                elapsed_ms: 0,
                repeat: false,
                is_raf: false,
            });
        }
        return JsValue::Undefined;
    }
    queue_navigation(vm, url, replace)
}

fn deliver_hashchange(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let win = vm.get_global("window");
    let evt = JsValue::new_object();
    evt.set_property("type".into(), JsValue::String("hashchange".into()));
    evt.set_property("target".into(), win.clone());
    evt.set_property("currentTarget".into(), win.clone());
    evt.set_property("oldURL".into(), args[0].clone());
    evt.set_property("newURL".into(), args[1].clone());
    let listeners = element::synthetic_event_callbacks(vm, usize::MAX, "hashchange", None);
    super::call_event_listener(vm, &win.get_property("onhashchange"), &evt, &win);
    for listener in listeners {
        super::call_event_listener(vm, &listener, &evt, &win);
    }
    JsValue::Undefined
}

fn location_set_hash(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let current = vm.current_this.get_property("href").to_js_string();
    let base = current.split('#').next().unwrap_or("");
    let raw = arg_string(args, 0);
    if raw.is_empty() {
        if base == current {
            return JsValue::Undefined;
        }
        navigate_location(vm, String::from(base), false)
    } else {
        let hash = raw.strip_prefix('#').unwrap_or(&raw);
        navigate_location(vm, alloc::format!("{base}#{hash}"), false)
    }
}

fn location_assign(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    navigate_location(vm, arg_string(args, 0), false)
}

fn location_replace(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    navigate_location(vm, arg_string(args, 0), true)
}

fn location_reload(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let href = vm.current_this.get_property("href").to_js_string();
    queue_navigation(vm, href, true)
}

/// Create the native `document` host object.
///
/// * `url`     — the current page URL (used to populate `document.location`).
/// * `cookies` — the `Cookie` header value for this domain, used to populate
///               `document.cookie`.  Writes to `document.cookie` are recorded
///               as `DomMutation::SetCookie` mutations.
pub fn make_document(vm: &mut Vm, dom: &Dom, url: &str, cookies: &str) -> JsValue {
    let title = dom.find_title().unwrap_or_else(|| String::from(""));

    // Parse URL into location fields.
    let href = String::from(url);
    let (protocol, hostname, host, port, pathname, search, hash, origin) =
        parse_location_fields(url);

    let mut obj = JsObject::new();
    if let JsValue::Function(func) = vm.get_global("Document") {
        obj.prototype = func.borrow().prototype.clone();
    }

    // Properties.
    obj.set(String::from("nodeType"), JsValue::Number(9.0));
    obj.set(
        String::from("nodeName"),
        JsValue::String(String::from("#document")),
    );
    obj.set(String::from("nodeValue"), JsValue::Null);
    obj.set(String::from("ownerDocument"), JsValue::Null);
    obj.set(String::from("title"), JsValue::String(title));
    obj.set(String::from("parentNode"), JsValue::Null);
    obj.set(String::from("parentElement"), JsValue::Null);
    obj.set(String::from("childElementCount"), JsValue::Number(1.0));
    let doctype = if dom.has_doctype {
        let mut node = JsObject::new();
        node.set("nodeName".into(), JsValue::String("html".into()));
        node.set("name".into(), JsValue::String("html".into()));
        node.set("nodeType".into(), JsValue::Number(10.));
        node.set("nodeValue".into(), JsValue::Null);
        node.set("previousSibling".into(), JsValue::Null);
        for key in ["ownerDocument", "parentNode"] {
            node.properties.insert(key.into(), Property::accessor(
                Some(native_fn("get document", |vm, _| vm.get_global("document"))), None));
        }
        node.properties.insert("nextSibling".into(), Property::accessor(
            Some(native_fn("get nextSibling", doc_get_document_element)), None));
        JsValue::Object(Rc::new(RefCell::new(node)))
    } else { JsValue::Null };
    obj.set("doctype".into(), doctype.clone());
    if dom.has_doctype {
        obj.set("firstChild".into(), doctype);
    } else {
        obj.properties.insert("firstChild".into(), Property::accessor(
            Some(native_fn("get firstChild", doc_get_document_element)), None));
    }
    for key in ["lastChild", "firstElementChild", "lastElementChild"] {
        obj.properties.insert(key.into(), Property::accessor(
            Some(native_fn("get root", doc_get_document_element)), None));
    }
    for key in ["children", "childNodes"] {
        obj.properties.insert(key.into(), Property::accessor(
            Some(native_fn("get document children", |vm, _| {
                let mut children = Vec::new();
                if vm.current_property_name == "childNodes" {
                    let doctype = vm.current_this.get_property("doctype");
                    if !doctype.is_null() { children.push(doctype); }
                }
                children.push(doc_get_document_element(vm, &[]));
                make_array(children)
            })), None));
    }
    obj.properties.insert(
        String::from("documentElement"),
        Property::accessor(
            Some(native_fn("get documentElement", doc_get_document_element)),
            None,
        ),
    );
    obj.properties.insert(
        String::from("body"),
        Property::accessor(Some(native_fn("get body", doc_get_body)), None),
    );
    obj.properties.insert(
        String::from("head"),
        Property::accessor(Some(native_fn("get head", doc_get_head)), None),
    );
    obj.properties.insert(
        String::from("images"),
        Property::accessor(Some(native_fn("get images", doc_get_images)), None),
    );
    // cookie — readable; writes are intercepted by doc_property_hook
    obj.set(
        String::from("cookie"),
        JsValue::String(String::from(cookies)),
    );
    obj.set(
        String::from("readyState"),
        JsValue::String(String::from("complete")),
    );
    obj.set(String::from("referrer"), JsValue::String(String::new()));
    obj.set(String::from("domain"), JsValue::String(hostname.clone()));
    obj.set(String::from("URL"), JsValue::String(href.clone()));
    obj.set(
        String::from("characterSet"),
        JsValue::String(String::from("UTF-8")),
    );
    obj.set(
        String::from("contentType"),
        JsValue::String(String::from("text/html")),
    );
    obj.set(
        String::from("compatMode"),
        JsValue::String(String::from("CSS1Compat")),
    );
    obj.set(String::from("fonts"), make_font_face_set());
    obj.set(String::from("defaultView"), JsValue::Null);
    obj.set(String::from("currentScript"), JsValue::Null);

    // location sub-object — all fields populated from the current URL.
    let loc = JsValue::new_object();
    loc.set_property(String::from("hostname"), JsValue::String(hostname));
    loc.set_property(String::from("host"), JsValue::String(host));
    loc.set_property(String::from("port"), JsValue::String(port));
    loc.set_property(String::from("pathname"), JsValue::String(pathname));
    loc.set_property(String::from("protocol"), JsValue::String(protocol));
    loc.set_property(String::from("search"), JsValue::String(search));
    loc.set_property(String::from("origin"), JsValue::String(origin));
    loc.set_property(String::from("assign"), native_fn("assign", location_assign));
    loc.set_property(
        String::from("replace"),
        native_fn("replace", location_replace),
    );
    loc.set_property(String::from("reload"), native_fn("reload", location_reload));
    if let JsValue::Object(o) = &loc {
        let mut borrowed = o.borrow_mut();
        // Native URL resolution reads the data slot directly. JavaScript
        // assignment goes through the setter to handle fragment navigation.
        let mut href_prop = Property::accessor(
            Some(native_fn("get href", |vm, _| vm.current_this.get_property("href"))),
            Some(native_fn("set href", location_assign)),
        );
        href_prop.value = JsValue::String(href);
        borrowed.properties.insert("href".into(), href_prop);
        let mut hash_prop = Property::accessor(
            Some(native_fn("get hash", |vm, _| vm.current_this.get_property("hash"))),
            Some(native_fn("set hash", location_set_hash)),
        );
        hash_prop.value = JsValue::String(hash);
        borrowed.properties.insert("hash".into(), hash_prop);
    }
    obj.set(String::from("location"), loc);

    // implementation sub-object.
    let impl_obj = JsValue::new_object();
    impl_obj.set_property(
        String::from("hasFeature"),
        native_fn("hasFeature", |_, _| JsValue::Bool(true)),
    );
    impl_obj.set_property(
        String::from("createHTMLDocument"),
        native_fn("createHTMLDocument", element::parsed::create_html_document),
    );
    obj.set(String::from("implementation"), impl_obj);

    obj.set(
        String::from("addEventListener"),
        native_fn("addEventListener", doc_add_event_listener),
    );
    obj.set(
        String::from("installListener"),
        native_fn("installListener", doc_add_event_listener),
    );
    obj.set(
        String::from("removeEventListener"),
        native_fn("removeEventListener", super::native_remove_event_listener),
    );
    obj.set(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", |_, _| JsValue::Bool(true)),
    );
    // W3C DOM: activeElement defaults to <body>.
    obj.properties.insert(
        String::from("activeElement"),
        Property::accessor(
            Some(native_fn("get activeElement", doc_get_active_element)),
            None,
        ),
    );
    // hidden (used by some React checks).
    obj.set(String::from("hidden"), JsValue::Bool(false));
    obj.set(
        String::from("visibilityState"),
        JsValue::String(String::from("visible")),
    );

    // Install property-write hook to intercept `document.cookie = "..."`.
    obj.set_hook = Some(doc_property_hook);
    obj.set_hook_data = core::ptr::null_mut();

    let document = JsValue::Object(Rc::new(RefCell::new(obj)));
    element::install_event_handler_accessors_value(&document);
    document
}

// ═══════════════════════════════════════════════════════════
// Document methods
// ═══════════════════════════════════════════════════════════

fn make_font_face_set() -> JsValue {
    let mut obj = JsObject::new();
    obj.set(
        String::from("status"),
        JsValue::String(String::from("loaded")),
    );
    obj.set(
        String::from("ready"),
        native_promise::make_resolved_promise(JsValue::Undefined),
    );
    obj.set(String::from("load"), native_fn("load", font_face_set_load));
    obj.set(
        String::from("check"),
        native_fn("check", |_, _| JsValue::Bool(true)),
    );
    obj.set(String::from("add"), native_fn("add", font_face_set_add));
    obj.set(
        String::from("delete"),
        native_fn("delete", |_, _| JsValue::Bool(true)),
    );
    obj.set(
        String::from("clear"),
        native_fn("clear", |_, _| JsValue::Undefined),
    );
    obj.set(
        String::from("forEach"),
        native_fn("forEach", |_, _| JsValue::Undefined),
    );
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

fn font_face_set_load(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    native_promise::make_resolved_promise(make_array(Vec::new()))
}

fn font_face_set_add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    args.first()
        .cloned()
        .unwrap_or_else(|| vm.current_this.clone())
}

fn doc_get_document_element(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        for (i, node) in dom.nodes.iter().enumerate() {
            if matches!(&node.node_type, NodeType::Element { tag: Tag::Html, .. }) {
                return element::make_element(vm, i as i64);
            }
        }
        if !dom.nodes.is_empty() {
            return element::make_element(vm, 0);
        }
    }
    JsValue::Null
}

fn doc_get_body(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        if let Some(body_id) = dom.find_body() {
            return element::make_element(vm, body_id as i64);
        }
    }
    JsValue::Null
}

fn doc_get_head(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        for (i, node) in dom.nodes.iter().enumerate() {
            if matches!(&node.node_type, NodeType::Element { tag: Tag::Head, .. }) {
                return element::make_element(vm, i as i64);
            }
        }
    }
    JsValue::Null
}

fn doc_get_active_element(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let active = super::element::components::retarget_focus(vm, None);
    if active.is_null() { doc_get_body(vm, &[]) } else { active }
}

mod query;
use query::Query;

fn doc_get_element_by_id(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    Query::Id(&arg_string(args, 0)).document(vm, false)
}

fn doc_get_images(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    Query::Tag("img").document(vm, true)
}

fn doc_get_elements_by_tag_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    Query::Tag(&arg_string(args, 0)).document(vm, true)
}

fn doc_get_elements_by_class_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    Query::Classes(&arg_string(args, 0)).document(vm, true)
}

fn doc_get_elements_by_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    Query::Name(&arg_string(args, 0)).document(vm, true)
}

/// Hit-test the most recent layout snapshot without touching UI-owned layout
/// boxes on the JS thread. Descendants win over parents in document order.
fn doc_element_from_point(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let win = vm.get_global("window");
    let width = win.get_property("innerWidth").to_number();
    let height = win.get_property("innerHeight").to_number();
    let x = args.first().map_or(f64::NAN, JsValue::to_number);
    let y = args.get(1).map_or(f64::NAN, JsValue::to_number);
    if !(0.0 <= x && x < width && 0.0 <= y && y < height) {
        return JsValue::Null;
    }
    let x = (x + win.get_property("scrollX").to_number()) as i32;
    let y = (y + win.get_property("scrollY").to_number()) as i32;
    let Some(bridge) = get_bridge(vm) else { return JsValue::Null };
    let dom = bridge.dom();
    let mut hit = None;
    for id in selector::document_order(dom) {
        if dom.tag(id).is_none() {
            continue;
        }
        let Some(Some([left,top,w,h])) = bridge.geometry.get(id).copied() else { continue };
        if left <= x && x < left.saturating_add(w) && top <= y && y < top.saturating_add(h) {
            hit = Some(id);
        }
    }
    match hit {
        Some(id) => element::make_element(vm, id as i64),
        None => vm.current_this.get_property("documentElement"),
    }
}

fn doc_query_selector(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sel = arg_string(args, 0);
    if let Some(query) = Query::simple(&sel) {
        return query.document(vm, false);
    }
    if sel.is_empty() {
        return JsValue::Null;
    }
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        if let Some(id) = selector::find_first(dom, &sel) {
            return element::make_element(vm, id as i64);
        }
    }
    JsValue::Null
}

fn doc_query_selector_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let sel = arg_string(args, 0);
    if let Some(query) = Query::simple(&sel) {
        return query.document(vm, true);
    }
    if sel.is_empty() {
        return make_array(Vec::new());
    }
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        let ids = selector::find_all(dom, &sel);
        let elems: Vec<JsValue> = ids
            .iter()
            .map(|&id| element::make_element(vm, id as i64))
            .collect();
        return make_array(elems);
    }
    make_array(Vec::new())
}

fn doc_write(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

fn doc_writeln(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    doc_write(vm, args)
}

fn doc_create_element(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let tag = arg_string(args, 0).to_ascii_uppercase();
    let virtual_id = if let Some(bridge) = get_bridge(vm) {
        let id = bridge.alloc_virtual_id();
        bridge.mutations.push(DomMutation::CreateElement {
            virtual_id: id,
            tag: tag.clone(),
        });
        bridge.virtual_nodes.push(VirtualNode {
            id,
            tag: tag.clone(),
            attrs: Vec::new(),
            text_content: String::new(),
            child_ids: Vec::new(),
            parent_id: None,
        });
        id
    } else {
        -1
    };
    let node=element::make_element(vm,virtual_id);
    if tag == "SCRIPT" {
        // Only a freshly created script is eligible. Parser-created
        // scripts and inert markup from innerHTML never enter this path.
        node.set_hidden_property("__freshScript".into(), JsValue::Bool(true));
    }
    element::components::upgrade(vm,&node,&tag);
    node
}

/// `document.createElementNS(namespaceURI, qualifiedName)` — W3C DOM §4.5.
/// Creates an element with the given namespace.  We treat all namespaces
/// identically (HTML) but set `namespaceURI` on the resulting element.
fn doc_create_element_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ns = arg_string(args, 0);
    let tag = arg_string(args, 1).to_ascii_uppercase();
    let virtual_id = if let Some(bridge) = get_bridge(vm) {
        let id = bridge.alloc_virtual_id();
        bridge.mutations.push(DomMutation::CreateElement {
            virtual_id: id,
            tag: tag.clone(),
        });
        bridge.virtual_nodes.push(VirtualNode {
            id,
            tag: tag.clone(),
            attrs: Vec::new(),
            text_content: String::new(),
            child_ids: Vec::new(),
            parent_id: None,
        });
        id
    } else {
        -1
    };
    let el = element::make_element(vm, virtual_id);
    // Override namespace with the requested one.
    if !ns.is_empty() {
        el.set_property(String::from("namespaceURI"), JsValue::String(ns));
    }
    el
}

fn doc_create_text_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = arg_string(args, 0);
    let virtual_id = if let Some(bridge) = get_bridge(vm) {
        let id = bridge.alloc_virtual_id();
        bridge.mutations.push(DomMutation::CreateTextNode {
            virtual_id: id,
            text: text.clone(),
        });
        id
    } else {
        -9999
    };
    let mut obj = JsObject::new();
    if let JsValue::Function(func) = vm.get_global("Text") {
        obj.prototype = func.borrow().prototype.clone();
    }
    obj.set(String::from("__nodeId"), JsValue::Number(virtual_id as f64));
    obj.set(String::from("nodeType"), JsValue::Number(3.0));
    obj.set(
        String::from("nodeName"),
        JsValue::String(String::from("#text")),
    );
    obj.set(String::from("textContent"), JsValue::String(text.clone()));
    obj.set(String::from("nodeValue"), JsValue::String(text.clone()));
    obj.set(String::from("data"), JsValue::String(text.clone()));
    obj.set(String::from("innerText"), JsValue::String(text));
    obj.set(String::from("ownerDocument"), vm.get_global("document"));
    obj.set(String::from("parentNode"), JsValue::Null);
    obj.set(String::from("nextSibling"), JsValue::Null);
    obj.set(String::from("previousSibling"), JsValue::Null);
    obj.set_hook = Some(dom_property_hook);
    obj.set_hook_data = virtual_id as usize as *mut u8;
    let wrapper = JsValue::Object(Rc::new(RefCell::new(obj)));
    if let Some(bridge) = get_bridge(vm) {
        bridge.element_wrappers.insert(virtual_id, wrapper.clone());
    }
    wrapper
}

pub(super) fn doc_create_document_fragment(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let mut obj = JsObject::new();
    if let JsValue::Function(func) = vm.get_global("DocumentFragment") {
        obj.prototype = func.borrow().prototype.clone();
    }
    obj.set(String::from("nodeType"), JsValue::Number(11.0));
    obj.set(
        String::from("nodeName"),
        JsValue::String(String::from("#document-fragment")),
    );
    obj.set(String::from("ownerDocument"), vm.get_global("document"));
    obj.set(
        String::from("children"),
        JsValue::Array(Rc::new(RefCell::new(JsArray::new()))),
    );
    obj.set(
        String::from("childNodes"),
        JsValue::Array(Rc::new(RefCell::new(JsArray::new()))),
    );
    obj.set(String::from("firstChild"), JsValue::Null);
    obj.set(String::from("lastChild"), JsValue::Null);
    obj.set(String::from("childElementCount"), JsValue::Number(0.0));
    obj.set(String::from("textContent"), JsValue::String(String::new()));
    obj.set(
        String::from("appendChild"),
        native_fn("appendChild", frag_append_child),
    );
    obj.set(
        String::from("removeChild"),
        native_fn("removeChild", frag_remove_child),
    );
    obj.set(
        String::from("insertBefore"),
        native_fn("insertBefore", frag_insert_before),
    );
    obj.set(
        String::from("cloneNode"),
        native_fn("cloneNode", frag_clone_node),
    );
    obj.set(
        String::from("querySelector"),
        native_fn("querySelector", frag_query_selector),
    );
    obj.set(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", frag_query_selector_all),
    );
    obj.set(
        String::from("getElementById"),
        native_fn("getElementById", frag_get_element_by_id),
    );
    obj.set(
        String::from("append"),
        native_fn("append", frag_append_child),
    );
    obj.set(String::from("prepend"), native_fn("prepend", frag_prepend));
    obj.set(
        String::from("replaceChildren"),
        native_fn("replaceChildren", frag_replace_children),
    );
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

pub(super) fn doc_create_comment(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = arg_string(args, 0);
    let virtual_id = if let Some(bridge) = get_bridge(vm) {
        let id = bridge.alloc_virtual_id();
        bridge.virtual_nodes.push(super::VirtualNode {
            id,
            tag: String::from("#comment"),
            attrs: Vec::new(),
            text_content: text.clone(),
            child_ids: Vec::new(),
            parent_id: None,
        });
        bridge.mutations.push(DomMutation::CreateComment { virtual_id: id, text: text.clone() });
        id
    } else {
        -9999
    };
    let mut obj = JsObject::new();
    if let JsValue::Function(func) = vm.get_global("Comment") {
        obj.prototype = func.borrow().prototype.clone();
    }
    obj.set(String::from("__nodeId"), JsValue::Number(virtual_id as f64));
    obj.set(String::from("nodeType"), JsValue::Number(8.0));
    obj.set(
        String::from("nodeName"),
        JsValue::String(String::from("#comment")),
    );
    obj.set(String::from("textContent"), JsValue::String(text.clone()));
    obj.set(String::from("nodeValue"), JsValue::String(text.clone()));
    obj.set(String::from("data"), JsValue::String(text));
    obj.set(String::from("ownerDocument"), vm.get_global("document"));
    obj.set(String::from("parentNode"), JsValue::Null);
    obj.set(String::from("nextSibling"), JsValue::Null);
    obj.set(String::from("previousSibling"), JsValue::Null);
    obj.set_hook = Some(dom_property_hook);
    obj.set_hook_data = virtual_id as usize as *mut u8;
    let wrapper = JsValue::Object(Rc::new(RefCell::new(obj)));
    if let Some(bridge) = get_bridge(vm) {
        bridge.element_wrappers.insert(virtual_id, wrapper.clone());
    }
    wrapper
}

fn doc_create_event(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let typ = arg_string(args, 0);
    let evt = JsValue::new_object();
    evt.set_property(String::from("type"), JsValue::String(typ));
    evt.set_property(String::from("bubbles"), JsValue::Bool(false));
    evt.set_property(String::from("cancelable"), JsValue::Bool(false));
    evt.set_property(String::from("composed"), JsValue::Bool(false));
    evt.set_property(String::from("isTrusted"), JsValue::Bool(false));
    evt.set_property(String::from("defaultPrevented"), JsValue::Bool(false));
    evt.set_property(String::from("target"), JsValue::Null);
    evt.set_property(String::from("currentTarget"), JsValue::Null);
    evt.set_property(String::from("eventPhase"), JsValue::Number(0.0));
    evt.set_property(String::from("timeStamp"), JsValue::Number(0.0));
    evt.set_property(
        String::from("preventDefault"),
        native_fn("preventDefault", |vm, _| {
            vm.current_this
                .set_property(String::from("defaultPrevented"), JsValue::Bool(true));
            JsValue::Undefined
        }),
    );
    evt.set_property(
        String::from("stopPropagation"),
        native_fn("stopPropagation", doc_noop),
    );
    evt.set_property(
        String::from("stopImmediatePropagation"),
        native_fn("stopImmediatePropagation", doc_noop),
    );
    evt.set_property(
        String::from("composedPath"),
        native_fn("composedPath", |_, _| make_array(Vec::new())),
    );
    evt.set_property(
        String::from("initEvent"),
        native_fn("initEvent", |vm, args| {
            let typ = arg_string(args, 0);
            let bubbles = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
            let cancelable = args.get(2).map(|v| v.to_boolean()).unwrap_or(false);
            vm.current_this
                .set_property(String::from("type"), JsValue::String(typ));
            vm.current_this
                .set_property(String::from("bubbles"), JsValue::Bool(bubbles));
            vm.current_this
                .set_property(String::from("cancelable"), JsValue::Bool(cancelable));
            JsValue::Undefined
        }),
    );
    evt.set_property(
        String::from("initCustomEvent"),
        native_fn("initCustomEvent", |vm, args| {
            let typ = arg_string(args, 0);
            let bubbles = args.get(1).map(|v| v.to_boolean()).unwrap_or(false);
            let cancelable = args.get(2).map(|v| v.to_boolean()).unwrap_or(false);
            let detail = args.get(3).cloned().unwrap_or(JsValue::Null);
            vm.current_this
                .set_property(String::from("type"), JsValue::String(typ));
            vm.current_this
                .set_property(String::from("bubbles"), JsValue::Bool(bubbles));
            vm.current_this
                .set_property(String::from("cancelable"), JsValue::Bool(cancelable));
            vm.current_this.set_property(String::from("detail"), detail);
            JsValue::Undefined
        }),
    );
    evt
}

fn doc_add_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = arg_string(args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let capture = match args.get(2) {
        Some(JsValue::Bool(b)) => *b,
        Some(JsValue::Object(_)) => args[2].get_property("capture").to_boolean(),
        _ => false,
    };

    // For DOMContentLoaded/load, fire immediately since doc is already loaded.
    if event == "DOMContentLoaded" || event == "load" || event == "readystatechange" {
        let document = vm.get_global("document");
        super::call_event_listener(vm, &callback, &JsValue::Undefined, &document);
        return JsValue::Undefined;
    }

    // Store for other events (node_id 0 = document root).
    if let Some(bridge) = get_bridge(vm) {
        bridge.event_listeners.push(super::EventListener {
            node_id: 0,
            event,
            callback,
            inline: false,
            capture,
        });
    }
    JsValue::Undefined
}

fn doc_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

/// createTreeWalker (W3C DOM §5.2) — traverses the DOM tree depth-first.
///
/// Supports `whatToShow` filter:
/// - `NodeFilter.SHOW_ALL`     (0xFFFFFFFF)
/// - `NodeFilter.SHOW_ELEMENT` (0x1)
/// - `NodeFilter.SHOW_TEXT`    (0x4)
///
/// `nextNode()` does a depth-first pre-order traversal starting from root.
fn doc_create_tree_walker(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let root = args.first().cloned().unwrap_or(JsValue::Null);
    let what_to_show = args
        .get(1)
        .map(|v| v.to_number() as u32)
        .unwrap_or(0xFFFFFFFF);
    let walker = JsValue::new_object();
    walker.set_property(String::from("root"), root.clone());
    walker.set_property(String::from("currentNode"), root);
    walker.set_property(
        String::from("whatToShow"),
        JsValue::Number(what_to_show as f64),
    );
    walker.set_hidden_property(String::from("__ids"), JsValue::new_array(Vec::new()));
    walker.set_property(String::from("__pos"), JsValue::Number(-1.0));

    walker.set_property(
        String::from("nextNode"),
        native_fn("nextNode", |vm, _| {
            walker_rebase(vm);
            let pos = vm.current_this.get_property("__pos").to_number() as i64;
            let ids = vm.current_this.get_property("__ids");
            let next_pos = pos + 1;
            if let JsValue::Array(arr) = &ids {
                let a = arr.borrow();
                if (next_pos as usize) < a.len() {
                    vm.current_this
                        .set_property(String::from("__pos"), JsValue::Number(next_pos as f64));
                    let nid = a.elements[&(next_pos as usize)].to_number() as i64;
                    let el = super::element::make_element(vm, nid);
                    vm.current_this.set_hidden_property("__cursor".into(), el.clone());
                    vm.current_this
                        .set_property(String::from("currentNode"), el.clone());
                    return el;
                }
            }
            JsValue::Null
        }),
    );

    walker.set_property(
        String::from("previousNode"),
        native_fn("previousNode", |vm, _| {
            walker_rebase(vm);
            let pos = vm.current_this.get_property("__pos").to_number() as i64;
            let ids = vm.current_this.get_property("__ids");
            let prev_pos = pos - 1;
            if prev_pos >= 0 {
                if let JsValue::Array(arr) = &ids {
                    let a = arr.borrow();
                    if (prev_pos as usize) < a.len() {
                        vm.current_this
                            .set_property(String::from("__pos"), JsValue::Number(prev_pos as f64));
                        let nid = a.elements[&(prev_pos as usize)].to_number() as i64;
                        let el = super::element::make_element(vm, nid);
                        vm.current_this.set_hidden_property("__cursor".into(), el.clone());
                        vm.current_this
                            .set_property(String::from("currentNode"), el.clone());
                        return el;
                    }
                }
            }
            JsValue::Null
        }),
    );

    walker.set_property(
        String::from("firstChild"),
        native_fn("firstChild", |_, _| JsValue::Null),
    );
    walker.set_property(
        String::from("lastChild"),
        native_fn("lastChild", |_, _| JsValue::Null),
    );
    walker.set_property(
        String::from("parentNode"),
        native_fn("parentNode", |_, _| JsValue::Null),
    );

    walker
}

/// A walker can be reused by setting currentNode to a template fragment or
/// its clone. Resolve its descendants on demand, in document order, and skip
/// the root itself. Real nodes use the DOM arena without allocating wrappers.
fn walker_rebase(vm: &mut Vm) {
    let walker = vm.current_this.clone();
    let current = walker.get_property("currentNode");
    if walker.get_property("__cursor").strict_eq(&current) {
        return;
    }
    let mask = walker.get_property("whatToShow").to_number() as u32;
    let root = super::element::extract_node_id_pub(&current);
    let mut ids = Vec::new();
    if root >= 0 {
        if let Some(bridge) = get_bridge(vm) {
            let dom = bridge.dom();
            for id in super::selector::tree_order(dom, root as usize, false).skip(1) {
                let show = if dom.tag(id).is_some() { 1 } else { 4 };
                if mask & show != 0 {
                    ids.push(JsValue::Number(id as f64));
                }
            }
        }
    } else {
        let mut pending = Vec::new();
        super::element::ensure_children(vm, &current);
        if let JsValue::Array(a) = current.get_property("childNodes") {
            pending.extend(a.borrow().elements.values().rev().cloned());
        }
        let mut seen = alloc::collections::BTreeSet::new();
        while let Some(node) = pending.pop() {
            let id = super::element::extract_node_id_pub(&node);
            if id == -9999 || !seen.insert(id) {
                continue;
            }
            let kind = node.get_property("nodeType").to_number() as u32;
            if (1..=32).contains(&kind) && mask & (1 << (kind - 1)) != 0 {
                ids.push(JsValue::Number(id as f64));
            }
            super::element::ensure_children(vm, &node);
            if let JsValue::Array(a) = node.get_property("childNodes") {
                pending.extend(a.borrow().elements.values().rev().cloned());
            }
        }
    }
    walker.set_hidden_property("__ids".into(), JsValue::new_array(ids));
    walker.set_hidden_property("__cursor".into(), current);
    walker.set_hidden_property("__pos".into(), JsValue::Number(-1.0));
}

// ── DocumentFragment helpers ──

fn frag_append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    frag_append_js_child(&vm.current_this, child.clone());
    child
}

fn frag_remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    frag_remove_js_child(&vm.current_this, element::extract_node_id_pub(&child));
    child
}

/// insertBefore(newChild, refChild) on a DocumentFragment.
fn frag_insert_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let new_child = args.first().cloned().unwrap_or(JsValue::Null);
    let ref_child = args.get(1).cloned().unwrap_or(JsValue::Null);
    frag_insert_js_before(&vm.current_this, new_child.clone(), &ref_child);
    new_child
}

/// cloneNode(deep) on a DocumentFragment — returns a new empty fragment
/// (deep cloning of virtual children is not supported yet).
fn frag_clone_node(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    doc_create_document_fragment(_vm, _args)
}

/// querySelector on a DocumentFragment — searches children by tag/id/class.
fn frag_query_selector(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    element::components::query_fragment(vm,&arg_string(args,0),false)
}

fn frag_query_selector_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    element::components::query_fragment(vm,&arg_string(args,0),true)
}

/// getElementById on a DocumentFragment.
pub(super) fn frag_get_element_by_id(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    Query::Id(&arg_string(args, 0)).fragment(vm)
}

/// prepend(child) on a DocumentFragment — inserts at the beginning.
fn frag_prepend(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    frag_prepend_js_child(&vm.current_this, child.clone());
    JsValue::Undefined
}

/// replaceChildren(...nodes) on a DocumentFragment — removes all children then appends args.
fn frag_replace_children(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    frag_replace_js_children(&vm.current_this, args);
    JsValue::Undefined
}

fn refresh_fragment_children_metadata(fragment: &JsValue) {
    refresh_element_children_metadata(fragment);
    let ordered_children = match fragment.get_property("children") {
        JsValue::Array(arr) => arr.borrow().values_vec(),
        _ => Vec::new(),
    };
    for child in &ordered_children {
        if let JsValue::Object(cobj) = child {
            cobj.borrow_mut()
                .set(String::from("parentElement"), JsValue::Null);
        }
    }
}

fn frag_clear_parent_links(child: &JsValue) {
    if let JsValue::Object(cobj) = child {
        let mut c = cobj.borrow_mut();
        c.set(String::from("parentNode"), JsValue::Null);
        c.set(String::from("parentElement"), JsValue::Null);
        c.set(String::from("previousSibling"), JsValue::Null);
        c.set(String::from("nextSibling"), JsValue::Null);
        c.set(String::from("previousElementSibling"), JsValue::Null);
        c.set(String::from("nextElementSibling"), JsValue::Null);
    }
}

fn frag_remove_js_child(fragment: &JsValue, child_id: i64) {
    if child_id == -9999 {
        return;
    }
    let children = fragment.get_property("children");
    if let JsValue::Array(arr) = &children {
        arr.borrow_mut()
            .retain_values_dense(|el| element::extract_node_id_pub(el) != child_id);
        refresh_fragment_children_metadata(fragment);
    }
}

fn frag_detach_from_old_parent(child: &JsValue) {
    let old_parent = child.get_property("parentNode");
    let child_id = element::extract_node_id_pub(child);
    if !old_parent.is_null() && !old_parent.is_undefined() {
        if old_parent.get_property("nodeType").to_number() == 11.0 {
            frag_remove_js_child(&old_parent, child_id);
        } else {
            element::js_remove_child(&old_parent, child_id);
        }
    }
    element::clear_js_parent_links(child);
}

fn frag_append_js_child(fragment: &JsValue, child: JsValue) {
    frag_detach_from_old_parent(&child);
    let children = fragment.get_property("children");
    if let JsValue::Array(arr) = &children {
        arr.borrow_mut().push(child);
        refresh_fragment_children_metadata(fragment);
    }
}

fn frag_prepend_js_child(fragment: &JsValue, child: JsValue) {
    frag_detach_from_old_parent(&child);
    let children = fragment.get_property("children");
    if let JsValue::Array(arr) = &children {
        arr.borrow_mut().insert_and_shift(0, child);
        refresh_fragment_children_metadata(fragment);
    }
}

fn frag_insert_js_before(fragment: &JsValue, child: JsValue, ref_child: &JsValue) {
    frag_detach_from_old_parent(&child);
    let ref_id = element::extract_node_id_pub(ref_child);
    let children = fragment.get_property("children");
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        if ref_id == -9999 {
            arr_mut.push(child);
        } else if let Some(idx) = arr_mut
            .elements
            .iter()
            .find(|(_k, el)| element::extract_node_id_pub(el) == ref_id)
            .map(|(k, _)| *k)
        {
            arr_mut.insert_and_shift(idx, child);
        } else {
            arr_mut.push(child);
        }
        refresh_fragment_children_metadata(fragment);
    }
}

fn frag_replace_js_children(fragment: &JsValue, args: &[JsValue]) {
    let old_children = match fragment.get_property("children") {
        JsValue::Array(arr) => arr.borrow().values_vec(),
        _ => Vec::new(),
    };
    for child in &old_children {
        frag_clear_parent_links(child);
    }
    let children = fragment.get_property("children");
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        arr_mut.elements.clear();
        arr_mut.length = 0;
    }
    refresh_fragment_children_metadata(fragment);
    for arg in args {
        frag_append_js_child(fragment, arg.clone());
    }
}

/// Simple selector matching for DocumentFragment children.
/// Supports: tag name, #id, .class (shallow, single-level only).
pub(super) fn frag_matches_selector(el: &JsValue, sel: &str) -> bool {
    let sel = sel.trim();
    if sel.is_empty() {
        return false;
    }
    if sel.starts_with('#') {
        let id = el.get_property("id").to_js_string();
        return id == &sel[1..];
    }
    if sel.starts_with('.') {
        let class = el.get_property("className").to_js_string();
        let target = &sel[1..];
        return class.split_whitespace().any(|c| c == target);
    }
    // Tag name match (case-insensitive).
    let tag = el.get_property("tagName").to_js_string();
    tag.eq_ignore_ascii_case(sel)
}

/// Image constructor: `new Image()` → `document.createElement('img')`.
pub fn native_image_ctor(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    doc_create_element(vm, &[JsValue::String(String::from("img"))])
}
