//! Properties that objects of the page carry as their own data. Web IDL puts
//! them on the prototype as accessors, and scripts take them from there to
//! call them on any object, for example
//! `Object.getOwnPropertyDescriptor(Attr.prototype, 'ownerElement').get`.
use super::*;
use libjs::value::Property;

const READ_ONLY: &[(&str, &str)] = &[
    ("Attr", "name localName value ownerElement"),
    ("Document", "xmlEncoding xmlVersion"),
    ("HTMLCollection", "length"),
    ("NodeIterator", "root referenceNode pointerBeforeReferenceNode whatToShow filter"),
    ("NodeList", "length"),
    ("Performance", "timeOrigin timing navigation"),
    ("PerformanceEntry", "name entryType startTime duration"),
    ("PerformanceMark", "detail"),
    ("PerformanceMeasure", "detail"),
    ("PerformanceNavigation", "type redirectCount"),
    ("PerformanceNavigationTiming", "type redirectCount domInteractive domContentLoadedEventStart \
        domContentLoadedEventEnd domComplete loadEventStart loadEventEnd"),
    ("PerformanceResourceTiming", "initiatorType nextHopProtocol renderBlockingStatus workerStart redirectStart \
        redirectEnd fetchStart domainLookupStart domainLookupEnd connectStart connectEnd secureConnectionStart \
        requestStart responseStart responseEnd transferSize encodedBodySize decodedBodySize"),
    ("Request", "url method headers destination referrer referrerPolicy mode credentials cache redirect integrity keepalive"),
    ("TreeWalker", "root whatToShow filter"),
    ("URLSearchParams", "size"),
];

const WRITABLE: &[(&str, &str)] = &[
    ("TreeWalker", "currentNode"),
    ("Document", "xmlStandalone"),
    ("XMLHttpRequest", "responseType timeout withCredentials"),
];

/// Attributes of the window. Its data stays data, reading `document` has to
/// be fast.
const WINDOW: &str = "closed crypto customElements document frameElement history localStorage location navigator \
    sessionStorage top visualViewport window";
const WINDOW_WRITABLE: &str = "devicePixelRatio frames innerHeight innerWidth length name opener origin outerHeight \
    outerWidth pageXOffset pageYOffset parent performance screen scrollX scrollY self status";

fn announce_window_attributes(window: &JsValue) {
    let told = JsValue::new_object();
    let JsValue::Object(list) = &told else { return };
    for (names, writable) in [(WINDOW, false), (WINDOW_WRITABLE, true)] {
        for name in names.split_ascii_whitespace() {
            let get = Vm::make_bound_native_callback(&format!("get {name}"), |vm, args| {
                let JsValue::String(name) = &args[0] else { return JsValue::Undefined };
                let window = if vm.current_this.is_nullish() { vm.get_global("window") } else { vm.current_this.clone() };
                vm.get_property_invoking_getter(&window, name.as_str())
            }, alloc::vec![JsValue::String(name.into())]);
            let mut property = Property::accessor(Some(get), writable.then(|| setter(name)));
            property.configurable = !matches!(name, "document" | "location" | "top" | "window");
            list.borrow_mut().properties.insert(name.into(), property);
        }
    }
    window.set_hidden_property(libjs::vm::native_object::ANNOUNCED.into(), told);
}

pub(super) fn install(vm: &mut Vm, window: &JsValue) {
    announce_window_attributes(window);
    for (name, constructor) in [
        ("NodeIterator", node_iterator::constructor(vm)), ("TreeWalker", tree_walker::constructor(vm)),
    ] {
        window.set_property(name.into(), constructor.clone());
        vm.set_global(name, constructor);
    }
    for (list, writable) in [(READ_ONLY, false), (WRITABLE, true)] {
        for (interface, names) in list {
            let JsValue::Object(proto) = vm.get_property_with_proto(&window.get_property(interface), "prototype") else {
                continue;
            };
            let mut proto = proto.borrow_mut();
            for name in names.split_ascii_whitespace() {
                if proto.properties.get(name).is_some_and(|known| known.accessors.is_some()) {
                    continue;
                }
                let setter = writable.then(|| setter(name));
                proto.properties.insert(name.into(), Property::accessor(Some(getter(name)), setter));
            }
            proto.invalidate_shape();
        }
    }
}

type Method = fn(&mut Vm, &[JsValue]) -> JsValue;

/// An interface that scripts cannot construct themselves.
pub(super) fn interface(vm: &mut Vm, name: &str, methods: &[(&str, Method)]) -> JsValue {
    let constructor = window::make_native_constructor(vm, name, |vm, _| {
        let error = vm.make_type_error("Illegal constructor");
        vm.throw_native(error);
        JsValue::Undefined
    }, None);
    if let JsValue::Object(proto) = vm.get_property_with_proto(&constructor, "prototype") {
        for &(name, method) in methods {
            proto.borrow_mut().set(name.into(), native_fn(name, method));
        }
    }
    constructor
}

/// An object of an interface of the window.
pub(super) fn instance(vm: &mut Vm, name: &str) -> JsValue {
    let object = JsValue::new_object();
    let constructor = vm.get_global(name);
    if let (JsValue::Object(object), JsValue::Object(proto)) = (&object, vm.get_property_with_proto(&constructor, "prototype")) {
        object.borrow_mut().prototype = Some(proto);
    }
    object
}

/// What an object without such data answers.
fn absent(name: &str) -> JsValue {
    match name {
        "xmlEncoding" | "xmlVersion" => JsValue::Null,
        "xmlStandalone" => JsValue::Bool(false),
        _ => JsValue::Undefined,
    }
}

fn getter(name: &str) -> JsValue {
    Vm::make_bound_native_callback("get", |vm, args| {
        let JsValue::String(name) = &args[0] else { return JsValue::Undefined };
        match &vm.current_this {
            JsValue::Array(list) if name.as_str() == "length" => JsValue::Number(list.borrow().len() as f64),
            JsValue::Object(object) => match object.borrow().properties.get(name.as_str()) {
                Some(own) if own.accessors.is_none() => own.value.clone(),
                _ => absent(name.as_str()),
            },
            _ => absent(name.as_str()),
        }
    }, alloc::vec![JsValue::String(name.into())])
}

fn setter(name: &str) -> JsValue {
    Vm::make_bound_native_callback("set", |vm, args| {
        if let (JsValue::String(name), JsValue::Object(object)) = (&args[0], &vm.current_this) {
            object.borrow_mut().set_key(name.clone(), args.get(1).cloned().unwrap_or(JsValue::Undefined));
        }
        JsValue::Undefined
    }, alloc::vec![JsValue::String(name.into())])
}

#[cfg(test)]
#[test]
fn prototypes_answer_for_the_data_of_their_objects() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_url("https://example.test/");
    page.set_html_no_js("<p id=a title=t>x</p><svg id=s></svg>");
    page.execute_js(&[String::from(r#"
        const of = (type, name) => Object.getOwnPropertyDescriptor(type.prototype, name);
        const a = document.getElementById('a'), s = document.getElementById('s');
        const xhr = new XMLHttpRequest();
        of(XMLHttpRequest, 'responseType').set.call(xhr, 'json');
        console.log(
            of(URLSearchParams, 'size').get.call(new URLSearchParams('a=1&b=2')),
            of(Node, 'ownerDocument').get.call(a.firstChild) === document,
            of(Node, 'ownerDocument').get.call(document),
            of(Element, 'namespaceURI').get.call(a).slice(-5), of(Element, 'namespaceURI').get.call(s).slice(-3), a.namespaceURI === document.body.namespaceURI,
            of(HTMLCollection, 'length').get.call(document.getElementsByTagName('p')),
            of(Document, 'xmlVersion').get.call(document), document.xmlStandalone,
            of(Request, 'url').get.call(new Request('/x')),
            of(XMLHttpRequest, 'responseType').get.call(xhr), xhr.responseType, xhr.withCredentials,
            of(Attr, 'ownerElement').get.call(a.getAttributeNode('title')) === a,
            typeof of(HTMLIFrameElement, 'credentialless').get);
    "#)]);
    assert_eq!(page.js_console().join(" "),
        "2 true null xhtml svg true 1 null false https://example.test/x json json false true function");
}

#[cfg(test)]
#[test]
fn walkers_take_their_methods_from_the_prototype() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<div id=a><i></i><b></b></div>");
    page.execute_js(&[String::from(r#"
        const a = document.getElementById('a');
        const all = (object, next) => { const names = []; for (let node; (node = next.call(object)); ) names.push(node.tagName); return names.join(); };
        const walker = document.createTreeWalker(a, 1), iterator = document.createNodeIterator(a, 1);
        const current = Object.getOwnPropertyDescriptor(TreeWalker.prototype, 'currentNode');
        console.log(all(walker, TreeWalker.prototype.nextNode), all(iterator, NodeIterator.prototype.nextNode),
            current.get.call(walker).tagName, walker instanceof TreeWalker, iterator instanceof NodeIterator,
            walker instanceof NodeIterator, String(walker), Object.keys(iterator).includes('nextNode'));
        current.set.call(walker, a);
        console.log(walker.nextNode().tagName);
        try { new TreeWalker(); } catch (error) { console.log(error.message); }
    "#)]);
    assert_eq!(page.js_console().join(" "),
        "I,B DIV,I,B B true true false [object TreeWalker] false I Illegal constructor");
}

#[cfg(test)]
#[test]
fn the_window_shows_its_attributes_as_accessors() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<p>x</p>");
    page.execute_js(&[String::from(r#"
        const of = name => Object.getOwnPropertyDescriptor(window, name);
        console.log(of('document').get.call(window) === document, typeof of('document').value,
            of('closed').get.call(window), of('innerWidth').get.call(window) === innerWidth, of('self').get.call(window) === window,
            of('document').configurable, of('document').set, Object.getOwnPropertyNames(window).some(name => name.includes('announced')));
        var own = 3; Object.defineProperty(window, 'status', { get: () => 'mine', configurable: true });
        console.log(of('own').value, of('status').get(), status);
    "#)]);
    assert_eq!(page.js_console().join("|"), "true undefined false true true false undefined false|3 mine mine");
}
