//! Event handlers in the markup: `<select onchange="...">`.
//! https://html.spec.whatwg.org/#event-handler-content-attributes
//!
//! Each one is an ordinary listener whose text is compiled at its first
//! event. So everything that asks whether anybody listens finds it.

use alloc::{format, string::String, vec::Vec};

use super::{get_bridge, handlers, native_fn, Dom, EventListener, JsRuntime, JsValue, Vm};
use crate::dom::{NodeId, NodeType, Tag};

/// Handlers of `<body>` that belong to the window, beside those of
/// [`handlers::WINDOW`].
const FORWARDED: &[&str] = &["onblur", "onerror", "onfocus", "onload", "onresize", "onscroll"];

/// Whether one policy keeps handlers in the markup from running
/// (Content Security Policy 3, sections 6.7.3.2 and 6.8.4).
fn restricts_handlers(policy: &str) -> bool {
    let directive = |name: &str| policy.split(';').find_map(|directive| {
        let mut words = directive.split_ascii_whitespace();
        words.next().is_some_and(|word| word.eq_ignore_ascii_case(name)).then(|| words.collect::<Vec<_>>())
    });
    let has = |words: &[&str], wanted: &str| words.iter().any(|word| word.eq_ignore_ascii_case(wanted));
    if directive("sandbox").is_some_and(|words| !has(&words, "allow-scripts")) {
        return true;
    }
    let Some(sources) = directive("script-src-attr").or_else(|| directive("script-src")).or_else(|| directive("default-src")) else {
        return false;
    };
    // A nonce or a hash switches 'unsafe-inline' off.
    !has(&sources, "'unsafe-inline'") || has(&sources, "'strict-dynamic'")
        || sources.iter().any(|word| ["'nonce-", "'sha256-", "'sha384-", "'sha512-"].iter()
            .any(|start| word.get(..start.len()).is_some_and(|word| word.eq_ignore_ascii_case(start))))
}

impl crate::WebView {
    /// Let the handlers in the markup of this document run, unless its
    /// policy forbids them.
    pub fn enable_html_clicks(&mut self, headers: &str) {
        let blocked = headers.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("content-security-policy")
                    && value.split(',').any(restricts_handlers)
            })
        });
        let Some(dom) = self.dom_val.as_mut() else { return };
        dom.html_clicks = !blocked
            && !(0..dom.nodes.len()).any(|id| {
                dom.tag(id) == Some(Tag::Meta)
                    && dom.attr(id, "http-equiv").is_some_and(|v| v.trim().eq_ignore_ascii_case("content-security-policy"))
                    && dom.attr(id, "content").is_some_and(restricts_handlers)
            });
        self.js_runtime.adopt_handler_attributes(dom, 0..dom.nodes.len());
    }
}

impl JsRuntime {
    /// A document without scripts has no window until something in it asks
    /// for one. The handlers in its markup do.
    pub(crate) fn prepare_for_event(&mut self, dom: &Dom, url: &str, node: NodeId, event: &str) {
        // The document remembers which element has the focus, Tab starts there.
        if !self.native_api_initialized
            && (matches!(event, "focus" | "submit" | "input") || self.has_event_listener_for_node_path(dom, node, event))
        {
            self.prepare_window(dom, url);
        }
    }

    /// The same for `<body onload>`. Without it nobody hears the event.
    pub(crate) fn prepare_for_load(&mut self, dom: &Dom, url: &str) {
        if self.native_api_initialized || !self.window_load_pending {
            return;
        }
        if !dom.html_clicks || of_window(dom).is_empty() {
            self.document_ready_pending = false;
            self.window_load_pending = false;
        } else {
            self.prepare_window(dom, url);
        }
    }

    /// Register the handlers in the markup of these nodes.
    pub(super) fn adopt_handler_attributes(&mut self, dom: &Dom, nodes: impl Iterator<Item = NodeId>) {
        if !dom.html_clicks {
            return;
        }
        for id in nodes {
            let Some(NodeType::Element { attrs, tag }) = dom.nodes.get(id).map(|node| &node.node_type) else { continue };
            for attr in attrs.iter().filter(|attr| is_handler(&attr.name)) {
                if *tag == Tag::Body && belongs_to_window(&attr.name) {
                    continue;
                }
                let event = &attr.name[2..];
                if self.event_listeners.iter().any(|l| l.node_id == id && l.inline && l.event == event) {
                    continue;
                }
                self.event_listeners.push(EventListener {
                    node_id: id, event: String::from(event), callback: native_fn("handlerAttribute", run),
                    inline: true, capture: false, once: false, registration: super::next_registration(),
                });
            }
        }
    }
}

fn belongs_to_window(name: &str) -> bool {
    FORWARDED.contains(&name) || handlers::WINDOW.contains(&name)
}

pub(super) fn is_handler(name: &str) -> bool {
    name.starts_with("on") && (handlers::GLOBAL.contains(&name) || handlers::NODES.contains(&name))
}

/// The handlers of `<body>` that the window gets, with their text.
pub(super) fn of_window(dom: &Dom) -> Vec<(&'static str, &str)> {
    let Some(body) = dom.find_body() else { return Vec::new() };
    FORWARDED.iter().chain(handlers::WINDOW)
        .filter(|name| dom.html_clicks || **name == "onload")
        .filter_map(|name| Some((*name, dom.attr(body, name).filter(|text| !text.trim().is_empty())?)))
        .collect()
}

/// The function for the text of an attribute of this element.
pub(super) fn compiled(vm: &mut Vm, element: &JsValue, name: &str) -> JsValue {
    let id = super::element::extract_node_id(element);
    if !is_handler(name) || !get_bridge(vm).is_some_and(|bridge| bridge.dom().html_clicks) {
        return JsValue::Null;
    }
    let JsValue::String(text) = super::live_attribute(vm, id, name) else { return JsValue::Null };
    let (source, function) = (format!("__handler_text_{name}"), format!("__handler_{name}"));
    if matches!(element.get_property(&source), JsValue::String(known) if known.as_str() == text.as_str()) {
        return element.get_property(&function);
    }
    // The names of the element, its form and the document are in scope.
    let factory = format!("with(document)with(this.form||{{}})with(this)return function {name}(event) {{\n{text}\n}}");
    let factory = libjs::vm::native_globals::ctor_function(vm, &[JsValue::String(factory.into())]);
    let mut handler = JsValue::Null;
    if matches!(factory, JsValue::Function(_)) {
        handler = vm.call_value(&factory, &[], element.clone());
    }
    if !matches!(handler, JsValue::Function(_)) {
        super::errors::settle(vm, "handler");
        handler = JsValue::Null;
    }
    element.set_hidden_property(source, JsValue::String(text));
    element.set_hidden_property(function, handler.clone());
    handler
}

fn run(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let element = vm.current_this.clone();
    let Some(event) = args.first() else { return JsValue::Undefined };
    let name = format!("on{}", event.get_property("type").to_js_string());
    // An assignment, also of null, replaces the handler of the markup.
    if !element.get_property(&format!("__event_handler_{name}")).is_undefined() {
        return JsValue::Undefined;
    }
    let handler = compiled(vm, &element, &name);
    if !matches!(handler, JsValue::Function(_)) {
        return JsValue::Undefined;
    }
    vm.call_value(&handler, args, element)
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;
    use alloc::string::String;

    fn dispatch(page: &mut WebView, script: &str) -> bool {
        page.execute_js(&[String::from(script)]);
        let dom = page.dom().unwrap();
        let button = (0..dom.nodes.len())
            .find(|&n| dom.attr(n, "onclick").is_some())
            .unwrap();
        page.dispatch_click(Some(button), 2, 2, 0)
    }

    #[test]
    fn only_elements_with_a_target_property_shadow_the_window_name() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js(r#"<button target="ignored" onclick="console.log(target)">Open</button>
            <a target="frame" onclick="console.log(target)">Link</a>"#);
        page.enable_html_clicks("");
        dispatch(&mut page, "var target='global';");
        page.execute_js(&[String::from(r#"
            document.querySelector('a').click();
            console.log(['button','a','area','base','form','div'].map(tag => {
                const node = document.createElement(tag);
                const present = 'target' in node;
                node.target = 'test';
                return present + ':' + node.getAttribute('target');
            }).join(','));
        "#)]);
        assert_eq!(page.js_console().join(" "),
            "global frame false:null,true:test,true:test,true:test,true:test,false:null");
    }

    #[test]
    fn click_attributes_require_opt_in_and_respect_document_policy() {
        let html = r#"<button onclick="return false">cancel</button>"#;
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js(html);
        assert!(dispatch(&mut page, "var initialized=true"));
        page.enable_html_clicks("Content-Security-Policy: frame-ancestors 'self'");
        assert!(!dispatch(&mut page, "initialized=true"));
        page.set_html_dom_only(html);
        assert!(dispatch(&mut page, "initialized=true"));
        for policy in [
            "Content-Security-Policy: default-src 'self'",
            "content-security-policy: SCRIPT-SRC 'none'",
            "Content-Security-Policy: img-src *\r\nContent-Security-Policy: script-src-attr 'none'",
            "Content-Security-Policy: style-src *, sandbox",
        ] {
            page.set_html_no_js(html);
            page.enable_html_clicks(policy);
            assert!(dispatch(&mut page, "initialized=true"), "{policy}");
        }
        page.set_html_no_js(
            r#"<meta http-equiv="Content-Security-Policy" content="script-src 'none'">
            <button onclick="return false">cancel</button>"#,
        );
        page.enable_html_clicks("");
        assert!(dispatch(&mut page, "initialized=true"));
    }

    #[test]
    fn policies_decide_about_handlers() {
        for (policy, blocked) in [
            ("script-src 'self' 'unsafe-inline'", false),
            ("script-src 'self' 'unsafe-inline' 'nonce-abc'", true),
            ("default-src 'none'; script-src-attr 'unsafe-inline'", false),
            ("script-src 'unsafe-inline'; script-src-attr 'none'", true),
            ("sandbox allow-scripts allow-forms", false),
            ("img-src *", false),
        ] {
            assert_eq!(super::restricts_handlers(policy), blocked, "{policy}");
        }
    }

    #[test]
    fn handlers_work_in_a_page_without_scripts() {
        let mut page = WebView::new_headless(300, 180);
        page.set_url("https://example.test/");
        page.set_html_no_js(r#"<body onload="document.title = 'loaded'"><p onclick="this.textContent = 'clicked'">x</p>"#);
        page.enable_html_clicks("");
        let dom = page.dom().unwrap();
        let p = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(crate::dom::Tag::P)).unwrap();
        page.dispatch_dom_event_and_apply(p, "click", &crate::js::EventData::None);
        assert_eq!(page.dom().unwrap().text_content(p), "clicked");

        page.set_html_no_js(r#"<body onload="document.title = 'loaded'">"#);
        page.enable_html_clicks("");
        page.js_runtime().queue_window_load();
        page.run_timers(1);
        assert_eq!(page.take_changed_title().as_deref(), Some("loaded"));
    }

    #[test]
    fn a_page_without_scripts_can_forbid_its_handlers() {
        let mut page = WebView::new_headless(300, 180);
        page.set_url("https://example.test/");
        page.set_html_no_js(r#"<body onload="document.title = 'loaded'"><p onclick="this.textContent = 'clicked'">x</p>"#);
        page.enable_html_clicks("Content-Security-Policy: script-src 'self'");
        page.js_runtime().queue_window_load();
        page.run_timers(1);
        assert_eq!(page.take_changed_title(), None);
        let dom = page.dom().unwrap();
        let p = (0..dom.nodes.len()).find(|&id| dom.tag(id) == Some(crate::dom::Tag::P)).unwrap();
        page.dispatch_dom_event_and_apply(p, "click", &crate::js::EventData::None);
        assert_eq!(page.dom().unwrap().text_content(p), "x");
    }

    #[test]
    fn every_kind_of_handler_in_the_markup_runs() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js(r#"<form name=f onsubmit="log.push('submit'); return false"><input name=q value=7>
            <select name=s onchange="log.push(event.type, this.name, value, q.value)"><option>a<option selected>b</select></form>
            <p onclick="log.push('p')"><i id=i onclick="event.stopPropagation(); log.push('i')">x</i></p>"#);
        page.enable_html_clicks("");
        page.execute_js(&[String::from(r#"
            window.log = [];
            const s = document.querySelector('select'), i = document.querySelector('#i');
            s.dispatchEvent(new Event('change', { bubbles: true }));
            log.push(document.forms[0].dispatchEvent(new Event('submit', { cancelable: true })));
            log.push(typeof s.onchange, s.onclick);
            i.click();
            document.querySelector('p').innerHTML = '<b oninput="log.push(\'new\')"></b>';
        "#)]);
        page.relayout();
        page.execute_js(&[String::from(r#"
            const b = document.querySelector('b');
            b.dispatchEvent(new Event('input'));
            b.setAttribute('oninput', "log.push('changed')");
            b.dispatchEvent(new Event('input'));
            b.oninput = () => log.push('assigned');
            b.dispatchEvent(new Event('input'));
            console.log(log.join());
        "#)]);
        assert_eq!(page.js_console().last().map(String::as_str),
            Some("change,s,b,7,submit,false,function,,i,new,changed,assigned"));
    }

    #[test]
    fn explicit_handler_replaces_the_attribute_and_may_be_cleared() {
        let mut page = WebView::new_headless(300, 180);
        page.set_html_no_js(
            r#"<button onclick="console.log('attribute'); return false">action</button>"#,
        );
        page.enable_html_clicks("");
        assert!(dispatch(
            &mut page,
            "var b=document.querySelector('button'); b.onclick=()=>console.log('assigned');"
        ));
        assert!(dispatch(&mut page, "b.onclick=null"));
        assert_eq!(page.js_console().join(" "), "assigned");
    }
}
