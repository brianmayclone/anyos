//! Native window host object.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicU32, Ordering};

use libjs::value::{JsObject, Property};
use libjs::vm::{native_ctor_fn, native_fn, native_promise, native_symbol};
use libjs::JsValue;
use libjs::Vm;

use super::fetch;
use super::storage;
use super::xhr;
use super::{arg_string, get_bridge, make_array};
use crate::dom::NodeType;

// ── JsValue option helpers (not on the type itself) ──────────────────────────

/// Extract a number from a JsValue, returning `default` for Null/Undefined.
#[inline]
fn opt_num(v: JsValue, default: f64) -> JsValue {
    JsValue::Number(if v.is_undefined() || v.is_null() {
        default
    } else {
        v.to_number()
    })
}

/// Extract a String from a JsValue, returning `default` for Null/Undefined.
#[inline]
fn opt_str(v: JsValue, default: &str) -> JsValue {
    if v.is_undefined() || v.is_null() {
        JsValue::String(String::from(default))
    } else {
        JsValue::String(v.to_js_string())
    }
}

fn promise_resolve_value(vm: &mut Vm, value: JsValue) -> JsValue {
    let promise_ctor = vm.get_global("Promise");
    if let JsValue::Function(_) = &promise_ctor {
        let resolve_fn = vm.get_property_with_proto(&promise_ctor, "resolve");
        if let JsValue::Function(f) = resolve_fn {
            let kind = f.borrow().kind.clone();
            if let libjs::value::FnKind::Native(native) = kind {
                return native(vm, &[value]);
            }
        }
    }
    value
}

fn promise_reject_value(vm: &mut Vm, value: JsValue) -> JsValue {
    let promise_ctor = vm.get_global("Promise");
    if let JsValue::Function(_) = &promise_ctor {
        let reject_fn = vm.get_property_with_proto(&promise_ctor, "reject");
        if let JsValue::Function(f) = reject_fn {
            let kind = f.borrow().kind.clone();
            if let libjs::value::FnKind::Native(native) = kind {
                return native(vm, &[value]);
            }
        }
    }
    value
}

pub(super) fn illegal_constructor(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    vm.throw_native(vm.make_type_error("Illegal constructor"));
    JsValue::Undefined
}

pub(super) fn make_native_constructor(
    vm: &Vm,
    name: &str,
    native: fn(&mut Vm, &[JsValue]) -> JsValue,
    parent_proto: Option<Rc<RefCell<JsObject>>>,
) -> JsValue {
    let ctor = native_ctor_fn(name, native);
    if let JsValue::Function(func) = &ctor {
        let mut proto = JsObject::new();
        proto.prototype = Some(parent_proto.unwrap_or_else(|| vm.object_proto.clone()));
        let proto = Rc::new(RefCell::new(proto));
        proto
            .borrow_mut()
            .set(String::from("constructor"), ctor.clone());
        let mut func = func.borrow_mut();
        func.prototype = Some(proto.clone());
        func.own_props
            .insert(String::from("prototype"), JsValue::Object(proto));
    }
    ctor
}

fn install_event_target_noop_methods(obj: &JsValue) {
    obj.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", win_noop),
    );
    obj.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", win_noop),
    );
    obj.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", |_, _| JsValue::Bool(true)),
    );
}

/// Create the native `window` host object.
///
/// * `origin` — the page origin (e.g. `"https://example.com"`) used to key
///   the persistent localStorage file.
pub fn make_window(
    vm: &mut Vm,
    document: JsValue,
    origin: &str,
    viewport_w: u32,
    viewport_h: u32,
) -> JsValue {
    let mut obj = JsObject::new();

    obj.set(String::from("document"), document.clone());
    let node_filter = JsValue::new_object();
    node_filter.set_property(String::from("FILTER_ACCEPT"), JsValue::Number(1.0));
    node_filter.set_property(String::from("FILTER_REJECT"), JsValue::Number(2.0));
    node_filter.set_property(String::from("FILTER_SKIP"), JsValue::Number(3.0));
    node_filter.set_property(
        String::from("SHOW_ALL"),
        JsValue::Number(0xFFFF_FFFFu32 as f64),
    );
    node_filter.set_property(String::from("SHOW_ELEMENT"), JsValue::Number(0x1 as f64));
    node_filter.set_property(String::from("SHOW_TEXT"), JsValue::Number(0x4 as f64));
    node_filter.set_property(String::from("SHOW_COMMENT"), JsValue::Number(0x80 as f64));
    obj.set(String::from("NodeFilter"), node_filter);

    // location — share from document.
    let loc = document.get_property("location");
    obj.set(String::from("location"), loc);

    // navigator. Keep these values aligned with Surf's HTTP User-Agent.  Modern
    // sites compare the network and JS-visible browser identity during feature
    // checks; reporting "anyOS Surf" here while the request uses a Chrome-like
    // UA makes otherwise valid sessions look inconsistent.
    let nav = JsValue::new_object();
    nav.set_property(
        String::from("userAgent"),
        JsValue::String(String::from(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124 Safari/537.36",
        )),
    );
    nav.set_property(
        String::from("language"),
        JsValue::String(String::from("de-DE")),
    );
    nav.set_property(
        String::from("languages"),
        make_array(vec![
            JsValue::String(String::from("de-DE")),
            JsValue::String(String::from("de")),
            JsValue::String(String::from("en-US")),
            JsValue::String(String::from("en")),
        ]),
    );
    nav.set_property(
        String::from("platform"),
        JsValue::String(String::from("Linux x86_64")),
    );
    nav.set_property(
        String::from("product"),
        JsValue::String(String::from("Gecko")),
    );
    nav.set_property(String::from("webdriver"), JsValue::Bool(false));
    nav.set_property(String::from("hardwareConcurrency"), JsValue::Number(8.0));
    nav.set_property(String::from("deviceMemory"), JsValue::Number(8.0));
    nav.set_property(String::from("cookieEnabled"), JsValue::Bool(true));
    nav.set_property(String::from("onLine"), JsValue::Bool(true));
    let connection = JsValue::new_object();
    connection.set_property(
        String::from("effectiveType"),
        JsValue::String(String::from("4g")),
    );
    connection.set_property(String::from("downlink"), JsValue::Number(10.0));
    connection.set_property(String::from("rtt"), JsValue::Number(50.0));
    connection.set_property(String::from("saveData"), JsValue::Bool(false));
    connection.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", win_noop),
    );
    connection.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", win_noop),
    );
    nav.set_property(String::from("connection"), connection);
    nav.set_property(
        String::from("vendor"),
        JsValue::String(String::from("Google Inc.")),
    );
    nav.set_property(
        String::from("appName"),
        JsValue::String(String::from("Netscape")),
    );
    nav.set_property(
        String::from("appVersion"),
        JsValue::String(String::from(
            "5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124 Safari/537.36",
        )),
    );
    let permissions = JsValue::new_object();
    permissions.set_property(
        String::from("query"),
        native_fn("query", navigator_permissions_query),
    );
    nav.set_property(String::from("permissions"), permissions);
    let storage = JsValue::new_object();
    storage.set_property(
        String::from("estimate"),
        native_fn("estimate", navigator_storage_estimate),
    );
    storage.set_property(
        String::from("persist"),
        native_fn("persist", navigator_storage_persist),
    );
    storage.set_property(
        String::from("persisted"),
        native_fn("persisted", navigator_storage_persisted),
    );
    nav.set_property(String::from("storage"), storage);
    let clipboard = JsValue::new_object();
    clipboard.set_property(
        String::from("readText"),
        native_fn("readText", navigator_clipboard_read_text),
    );
    clipboard.set_property(
        String::from("writeText"),
        native_fn("writeText", navigator_clipboard_write_text),
    );
    nav.set_property(String::from("clipboard"), clipboard);
    nav.set_property(
        String::from("sendBeacon"),
        native_fn("sendBeacon", navigator_send_beacon),
    );
    nav.set_property(String::from("share"), native_fn("share", navigator_share));
    let media_capabilities = JsValue::new_object();
    media_capabilities.set_property(
        String::from("decodingInfo"),
        native_fn("decodingInfo", navigator_media_capabilities_decoding_info),
    );
    media_capabilities.set_property(
        String::from("encodingInfo"),
        native_fn("encodingInfo", navigator_media_capabilities_encoding_info),
    );
    nav.set_property(String::from("mediaCapabilities"), media_capabilities);
    nav.set_property(
        String::from("requestMediaKeySystemAccess"),
        native_fn(
            "requestMediaKeySystemAccess",
            navigator_request_media_key_system_access,
        ),
    );
    let service_worker = JsValue::new_object();
    service_worker.set_property(String::from("controller"), JsValue::Null);
    service_worker.set_property(
        String::from("register"),
        native_fn("register", navigator_service_worker_register),
    );
    service_worker.set_property(
        String::from("getRegistration"),
        native_fn("getRegistration", navigator_service_worker_get_registration),
    );
    service_worker.set_property(
        String::from("getRegistrations"),
        native_fn(
            "getRegistrations",
            navigator_service_worker_get_registrations,
        ),
    );
    service_worker.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", win_noop),
    );
    service_worker.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", win_noop),
    );
    nav.set_property(String::from("serviceWorker"), service_worker);
    // Surf has no embedded PDF viewer or registered browser plug-ins.
    nav.set_property("pdfViewerEnabled".into(), JsValue::Bool(false));
    for (name, attribute) in [("PluginArray", "plugins"), ("MimeTypeArray", "mimeTypes")] {
        let ctor = make_native_constructor(vm, name, illegal_constructor, None);
        let collection = JsValue::new_object();
        if let (JsValue::Object(instance), JsValue::Object(proto)) =
            (&collection, vm.get_property_with_proto(&ctor, "prototype"))
        {
            instance.borrow_mut().prototype = Some(proto.clone());
            let mut proto = proto.borrow_mut();
            proto.set("length".into(), JsValue::Number(0.0));
            for method in ["item", "namedItem"] {
                proto.set(method.into(), native_fn(method, |_, _| JsValue::Null));
            }
            if attribute == "plugins" {
                proto.set("refresh".into(), native_fn("refresh", win_noop));
            }
            proto.set(
                native_symbol::WELL_KNOWN_ITERATOR.into(),
                native_fn("[Symbol.iterator]", |vm, _| {
                    vm.make_internal_iterator(Vec::new())
                }),
            );
        }
        obj.set(name.into(), ctor);
        nav.set_property(attribute.into(), collection);
    }
    // Web IDL attributes are getters on Navigator.prototype. Preserve the
    // same values for ordinary reads and descriptor.get.call(navigator).
    let navigator_ctor = make_native_constructor(vm, "Navigator", illegal_constructor, None);
    if let (JsValue::Object(instance), JsValue::Object(proto)) = (
        &nav,
        vm.get_property_with_proto(&navigator_ctor, "prototype"),
    ) {
        let mut instance = instance.borrow_mut();
        instance.prototype = Some(proto.clone());
        instance.internal_tag = Some("Navigator".into());
        let mut proto = proto.borrow_mut();
        for (name, attr) in core::mem::take(&mut instance.properties) {
            if attr.value.is_function() {
                proto.set(name, attr.value);
                continue;
            }
            let getter = native_fn(&alloc::format!("get {name}"), |vm, args| {
                if !matches!(&vm.current_this, JsValue::Object(this)
                    if this.borrow().internal_tag.as_deref() == Some("Navigator"))
                {
                    vm.throw_native(vm.make_type_error("Illegal invocation"));
                    return JsValue::Undefined;
                }
                args.first().cloned().unwrap_or(JsValue::Undefined)
            });
            if let JsValue::Function(f) = &getter {
                f.borrow_mut().bound_args.push(attr.value);
            }
            proto
                .properties
                .insert(name, Property::accessor(Some(getter), None));
        }
    }
    obj.set(String::from("Navigator"), navigator_ctor);
    obj.set(String::from("navigator"), nav);

    let chrome = JsValue::new_object();
    chrome.set_property(String::from("runtime"), JsValue::new_object());
    obj.set(String::from("chrome"), chrome);

    // screen.
    let screen = JsValue::new_object();
    screen.set_property(String::from("width"), JsValue::Number(viewport_w as f64));
    screen.set_property(String::from("height"), JsValue::Number(viewport_h as f64));
    screen.set_property(
        String::from("availWidth"),
        JsValue::Number(viewport_w as f64),
    );
    screen.set_property(
        String::from("availHeight"),
        JsValue::Number(viewport_h as f64),
    );
    screen.set_property(String::from("colorDepth"), JsValue::Number(32.0));
    screen.set_property(String::from("pixelDepth"), JsValue::Number(32.0));
    let orient = JsValue::new_object();
    orient.set_property(
        String::from("type"),
        JsValue::String(String::from("landscape-primary")),
    );
    orient.set_property(String::from("angle"), JsValue::Number(0.0));
    screen.set_property(String::from("orientation"), orient);
    obj.set(String::from("screen"), screen);

    // Dimensions.
    obj.set(
        String::from("innerWidth"),
        JsValue::Number(viewport_w as f64),
    );
    obj.set(
        String::from("innerHeight"),
        JsValue::Number(viewport_h as f64),
    );
    obj.set(
        String::from("outerWidth"),
        JsValue::Number(viewport_w as f64),
    );
    obj.set(
        String::from("outerHeight"),
        JsValue::Number(viewport_h as f64),
    );
    obj.set(String::from("devicePixelRatio"), JsValue::Number(1.0));
    obj.set(String::from("pageXOffset"), JsValue::Number(0.0));
    obj.set(String::from("pageYOffset"), JsValue::Number(0.0));
    obj.set(String::from("scrollX"), JsValue::Number(0.0));
    obj.set(String::from("scrollY"), JsValue::Number(0.0));
    let visual_viewport = JsValue::new_object();
    visual_viewport.set_property(String::from("width"), JsValue::Number(viewport_w as f64));
    visual_viewport.set_property(String::from("height"), JsValue::Number(viewport_h as f64));
    visual_viewport.set_property(String::from("offsetLeft"), JsValue::Number(0.0));
    visual_viewport.set_property(String::from("offsetTop"), JsValue::Number(0.0));
    visual_viewport.set_property(String::from("pageLeft"), JsValue::Number(0.0));
    visual_viewport.set_property(String::from("pageTop"), JsValue::Number(0.0));
    visual_viewport.set_property(String::from("scale"), JsValue::Number(1.0));
    visual_viewport.set_property(String::from("onresize"), JsValue::Null);
    visual_viewport.set_property(String::from("onscroll"), JsValue::Null);
    install_event_target_noop_methods(&visual_viewport);
    obj.set(String::from("visualViewport"), visual_viewport);

    // Timer functions (backed by real timer infrastructure in mod.rs).
    obj.set(String::from("alert"), native_fn("alert", native_alert));
    obj.set(
        String::from("setTimeout"),
        native_fn("setTimeout", super::native_set_timeout),
    );
    obj.set(
        String::from("setInterval"),
        native_fn("setInterval", super::native_set_interval),
    );
    obj.set(
        String::from("setImmediate"),
        native_fn("setImmediate", super::native_set_immediate),
    );
    obj.set(
        String::from("requestIdleCallback"),
        native_fn("requestIdleCallback", super::native_set_timeout),
    );
    obj.set(
        String::from("clearTimeout"),
        native_fn("clearTimeout", super::native_clear_timeout),
    );
    obj.set(
        String::from("clearInterval"),
        native_fn("clearInterval", super::native_clear_interval),
    );
    obj.set(
        String::from("clearImmediate"),
        native_fn("clearImmediate", super::native_clear_timeout),
    );
    obj.set(
        String::from("cancelIdleCallback"),
        native_fn("cancelIdleCallback", super::native_clear_timeout),
    );

    // Style.
    obj.set(
        String::from("getComputedStyle"),
        native_fn("getComputedStyle", win_get_computed_style),
    );
    obj.set(
        String::from("requestAnimationFrame"),
        native_fn(
            "requestAnimationFrame",
            super::native_request_animation_frame,
        ),
    );
    obj.set(
        String::from("cancelAnimationFrame"),
        native_fn("cancelAnimationFrame", super::native_clear_timeout),
    );

    // Events.
    obj.set(
        String::from("addEventListener"),
        native_fn("addEventListener", win_add_event_listener),
    );
    obj.set(
        String::from("installListener"),
        native_fn("installListener", win_add_event_listener),
    );
    obj.set(
        String::from("removeEventListener"),
        native_fn("removeEventListener", super::native_remove_event_listener),
    );
    obj.set(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", |_, _| JsValue::Bool(true)),
    );
    obj.set(
        String::from("__shady_native_addEventListener"),
        native_fn("addEventListener", win_add_event_listener),
    );
    obj.set(
        String::from("__shady_native_removeEventListener"),
        native_fn("removeEventListener", super::native_remove_event_listener),
    );
    obj.set(
        String::from("__shady_native_dispatchEvent"),
        native_fn("dispatchEvent", |_, _| JsValue::Bool(true)),
    );

    // Base64 encoding/decoding (W3C HTML §8.3).
    obj.set(String::from("atob"), native_fn("atob", win_atob));
    obj.set(String::from("btoa"), native_fn("btoa", win_btoa));

    // Network.
    obj.set(
        String::from("fetch"),
        native_fn("fetch", fetch::native_fetch),
    );
    obj.set(String::from("Headers"), fetch::make_headers_constructor());
    obj.set(String::from("Request"), fetch::make_request_constructor());
    obj.set(String::from("Response"), fetch::make_response_constructor());

    // Performance (W3C Performance Timeline §4).
    let perf = JsValue::new_object();
    let navigation_entry = make_navigation_timing_entry(viewport_w, viewport_h);
    perf.set_hidden_property(
        String::from("__surfPerformanceEntries"),
        JsValue::new_array(vec![navigation_entry]),
    );
    perf.set_property(String::from("now"), native_fn("now", win_performance_now));
    perf.set_property(
        String::from("mark"),
        native_fn("mark", win_performance_mark),
    );
    perf.set_property(
        String::from("measure"),
        native_fn("measure", win_performance_measure),
    );
    let timing = JsValue::new_object();
    for key in [
        "navigationStart",
        "fetchStart",
        "domainLookupStart",
        "domainLookupEnd",
        "connectStart",
        "connectEnd",
        "requestStart",
        "responseStart",
        "responseEnd",
        "domLoading",
        "domInteractive",
        "domContentLoadedEventStart",
        "domContentLoadedEventEnd",
        "domComplete",
        "loadEventStart",
        "loadEventEnd",
    ] {
        timing.set_property(String::from(key), JsValue::Number(1.0));
    }
    perf.set_property(String::from("timing"), timing);
    let navigation = JsValue::new_object();
    navigation.set_property(String::from("TYPE_NAVIGATE"), JsValue::Number(0.0));
    navigation.set_property(String::from("TYPE_RELOAD"), JsValue::Number(1.0));
    navigation.set_property(String::from("TYPE_BACK_FORWARD"), JsValue::Number(2.0));
    navigation.set_property(String::from("TYPE_RESERVED"), JsValue::Number(255.0));
    navigation.set_property(String::from("type"), JsValue::Number(0.0));
    navigation.set_property(String::from("redirectCount"), JsValue::Number(0.0));
    perf.set_property(String::from("navigation"), navigation);
    perf.set_property(
        String::from("getEntriesByName"),
        native_fn("getEntriesByName", win_performance_get_entries_by_name),
    );
    perf.set_property(
        String::from("getEntriesByType"),
        native_fn("getEntriesByType", win_performance_get_entries_by_type),
    );
    perf.set_property(
        String::from("getEntries"),
        native_fn("getEntries", win_performance_get_entries),
    );
    perf.set_property(
        String::from("clearMarks"),
        native_fn("clearMarks", win_performance_clear_marks),
    );
    perf.set_property(
        String::from("clearMeasures"),
        native_fn("clearMeasures", win_performance_clear_measures),
    );
    perf.set_hidden_property("__clockOrigin".into(), JsValue::Number(monotonic_ms()));
    perf.set_property(String::from("timeOrigin"), JsValue::Number(0.0));
    obj.set(String::from("performance"), perf);

    // Storage.
    obj.set(
        String::from("localStorage"),
        storage::make_storage(origin, true),
    );
    obj.set(
        String::from("sessionStorage"),
        storage::make_storage(origin, false),
    );

    // History.
    let history = JsValue::new_object();
    history.set_property(String::from("length"), JsValue::Number(1.0));
    history.set_property(String::from("state"), JsValue::Null);
    history.set_property(
        String::from("pushState"),
        native_fn("pushState", history_push_state),
    );
    history.set_property(
        String::from("replaceState"),
        native_fn("replaceState", history_replace_state),
    );
    history.set_property(String::from("back"), native_fn("back", win_noop));
    history.set_property(String::from("forward"), native_fn("forward", win_noop));
    history.set_property(String::from("go"), native_fn("go", win_noop));
    obj.set(String::from("history"), history);

    // Scroll.
    obj.set(String::from("scrollTo"), native_fn("scrollTo", win_noop));
    obj.set(String::from("scrollBy"), native_fn("scrollBy", win_noop));

    // Dialogs.
    obj.set(
        String::from("open"),
        native_fn("open", |_, _| JsValue::Null),
    );
    obj.set(String::from("close"), native_fn("close", win_noop));
    obj.set(String::from("print"), native_fn("print", win_noop));
    obj.set(
        String::from("confirm"),
        native_fn("confirm", |_, _| JsValue::Bool(false)),
    );
    obj.set(String::from("prompt"), native_fn("prompt", win_prompt));
    obj.set(
        String::from("postMessage"),
        native_fn("postMessage", win_post_message),
    );

    // Media queries.
    obj.set(
        String::from("matchMedia"),
        native_fn("matchMedia", win_match_media),
    );
    obj.set(
        String::from("getSelection"),
        native_fn("getSelection", super::selection::get_selection),
    );
    let css = JsValue::new_object();
    css.set_property(
        String::from("supports"),
        native_fn("supports", win_css_supports),
    );
    css.set_property(String::from("escape"), native_fn("escape", win_css_escape));
    css.set_property(
        String::from("registerProperty"),
        native_fn("registerProperty", win_noop),
    );
    obj.set(String::from("CSS"), css);

    // Observer stubs.
    obj.set(
        String::from("ResizeObserver"),
        native_ctor_fn("ResizeObserver", win_resize_observer_ctor),
    );
    obj.set(
        String::from("MutationObserver"),
        native_ctor_fn("MutationObserver", win_mutation_observer_ctor),
    );
    obj.set(
        String::from("IntersectionObserver"),
        native_ctor_fn("IntersectionObserver", win_intersection_observer_ctor),
    );

    // Event constructors (W3C DOM Events Level 3 / UIEvents / Pointer Events).
    let event_target_ctor = make_native_constructor(vm, "EventTarget", win_event_target, None);
    let event_target_proto = match &event_target_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(proto) = &event_target_proto {
        super::element::install_event_target(&mut proto.borrow_mut());
    }
    super::media::source::install(vm, &mut obj, event_target_proto.clone());
    xhr::install(vm, &mut obj, event_target_proto.clone());
    obj.set(String::from("Range"), super::selection::range_constructor(vm));
    obj.set(String::from("EventTarget"), event_target_ctor);
    // Dispatch helpers attach their metadata to event prototypes. Returning
    // plain objects here would put those fields on Object.prototype instead.
    let mut event_type = |name: &str, native, parent| {
        let ctor = make_native_constructor(vm, name, native, parent);
        let proto = match &ctor {
            JsValue::Function(f) => f.borrow().prototype.clone(),
            _ => None,
        };
        if let Some(proto) = &proto {
            obj.set_hidden(alloc::format!("__native{name}Prototype"), JsValue::Object(proto.clone()));
        }
        obj.set(name.into(), ctor);
        proto
    };
    let event = event_type("Event", win_event, None);
    event_type("AnimationEvent", win_animation_event, event.clone());
    event_type("TransitionEvent", win_transition_event, event.clone());
    event_type("CustomEvent", win_custom_event, event.clone());
    event_type("MessageEvent", win_message_event, event.clone());
    let ui = event_type("UIEvent", win_ui_event, event);
    event_type("KeyboardEvent", win_keyboard_event, ui.clone());
    event_type("InputEvent", win_input_event, ui.clone());
    event_type("FocusEvent", win_focus_event, ui.clone());
    let mouse = event_type("MouseEvent", win_mouse_event, ui);
    event_type("WheelEvent", win_wheel_event, mouse.clone());
    event_type("PointerEvent", win_pointer_event, mouse);

    let port_ctor = make_native_constructor(
        vm,
        "MessagePort",
        illegal_constructor,
        event_target_proto.clone(),
    );
    if let JsValue::Object(proto) = vm.get_property_with_proto(&port_ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        super::event_target::install(&mut proto);
        proto.set(
            "postMessage".into(),
            native_fn("postMessage", port_post_message),
        );
        proto.set("start".into(), native_fn("start", port_start));
        proto.set("close".into(), native_fn("close", port_close));
        proto.properties.insert(
            "onmessage".into(),
            Property::accessor(
                Some(native_fn("get onmessage", |vm, _| {
                    vm.current_this.get_property("__handler")
                })),
                Some(native_fn("set onmessage", |vm, args| {
                    let callback = args
                        .first()
                        .filter(|v| v.is_function())
                        .cloned()
                        .unwrap_or(JsValue::Null);
                    vm.current_this
                        .set_hidden_property("__handler".into(), callback.clone());
                    if callback.is_function() {
                        port_start(vm, &[]);
                    }
                    JsValue::Undefined
                })),
            ),
        );
    }
    obj.set("MessagePort".into(), port_ctor);
    obj.set(
        "MessageChannel".into(),
        make_native_constructor(vm, "MessageChannel", win_message_channel, None),
    );

    // URL / misc.
    let url_ctor = native_ctor_fn("URL", win_url_ctor);
    url_ctor.set_property(
        String::from("createObjectURL"),
        native_fn("createObjectURL", win_url_create_object_url),
    );
    url_ctor.set_property(
        String::from("revokeObjectURL"),
        native_fn("revokeObjectURL", win_url_revoke_object_url),
    );
    obj.set(String::from("URL"), url_ctor);
    obj.set(
        String::from("URLSearchParams"),
        native_ctor_fn("URLSearchParams", win_url_search_params),
    );
    obj.set(
        String::from("TextEncoder"),
        native_ctor_fn("TextEncoder", win_text_encoder),
    );
    obj.set(
        String::from("TextDecoder"),
        native_ctor_fn("TextDecoder", win_text_decoder),
    );
    obj.set(
        String::from("TextEncoderStream"),
        native_ctor_fn("TextEncoderStream", win_text_encoder_stream),
    );
    obj.set(
        String::from("TextDecoderStream"),
        native_ctor_fn("TextDecoderStream", win_text_decoder_stream),
    );
    obj.set(
        String::from("AbortController"),
        native_ctor_fn("AbortController", win_abort_controller),
    );
    let abort_signal_ctor = native_ctor_fn("AbortSignal", win_abort_signal);
    abort_signal_ctor.set_property(
        String::from("abort"),
        native_fn("abort", win_abort_signal_abort),
    );
    abort_signal_ctor.set_property(
        String::from("timeout"),
        native_fn("timeout", win_abort_signal_timeout),
    );
    abort_signal_ctor.set_property(String::from("any"), native_fn("any", win_abort_signal_any));
    obj.set(String::from("AbortSignal"), abort_signal_ctor);
    obj.set(String::from("Blob"), native_ctor_fn("Blob", win_blob));
    obj.set("DOMTokenList".into(), super::classlist::token_list_constructor(vm));
    let dom_string_map_ctor = make_native_constructor(vm, "DOMStringMap", win_dom_ctor, None);
    obj.set(String::from("DOMStringMap"), dom_string_map_ctor);
    obj.set(
        String::from("ReadableStream"),
        native_ctor_fn("ReadableStream", win_readable_stream),
    );
    obj.set(
        String::from("WritableStream"),
        native_ctor_fn("WritableStream", win_writable_stream),
    );
    obj.set(
        String::from("TransformStream"),
        native_ctor_fn("TransformStream", win_transform_stream),
    );
    obj.set(
        String::from("queueMicrotask"),
        native_fn("queueMicrotask", win_queue_microtask),
    );
    obj.set(
        String::from("structuredClone"),
        native_fn("structuredClone", win_structured_clone),
    );
    obj.set(
        String::from("getCookie"),
        native_fn("getCookie", win_get_cookie),
    );
    obj.set(
        String::from("getParameterByName"),
        native_fn("getParameterByName", win_get_parameter_by_name),
    );
    obj.set(
        String::from("clearEventListeners"),
        native_fn("clearEventListeners", win_noop),
    );
    obj.set(String::from("clarity"), native_fn("clarity", win_noop));
    obj.set(
        String::from("renderClarity"),
        native_fn("renderClarity", win_noop),
    );
    obj.set(
        String::from("getRequestUUID"),
        native_fn("getRequestUUID", win_get_request_uuid),
    );
    obj.set(
        String::from("DOMParser"),
        native_ctor_fn("DOMParser", win_dom_parser),
    );
    let crypto_ctor = make_native_constructor(vm, "Crypto", illegal_constructor, None);
    let mut crypto = JsObject::with_tag("Crypto");
    if let JsValue::Object(proto) = vm.get_property_with_proto(&crypto_ctor, "prototype") {
        proto.borrow_mut().set("randomUUID".into(), native_fn("randomUUID", win_get_request_uuid));
        proto.borrow_mut().set("getRandomValues".into(), native_fn("getRandomValues", get_random_values));
        crypto.prototype = Some(proto);
    }
    obj.set("Crypto".into(), crypto_ctor);
    obj.set("crypto".into(), JsValue::Object(Rc::new(RefCell::new(crypto))));
    obj.set(
        String::from("Image"),
        native_ctor_fn("Image", super::document::native_image_ctor),
    );
    let node_ctor = make_native_constructor(vm, "Node", win_dom_ctor, event_target_proto);
    let window_ctor = make_native_constructor(vm, "Window", win_dom_ctor, None);
    let node_proto = match &node_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(ref proto_rc) = node_proto {
        let proto_val = JsValue::Object(proto_rc.clone());
        super::element::populate_node_prototype(&proto_val);
        for (name, value) in [
            ("ELEMENT_NODE", 1), ("ATTRIBUTE_NODE", 2), ("TEXT_NODE", 3),
            ("CDATA_SECTION_NODE", 4), ("ENTITY_REFERENCE_NODE", 5), ("ENTITY_NODE", 6),
            ("PROCESSING_INSTRUCTION_NODE", 7), ("COMMENT_NODE", 8), ("DOCUMENT_NODE", 9),
            ("DOCUMENT_TYPE_NODE", 10), ("DOCUMENT_FRAGMENT_NODE", 11), ("NOTATION_NODE", 12),
            ("DOCUMENT_POSITION_DISCONNECTED", 1), ("DOCUMENT_POSITION_PRECEDING", 2),
            ("DOCUMENT_POSITION_FOLLOWING", 4), ("DOCUMENT_POSITION_CONTAINS", 8),
            ("DOCUMENT_POSITION_CONTAINED_BY", 16), ("DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC", 32),
        ] {
            let number = JsValue::Number(value as f64);
            node_ctor.set_property(name.into(), number.clone());
            let mut property = Property::data(number);
            property.writable = false;
            property.configurable = false;
            proto_rc.borrow_mut().properties.insert(name.into(), property);
        }
        proto_rc.borrow_mut().invalidate_shape();
    }
    let document_ctor = make_native_constructor(vm, "Document", win_dom_ctor, node_proto.clone());
    let document_proto = match &document_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(ref proto_rc) = document_proto {
        let proto_val = JsValue::Object(proto_rc.clone());
        super::document::populate_document_prototype(&proto_val);
    }
    let document_fragment_ctor =
        make_native_constructor(vm, "DocumentFragment", super::document::fragment_constructor, node_proto.clone());
    let character_data_ctor =
        make_native_constructor(vm, "CharacterData", win_dom_ctor, node_proto.clone());
    let character_data_proto = match &character_data_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    };
    if let Some(proto) = &character_data_proto {
        super::element::populate_character_data_prototype(&mut proto.borrow_mut());
    }
    let document_type_ctor =
        make_native_constructor(vm, "DocumentType", win_dom_ctor, node_proto.clone());
    let text_ctor = make_native_constructor(vm, "Text", win_dom_ctor, character_data_proto.clone());
    let comment_ctor =
        make_native_constructor(vm, "Comment", win_dom_ctor, character_data_proto.clone());
    let element_ctor = make_native_constructor(vm, "Element", win_dom_ctor, node_proto.clone());
    let element_proto = match &element_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    };
    // Populate Element.prototype with standard DOM methods so that
    // polyfill / framework code that feature-detects via
    // `Element.prototype.replaceWith` etc. finds them.
    if let Some(ref proto_rc) = element_proto {
        let proto_val = JsValue::Object(proto_rc.clone());
        super::element::populate_element_prototype(&proto_val);
    }
    let html_element_ctor =
        make_native_constructor(vm, "HTMLElement", super::element::components::html_constructor, element_proto.clone());
    let html_element_proto = match &html_element_ctor {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => element_proto.clone(),
    };
    if let Some(proto) = &html_element_proto {
        proto.borrow_mut().properties.insert("hidden".into(), Property::accessor(
            Some(native_fn("get hidden", super::element::hidden_get)),
            Some(native_fn("set hidden", super::element::hidden_set)),
        ));
    }
    let node_list_ctor = make_native_constructor(vm, "NodeList", win_dom_ctor, None);
    let html_collection_ctor = make_native_constructor(vm, "HTMLCollection", win_dom_ctor, None);
    let attr_ctor = make_native_constructor(vm, "Attr", win_attr_ctor, node_proto.clone());
    if let JsValue::Function(func) = &attr_ctor {
        if let Some(proto) = func.borrow().prototype.clone() {
            proto.borrow_mut().properties.insert(
                String::from("value"),
                Property::accessor(
                    Some(native_fn("get value", attr_value_get)),
                    Some(native_fn("set value", attr_value_set)),
                ),
            );
        }
    }
    let custom_element_registry_ctor = make_native_constructor(
        vm,
        "CustomElementRegistry",
        win_custom_element_registry_ctor,
        None,
    );
    let custom_elements = win_custom_element_registry_ctor(vm, &[]);

    obj.set(String::from("Node"), node_ctor);
    obj.set(String::from("Window"), window_ctor);
    obj.set(String::from("Document"), document_ctor);
    let fragment_proto = vm.get_property_with_proto(&document_fragment_ctor, "prototype");
    if let JsValue::Object(proto) = fragment_proto {
        super::document::populate_fragment_prototype(&mut proto.borrow_mut());
        let shadow_ctor = make_native_constructor(vm, "ShadowRoot", illegal_constructor, Some(proto));
        let shadow_proto = vm.get_property_with_proto(&shadow_ctor, "prototype");
        super::element::components::populate_shadow_prototype(&shadow_proto);
        obj.set("ShadowRoot".into(), shadow_ctor);
    }
    obj.set(String::from("DocumentFragment"), document_fragment_ctor);
    obj.set(String::from("CharacterData"), character_data_ctor);
    obj.set(
        String::from("CDATASection"),
        make_native_constructor(
            vm,
            "CDATASection",
            win_dom_ctor,
            character_data_proto.clone(),
        ),
    );
    obj.set(
        String::from("ProcessingInstruction"),
        make_native_constructor(
            vm,
            "ProcessingInstruction",
            win_dom_ctor,
            character_data_proto.clone(),
        ),
    );
    obj.set(String::from("DocumentType"), document_type_ctor);
    obj.set(String::from("Text"), text_ctor);
    obj.set(String::from("Comment"), comment_ctor);
    obj.set(String::from("Element"), element_ctor);
    obj.set(String::from("HTMLElement"), html_element_ctor);
    obj.set(String::from("NodeList"), node_list_ctor);
    obj.set(String::from("HTMLCollection"), html_collection_ctor);
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLAnchorElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLAreaElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLBodyElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLBRElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLButtonElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLCanvasElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLDivElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLFormElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLHeadElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLHeadingElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLHtmlElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLIFrameElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLImageElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLInputElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLLabelElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLLIElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLLinkElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLMediaElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLMetaElement", html_element_proto.clone());
    let media_proto = match obj.get("HTMLMediaElement") {
        JsValue::Function(ctor) => ctor.borrow().prototype.clone(),
        _ => None,
    };
    install_html_element_constructor(vm, &mut obj, "HTMLAudioElement", media_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLVideoElement", media_proto);
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLSourceElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLPictureElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLTitleElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLOptionElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLParagraphElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLScriptElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLSelectElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLSlotElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLSpanElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLStyleElement", html_element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "HTMLTableElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLTemplateElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLTextAreaElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "HTMLUListElement", html_element_proto.clone());
    install_html_element_constructor(
        vm,
        &mut obj,
        "HTMLUnknownElement",
        html_element_proto.clone(),
    );
    install_html_element_constructor(vm, &mut obj, "SVGElement", element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "SVGSVGElement", element_proto.clone());
    install_html_element_constructor(vm, &mut obj, "SVGGraphicsElement", element_proto.clone());
    obj.set(String::from("Attr"), attr_ctor);
    obj.set(
        String::from("CustomElementRegistry"),
        custom_element_registry_ctor,
    );
    obj.set(String::from("customElements"), custom_elements);
    obj.set("CSSStyleDeclaration".into(), super::element::css_declaration_constructor(vm));
    obj.set("CSSStyleSheet".into(), make_native_constructor(vm, "CSSStyleSheet", win_style_sheet_ctor, None));

    obj.set("onhashchange".into(), JsValue::Null);

    // Set document.defaultView = window (after creation).
    let win = JsValue::Object(Rc::new(RefCell::new(obj)));
    let frames = JsValue::new_object();
    frames.set_property(String::from("length"), JsValue::Number(0.0));
    win.set_property(String::from("frames"), frames);
    win.set_property(String::from("frameElement"), JsValue::Null);
    win.set_property(String::from("opener"), JsValue::Null);
    win.set_property(String::from("name"), JsValue::String(String::new()));
    win.set_property(String::from("length"), JsValue::Number(0.0));
    // Consent management is supplied by the page. A preinstalled stub would
    // intercept its initialization and report an invented consent state.
    // Top-level documents are their own parent/top. Exposing a detached stub
    // here breaks feature detection on sites that access helpers through
    // `window.top` / `window.parent`.
    win.set_property(String::from("top"), win.clone());
    win.set_property(String::from("parent"), win.clone());
    if let (JsValue::Object(doc_obj), Some(doc_proto)) = (&document, document_proto) {
        doc_obj.borrow_mut().prototype = Some(doc_proto);
    }
    document.set_property(String::from("defaultView"), win.clone());
    if let JsValue::Object(win_obj) = &win {
        let mut win_obj = win_obj.borrow_mut();
        win_obj.set_hook = Some(window_property_hook);
        win_obj.set_hook_data = usize::MAX as *mut u8;
    }
    win
}

// ═══════════════════════════════════════════════════════════
// Window method implementations
// ═══════════════════════════════════════════════════════════

pub fn native_alert(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(msg) = args.first() {
        vm.console_output
            .push(alloc::format!("[alert] {}", msg.to_js_string()));
    }
    JsValue::Undefined
}

// Window properties are not virtual DOM nodes. In particular the window
// sentinel is also the signed ID of the first detached element.
fn window_property_hook(data: *mut u8, key: &str, value: &JsValue) {
    if key != "onload" {
        super::dom_property_hook(data, key, value);
    }
}

fn win_add_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = super::arg_string(args, 0);
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    // Third argument: boolean or EventListenerOptions { capture: bool }.
    let capture = match args.get(2) {
        Some(JsValue::Bool(b)) => *b,
        Some(JsValue::Object(_)) => args[2].get_property("capture").to_boolean(),
        _ => false,
    };

    // For load/DOMContentLoaded, fire immediately.
    if event == "load" || event == "DOMContentLoaded" {
        super::call_ready_listener(vm, &callback, &event, true, capture);
        return JsValue::Undefined;
    }

    // Store for later dispatch.
    if let Some(bridge) = super::get_bridge(vm) {
        bridge.event_listeners.push(super::EventListener {
            node_id: usize::MAX, // window pseudo-node
            event,
            callback,
            inline: false,
            capture,
        });
    }
    JsValue::Undefined
}

fn win_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

fn history_push_state(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    history_state_update(vm, args, false)
}

fn history_replace_state(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    history_state_update(vm, args, true)
}

fn history_state_update(vm: &mut Vm, args: &[JsValue], replace: bool) -> JsValue {
    let state = args.first().cloned().unwrap_or(JsValue::Null);
    vm.current_this
        .set_property(String::from("state"), state.clone());

    if !replace {
        let len = vm.current_this.get_property("length").to_number();
        vm.current_this.set_property(
            String::from("length"),
            JsValue::Number((len + 1.0).max(1.0)),
        );
    }

    let Some(url_arg) = args.get(2) else {
        return JsValue::Undefined;
    };
    if url_arg.is_undefined() || url_arg.is_null() {
        return JsValue::Undefined;
    }

    let window = vm.get_global("window");
    let location = window.get_property("location");
    let current_href = location.get_property("href").to_js_string();
    let href = resolve_history_url(&current_href, &url_arg.to_js_string());
    if href.is_empty() {
        return JsValue::Undefined;
    }

    update_location_object(&location, &href);
    let document = vm.get_global("document");
    if !document.is_undefined() {
        document.set_property(String::from("URL"), JsValue::String(href));
    }
    JsValue::Undefined
}

pub(super) fn update_location_object(location: &JsValue, href: &str) {
    let (protocol, hostname, host, port, pathname, search, hash, origin) =
        super::document::parse_location_fields(href);
    set_location_data(location, "href", JsValue::String(String::from(href)));
    set_location_data(location, "hostname", JsValue::String(hostname));
    set_location_data(location, "host", JsValue::String(host));
    set_location_data(location, "port", JsValue::String(port));
    set_location_data(location, "pathname", JsValue::String(pathname));
    set_location_data(location, "protocol", JsValue::String(protocol));
    set_location_data(location, "search", JsValue::String(search));
    set_location_data(location, "hash", JsValue::String(hash));
    set_location_data(location, "origin", JsValue::String(origin));
}

fn set_location_data(location: &JsValue, key: &str, value: JsValue) {
    if let JsValue::Object(obj) = location {
        let mut borrowed = obj.borrow_mut();
        let hook = borrowed.set_hook.take();
        let hook_data = borrowed.set_hook_data;
        borrowed.set(String::from(key), value);
        borrowed.set_hook = hook;
        borrowed.set_hook_data = hook_data;
    } else {
        location.set_property(String::from(key), value);
    }
}

fn resolve_history_url(current_href: &str, raw_url: &str) -> String {
    let raw = raw_url.trim();
    if raw.is_empty() {
        return String::from(current_href);
    }
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return String::from(raw);
    }

    let (_, _, _, _, pathname, search, _, origin) =
        super::document::parse_location_fields(current_href);
    if raw.starts_with('/') {
        return alloc::format!("{}{}", origin, raw);
    }
    if raw.starts_with('?') {
        return alloc::format!("{}{}{}", origin, pathname, raw);
    }
    if raw.starts_with('#') {
        return alloc::format!("{}{}{}{}", origin, pathname, search, raw);
    }

    let base_dir = match pathname.rfind('/') {
        Some(pos) => &pathname[..pos + 1],
        None => "/",
    };
    alloc::format!("{}{}{}", origin, base_dir, raw)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn node_constants_support_component_tree_filters() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main>label<test-card></test-card></main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector("main");
        const match = Array.from(m.childNodes).filter(n => n.nodeType === Node.ELEMENT_NODE);
        console.log(match.length, match[0] === m.querySelector("test-card"),
                    m.firstChild.nodeType === Node.TEXT_NODE, m.ELEMENT_NODE === 1,
                    document.createDocumentFragment().nodeType === Node.DOCUMENT_FRAGMENT_NODE,
                    Node.DOCUMENT_POSITION_CONTAINED_BY === 16);
    "#)]);
    assert_eq!(page.js_console().join(" "), "1 true true true true true");
}

fn win_noop_obj(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::new_object()
}
fn win_media_set_media_keys(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().cloned().unwrap_or(JsValue::Null);
    vm.current_this
        .set_property(String::from("mediaKeys"), value);
    promise_resolve_value(vm, JsValue::Undefined)
}
fn win_dom_ctor(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::new_object()
}
fn win_event_target(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    // Preserve new.target's prototype when invoked through super().
    let target = vm.current_this.clone();
    target.set_hidden_property("__eventTargetListeners".into(), JsValue::new_object());
    target
}

fn install_html_element_constructor(
    vm: &Vm,
    window: &mut JsObject,
    name: &str,
    element_proto: Option<Rc<RefCell<JsObject>>>,
) {
    let ctor = make_native_constructor(vm, name, win_dom_ctor, element_proto);
    if let JsValue::Function(func) = &ctor {
        if let Some(proto) = func.borrow().prototype.clone() {
            let proto_val = JsValue::Object(proto);
            super::element::install_event_handler_accessors_value(&proto_val);
            match name {
                "HTMLAnchorElement" => {
                    super::element::install_reflected_accessors_value(&proto_val, &["href", "text"]);
                }
                "HTMLAreaElement" => {
                    super::element::install_reflected_accessors_value(&proto_val, &["href"]);
                }
                "HTMLOptionElement" | "HTMLTitleElement" => {
                    super::element::install_reflected_accessors_value(&proto_val, &["text"]);
                }
                "HTMLIFrameElement" => {
                    super::element::install_reflected_accessors_value(
                        &proto_val,
                        &["src", "srcdoc", "contentDocument", "contentWindow"],
                    );
                }
                "HTMLImageElement" => {
                    super::element::install_reflected_accessors_value(&proto_val, &["src"]);
                }
                "HTMLVideoElement" => {
                    super::element::install_reflected_accessors_value(&proto_val, &["poster"]);
                }
                "HTMLMediaElement" => {
                    super::element::install_reflected_accessors_value(
                        &proto_val,
                        &["src", "currentSrc", "preload"],
                    );
                    if let JsValue::Object(o) = &proto_val {
                        for key in ["buffered", "seekable"] {
                            let getter = native_fn(key, super::media::source::ranges::media);
                            o.borrow_mut().properties.insert(
                                key.into(), Property::accessor(Some(getter), None),
                            );
                        }
                    }
                    proto_val.set_property(String::from("mediaKeys"), JsValue::Null);
                    proto_val.set_property(String::from("currentTime"), JsValue::Number(0.0));
                    proto_val.set_property(String::from("duration"), JsValue::Number(0.0));
                    proto_val.set_property(String::from("paused"), JsValue::Bool(true));
                    proto_val.set_property(String::from("muted"), JsValue::Bool(false));
                    proto_val.set_property(String::from("volume"), JsValue::Number(1.0));
                    proto_val.set_property(String::from("readyState"), JsValue::Number(0.0));
                    proto_val.set_property(String::from("networkState"), JsValue::Number(0.0));
                    proto_val.set_property(
                        String::from("canPlayType"),
                        native_fn("canPlayType", super::media::can_play_type),
                    );
                    proto_val.set_property(String::from("load"), native_fn("load", win_noop));
                    proto_val.set_property(String::from("pause"), native_fn("pause", super::media::pause));
                    proto_val.set_property(String::from("play"), native_fn("play", super::media::play));
                    proto_val.set_property(
                        String::from("setMediaKeys"),
                        native_fn("setMediaKeys", win_media_set_media_keys),
                    );
                }
                "HTMLMetaElement" => {
                    super::element::install_reflected_accessors_value(
                        &proto_val,
                        &["content", "httpEquiv"],
                    );
                }
                "HTMLScriptElement" => {
                    super::element::install_reflected_accessors_value(
                        &proto_val, &["src", "text", "noModule"],
                    );
                }
                _ => {}
            }
            if name == "HTMLAnchorElement" || name == "HTMLAreaElement" {
                proto_val.set_property(String::from("href"), JsValue::String(String::new()));
                proto_val.set_property(String::from("protocol"), JsValue::String(String::new()));
                proto_val.set_property(String::from("host"), JsValue::String(String::new()));
                proto_val.set_property(String::from("hostname"), JsValue::String(String::new()));
                proto_val.set_property(String::from("pathname"), JsValue::String(String::new()));
                proto_val.set_property(String::from("search"), JsValue::String(String::new()));
                proto_val.set_property(String::from("hash"), JsValue::String(String::new()));
            }
            if name == "HTMLImageElement" {
                proto_val.set_property(String::from("complete"), JsValue::Bool(false));
                proto_val.set_property(String::from("naturalWidth"), JsValue::Number(0.0));
                proto_val.set_property(String::from("naturalHeight"), JsValue::Number(0.0));
            }
        }
    }
    window.set(String::from(name), ctor);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn media_elements_share_playback_prototype_on_parsed_and_dynamic_nodes() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main><video></video><audio></audio></main>");
    page.execute_js(&[String::from(r#"
        const proto = HTMLMediaElement.prototype;
        const nodes = [document.querySelector('video'), document.querySelector('audio'),
            document.createElement('video'), document.createElement('audio')];
        console.log(nodes.every(n => n instanceof HTMLMediaElement && n instanceof HTMLElement &&
            n.play===proto.play && n.pause===proto.pause && n.canPlayType===proto.canPlayType));
        console.log(nodes[0] instanceof HTMLVideoElement, nodes[1] instanceof HTMLAudioElement,
            'poster' in nodes[2], !('poster' in nodes[3]));
        proto.play = function(){return this;};
        console.log(nodes.every(n => n.play()===n));
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true true true true true");
}

fn win_attr_ctor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    let value = args
        .get(1)
        .map(|v| v.to_js_string())
        .unwrap_or_else(String::new);
    let attr = JsValue::new_object();
    attr.set_property(String::from("name"), JsValue::String(name.clone()));
    attr.set_property(String::from("nodeName"), JsValue::String(name));
    attr.set_property(String::from("value"), JsValue::String(value.clone()));
    attr.set_property(String::from("nodeValue"), JsValue::String(value));
    attr.set_property(String::from("specified"), JsValue::Bool(true));
    attr.set_property(String::from("ownerElement"), JsValue::Null);
    attr
}

fn attr_value_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let value = vm.current_this.get_property("__attr_value");
    if !value.is_undefined() {
        return value;
    }
    vm.current_this.get_property("value")
}

fn attr_value_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args
        .first()
        .cloned()
        .unwrap_or(JsValue::String(String::new()));
    vm.current_this
        .set_property(String::from("__attr_value"), value.clone());
    vm.current_this
        .set_property(String::from("nodeValue"), value.clone());
    JsValue::Undefined
}

fn win_style_sheet_ctor(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let sheet = vm.current_this.clone();
    sheet.set_hidden_property("__sheetText".into(),JsValue::String(String::new()));
    sheet.set_property("replaceSync".into(),native_fn("replaceSync", |vm,args| {
        vm.current_this.set_hidden_property("__sheetText".into(),JsValue::String(arg_string(args,0)));
        JsValue::Undefined
    }));
    sheet
}

fn win_custom_element_registry_ctor(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let registry = JsValue::new_object();
    registry.set_property(String::from("__entries"), JsValue::new_object());
    registry.set_hidden_property("__definitionsPending".into(), JsValue::new_object());
    registry.set_hidden_property("__lifecycle".into(), JsValue::new_object());
    registry.set_property(
        String::from("define"),
        native_fn("define", win_custom_elements_define),
    );
    registry.set_property(
        String::from("get"),
        native_fn("get", win_custom_elements_get),
    );
    registry.set_property(
        String::from("whenDefined"),
        native_fn("whenDefined", win_custom_elements_when_defined),
    );
    registry.set_property(String::from("upgrade"), native_fn("upgrade", win_noop));
    registry
}

fn win_custom_elements_define(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    let ctor = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let entries = vm.current_this.get_property("__entries");
    if let JsValue::Object(obj) = entries {
        // The definition owns these hooks. Component libraries temporarily
        // install wrappers during define() and restore their prototype later.
        let lifecycle = vm.current_this.get_property("__lifecycle");
        let prototype = vm.get_property_invoking_getter(&ctor, "prototype");
        let hooks = JsValue::new_object();
        for key in ["connectedCallback", "attributeChangedCallback"] {
            let handler = vm.get_property_invoking_getter(&prototype, key);
            hooks.set_hidden_property(key.into(), handler);
        }
        if matches!(hooks.get_property("attributeChangedCallback"), JsValue::Function(_)) {
            let observed = vm.get_property_invoking_getter(&ctor, "observedAttributes");
            if let JsValue::Array(names) = observed {
                hooks.set_hidden_property("observedAttributes".into(), super::make_array(names.borrow().values_vec()));
            }
        }
        lifecycle.set_hidden_property(name.clone(), hooks);
        obj.borrow_mut().set(name.clone(), ctor.clone());
        let pending = vm.current_this.get_property("__definitionsPending");
        let promise = pending.get_property(&name);
        pending.delete_property(&name);
        super::element::components::upgrade_defined(vm, &name);
        if !promise.is_undefined() {
            native_promise::settle_host_promise(vm, &promise, Ok(ctor));
        }
    }
    JsValue::Undefined
}

fn win_custom_elements_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    let entries = vm.current_this.get_property("__entries");
    if let JsValue::Object(obj) = entries {
        return obj.borrow().get(&name);
    }
    JsValue::Undefined
}

fn win_custom_elements_when_defined(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ctor = win_custom_elements_get(vm, args);
    if !ctor.is_undefined() {
        return native_promise::promise_resolve(vm, &[ctor]);
    }
    let name = arg_string(args, 0);
    let pending = vm.current_this.get_property("__definitionsPending");
    let existing = pending.get_property(&name);
    if !existing.is_undefined() {
        return existing;
    }
    let promise = native_promise::make_pending_promise(vm);
    pending.set_hidden_property(name, promise.clone());
    promise
}

#[cfg(all(test, feature = "host"))]
#[test]
fn custom_element_when_defined_waits_for_matching_constructor() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const first = customElements.whenDefined("example-card");
        console.log("same", first === customElements.whenDefined("example-card"));
        first.then(C => console.log("early", C === Card));
        customElements.whenDefined("other-card").then(() => console.log("unexpected"));
    "#)]);
    assert_eq!(page.js_console().join(" "), "same true");
    page.eval_js_for_devtools(r#"
        class Card extends HTMLElement {}
        customElements.define("example-card", Card);
        customElements.whenDefined("example-card").then(C => console.log("late", C === Card));
    "#);
    let output = page.js_console().join(" ");
    assert!(output.contains("early true late true"), "{output}");
    assert!(!output.contains("unexpected"));
}

fn win_passthrough(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    args.first()
        .cloned()
        .unwrap_or(JsValue::String(String::new()))
}

fn win_get_computed_style(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Build a CSSStyleDeclaration-like object with computed values.
    let el = match args.first() {
        Some(el) => el,
        None => return JsValue::new_object(),
    };

    let mut obj = JsObject::new();

    // Copy all properties from the element's inline style object.
    let style = el.get_property("style");
    if let JsValue::Object(ref s) = style {
        let s_borrowed = s.borrow();
        for (key, prop) in &s_borrowed.properties {
            // Inline declarations expose empty strings for unset properties.
            // These must not hide values resolved from the DOM or defaults.
            if let JsValue::String(value) = &prop.value {
                if !value.is_empty() {
                    obj.set(key.clone(), prop.value.clone());
                }
            }
        }
    }

    // Try to read computed styles from the layout engine via the DOM bridge.
    let node_id = el.get_property("__nodeId").to_number() as i64;
    if node_id >= 0 {
        if let Some(bridge) = get_bridge(vm) {
            let dom = bridge.dom();
            let nid = node_id as usize;
            if nid < dom.nodes.len() {
                // Read inline style attribute values as additional computed properties.
                if let NodeType::Element { ref attrs, .. } = dom.nodes[nid].node_type {
                    for attr in attrs {
                        if attr.name == "style" {
                            // Parse inline style string into individual properties.
                            for decl in attr.value.split(';') {
                                let decl = decl.trim();
                                if let Some(colon) = decl.find(':') {
                                    let prop = decl[..colon].trim();
                                    let val = decl[colon + 1..].trim();
                                    if !prop.is_empty() && !val.is_empty() {
                                        let camel = css_to_camel(prop);
                                        // Don't overwrite properties already set from style object.
                                        let existing = obj.get(&camel);
                                        if existing.is_undefined() || existing.is_null() {
                                            obj.set(camel, JsValue::String(String::from(val)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if obj.get("display").is_undefined() {
        let display = get_bridge(vm).and_then(|bridge| {
            let id = bridge.resolve_node_id(node_id)?;
            bridge.geometry.displays.get(id).copied()
        });
        if let Some(display) = display {
            use crate::style::Display;
            let name = match display {
                Display::Block => "block",
                Display::Inline => "inline",
                Display::InlineBlock => "inline-block",
                Display::ListItem => "list-item",
                Display::TableRow => "table-row",
                Display::TableCell => "table-cell",
                Display::Flex => "flex",
                Display::InlineFlex => "inline-flex",
                Display::Grid => "grid",
                Display::InlineGrid => "inline-grid",
                Display::FlowRoot => "flow-root",
                Display::Contents => "contents",
                Display::None => "none",
            };
            obj.set("display".into(), JsValue::String(name.into()));
        }
    }

    // Computed width/height resolve auto and percentages after layout,
    // including wrappers created by JS before they were attached to the DOM.
    if let Some([_, _, w, h]) = super::element::committed_rect(vm, node_id) {
        for (name, value) in [("width", w), ("height", h)] {
            if !obj.get(name).to_js_string().ends_with("px") {
                obj.set(String::from(name), JsValue::String(alloc::format!("{}px", value)));
            }
        }
    }

    // A framework may synchronously measure a new block before the UI
    // receives the mutation. Auto-width blocks fill their containing block.
    if !obj.get("width").to_js_string().ends_with("px")
        && matches!(el.get_property("tagName").to_js_string().as_str(),
            "DIV"|"MAIN"|"SECTION"|"ARTICLE"|"BODY"|"HTML"|"HEADER"|"FOOTER") {
        let mut ancestor=el.clone();
        let mut width = None;
        for _ in 0..64 {
            ancestor = vm.get_property_invoking_getter(&ancestor, "parentElement");
            if ancestor.is_nullish() {break;}
            let id = super::element::extract_node_id_pub(&ancestor);
            if let Some([_,_,w,_])=super::element::committed_rect(vm,id) {
                width=Some(w as f64);
                break;
            }
        }
        let width=width.unwrap_or_else(||vm.get_global("window").get_property("innerWidth").to_number());
        if width.is_finite() {
            obj.set("width".into(),JsValue::String(alloc::format!("{width}px")));
        }
    }

    super::element::attach_style_prototype(vm, &mut obj, true);

    // Set default values for commonly queried CSS properties if not already set.
    let defaults: &[(&str, &str)] = &[
        ("display", "block"),
        ("visibility", "visible"),
        ("opacity", "1"),
        ("position", "static"),
        ("overflow", "visible"),
        ("pointerEvents", "auto"),
        ("userSelect", "auto"),
        ("float", "none"),
        ("clear", "none"),
        ("boxSizing", "content-box"),
        ("zIndex", "auto"),
        ("cursor", "auto"),
        ("textAlign", "start"),
        ("textDecoration", "none"),
        ("textTransform", "none"),
        ("whiteSpace", "normal"),
        ("wordBreak", "normal"),
        ("overflowWrap", "normal"),
        ("lineHeight", "normal"),
        ("fontStyle", "normal"),
        ("fontWeight", "400"),
        ("fontSize", "16px"),
        ("fontFamily", "serif"),
        ("color", "rgb(0, 0, 0)"),
        ("backgroundColor", "rgba(0, 0, 0, 0)"),
        ("margin", "0px"),
        ("marginTop", "0px"),
        ("marginRight", "0px"),
        ("marginBottom", "0px"),
        ("marginLeft", "0px"),
        ("padding", "0px"),
        ("paddingTop", "0px"),
        ("paddingRight", "0px"),
        ("paddingBottom", "0px"),
        ("paddingLeft", "0px"),
        ("borderStyle", "none"),
        ("borderWidth", "0px"),
        ("borderColor", "rgb(0, 0, 0)"),
        ("width", "auto"),
        ("height", "auto"),
        ("maxWidth", "none"),
        ("maxHeight", "none"),
        ("minWidth", "0px"),
        ("minHeight", "0px"),
        ("top", "auto"),
        ("right", "auto"),
        ("bottom", "auto"),
        ("left", "auto"),
        ("transform", "none"),
        ("transition", "all 0s ease 0s"),
        ("verticalAlign", "baseline"),
    ];
    for &(prop, default) in defaults {
        let existing = obj.get(prop);
        if existing.is_undefined() || existing.is_null() {
            obj.set(String::from(prop), JsValue::String(String::from(default)));
        }
    }

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// Convert a CSS kebab-case property name to camelCase.
/// e.g. "background-color" → "backgroundColor", "pointer-events" → "pointerEvents".
fn css_to_camel(name: &str) -> String {
    if name == "float" {
        return String::from("cssFloat");
    }
    if !name.contains('-') {
        return String::from(name);
    }
    let mut out = String::with_capacity(name.len());
    let mut capitalize_next = false;
    for ch in name.chars() {
        if ch == '-' {
            capitalize_next = true;
        } else if capitalize_next {
            out.push(ch.to_ascii_uppercase());
            capitalize_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn win_prompt(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    args.get(1).cloned().unwrap_or(JsValue::Null)
}

fn win_match_media(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let q = arg_string(args, 0);
    let (vw, vh) = current_viewport(vm);
    let matches = eval_media_query(&q, vw, vh);
    let mql = JsValue::new_object();
    mql.set_property(String::from("matches"), JsValue::Bool(matches));
    mql.set_property(String::from("media"), JsValue::String(q));
    mql.set_property(String::from("onchange"), JsValue::Null);
    mql.set_property(
        String::from("addListener"),
        native_fn("addListener", win_noop),
    );
    mql.set_property(
        String::from("removeListener"),
        native_fn("removeListener", win_noop),
    );
    mql.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", win_noop),
    );
    mql.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", win_noop),
    );
    mql
}

fn win_css_supports(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let prop = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    let value = args.get(1).map(|v| v.to_js_string()).unwrap_or_default();
    if prop.is_empty() {
        return JsValue::Bool(false);
    }
    let prop = prop.trim().to_ascii_lowercase();
    let value = value.trim().to_ascii_lowercase();
    let supported = match prop.as_str() {
        "display" => matches!(
            value.as_str(),
            "block"
                | "inline"
                | "inline-block"
                | "none"
                | "flex"
                | "inline-flex"
                | "grid"
                | "inline-grid"
        ),
        "position" => matches!(
            value.as_str(),
            "static" | "relative" | "absolute" | "fixed" | "sticky"
        ),
        "animation-timing-function" => {
            value.starts_with("linear(")
                || value.starts_with("cubic-bezier(")
                || matches!(
                    value.as_str(),
                    "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out"
                )
        }
        "color" | "background-color" | "opacity" | "transform" | "filter" => !value.is_empty(),
        _ => false,
    };
    JsValue::Bool(supported)
}

fn win_css_escape(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let input = args.first().map(|v| v.to_js_string()).unwrap_or_default();
    if input.is_empty() {
        return JsValue::String(String::new());
    }
    let mut out = String::new();
    for (idx, ch) in input.chars().enumerate() {
        let is_ident = ch == '_' || ch == '-' || ch.is_ascii_alphanumeric() || (ch as u32) >= 0x80;
        if idx == 0 && ch.is_ascii_digit() {
            out.push('\\');
            out.push(ch);
        } else if is_ident {
            out.push(ch);
        } else {
            out.push('\\');
            out.push(ch);
        }
    }
    JsValue::String(out)
}

fn current_viewport(vm: &mut Vm) -> (u32, u32) {
    let win = vm.get_global("window");
    let vw = match win.get_property("innerWidth") {
        JsValue::Number(n) if n > 0.0 => n as u32,
        _ => 1024,
    };
    let vh = match win.get_property("innerHeight") {
        JsValue::Number(n) if n > 0.0 => n as u32,
        _ => 768,
    };
    (vw, vh)
}

/// Evaluate common CSS media query patterns against viewport dimensions.
///
/// Supports: `(min-width: Npx)`, `(max-width: Npx)`, `(min-height: Npx)`,
/// `(max-height: Npx)`, `screen`, `all`, `(prefers-color-scheme: light|dark)`,
/// `(pointer: fine|coarse)`.
fn eval_media_query(query: &str, vw: u32, vh: u32) -> bool {
    let q = query.trim().to_ascii_lowercase();
    // "all" and "screen" always match.
    if q == "all" || q == "screen" || q.is_empty() {
        return true;
    }
    if q == "print" {
        return false;
    }

    // Check individual conditions separated by " and ".
    let conditions: Vec<&str> = if q.contains(" and ") {
        q.split(" and ").collect()
    } else {
        vec![q.as_str()]
    };

    for cond in conditions {
        let c = cond
            .trim()
            .trim_start_matches("screen")
            .trim()
            .trim_start_matches("all")
            .trim();
        if c.is_empty() || c == "screen" || c == "all" {
            continue;
        }
        let inner = c.trim_matches('(').trim_matches(')').trim();

        if inner.starts_with("min-width:") {
            if let Some(px) = parse_px_value(&inner[10..]) {
                if (vw as f64) < px {
                    return false;
                }
            }
        } else if inner.starts_with("max-width:") {
            if let Some(px) = parse_px_value(&inner[10..]) {
                if (vw as f64) > px {
                    return false;
                }
            }
        } else if inner.starts_with("min-height:") {
            if let Some(px) = parse_px_value(&inner[11..]) {
                if (vh as f64) < px {
                    return false;
                }
            }
        } else if inner.starts_with("max-height:") {
            if let Some(px) = parse_px_value(&inner[11..]) {
                if (vh as f64) > px {
                    return false;
                }
            }
        } else if inner == "prefers-color-scheme: dark" {
            return false; // we're light mode
        } else if inner == "prefers-color-scheme: light" {
            continue; // matches
        } else if inner == "pointer: fine" {
            continue; // desktop = fine pointer
        } else if inner == "pointer: coarse" {
            return false;
        } else if inner == "hover: hover" {
            continue; // desktop has hover
        } else if inner == "hover: none" {
            return false;
        } else if inner == "prefers-reduced-motion" {
            return false;
        } else if inner == "prefers-reduced-motion: reduce" {
            return false;
        } else if inner == "prefers-reduced-motion: no-preference" {
            continue;
        }
        // Unknown conditions: treat as matching (lenient).
    }
    true
}

fn parse_px_value(s: &str) -> Option<f64> {
    let s = s.trim().trim_end_matches("px").trim();
    s.parse::<f64>().ok()
}

fn win_resize_observer_ctor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let obs = JsValue::new_object();
    obs.set_property(String::from("__callback"), callback);
    obs.set_property(
        String::from("observe"),
        native_fn("observe", win_resize_observer_observe),
    );
    obs.set_property(String::from("unobserve"), native_fn("unobserve", win_noop));
    obs.set_property(
        String::from("disconnect"),
        native_fn("disconnect", win_noop),
    );
    obs
}

fn win_resize_observer_observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Defer the initial measurement until the current script's DOM changes
    // have been applied. Synchronous delivery measures detached children.
    let observer = vm.current_this.clone();
    if let (Some(target), Some(bridge)) = (args.first(), get_bridge(vm)) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        super::push_pending_timer(&mut bridge.timers, super::PendingTimer {
            id,
            callback: native_fn("deliverResize", win_resize_observer_deliver),
            this_arg: observer,
            args: alloc::vec![target.clone()],
            delay_ms: 0,
            elapsed_ms: 0,
            repeat: false,
            is_raf: false,
        });
    }
    JsValue::Undefined
}

fn win_resize_observer_deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let callback = vm.current_this.get_property("__callback");
    if callback.is_function() {
        let rect = target.get_property("getBoundingClientRect");
        let content_rect = if rect.is_function() {
            vm.call_value(&rect, &[], target.clone())
        } else {
            make_dom_rect(0.0, 0.0, 0.0, 0.0)
        };
        let entry = JsValue::new_object();
        entry.set_property(String::from("target"), target);
        entry.set_property(String::from("contentRect"), content_rect);
        let entries = make_array(vec![entry]);
        let observer = vm.current_this.clone();
        vm.call_value(&callback, &[entries, observer], JsValue::Undefined);
    }
    JsValue::Undefined
}

fn win_intersection_observer_ctor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    #[cfg(feature = "host")]
    if std::env::var_os("SURF_DEBUG_OBSERVERS").is_some() {
        eprintln!(
            "[libwebview] IntersectionObserver ctor callback_fn={}",
            callback.is_function()
        );
    }
    let obs = JsValue::new_object();
    obs.set_property(String::from("__callback"), callback);
    obs.set_property(String::from("__options"), options);
    obs.set_property(
        String::from("observe"),
        native_fn("observe", win_intersection_observer_observe),
    );
    obs.set_property(String::from("unobserve"), native_fn("unobserve", win_noop));
    obs.set_property(
        String::from("disconnect"),
        native_fn("disconnect", win_noop),
    );
    obs.set_property(
        String::from("takeRecords"),
        native_fn("takeRecords", |_, _| make_array(Vec::new())),
    );
    obs
}

fn win_intersection_observer_observe(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let callback = vm.current_this.get_property("__callback");
    #[cfg(feature = "host")]
    if std::env::var_os("SURF_DEBUG_OBSERVERS").is_some() {
        eprintln!(
            "[libwebview] IntersectionObserver.observe target_node={} callback_fn={}",
            target.get_property("__nodeId").to_js_string(),
            callback.is_function()
        );
    }
    if callback.is_function() {
        let rect_fn = target.get_property("getBoundingClientRect");
        let rect = if rect_fn.is_function() {
            vm.call_value(&rect_fn, &[], target.clone())
        } else {
            make_dom_rect(0.0, 0.0, 0.0, 0.0)
        };
        let root_bounds = make_dom_rect(
            0.0,
            0.0,
            vm.get_global("innerWidth").to_number(),
            vm.get_global("innerHeight").to_number(),
        );
        let entry = JsValue::new_object();
        entry.set_property(String::from("time"), JsValue::Number(0.0));
        entry.set_property(String::from("target"), target);
        entry.set_property(String::from("rootBounds"), root_bounds);
        entry.set_property(String::from("boundingClientRect"), rect.clone());
        entry.set_property(String::from("intersectionRect"), rect);
        entry.set_property(String::from("isIntersecting"), JsValue::Bool(true));
        entry.set_property(String::from("intersectionRatio"), JsValue::Number(1.0));
        let entries = make_array(vec![entry]);
        let observer = vm.current_this.clone();
        vm.call_value(&callback, &[entries, observer], JsValue::Undefined);
    }
    JsValue::Undefined
}

fn make_dom_rect(x: f64, y: f64, width: f64, height: f64) -> JsValue {
    let rect = JsValue::new_object();
    rect.set_property(String::from("x"), JsValue::Number(x));
    rect.set_property(String::from("y"), JsValue::Number(y));
    rect.set_property(String::from("left"), JsValue::Number(x));
    rect.set_property(String::from("top"), JsValue::Number(y));
    rect.set_property(String::from("width"), JsValue::Number(width));
    rect.set_property(String::from("height"), JsValue::Number(height));
    rect.set_property(String::from("right"), JsValue::Number(x + width));
    rect.set_property(String::from("bottom"), JsValue::Number(y + height));
    rect
}

fn win_mutation_observer_ctor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let obs = JsValue::new_object();

    // Store callback and observed config.
    obs.set_property(String::from("__callback"), callback);
    obs.set_property(String::from("__observing"), JsValue::Bool(false));
    obs.set_property(String::from("__target"), JsValue::Null);
    obs.set_property(String::from("__records"), JsValue::new_array(Vec::new()));
    // Options booleans.
    obs.set_property(String::from("__childList"), JsValue::Bool(false));
    obs.set_property(String::from("__attributes"), JsValue::Bool(false));
    obs.set_property(String::from("__characterData"), JsValue::Bool(false));
    obs.set_property(String::from("__subtree"), JsValue::Bool(false));

    obs.set_property(
        String::from("observe"),
        native_fn("observe", |vm, args| {
            let target = args.first().cloned().unwrap_or(JsValue::Null);
            let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());

            if let JsValue::Object(obj) = &vm.current_this {
                let mut o = obj.borrow_mut();
                o.set(String::from("__observing"), JsValue::Bool(true));
                o.set(String::from("__target"), target);
                o.set(
                    String::from("__childList"),
                    JsValue::Bool(opts.get_property("childList").to_boolean()),
                );
                o.set(
                    String::from("__attributes"),
                    JsValue::Bool(opts.get_property("attributes").to_boolean()),
                );
                o.set(
                    String::from("__characterData"),
                    JsValue::Bool(opts.get_property("characterData").to_boolean()),
                );
                o.set(
                    String::from("__subtree"),
                    JsValue::Bool(opts.get_property("subtree").to_boolean()),
                );
            }

            // Register in bridge so mutations trigger callback.
            let observer = vm.current_this.clone();
            if let Some(bridge) = super::get_bridge(vm) {
                bridge.event_listeners.push(super::EventListener {
                    node_id: usize::MAX - 1, // special sentinel for mutation observers
                    event: String::from("__mutation_observer"),
                    callback: observer,
                    inline: false,
                    capture: false,
                });
            }
            JsValue::Undefined
        }),
    );

    obs.set_property(
        String::from("disconnect"),
        native_fn("disconnect", |vm, _| {
            if let JsValue::Object(obj) = &vm.current_this {
                obj.borrow_mut()
                    .set(String::from("__observing"), JsValue::Bool(false));
            }
            JsValue::Undefined
        }),
    );

    obs.set_property(
        String::from("takeRecords"),
        native_fn("takeRecords", |vm, _| {
            let records = vm.current_this.get_property("__records");
            // Clear records after taking.
            vm.current_this
                .set_property(String::from("__records"), JsValue::new_array(Vec::new()));
            records
        }),
    );

    obs
}

fn win_post_message(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let data = args.first().cloned().unwrap_or(JsValue::Null);
    let window = vm.get_global("window");
    let evt = browser_message(vm, window.clone(), data);
    evt.set_property("source".into(), window.clone());
    evt.set_property(
        String::from("origin"),
        vm.get_global("location").get_property("origin"),
    );

    if let Some(bridge) = super::get_bridge(vm) {
        let listeners = bridge.event_listeners.clone();
        for listener in listeners
            .iter()
            .filter(|l| l.node_id == usize::MAX && l.event == "message")
        {
            super::call_event_listener(vm, &listener.callback, &evt, &window);
        }
    }
    JsValue::Undefined
}

fn navigator_permissions_query(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let result = JsValue::new_object();
    result.set_property(
        String::from("state"),
        JsValue::String(String::from("denied")),
    );
    result.set_property(String::from("onchange"), JsValue::Null);
    promise_resolve_value(vm, result)
}

fn navigator_storage_estimate(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let result = JsValue::new_object();
    result.set_property(String::from("quota"), JsValue::Number(0.0));
    result.set_property(String::from("usage"), JsValue::Number(0.0));
    promise_resolve_value(vm, result)
}

fn navigator_storage_persist(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Bool(false))
}

fn navigator_storage_persisted(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Bool(false))
}

fn navigator_clipboard_read_text(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::String(String::new()))
}

fn navigator_clipboard_write_text(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Undefined)
}

fn navigator_send_beacon(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Bool(false)
}

fn navigator_share(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Undefined)
}

fn navigator_media_capabilities_decoding_info(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let supported = args.first().is_some_and(|config| {
        super::media::source::decoding_supported(vm, config)
    });
    media_capability_result(vm, supported)
}

fn navigator_media_capabilities_encoding_info(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    media_capability_result(vm, false)
}

fn media_capability_result(vm: &mut Vm, supported: bool) -> JsValue {
    let result = JsValue::new_object();
    result.set_property(String::from("supported"), JsValue::Bool(supported));
    // Codec availability alone cannot predict sustained playback or power usage.
    result.set_property(String::from("smooth"), JsValue::Bool(false));
    result.set_property(String::from("powerEfficient"), JsValue::Bool(false));
    promise_resolve_value(vm, result)
}

fn navigator_request_media_key_system_access(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let err = vm.make_error("Encrypted Media Extensions are not available");
    promise_reject_value(vm, err)
}

fn navigator_service_worker_register(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Undefined)
}

fn navigator_service_worker_get_registration(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Undefined)
}

fn navigator_service_worker_get_registrations(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, make_array(Vec::new()))
}

/// Events delivered by the browser must use the original interface even
/// when scripts wrap the corresponding constructor on the global object.
pub(super) fn event_instance(vm: &mut Vm, class: &str) -> JsValue {
    let event = JsValue::new_object();
    let proto = vm.get_global("window").get_property(&alloc::format!("__native{class}Prototype"));
    if let (JsValue::Object(obj), JsValue::Object(proto)) = (&event, proto) {
        obj.borrow_mut().prototype = Some(proto);
    }
    event
}

fn win_ui_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = win_event(vm, args);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    event.set_property("detail".into(), opt_num(options.get_property("detail"), 0.));
    event.set_property("view".into(), options.get_property("view"));
    event
}

#[cfg(all(test, feature = "host"))]
#[test]
fn event_metadata_is_scoped_to_the_constructor_prototype() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const signal = new CustomEvent('ready', {detail: 7});
        Object.getPrototypeOf(signal).componentMetadata = {};
        console.log(signal instanceof CustomEvent, signal instanceof Event,
            Object.getPrototypeOf(signal)===CustomEvent.prototype, signal.detail,
            !('componentMetadata' in {}), !('componentMetadata' in new Event('ready')));
        const legacy = document.createEvent('CustomEvent');
        legacy.initCustomEvent('test', true, true, 123);
        console.log(legacy instanceof CustomEvent, legacy.detail === 123);
        const p = new PointerEvent('pointerdown');
        console.log(p instanceof PointerEvent, p instanceof MouseEvent,
            p instanceof UIEvent, p instanceof Event, new WheelEvent('wheel') instanceof MouseEvent,
            new KeyboardEvent('keydown') instanceof UIEvent, new InputEvent('input') instanceof UIEvent,
            new FocusEvent('focus') instanceof UIEvent);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true true 7 true true true true true true true true true true true true");
}

fn win_message_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let event = win_event(vm, args);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    for key in ["data", "source"] {
        let value = options.get_property(key);
        event.set_property(key.into(), if value.is_undefined() { JsValue::Null } else { value });
    }
    for key in ["origin", "lastEventId"] {
        event.set_property(key.into(), opt_str(options.get_property(key), ""));
    }
    let ports = options.get_property("ports");
    let ports = match ports {
        JsValue::Array(a) => a.borrow().values_vec(),
        _ => Vec::new(),
    };
    event.set_property("ports".into(), JsValue::new_array(ports));
    event
}

pub(super) fn browser_message(vm: &mut Vm, target: JsValue, data: JsValue) -> JsValue {
    let event = super::build_event_object(vm, "message", &super::EventData::None, target, false, false);
    event.set_property("composed".into(), JsValue::Bool(false));
    event.set_property("data".into(), data);
    event.set_property("origin".into(), JsValue::String(String::new()));
    event.set_property("lastEventId".into(), JsValue::String(String::new()));
    event.set_property("source".into(), JsValue::Null);
    event.set_property("ports".into(), JsValue::new_array(Vec::new()));
    event
}

fn win_custom_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    evt.set_property(String::from("detail"), opts.get_property("detail"));
    evt
}

fn win_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let typ = arg_string(args, 0);
    let opts = args.get(1).cloned().unwrap_or_else(JsValue::new_object);
    let event = make_base_event(&typ, &opts);
    if vm.is_in_constructor_call() {
        if let (JsValue::Object(target), JsValue::Object(source)) = (&vm.current_this, &event) {
            let mut receiver = target.borrow_mut();
            receiver.properties.append(&mut source.borrow_mut().properties);
            receiver.invalidate_shape();
            return vm.current_this.clone();
        }
    }
    event
}

fn css_event(vm: &mut Vm, args: &[JsValue], field: &str) -> JsValue {
    let event = win_event(vm, args);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    for key in [field, "pseudoElement"] {
        event.set_property(key.into(), opt_str(options.get_property(key), ""));
    }
    event.set_property("elapsedTime".into(), opt_num(options.get_property("elapsedTime"), 0.));
    event
}

fn win_animation_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    css_event(vm, args, "animationName")
}

fn win_transition_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    css_event(vm, args, "propertyName")
}

#[cfg(all(test, feature = "host"))]
#[test]
fn css_event_constructors_inherit_event_and_accept_init() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const a = new AnimationEvent('animationstart', {
            animationName:'fade', elapsedTime:1.5, pseudoElement:'::before', bubbles:true
        });
        console.log(a instanceof AnimationEvent, a instanceof Event, a.hasOwnProperty('type'),
                    a.animationName, a.elapsedTime, a.pseudoElement, a.bubbles);
        const t = new TransitionEvent('transitionend', {propertyName:'opacity'});
        console.log(t instanceof TransitionEvent, t instanceof Event, t.propertyName,
                    t.elapsedTime, t.pseudoElement === '');
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true true fade 1.5 ::before true true true opacity 0 true");
}

fn win_mouse_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // MouseEventInit dictionary properties (W3C UIEvents §5.3).
    evt.set_property(
        String::from("clientX"),
        opt_num(opts.get_property("clientX"), 0.0),
    );
    evt.set_property(
        String::from("clientY"),
        opt_num(opts.get_property("clientY"), 0.0),
    );
    evt.set_property(
        String::from("screenX"),
        opt_num(opts.get_property("screenX"), 0.0),
    );
    evt.set_property(
        String::from("screenY"),
        opt_num(opts.get_property("screenY"), 0.0),
    );
    evt.set_property(
        String::from("pageX"),
        opt_num(opts.get_property("pageX"), 0.0),
    );
    evt.set_property(
        String::from("pageY"),
        opt_num(opts.get_property("pageY"), 0.0),
    );
    evt.set_property(
        String::from("offsetX"),
        opt_num(opts.get_property("offsetX"), 0.0),
    );
    evt.set_property(
        String::from("offsetY"),
        opt_num(opts.get_property("offsetY"), 0.0),
    );
    evt.set_property(
        String::from("x"),
        opt_num(opts.get_property("clientX"), 0.0),
    );
    evt.set_property(
        String::from("y"),
        opt_num(opts.get_property("clientY"), 0.0),
    );
    evt.set_property(
        String::from("button"),
        opt_num(opts.get_property("button"), 0.0),
    );
    evt.set_property(
        String::from("buttons"),
        opt_num(opts.get_property("buttons"), 0.0),
    );
    evt.set_property(
        String::from("ctrlKey"),
        JsValue::Bool(opts.get_property("ctrlKey").to_boolean()),
    );
    evt.set_property(
        String::from("shiftKey"),
        JsValue::Bool(opts.get_property("shiftKey").to_boolean()),
    );
    evt.set_property(
        String::from("altKey"),
        JsValue::Bool(opts.get_property("altKey").to_boolean()),
    );
    evt.set_property(
        String::from("metaKey"),
        JsValue::Bool(opts.get_property("metaKey").to_boolean()),
    );
    evt.set_property(String::from("movementX"), JsValue::Number(0.0));
    evt.set_property(String::from("movementY"), JsValue::Number(0.0));
    evt.set_property(String::from("relatedTarget"), JsValue::Null);
    evt
}

fn win_keyboard_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // KeyboardEventInit dictionary (W3C UIEvents §8.2).
    evt.set_property(String::from("key"), opt_str(opts.get_property("key"), ""));
    evt.set_property(String::from("code"), opt_str(opts.get_property("code"), ""));
    evt.set_property(
        String::from("keyCode"),
        opt_num(opts.get_property("keyCode"), 0.0),
    );
    evt.set_property(
        String::from("which"),
        opt_num(opts.get_property("which"), 0.0),
    );
    evt.set_property(
        String::from("charCode"),
        opt_num(opts.get_property("charCode"), 0.0),
    );
    evt.set_property(
        String::from("ctrlKey"),
        JsValue::Bool(opts.get_property("ctrlKey").to_boolean()),
    );
    evt.set_property(
        String::from("shiftKey"),
        JsValue::Bool(opts.get_property("shiftKey").to_boolean()),
    );
    evt.set_property(
        String::from("altKey"),
        JsValue::Bool(opts.get_property("altKey").to_boolean()),
    );
    evt.set_property(
        String::from("metaKey"),
        JsValue::Bool(opts.get_property("metaKey").to_boolean()),
    );
    evt.set_property(
        String::from("repeat"),
        JsValue::Bool(opts.get_property("repeat").to_boolean()),
    );
    evt.set_property(
        String::from("isComposing"),
        JsValue::Bool(opts.get_property("isComposing").to_boolean()),
    );
    evt.set_property(
        String::from("location"),
        opt_num(opts.get_property("location"), 0.0),
    );
    evt.set_property(
        String::from("DOM_KEY_LOCATION_STANDARD"),
        JsValue::Number(0.0),
    );
    evt.set_property(String::from("DOM_KEY_LOCATION_LEFT"), JsValue::Number(1.0));
    evt.set_property(String::from("DOM_KEY_LOCATION_RIGHT"), JsValue::Number(2.0));
    evt.set_property(
        String::from("DOM_KEY_LOCATION_NUMPAD"),
        JsValue::Number(3.0),
    );
    evt.set_property(
        String::from("getModifierState"),
        native_fn("getModifierState", |_, _| JsValue::Bool(false)),
    );
    evt
}

fn win_input_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // InputEventInit (W3C Input Events Level 2 §4.1).
    let data_val = opts.get_property("data");
    evt.set_property(
        String::from("data"),
        if matches!(data_val, JsValue::Null | JsValue::Undefined) {
            JsValue::Null
        } else {
            data_val
        },
    );
    evt.set_property(
        String::from("inputType"),
        opt_str(opts.get_property("inputType"), ""),
    );
    evt.set_property(
        String::from("isComposing"),
        JsValue::Bool(opts.get_property("isComposing").to_boolean()),
    );
    evt.set_property(String::from("dataTransfer"), JsValue::Null);
    evt
}

fn win_focus_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // FocusEventInit (W3C UIEvents §6.2).
    evt.set_property(String::from("relatedTarget"), JsValue::Null);
    let _ = opts; // relatedTarget requires a live element object; not yet supported
    evt
}

fn win_wheel_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // WheelEventInit (W3C UIEvents §7.3) — extends MouseEventInit.
    evt.set_property(
        String::from("deltaX"),
        opt_num(opts.get_property("deltaX"), 0.0),
    );
    evt.set_property(
        String::from("deltaY"),
        opt_num(opts.get_property("deltaY"), 0.0),
    );
    evt.set_property(
        String::from("deltaZ"),
        opt_num(opts.get_property("deltaZ"), 0.0),
    );
    evt.set_property(
        String::from("deltaMode"),
        opt_num(opts.get_property("deltaMode"), 0.0),
    );
    evt.set_property(String::from("DOM_DELTA_PIXEL"), JsValue::Number(0.0));
    evt.set_property(String::from("DOM_DELTA_LINE"), JsValue::Number(1.0));
    evt.set_property(String::from("DOM_DELTA_PAGE"), JsValue::Number(2.0));
    evt.set_property(
        String::from("clientX"),
        opt_num(opts.get_property("clientX"), 0.0),
    );
    evt.set_property(
        String::from("clientY"),
        opt_num(opts.get_property("clientY"), 0.0),
    );
    evt.set_property(
        String::from("button"),
        opt_num(opts.get_property("button"), 0.0),
    );
    evt.set_property(
        String::from("buttons"),
        opt_num(opts.get_property("buttons"), 0.0),
    );
    evt.set_property(
        String::from("ctrlKey"),
        JsValue::Bool(opts.get_property("ctrlKey").to_boolean()),
    );
    evt.set_property(
        String::from("shiftKey"),
        JsValue::Bool(opts.get_property("shiftKey").to_boolean()),
    );
    evt.set_property(
        String::from("altKey"),
        JsValue::Bool(opts.get_property("altKey").to_boolean()),
    );
    evt.set_property(
        String::from("metaKey"),
        JsValue::Bool(opts.get_property("metaKey").to_boolean()),
    );
    evt
}

fn win_pointer_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let opts = args.get(1).cloned().unwrap_or(JsValue::new_object());
    let evt = win_event(vm, args);
    // PointerEventInit (W3C Pointer Events §4.2) — extends MouseEventInit.
    evt.set_property(
        String::from("clientX"),
        opt_num(opts.get_property("clientX"), 0.0),
    );
    evt.set_property(
        String::from("clientY"),
        opt_num(opts.get_property("clientY"), 0.0),
    );
    evt.set_property(
        String::from("screenX"),
        opt_num(opts.get_property("screenX"), 0.0),
    );
    evt.set_property(
        String::from("screenY"),
        opt_num(opts.get_property("screenY"), 0.0),
    );
    evt.set_property(
        String::from("pageX"),
        opt_num(opts.get_property("pageX"), 0.0),
    );
    evt.set_property(
        String::from("pageY"),
        opt_num(opts.get_property("pageY"), 0.0),
    );
    evt.set_property(
        String::from("button"),
        opt_num(opts.get_property("button"), 0.0),
    );
    evt.set_property(
        String::from("buttons"),
        opt_num(opts.get_property("buttons"), 0.0),
    );
    evt.set_property(
        String::from("ctrlKey"),
        JsValue::Bool(opts.get_property("ctrlKey").to_boolean()),
    );
    evt.set_property(
        String::from("shiftKey"),
        JsValue::Bool(opts.get_property("shiftKey").to_boolean()),
    );
    evt.set_property(
        String::from("altKey"),
        JsValue::Bool(opts.get_property("altKey").to_boolean()),
    );
    evt.set_property(
        String::from("metaKey"),
        JsValue::Bool(opts.get_property("metaKey").to_boolean()),
    );
    evt.set_property(
        String::from("pointerId"),
        opt_num(opts.get_property("pointerId"), 1.0),
    );
    evt.set_property(
        String::from("width"),
        opt_num(opts.get_property("width"), 1.0),
    );
    evt.set_property(
        String::from("height"),
        opt_num(opts.get_property("height"), 1.0),
    );
    evt.set_property(
        String::from("pressure"),
        opt_num(opts.get_property("pressure"), 0.0),
    );
    evt.set_property(String::from("tangentialPressure"), JsValue::Number(0.0));
    evt.set_property(
        String::from("tiltX"),
        opt_num(opts.get_property("tiltX"), 0.0),
    );
    evt.set_property(
        String::from("tiltY"),
        opt_num(opts.get_property("tiltY"), 0.0),
    );
    evt.set_property(String::from("twist"), JsValue::Number(0.0));
    evt.set_property(
        String::from("pointerType"),
        opt_str(opts.get_property("pointerType"), "mouse"),
    );
    evt.set_property(
        String::from("isPrimary"),
        JsValue::Bool(opts.get_property("isPrimary").to_boolean()),
    );
    evt.set_property(String::from("relatedTarget"), JsValue::Null);
    evt.set_property(
        String::from("getCoalescedEvents"),
        native_fn("getCoalescedEvents", |_, _| super::make_array(Vec::new())),
    );
    evt.set_property(
        String::from("getPredictedEvents"),
        native_fn("getPredictedEvents", |_, _| super::make_array(Vec::new())),
    );
    evt
}

/// Build the common `Event` interface properties shared by all event types.
///
/// Accepts an `EventInit` dictionary object (`opts`) that may contain
/// `bubbles`, `cancelable`, and `composed`.
fn make_base_event(typ: &str, opts: &JsValue) -> JsValue {
    let bubbles = opts.get_property("bubbles").to_boolean();
    let cancelable = opts.get_property("cancelable").to_boolean();
    let composed = opts.get_property("composed").to_boolean();
    let evt = JsValue::new_object();
    evt.set_property(String::from("type"), JsValue::String(String::from(typ)));
    evt.set_property(String::from("bubbles"), JsValue::Bool(bubbles));
    evt.set_property(String::from("cancelable"), JsValue::Bool(cancelable));
    evt.set_property(String::from("composed"), JsValue::Bool(composed));
    evt.set_property(String::from("isTrusted"), JsValue::Bool(false));
    evt.set_property(String::from("defaultPrevented"), JsValue::Bool(false));
    evt.set_property(String::from("target"), JsValue::Null);
    evt.set_property(String::from("currentTarget"), JsValue::Null);
    evt.set_property(String::from("eventPhase"), JsValue::Number(0.0));
    evt.set_property(String::from("timeStamp"), JsValue::Number(0.0));
    evt.set_property(String::from("NONE"), JsValue::Number(0.0));
    evt.set_property(String::from("CAPTURING_PHASE"), JsValue::Number(1.0));
    evt.set_property(String::from("AT_TARGET"), JsValue::Number(2.0));
    evt.set_property(String::from("BUBBLING_PHASE"), JsValue::Number(3.0));
    evt.set_property(
        String::from("preventDefault"),
        native_fn("preventDefault", super::native_prevent_default),
    );
    evt.set_property(
        String::from("stopPropagation"),
        native_fn("stopPropagation", super::native_stop_propagation),
    );
    evt.set_property(
        String::from("stopImmediatePropagation"),
        native_fn(
            "stopImmediatePropagation",
            super::native_stop_immediate_propagation,
        ),
    );
    evt.set_property(
        String::from("composedPath"),
        native_fn("composedPath", |_, _| super::make_array(Vec::new())),
    );
    evt
}

// ═══════════════════════════════════════════════════════════
// MessageChannel (W3C HTML Living Standard §9.4)
// ═══════════════════════════════════════════════════════════
//
// React Scheduler (react-dom 18+) uses `MessageChannel` to defer work to the
// next macrotask.  The pattern is:
//
//   const channel = new MessageChannel();
//   channel.port1.onmessage = performWork;
//   channel.port2.postMessage(null);   // schedules performWork for next task
//
// We implement this by scheduling a timer (delay=0) in `postMessage`, which
// is picked up by `JsRuntime::tick()` on the next frame.

fn win_message_channel(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("MessageChannel requires new"));
        return JsValue::Undefined;
    }
    let ctor = vm.get_global("MessagePort");
    let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") else {
        return JsValue::Undefined;
    };
    let make_port = || {
        let mut port = JsObject::with_tag("MessagePort");
        port.prototype = Some(proto.clone());
        let port = JsValue::Object(Rc::new(RefCell::new(port)));
        port.set_hidden_property("__handler".into(), JsValue::Null);
        port.set_hidden_property("__pending".into(), JsValue::new_array(Vec::new()));
        port.set_hidden_property("__deliver".into(), native_fn("deliver", port_deliver));
        port
    };
    let port1 = make_port();
    let port2 = make_port();
    port1.set_hidden_property("__peer".into(), port2.clone());
    port2.set_hidden_property("__peer".into(), port1.clone());
    vm.current_this.set_property("port1".into(), port1);
    vm.current_this.set_property("port2".into(), port2);
    JsValue::Undefined
}

fn port_start(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let port = vm.current_this.clone();
    if let JsValue::Array(queue) = port.get_property("__pending") {
        port.set_hidden_property("__pending".into(), JsValue::Null);
        for message in queue.borrow().elements.values() {
            schedule_message(vm, &port, message.clone());
        }
    }
    JsValue::Undefined
}

fn port_close(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let port = vm.current_this.clone();
    let peer = port.get_property("__peer");
    peer.set_hidden_property("__peer".into(), JsValue::Null);
    port.set_hidden_property("__peer".into(), JsValue::Null);
    port.set_hidden_property("__pending".into(), JsValue::Null);
    port.set_hidden_property("__closed".into(), JsValue::Bool(true));
    JsValue::Undefined
}

fn port_post_message(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let peer = vm.current_this.get_property("__peer");
    if peer.is_nullish() {
        return JsValue::Undefined;
    }
    let data = args.first().cloned().unwrap_or(JsValue::Undefined);
    let data = if matches!(data, JsValue::Object(_) | JsValue::Array(_)) {
        libjs::vm::native_es2024::structured_clone(vm, &[data])
    } else {
        data
    };
    if let JsValue::Array(queue) = peer.get_property("__pending") {
        if queue.borrow().len() < super::MAX_PENDING_TIMERS {
            queue.borrow_mut().push(data);
        }
    } else {
        schedule_message(vm, &peer, data);
    }
    JsValue::Undefined
}

fn schedule_message(vm: &mut Vm, port: &JsValue, data: JsValue) {
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        super::push_pending_timer(
            &mut bridge.timers,
            super::PendingTimer {
                id,
                callback: port.get_property("__deliver"),
                this_arg: port.clone(),
                args: vec![data],
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                is_raf: false,
            },
        );
    }
}

fn port_deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if vm.current_this.get_property("__closed").to_boolean() {
        return JsValue::Undefined;
    }
    let data = args.first().cloned().unwrap_or(JsValue::Undefined);
    let event = browser_message(vm, vm.current_this.clone(), data);
    super::event_target::dispatch_event(vm, "message", event);
    JsValue::Undefined
}

fn stream_resolved_undefined(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::Undefined)
}

pub(super) mod readable;
use readable::{make_readable_stream_object, win_readable_stream};

fn make_writable_stream_object() -> JsValue {
    let stream = JsValue::new_object();
    stream.set_property(String::from("locked"), JsValue::Bool(false));
    stream.set_property(
        String::from("getWriter"),
        native_fn("getWriter", |vm, _args| {
            let writer = JsValue::new_object();
            writer.set_property(
                String::from("closed"),
                promise_resolve_value(vm, JsValue::Undefined),
            );
            writer.set_property(
                String::from("ready"),
                promise_resolve_value(vm, JsValue::Undefined),
            );
            writer.set_property(String::from("desiredSize"), JsValue::Number(1.0));
            writer.set_property(
                String::from("write"),
                native_fn("write", stream_resolved_undefined),
            );
            writer.set_property(
                String::from("close"),
                native_fn("close", stream_resolved_undefined),
            );
            writer.set_property(
                String::from("abort"),
                native_fn("abort", stream_resolved_undefined),
            );
            writer.set_property(
                String::from("releaseLock"),
                native_fn("releaseLock", win_noop),
            );
            writer
        }),
    );
    stream.set_property(
        String::from("abort"),
        native_fn("abort", stream_resolved_undefined),
    );
    stream.set_property(
        String::from("close"),
        native_fn("close", stream_resolved_undefined),
    );
    stream
}

fn win_writable_stream(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let stream = make_writable_stream_object();
    let sink = args.first().cloned().unwrap_or(JsValue::Undefined);
    let start = sink.get_property("start");
    if start.is_function() {
        let controller = JsValue::new_object();
        controller.set_property(String::from("error"), native_fn("error", win_noop));
        vm.call_value(&start, &[controller], sink);
    }
    stream
}

fn win_transform_stream(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let transform = JsValue::new_object();
    transform.set_property(String::from("readable"), make_readable_stream_object());
    transform.set_property(String::from("writable"), make_writable_stream_object());
    transform
}

fn win_url_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let url = arg_string(args, 0);
    let u = JsValue::new_object();
    let (protocol, host, pathname, search, hash, origin) = parse_url_parts(&url);
    u.set_property(String::from("href"), JsValue::String(url.clone()));
    u.set_property(String::from("protocol"), JsValue::String(protocol));
    u.set_property(String::from("host"), JsValue::String(host.clone()));
    u.set_property(String::from("hostname"), JsValue::String(host));
    u.set_property(String::from("pathname"), JsValue::String(pathname));
    u.set_property(String::from("search"), JsValue::String(search.clone()));
    u.set_property(String::from("hash"), JsValue::String(hash));
    u.set_property(String::from("origin"), JsValue::String(origin));
    u.set_property(
        String::from("searchParams"),
        win_url_search_params(vm, &[JsValue::String(search)]),
    );
    u.set_property(
        String::from("toString"),
        native_fn("toString", |vm, _| {
            if let JsValue::Object(o) = &vm.current_this {
                return o.borrow().get("href");
            }
            JsValue::String(String::new())
        }),
    );
    u
}

fn parse_url_parts(url: &str) -> (String, String, String, String, String, String) {
    let (protocol, rest) = if let Some(pos) = url.find("://") {
        (String::from(&url[..pos + 1]), &url[pos + 3..])
    } else {
        (String::new(), url)
    };
    let (without_hash, hash) = if let Some(pos) = rest.find('#') {
        (&rest[..pos], String::from(&rest[pos..]))
    } else {
        (rest, String::new())
    };
    let (without_search, search) = if let Some(pos) = without_hash.find('?') {
        (&without_hash[..pos], String::from(&without_hash[pos..]))
    } else {
        (without_hash, String::new())
    };
    let (host, pathname) = if protocol.is_empty() {
        (String::new(), String::from(without_search))
    } else if let Some(pos) = without_search.find('/') {
        (
            String::from(&without_search[..pos]),
            String::from(&without_search[pos..]),
        )
    } else {
        (String::from(without_search), String::from("/"))
    };
    let origin = if protocol.is_empty() || host.is_empty() {
        String::new()
    } else {
        let mut out = protocol.clone();
        out.push_str("//");
        out.push_str(&host);
        out
    };
    (protocol, host, pathname, search, hash, origin)
}

mod codec;
use codec::{win_text_decoder, win_text_encoder};

fn make_text_codec_stream(encoding: &str) -> JsValue {
    let stream = JsValue::new_object();
    stream.set_property(String::from("readable"), make_readable_stream_object());
    stream.set_property(String::from("writable"), make_writable_stream_object());
    stream.set_property(
        String::from("encoding"),
        JsValue::String(String::from(encoding)),
    );
    stream
}

fn win_text_encoder_stream(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_text_codec_stream("utf-8")
}

fn win_text_decoder_stream(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_text_codec_stream("utf-8")
}

fn make_abort_signal(aborted: bool, reason: JsValue) -> JsValue {
    let sig = JsValue::new_object();
    sig.set_property(String::from("aborted"), JsValue::Bool(aborted));
    sig.set_property(String::from("reason"), reason);
    sig.set_property(String::from("onabort"), JsValue::Null);
    sig.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", win_noop),
    );
    sig.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", win_noop),
    );
    sig.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", |_, _| JsValue::Bool(true)),
    );
    sig.set_property(
        String::from("throwIfAborted"),
        native_fn("throwIfAborted", |vm, _| {
            if vm.current_this.get_property("aborted").to_boolean() {
                let err = vm.make_type_error("operation aborted");
                vm.throw_native(err);
                return JsValue::Undefined;
            }
            JsValue::Undefined
        }),
    );
    sig
}

fn win_abort_signal(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_abort_signal(false, JsValue::Undefined)
}

fn win_abort_signal_abort(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let reason = args
        .first()
        .cloned()
        .unwrap_or_else(|| JsValue::String(String::from("AbortError")));
    make_abort_signal(true, reason)
}

fn win_abort_signal_timeout(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_abort_signal(false, JsValue::Undefined)
}

fn win_abort_signal_any(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(JsValue::Array(arr)) = args.first() {
        for (_idx, signal) in arr.borrow().elements.iter() {
            if signal.get_property("aborted").to_boolean() {
                return make_abort_signal(true, signal.get_property("reason"));
            }
        }
    }
    make_abort_signal(false, JsValue::Undefined)
}

fn win_abort_controller(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let sig = make_abort_signal(false, JsValue::Undefined);
    let ctrl = JsValue::new_object();
    ctrl.set_property(String::from("signal"), sig);
    ctrl.set_property(
        String::from("abort"),
        native_fn("abort", |vm, _| {
            if let JsValue::Object(o) = &vm.current_this {
                let sig = o.borrow().get("signal");
                sig.set_property(String::from("aborted"), JsValue::Bool(true));
                sig.set_property(
                    String::from("reason"),
                    JsValue::String(String::from("AbortError")),
                );
            }
            JsValue::Undefined
        }),
    );
    ctrl
}

fn win_blob(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let parts = args.first().cloned().unwrap_or(JsValue::Undefined);
    let opts = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let typ = blob_type_from_options(&opts);
    let text = collect_blob_parts(&parts);
    make_blob_object(text, typ)
}

fn blob_type_from_options(opts: &JsValue) -> String {
    if opts.is_nullish() {
        return String::new();
    }
    let type_value = opts.get_property("type");
    if type_value.is_nullish() {
        return String::new();
    }
    let mut typ = type_value.to_js_string();
    typ.make_ascii_lowercase();
    typ
}

fn collect_blob_parts(parts: &JsValue) -> String {
    let mut text = String::new();
    if let JsValue::Array(arr) = parts {
        let arr = arr.borrow();
        for idx in 0..arr.len() {
            if let Some(part) = arr.elements.get(&idx) {
                text.push_str(&blob_part_to_text(part));
            }
        }
    }
    text
}

fn blob_part_to_text(part: &JsValue) -> String {
    if let JsValue::String(text) = part.get_property("__blobText") {
        return text;
    }

    if let Some(buf) = libjs::vm::native_typed_array::get_buffer(part) {
        let bytes = buf.borrow();
        return string_from_utf8_bytes(&bytes);
    }

    if let JsValue::Array(arr) = part {
        let arr = arr.borrow();
        let byte_length = part.get_property("byteLength");
        if let JsValue::Number(n) = byte_length {
            let byte_len = n.max(0.0) as usize;
            if byte_len == arr.len() {
                let mut bytes = Vec::new();
                for idx in 0..byte_len {
                    if let Some(JsValue::Number(byte)) = arr.elements.get(&idx) {
                        bytes.push(byte.clamp(0.0, 255.0) as u8);
                    } else {
                        bytes.clear();
                        break;
                    }
                }
                if bytes.len() == byte_len {
                    return string_from_utf8_bytes(&bytes);
                }
            }
        }
    }

    part.to_js_string()
}

fn string_from_utf8_bytes(bytes: &[u8]) -> String {
    match core::str::from_utf8(bytes) {
        Ok(text) => String::from(text),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

fn make_blob_object(text: String, typ: String) -> JsValue {
    let size = text.as_bytes().len();
    let blob = JsValue::new_object();
    if let JsValue::Object(obj) = &blob {
        obj.borrow_mut().internal_tag = Some(String::from("__blob__"));
    }
    blob.set_property(String::from("size"), JsValue::Number(size as f64));
    blob.set_property(String::from("type"), JsValue::String(typ));
    blob.set_hidden_property(String::from("__blobText"), JsValue::String(text));
    blob.set_property(String::from("text"), native_fn("text", win_blob_text));
    blob.set_property(
        String::from("arrayBuffer"),
        native_fn("arrayBuffer", win_blob_array_buffer),
    );
    blob.set_property(String::from("slice"), native_fn("slice", win_blob_slice));
    blob
}

fn current_blob_text(vm: &Vm) -> String {
    if let JsValue::String(text) = vm.current_this.get_property("__blobText") {
        text
    } else {
        String::new()
    }
}

fn win_blob_text(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    promise_resolve_value(vm, JsValue::String(current_blob_text(vm)))
}

fn win_blob_array_buffer(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let text = current_blob_text(vm);
    let buf = libjs::vm::native_typed_array::create_arraybuffer(vm, text.as_bytes().len());
    if let Some(bytes) = libjs::vm::native_typed_array::get_buffer(&buf) {
        bytes.borrow_mut().copy_from_slice(text.as_bytes());
    }
    promise_resolve_value(vm, buf)
}

fn win_blob_slice(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = current_blob_text(vm);
    let len = text.len();
    let start = blob_slice_index(args.first(), len, 0);
    let end = blob_slice_index(args.get(1), len, len);
    let content_type = args
        .get(2)
        .map(|v| v.to_js_string())
        .unwrap_or_else(String::new);
    let begin = byte_boundary_at_or_after(&text, start.min(len));
    let finish = byte_boundary_at_or_after(&text, end.min(len));
    let sliced = if finish > begin {
        String::from(&text[begin..finish])
    } else {
        String::new()
    };
    make_blob_object(sliced, content_type)
}

fn blob_slice_index(value: Option<&JsValue>, len: usize, default: usize) -> usize {
    let Some(value) = value else {
        return default;
    };
    if value.is_undefined() {
        return default;
    }
    let n = value.to_number();
    if !n.is_finite() {
        return 0;
    }
    if n < 0.0 {
        let from_end = len as isize + n as isize;
        from_end.max(0) as usize
    } else {
        (n as usize).min(len)
    }
}

fn byte_boundary_at_or_after(text: &str, mut idx: usize) -> usize {
    idx = idx.min(text.len());
    while idx < text.len() && !text.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

fn win_url_create_object_url(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    static NEXT_BLOB_URL: AtomicU32 = AtomicU32::new(1);
    let id = NEXT_BLOB_URL.fetch_add(1, Ordering::Relaxed);
    let blob = args.first().cloned().unwrap_or(JsValue::Undefined);
    let size = blob.get_property("size").to_number().max(0.0) as usize;
    let url = alloc::format!("blob:anyos/{}-{}", id, size);
    super::media::source::register(_vm, &blob, &url);
    JsValue::String(url)
}

fn win_url_revoke_object_url(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    super::media::source::revoke(vm, &arg_string(args, 0));
    JsValue::Undefined
}

fn win_queue_microtask(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(callback) = args.first() {
        if callback.is_function() {
            _vm.enqueue_microtask(callback.clone(), alloc::vec::Vec::new());
        }
    }
    JsValue::Undefined
}

fn win_structured_clone(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Simplified: JSON round-trip.
    let json = vm.get_global("JSON");
    let stringify = json.get_property("stringify");
    let parse = json.get_property("parse");
    if let (JsValue::Function(sf), JsValue::Function(pf)) = (&stringify, &parse) {
        let sk = sf.borrow().kind.clone();
        if let libjs::value::FnKind::Native(s_native) = sk {
            let str_val = s_native(vm, args);
            let pk = pf.borrow().kind.clone();
            if let libjs::value::FnKind::Native(p_native) = pk {
                return p_native(vm, &[str_val]);
            }
        }
    }
    args.first().cloned().unwrap_or(JsValue::Undefined)
}

fn win_dom_parser(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let parser = JsValue::new_object();
    parser.set_property(
        String::from("parseFromString"),
        native_fn("parseFromString", super::element::parse_detached_document),
    );
    parser
}

// ═══════════════════════════════════════════════════════════
// Base64 (W3C HTML §8.3)
// ═══════════════════════════════════════════════════════════

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `atob(data)` — decode a Base64-encoded ASCII string to binary.
fn win_atob(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let input = arg_string(args, 0);
    let clean: Vec<u8> = input
        .bytes()
        .filter(|&b| b != b'\n' && b != b'\r' && b != b' ')
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &ch in &clean {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => continue,
            _ => continue,
        };
        buf = (buf << 6) | val as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    let mut text = String::with_capacity(out.len());
    for byte in out {
        text.push(byte as char);
    }
    JsValue::String(text)
}

/// `btoa(data)` — encode a binary string to Base64 ASCII.
fn win_btoa(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let input = arg_string(args, 0);
    let mut bytes = Vec::with_capacity(input.len());
    for ch in input.chars() {
        let code = ch as u32;
        if code > 0xFF {
            let err = vm.make_type_error("String contains an invalid character");
            vm.throw_native(err);
            return JsValue::Undefined;
        }
        bytes.push(code as u8);
    }
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_CHARS[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_CHARS[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    JsValue::String(out)
}

// ═══════════════════════════════════════════════════════════
// performance.now() (W3C High Resolution Time §4)
// ═══════════════════════════════════════════════════════════

/// Keep the precision of the real clock. Consecutive readings are allowed
/// to coincide, including on platforms with only a millisecond tick.
fn monotonic_ms() -> f64 {
    #[cfg(feature="host")]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()*1000.0
    }
    #[cfg(not(feature="host"))]
    { anyos_std::sys::uptime_ms() as f64 }
}

fn win_performance_now(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let origin = performance_target(vm).get_property("__clockOrigin").to_number();
    let elapsed = monotonic_ms() - origin;
    // Guest uptime wraps every 2^32 milliseconds.
    JsValue::Number(if elapsed < 0.0 { elapsed + 4294967296.0 } else { elapsed })
}

fn performance_target(vm: &mut Vm) -> JsValue {
    if !vm
        .current_this
        .get_property("__surfPerformanceEntries")
        .is_undefined()
    {
        return vm.current_this.clone();
    }
    vm.get_global("performance")
}

fn performance_entries(perf: &JsValue) -> JsValue {
    let entries = perf.get_property("__surfPerformanceEntries");
    if !entries.is_undefined() {
        return entries;
    }
    let entries = JsValue::new_array(Vec::new());
    perf.set_hidden_property(String::from("__surfPerformanceEntries"), entries.clone());
    entries
}

fn performance_entry(name: String, entry_type: &str, start_time: f64, duration: f64) -> JsValue {
    let entry = JsValue::new_object();
    entry.set_property(String::from("name"), JsValue::String(name));
    entry.set_property(
        String::from("entryType"),
        JsValue::String(String::from(entry_type)),
    );
    entry.set_property(String::from("startTime"), JsValue::Number(start_time));
    entry.set_property(String::from("duration"), JsValue::Number(duration.max(0.0)));
    entry
}

fn make_navigation_timing_entry(viewport_w: u32, viewport_h: u32) -> JsValue {
    let entry = performance_entry(
        String::from("document"),
        "navigation",
        0.0,
        anyos_std::sys::uptime_ms() as f64,
    );
    entry.set_property(
        String::from("initiatorType"),
        JsValue::String(String::new()),
    );
    entry.set_property(
        String::from("type"),
        JsValue::String(String::from("navigate")),
    );
    entry.set_property(String::from("redirectCount"), JsValue::Number(0.0));
    entry.set_property(String::from("workerStart"), JsValue::Number(0.0));
    entry.set_property(String::from("fetchStart"), JsValue::Number(0.0));
    entry.set_property(String::from("domainLookupStart"), JsValue::Number(0.0));
    entry.set_property(String::from("domainLookupEnd"), JsValue::Number(0.0));
    entry.set_property(String::from("connectStart"), JsValue::Number(0.0));
    entry.set_property(String::from("connectEnd"), JsValue::Number(0.0));
    entry.set_property(String::from("secureConnectionStart"), JsValue::Number(0.0));
    entry.set_property(String::from("requestStart"), JsValue::Number(0.0));
    entry.set_property(String::from("responseStart"), JsValue::Number(1.0));
    entry.set_property(String::from("responseEnd"), JsValue::Number(1.0));
    entry.set_property(String::from("domInteractive"), JsValue::Number(1.0));
    entry.set_property(
        String::from("domContentLoadedEventStart"),
        JsValue::Number(1.0),
    );
    entry.set_property(
        String::from("domContentLoadedEventEnd"),
        JsValue::Number(1.0),
    );
    entry.set_property(String::from("domComplete"), JsValue::Number(1.0));
    entry.set_property(String::from("loadEventStart"), JsValue::Number(1.0));
    entry.set_property(String::from("loadEventEnd"), JsValue::Number(1.0));
    entry.set_property(String::from("transferSize"), JsValue::Number(0.0));
    entry.set_property(String::from("encodedBodySize"), JsValue::Number(0.0));
    entry.set_property(String::from("decodedBodySize"), JsValue::Number(0.0));
    entry.set_property(
        String::from("nextHopProtocol"),
        JsValue::String(String::from("h2")),
    );
    entry.set_property(
        String::from("renderBlockingStatus"),
        JsValue::String(String::from("blocking")),
    );
    entry.set_property(
        String::from("__viewportWidth"),
        JsValue::Number(viewport_w as f64),
    );
    entry.set_property(
        String::from("__viewportHeight"),
        JsValue::Number(viewport_h as f64),
    );
    entry
}

fn push_performance_entry(perf: &JsValue, entry: JsValue) {
    let entries = performance_entries(perf);
    if let JsValue::Array(arr) = entries {
        arr.borrow_mut().push(entry);
    }
}

fn latest_performance_mark(perf: &JsValue, name: &str) -> Option<f64> {
    let entries = performance_entries(perf);
    let JsValue::Array(arr) = entries else {
        return None;
    };
    let arr = arr.borrow();
    for index in (0..arr.len()).rev() {
        let entry = arr.get(index);
        if entry.get_property("entryType").to_js_string() == "mark"
            && entry.get_property("name").to_js_string() == name
        {
            return Some(entry.get_property("startTime").to_number());
        }
    }
    None
}

fn filtered_performance_entries(
    perf: &JsValue,
    name_filter: Option<&str>,
    type_filter: Option<&str>,
) -> JsValue {
    let entries = performance_entries(perf);
    let mut out = Vec::new();
    if let JsValue::Array(arr) = entries {
        let arr = arr.borrow();
        for index in 0..arr.len() {
            let entry = arr.get(index);
            let name_matches = name_filter
                .map(|name| entry.get_property("name").to_js_string() == name)
                .unwrap_or(true);
            let type_matches = type_filter
                .map(|entry_type| entry.get_property("entryType").to_js_string() == entry_type)
                .unwrap_or(true);
            if name_matches && type_matches {
                out.push(entry);
            }
        }
    }
    make_array(out)
}

fn clear_performance_entries(perf: &JsValue, entry_type: &str, name_filter: Option<&str>) {
    let entries = performance_entries(perf);
    let JsValue::Array(arr) = entries else {
        return;
    };
    let mut keep = Vec::new();
    {
        let arr = arr.borrow();
        for index in 0..arr.len() {
            let entry = arr.get(index);
            let is_target_type = entry.get_property("entryType").to_js_string() == entry_type;
            let is_target_name = name_filter
                .map(|name| entry.get_property("name").to_js_string() == name)
                .unwrap_or(true);
            if !(is_target_type && is_target_name) {
                keep.push(entry);
            }
        }
    }
    *arr.borrow_mut() = libjs::value::JsArray::from_vec(keep);
}

fn win_performance_mark(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args
        .first()
        .map(|v| v.to_js_string())
        .unwrap_or_else(|| String::from(""));
    let perf = performance_target(vm);
    let now = win_performance_now(vm, &[]).to_number();
    let entry = performance_entry(name, "mark", now, 0.0);
    push_performance_entry(&perf, entry.clone());
    entry
}

fn win_performance_measure(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args
        .first()
        .map(|v| v.to_js_string())
        .unwrap_or_else(|| String::from(""));
    let perf = performance_target(vm);
    let now = win_performance_now(vm, &[]).to_number();
    let start = args
        .get(1)
        .filter(|v| !v.is_undefined() && !v.is_null())
        .and_then(|v| latest_performance_mark(&perf, &v.to_js_string()))
        .unwrap_or(0.0);
    let end = args
        .get(2)
        .filter(|v| !v.is_undefined() && !v.is_null())
        .and_then(|v| latest_performance_mark(&perf, &v.to_js_string()))
        .unwrap_or(now);
    if option_env!("SURF_TRACE_FRAMES").is_some() {
        anyos_std::println!("[js-measure] {} elapsed={}ms", name, (end-start).max(0.0));
    }
    let entry = performance_entry(name, "measure", start, (end - start).max(0.0));
    push_performance_entry(&perf, entry.clone());
    entry
}

fn win_performance_get_entries(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let perf = performance_target(vm);
    filtered_performance_entries(&perf, None, None)
}

fn win_performance_get_entries_by_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    let entry_type = args
        .get(1)
        .filter(|v| !v.is_undefined() && !v.is_null())
        .map(|v| v.to_js_string());
    let perf = performance_target(vm);
    filtered_performance_entries(&perf, Some(&name), entry_type.as_deref())
}

fn win_performance_get_entries_by_type(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let entry_type = arg_string(args, 0);
    let perf = performance_target(vm);
    filtered_performance_entries(&perf, None, Some(&entry_type))
}

fn win_performance_clear_marks(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args
        .first()
        .filter(|v| !v.is_undefined() && !v.is_null())
        .map(|v| v.to_js_string());
    let perf = performance_target(vm);
    clear_performance_entries(&perf, "mark", name.as_deref());
    JsValue::Undefined
}

fn win_performance_clear_measures(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args
        .first()
        .filter(|v| !v.is_undefined() && !v.is_null())
        .map(|v| v.to_js_string());
    let perf = performance_target(vm);
    clear_performance_entries(&perf, "measure", name.as_deref());
    JsValue::Undefined
}

fn document_cookie_string(vm: &mut Vm) -> String {
    vm.get_global("document")
        .get_property("cookie")
        .to_js_string()
}

fn parse_cookie_value(cookie_string: &str, name: &str) -> Option<String> {
    for part in cookie_string.split(';') {
        let trimmed = part.trim();
        let mut pieces = trimmed.splitn(2, '=');
        let key = pieces.next().unwrap_or("").trim();
        if key == name {
            return Some(url_decode(pieces.next().unwrap_or("").trim()));
        }
    }
    None
}

fn win_get_cookie(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    if name.is_empty() {
        return JsValue::Null;
    }
    parse_cookie_value(&document_cookie_string(vm), &name)
        .map(JsValue::String)
        .unwrap_or(JsValue::Null)
}

fn extract_query_string(url: &str) -> &str {
    match url.find('?') {
        Some(start) => {
            let query = &url[start + 1..];
            match query.find('#') {
                Some(end) => &query[..end],
                None => query,
            }
        }
        None => url,
    }
}

fn win_get_parameter_by_name(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(args, 0);
    if name.is_empty() {
        return JsValue::Null;
    }
    let url = args
        .get(1)
        .map(|v| v.to_js_string())
        .filter(|s| !s.is_empty() && s != "undefined")
        .unwrap_or_else(|| {
            vm.get_global("location")
                .get_property("href")
                .to_js_string()
        });
    let query = extract_query_string(&url);
    for pair in query.split('&').filter(|s| !s.is_empty()) {
        let mut parts = pair.splitn(2, '=');
        let key = url_decode(parts.next().unwrap_or(""));
        if key == name {
            return JsValue::String(url_decode(parts.next().unwrap_or("")));
        }
    }
    JsValue::Null
}

#[cfg(feature = "host")]
fn fill_random(bytes: &mut [u8]) -> bool {
    use std::io::Read;
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(bytes))
        .is_ok()
}

#[cfg(not(feature = "host"))]
fn fill_random(bytes: &mut [u8]) -> bool {
    // SYS_RANDOM accepts a maximum of 256 bytes per call.
    bytes
        .chunks_mut(256)
        .all(|chunk| anyos_std::sys::random(chunk) as usize == chunk.len())
}

fn get_random_values(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    use libjs::vm::native_typed_array::{get_typed_array_info, TypedArrayKind};
    let Some((buf, offset, len, kind)) = args.first().and_then(get_typed_array_info) else {
        vm.throw_native(vm.make_type_error("getRandomValues requires an integer typed array"));
        return JsValue::Undefined;
    };
    if matches!(kind, TypedArrayKind::Float32 | TypedArrayKind::Float64) {
        let error = vm.make_type_error("Expected an integer typed array");
        error.set_property("name".into(), JsValue::String("TypeMismatchError".into()));
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    if len > 65_536 {
        let error = vm.make_range_error("getRandomValues exceeds 65536 bytes");
        error.set_property("name".into(), JsValue::String("QuotaExceededError".into()));
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    if !fill_random(&mut buf.borrow_mut()[offset..offset + len]) {
        vm.throw_native(vm.make_type_error("Random source unavailable"));
        return JsValue::Undefined;
    }
    args[0].clone()
}

fn win_get_request_uuid(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let mut bytes = [0u8; 16];
    if !fill_random(&mut bytes) {
        vm.throw_native(vm.make_type_error("Random source unavailable"));
        return JsValue::Undefined;
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const HEX: &[u8] = b"0123456789abcdef";
    let mut uuid = String::with_capacity(36);
    for (i, b) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            uuid.push('-');
        }
        uuid.push(HEX[(b >> 4) as usize] as char);
        uuid.push(HEX[(b & 15) as usize] as char);
    }
    JsValue::String(uuid)
}

// ═══════════════════════════════════════════════════════════
// URLSearchParams (W3C URL §5)
// ═══════════════════════════════════════════════════════════

fn search_param_pairs(params: &JsValue) -> Option<Vec<(String, String)>> {
    let JsValue::Object(obj) = params else {
        return None;
    };
    if obj.borrow().internal_tag.as_deref() != Some("URLSearchParams") {
        return None;
    }
    let JsValue::Array(entries) = params.get_property("__entries") else {
        return None;
    };
    let mut pairs = Vec::new();
    for entry in entries.borrow().elements.values() {
        let JsValue::Array(pair) = entry else {
            continue;
        };
        let pair = pair.borrow();
        pairs.push((pair.get(0).to_js_string(), pair.get(1).to_js_string()));
    }
    Some(pairs)
}

fn set_search_param_pairs(params: &JsValue, entries: Vec<(String, String)>) {
    let entries = entries
        .into_iter()
        .map(|(key, value)| JsValue::new_array(vec![JsValue::String(key), JsValue::String(value)]))
        .collect::<Vec<_>>();
    params.set_hidden_property("size".into(), JsValue::Number(entries.len() as f64));
    params.set_hidden_property("__entries".into(), JsValue::new_array(entries));
}

fn append_form_component(out: &mut String, s: &str) {
    const HEX: &[u8] = b"0123456789ABCDEF";
    for b in s.bytes() {
        match b {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' => out.push(b as char),
            b if b.is_ascii_alphanumeric() => out.push(b as char),
            _ => {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 15) as usize] as char);
            }
        }
    }
}

pub(super) fn serialize_search_params(params: &JsValue) -> Option<String> {
    let mut out = String::new();
    for (name, value) in search_param_pairs(params)? {
        if !out.is_empty() {
            out.push('&');
        }
        append_form_component(&mut out, &name);
        out.push('=');
        append_form_component(&mut out, &value);
    }
    Some(out)
}

fn win_url_search_params(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let entries = match args.first() {
        None | Some(JsValue::Undefined) => Vec::new(),
        Some(JsValue::Array(array)) => {
            let mut entries = Vec::new();
            for entry in array.borrow().elements.values() {
                if let JsValue::Array(pair) = entry {
                    let pair = pair.borrow();
                    if pair.len() == 2 {
                        entries.push((pair.get(0).to_js_string(), pair.get(1).to_js_string()));
                        continue;
                    }
                }
                vm.throw_native(vm.make_type_error("URLSearchParams entries must be pairs"));
                return JsValue::Undefined;
            }
            entries
        }
        Some(value @ JsValue::Object(obj)) => search_param_pairs(value).unwrap_or_else(|| {
            obj.borrow()
                .keys()
                .into_iter()
                .map(|name| (name.clone(), value.get_property(&name).to_js_string()))
                .collect()
        }),
        Some(value) => {
            let input = value.to_js_string();
            let query = input.strip_prefix('?').unwrap_or(&input);
            query
                .split('&')
                .filter(|s| !s.is_empty())
                .map(|pair| {
                    let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                    (url_decode(key), url_decode(value))
                })
                .collect()
        }
    };
    let params = JsValue::new_object();
    if let JsValue::Object(obj) = &params {
        obj.borrow_mut().internal_tag = Some("URLSearchParams".into());
    }
    set_search_param_pairs(&params, entries);

    params.set_hidden_property(
        String::from("get"),
        native_fn("get", |vm, args| {
            let key = super::arg_string(args, 0);
            let entries = vm.current_this.get_property("__entries");
            if let JsValue::Array(arr) = &entries {
                for (_k, e) in &arr.borrow().elements {
                    if let JsValue::Array(pair) = e {
                        let p = pair.borrow();
                        if p.get(0).to_js_string() == key {
                            return p.get(1);
                        }
                    }
                }
            }
            JsValue::Null
        }),
    );

    params.set_hidden_property(
        String::from("has"),
        native_fn("has", |vm, args| {
            let key = super::arg_string(args, 0);
            let entries = vm.current_this.get_property("__entries");
            if let JsValue::Array(arr) = &entries {
                for (_k, e) in &arr.borrow().elements {
                    if let JsValue::Array(pair) = e {
                        if pair.borrow().get(0).to_js_string() == key {
                            return JsValue::Bool(true);
                        }
                    }
                }
            }
            JsValue::Bool(false)
        }),
    );

    params.set_hidden_property(
        String::from("getAll"),
        native_fn("getAll", |vm, args| {
            let key = super::arg_string(args, 0);
            let entries = vm.current_this.get_property("__entries");
            let mut results = Vec::new();
            if let JsValue::Array(arr) = &entries {
                for (_k, e) in &arr.borrow().elements {
                    if let JsValue::Array(pair) = e {
                        let p = pair.borrow();
                        if p.get(0).to_js_string() == key {
                            results.push(p.get(1));
                        }
                    }
                }
            }
            super::make_array(results)
        }),
    );

    params.set_hidden_property(
        String::from("toString"),
        native_fn("toString", |vm, _| {
            JsValue::String(serialize_search_params(&vm.current_this).unwrap_or_default())
        }),
    );

    params.set_hidden_property(
        String::from("forEach"),
        native_fn("forEach", |vm, args| {
            let cb = args.first().cloned().unwrap_or(JsValue::Undefined);
            if !cb.is_function() {
                return JsValue::Undefined;
            }
            let entries = vm.current_this.get_property("__entries");
            if let JsValue::Array(arr) = &entries {
                for (_k, e) in arr.borrow().elements.clone() {
                    if let JsValue::Array(pair) = &e {
                        let p = pair.borrow();
                        let val = p.get(1);
                        let key = p.get(0);
                        vm.call_value(&cb, &[val, key], JsValue::Undefined);
                    }
                }
            }
            JsValue::Undefined
        }),
    );

    params.set_hidden_property(
        String::from("entries"),
        native_fn("entries", |vm, _| {
            let entries = vm.current_this.get_property("__entries");
            if let JsValue::Array(arr) = entries {
                return vm.make_internal_iterator(arr.borrow().to_dense_vec());
            }
            vm.make_internal_iterator(Vec::new())
        }),
    );
    params.set_hidden_property(
        String::from(native_symbol::WELL_KNOWN_ITERATOR),
        native_fn("[Symbol.iterator]", |vm, _| {
            let entries = vm.current_this.get_property("__entries");
            if let JsValue::Array(arr) = entries {
                return vm.make_internal_iterator(arr.borrow().to_dense_vec());
            }
            vm.make_internal_iterator(Vec::new())
        }),
    );

    params.set_hidden_property(
        "append".into(),
        native_fn("append", |vm, args| {
            let mut entries = search_param_pairs(&vm.current_this).unwrap_or_default();
            entries.push((arg_string(args, 0), arg_string(args, 1)));
            set_search_param_pairs(&vm.current_this, entries);
            JsValue::Undefined
        }),
    );
    params.set_hidden_property(
        "set".into(),
        native_fn("set", |vm, args| {
            let mut entries = search_param_pairs(&vm.current_this).unwrap_or_default();
            let name = arg_string(args, 0);
            let mut value = Some(arg_string(args, 1));
            entries.retain_mut(|(key, current)| {
                if *key != name {
                    return true;
                }
                if let Some(new_value) = value.take() {
                    *current = new_value;
                    return true;
                }
                false
            });
            if let Some(new_value) = value {
                entries.push((name, new_value));
            }
            set_search_param_pairs(&vm.current_this, entries);
            JsValue::Undefined
        }),
    );
    params.set_hidden_property(
        "delete".into(),
        native_fn("delete", |vm, args| {
            let mut entries = search_param_pairs(&vm.current_this).unwrap_or_default();
            let name = arg_string(args, 0);
            let value = args
                .get(1)
                .filter(|v| !v.is_undefined())
                .map(JsValue::to_js_string);
            entries.retain(|(k, v)| *k != name || value.as_ref().is_some_and(|target| target != v));
            set_search_param_pairs(&vm.current_this, entries);
            JsValue::Undefined
        }),
    );
    params.set_hidden_property(
        "sort".into(),
        native_fn("sort", |vm, _| {
            let mut entries = search_param_pairs(&vm.current_this).unwrap_or_default();
            entries.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
            set_search_param_pairs(&vm.current_this, entries);
            JsValue::Undefined
        }),
    );

    params
}

/// Simple percent-decoding for URL parameters.
fn url_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_digit(bytes[i + 1]);
            let lo = hex_digit(bytes[i + 2]);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h << 4) | l);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod stream_tests {
    use crate::{html, js::JsRuntime};

    fn check(script: &str, expected: &str) {
        let dom = html::parse("<!doctype html><body></body>");
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&dom, "https://example.com/", &[script.into()]);
        let vm = runtime.engine.vm();
        vm.drain_microtasks();
        assert!(vm.last_exception.is_none(), "JS failure: {:?}", vm.last_exception);
        assert_eq!(vm.get_global("report").to_js_string(), expected);
    }

    #[test]
    fn text_codec_preserves_byte_ranges_and_stream_boundaries() {
        check(r#"
            var enc = new TextEncoder(), dec = new TextDecoder();
            var view = enc.encode('a€b');
            var report = view.byteLength + ':' + dec.decode(view.subarray(1,3),{stream:true});
            report += dec.decode(view.subarray(3,4)) + ':' + dec.decode() + ':';
            var dest = new Uint8Array(7);
            var stat = enc.encodeInto('ü🌐é',dest.subarray(1));
            report += stat.read + '/' + stat.written + ':' + dec.decode(dest.subarray(1));
            report += ':' + dec.decode(new Uint8Array([239,187,191,65]).buffer);
            try { new TextDecoder('utf-8',{fatal:true}).decode(new Uint8Array([255])); }
            catch(err) { report += '!'; }
        "#, "5:€::3/6:ü🌐:A!");
    }

    #[test]
    fn reader_preserves_early_chunks_and_waits_for_late_chunks() {
        check(r#"
            var report = '', ctl;
            var stream = new ReadableStream({start(c){ctl=c;c.enqueue('A');c.enqueue('B')}});
            var reader=stream.getReader();
            reader.read().then(r=>report+=r.value);
            reader.read().then(r=>report+=r.value);
            reader.read().then(r=>report+=r.value);
            reader.read().then(r=>report+=r.done?'end':'wrong');
            ctl.enqueue('C'); ctl.close();
            reader.closed.then(()=>report+='!');
        "#, "ABCend!");
    }

    #[test]
    fn stream_errors_cancel_and_tee() {
        check(r#"
            var report='', ctl;
            var s=new ReadableStream({start(c){ctl=c}});
            var r=s.getReader();
            r.read().catch(e=>report+=e);
            ctl.error('error:');
            var branches = new ReadableStream({start(c){c.enqueue(7);c.close()}}).tee();
            branches[0].getReader().read().then(v=>report+=v.value);
            branches[1].getReader().read().then(v=>report+=v.value);
            var p = new ReadableStream({pull(c){c.enqueue(9);c.close()}}).getReader();
            p.read().then(v=>report+=v.value);
            var end = new ReadableStream().getReader();
            end.read().then(r=>report+=r.done);
            end.cancel();
        "#, "error:779true");
    }
}
