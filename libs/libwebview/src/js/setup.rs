//! The window and the document as scripts see them.
use super::*;

impl JsRuntime {
    /// Set up all native host objects — zero JS injection.
    ///
    /// * `url`     — current page URL (populates `window.location`).
    /// * `cookies` — cookie string for this domain (populates `document.cookie`).
    pub(super) fn setup_native_api(&mut self, dom: &Dom, url: &str, cookies: &str) {
        *self.history.borrow_mut() = History::new(url);
        let vm = self.engine.vm();
        js_trace!("[js] setup native api: event-callbacks begin");

        // Event callback storage (only tiny bit of eval for array init).
        vm.set_global(
            "__eventCallbacks",
            JsValue::Array(Rc::new(RefCell::new(JsArray::new()))),
        );
        js_trace!("[js] setup native api: event-callbacks done");

        // Create document object natively.
        js_trace!("[js] setup native api: document make begin");
        let doc = document::make_document(vm, dom, url, cookies);
        if self.http_get.as_ref().is_some_and(|h| h.first_party.is_some()) {
            document::install_session_cookie(&doc);
        }
        js_trace!("[js] setup native api: document make done");
        js_trace!("[js] setup native api: document global begin");
        vm.set_global("document", doc.clone());
        self.install_stage();
        let vm = self.engine.vm();
        js_trace!("[js] setup native api: document global done");

        // Extract origin (scheme + "://" + host) for localStorage key isolation.
        js_trace!("[js] setup native api: origin extract begin");
        let origin = extract_origin(url);
        js_trace!("[js] setup native api: origin extract done: {}", origin);

        // Create window object natively.
        js_trace!("[js] setup native api: window make begin");
        let win = window::make_window(vm, doc, self.viewport_width, self.viewport_height, self.scale_percent);
        if let Some(page) = &self.popup { page.install(&win); }
        self.storages.open(&win, &origin);
        super::webapi::journal::install(&win, &origin);
        super::webapi::locks::install(&win, &origin);
        // Keep the original realm prototype even if the page replaces
        // window.DOMException before play() or before an output reply.
        self.media.borrow_mut().exception_proto = Some(
            vm.get_property_with_proto(&win.get_property("DOMException"), "prototype")
        );
        js_trace!("[js] setup native api: window make done");
        js_trace!("[js] setup native api: global window begin");
        // The global bindings and their Window properties must refer to the
        // same realm. UMD loaders often detect the host via self.self.
        for key in ["window", "self", "globalThis"] {
            win.set_hidden_property(String::from(key), win.clone());
        }
        if self.parent_messages.is_some() {
            element::live_frame::messages::install_parent(vm, &win);
        }
        vm.set_global("window", win.clone());
        js_trace!("[js] setup native api: global window done");
        js_trace!("[js] setup native api: global self begin");
        vm.set_global("self", win.clone());
        js_trace!("[js] setup native api: global self done");
        js_trace!("[js] setup native api: global globalThis begin");
        vm.set_global("globalThis", win.clone());
        js_trace!("[js] setup native api: global globalThis done");

        // Browser semantics: `globalThis` is the Window object, so built-in
        // constructors and namespaces must also be visible as window properties.
        // Many modern bundles intentionally read `globalThis.Object`,
        // `globalThis.Symbol`, or typed-array constructors instead of bare
        // globals.  Keep these in sync before page scripts start.
        for key in &[
            "Object",
            "Array",
            "String",
            "Number",
            "Boolean",
            "Function",
            "Error",
            "TypeError",
            "RangeError",
            "ReferenceError",
            "SyntaxError",
            "URIError",
            "EvalError",
            "AggregateError",
            "Promise",
            "Map",
            "Set",
            "WeakMap",
            "WeakSet",
            "WeakRef",
            "FinalizationRegistry",
            "Date",
            "RegExp",
            "Symbol",
            "Proxy",
            "Reflect",
            "BigInt",
            "ArrayBuffer",
            "DataView",
            "Int8Array",
            "Uint8Array",
            "Uint8ClampedArray",
            "Int16Array",
            "Uint16Array",
            "Int32Array",
            "Uint32Array",
            "Float32Array",
            "Float64Array",
            "BigInt64Array",
            "BigUint64Array",
            "Math",
            "Intl",
            "JSON",
            "console",
            "parseInt",
            "parseFloat",
            "isNaN",
            "isFinite",
            "eval",
            "encodeURIComponent",
            "decodeURIComponent",
            "encodeURI",
            "decodeURI",
            "escape",
            "unescape",
            "Iterator",
            "Infinity",
            "NaN",
            "undefined",
        ] {
            let val = vm.get_global(key);
            if !val.is_undefined() || *key == "undefined" {
                win.set_property(String::from(*key), val);
            }
        }
        // Interfaces and namespaces are not enumerable on the global object.
        if let JsValue::Object(win) = &win {
            for (name, property) in win.borrow_mut().properties.iter_mut() {
                if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    property.enumerable = false;
                }
            }
        }

        // In browsers, window IS the global object — properties on window are directly
        // accessible as global variables (e.g. `MutationObserver` === `window.MutationObserver`).
        // Explicitly mirror all window constructors/functions as top-level globals so that
        // modern bundlers (Vite/React) that reference them without the `window.` prefix work.
        let names = [
            "devicePixelRatio",
            "Node",
            "Window",
            "Document",
            "HTMLDocument",
            "XMLDocument",
            "DocumentFragment",
            "Range",
            "ShadowRoot",
            "CharacterData",
            "CDATASection",
            "ProcessingInstruction",
            "DocumentType",
            "Text",
            "Comment",
            "Element",
            "HTMLElement",
            "NodeList",
            "HTMLCollection",
            "HTMLAnchorElement",
            "HTMLAreaElement",
            "HTMLBodyElement",
            "HTMLBRElement",
            "HTMLButtonElement",
            "HTMLCanvasElement",
            "HTMLDivElement",
            "HTMLFormElement",
            "HTMLHeadElement",
            "HTMLHeadingElement",
            "HTMLHtmlElement",
            "HTMLIFrameElement",
            "HTMLImageElement",
            "HTMLInputElement",
            "HTMLLabelElement",
            "HTMLLIElement",
            "HTMLLinkElement",
            "HTMLMediaElement",
            "HTMLMetaElement",
            "HTMLAudioElement",
            "HTMLVideoElement",
            "HTMLSourceElement",
            "HTMLPictureElement",
            "HTMLOptionElement",
            "HTMLTitleElement",
            "HTMLParagraphElement",
            "HTMLScriptElement",
            "HTMLSelectElement",
            "HTMLSlotElement",
            "HTMLSpanElement",
            "HTMLStyleElement",
            "HTMLTableElement",
            "HTMLTemplateElement",
            "HTMLTextAreaElement",
            "HTMLUListElement",
            "HTMLUnknownElement",
            "SVGElement",
            "SVGSVGElement",
            "SVGGraphicsElement",
            "SVGGeometryElement",
            "SVGTextContentElement",
            "Attr",
            "NodeFilter",
            "CustomElementRegistry",
            "customElements",
            "CSSStyleSheet",
            "CSSStyleDeclaration",
            "MutationObserver",
            "ResizeObserver",
            "IntersectionObserver",
            "AbortController",
            "AbortSignal",
            "Blob",
            "DOMStringMap",
            "DOMTokenList",
            "ReadableStream",
            "ReadableStreamDefaultReader",
            "ReadableStreamDefaultController",
            "queueMicrotask",
            "TextEncoder",
            "TextDecoder",
            "URL",
            "URLSearchParams",
            "EventTarget",
            "CustomEvent",
            "MessageEvent",
            "PopStateEvent",
            "UIEvent",
            "Event",
            "AnimationEvent",
            "Animation",
            "KeyframeEffect",
            "TransitionEvent",
            "MouseEvent",
            "KeyboardEvent",
            "InputEvent",
            "FocusEvent",
            "WheelEvent",
            "PointerEvent",
            "MessageChannel",
            "MessagePort",
            "IdleDeadline",
            "DOMException",
            "requestIdleCallback",
            "cancelIdleCallback",
            "structuredClone",
            "DOMParser",
            "performance",
            "Performance",
            "PerformanceEntry",
            "PerformanceMark",
            "PerformanceMeasure",
            "PerformanceTiming",
            "PerformanceNavigation",
            "PerformanceResourceTiming",
            "PerformanceNavigationTiming",
            "history",
            "location",
            "localStorage",
            "sessionStorage",
            "navigator",
            "Navigator",
            "PluginArray",
            "MimeTypeArray",
            "screen",
            "visualViewport",
            "matchMedia",
            "CSS",
            "getSelection",
            "scrollTo",
            "scrollBy",
            "addEventListener",
            "removeEventListener",
            "dispatchEvent",
            "__shady_native_addEventListener",
            "__shady_native_removeEventListener",
            "__shady_native_dispatchEvent",
            "setTimeout",
            "setInterval",
            "clearTimeout",
            "clearInterval",
            "requestAnimationFrame",
            "cancelAnimationFrame",
            "atob",
            "btoa",
            "fetch",
            "XMLHttpRequest",
            "XMLHttpRequestEventTarget",
            "XMLHttpRequestUpload",
            "Headers",
            "Request",
            "Response",
            "confirm",
            "prompt",
            "Crypto",
            "crypto",
        ];
        for key in names.iter().chain(&window::SVG_SHAPES) {
            js_trace!("[js] setup native api: mirror {} begin", key);
            let val = win.get_property(key);
            if !val.is_undefined() {
                vm.set_global(key, val);
                js_trace!("[js] setup native api: mirror {} done", key);
            } else {
                js_trace!("[js] setup native api: mirror {} skipped(undefined)", key);
            }
        }

        // Top-level constructors/functions from window.
        js_trace!("[js] setup native api: top-level globals begin");
        vm.set_global("alert", native_fn("alert", window::native_alert));
        vm.set_global("fetch", native_fn("fetch", fetch::native_fetch));
        let web_socket = websocket::constructor(vm);
        win.set_property("WebSocket".into(), web_socket.clone());
        vm.set_global("WebSocket", web_socket);
        let event_source = event_source::constructor(vm);
        win.set_property("EventSource".into(), event_source.clone());
        vm.set_global("EventSource", event_source);
        let headers = win.get_property("Headers");
        vm.set_global("Headers", headers);
        let request = win.get_property("Request");
        vm.set_global("Request", request);
        vm.set_global(
            "Image",
            native_ctor_fn("Image", document::native_image_ctor),
        );
        let form_data = window::make_native_constructor(vm, "FormData", form_data::construct, None);
        win.set_property("FormData".into(), form_data.clone());
        vm.set_global("FormData", form_data);
        // The first object of each kind fills the shared prototype.
        for name in ["URLSearchParams", "Headers", "FormData"] {
            let JsValue::Function(constructor) = vm.get_global(name) else { continue };
            let kind = constructor.borrow().kind.clone();
            if let libjs::value::FnKind::Native(create) = kind {
                create(vm, &[]);
            }
        }
        own_data::install(vm, &win);
        js_trace!("[js] setup native api: top-level globals done");

        // Timer globals.
        js_trace!("[js] setup native api: timer globals begin");
        vm.set_global("setTimeout", native_fn("setTimeout", native_set_timeout));
        vm.set_global("setInterval", native_fn("setInterval", native_set_interval));
        vm.set_global(
            "setImmediate",
            native_fn("setImmediate", native_set_immediate),
        );
        vm.set_global(
            "clearTimeout",
            native_fn("clearTimeout", native_clear_timeout),
        );
        vm.set_global(
            "clearInterval",
            native_fn("clearInterval", native_clear_interval),
        );
        vm.set_global(
            "clearImmediate",
            native_fn("clearImmediate", native_clear_timeout),
        );
        vm.set_global(
            "requestAnimationFrame",
            native_fn("requestAnimationFrame", native_request_animation_frame),
        );
        vm.set_global(
            "cancelAnimationFrame",
            native_fn("cancelAnimationFrame", native_clear_timeout),
        );
        js_trace!("[js] setup native api: timer globals done");

        // HTML forwards some handlers of body to the window. Install
        // it before author scripts so assigning or clearing window.onload
        // replaces it. Compile the attribute without running it here.
        for (name, source) in handler_attributes::of_window(dom) {
            let vm = self.engine.vm();
            let ctor = vm.get_global("Function");
            let args = [JsValue::String("event".into()), JsValue::String(source.into())];
            let handler = vm.call_value(&ctor, &args, JsValue::Undefined);
            if let Some(error) = vm.last_exception.take().or(vm.pending_exception.take()) {
                self.push_console_line(alloc::format!("[body {name}] {}", js_exception_summary(&error)));
            } else if matches!(handler, JsValue::Function(_)) {
                win.set_property(name.into(), handler);
            }
        }
    }
}
