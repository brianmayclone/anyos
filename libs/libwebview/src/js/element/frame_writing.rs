//! Writing into the document of a frame without an address of its own
//! (https://html.spec.whatwg.org/#dynamic-markup-insertion).
//! Scripts in the text stay inert, as in `frame_dom::populate`.
//!
//! Limit: there is no parser that waits for more text. Each `write` builds the
//! document again from all text since `open`. Elements that a script fetched
//! between two calls of `write` are then no longer part of the document, and
//! what it changed in them is lost. After the last `write` they stay.

use super::*;

/// The text since `open`. Without it the document is closed.
const TEXT: &str = "__written";

pub(super) fn install(vm: &mut Vm, document: &JsValue) {
    for (name, function) in [
        ("open", open as fn(&mut Vm, &[JsValue]) -> JsValue),
        ("write", |vm, args| write(vm, args, "")),
        ("writeln", |vm, args| write(vm, args, "\n")),
        ("close", close),
    ] {
        document.set_property(name.into(), native_fn(name, function));
    }
    for (name, value) in [("title", ""), ("cookie", ""), ("compatMode", "BackCompat"), ("characterSet", "UTF-8"), ("URL", "about:blank")] {
        document.set_property(name.into(), JsValue::String(value.into()));
    }
    // The first document of a frame has the origin of the page.
    let domain = vm.get_global("document").get_property("domain");
    document.set_property("domain".into(), if domain.is_undefined() { JsValue::String("".into()) } else { domain });
    document.set_property("implementation".into(), parsed::implementation());
}

fn open(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let document = vm.current_this.clone();
    frame_dom::populate(vm, &document, "");
    document.set_hidden_property(TEXT.into(), JsValue::String("".into()));
    document.set_property("readyState".into(), JsValue::String("loading".into()));
    document
}

fn write(vm: &mut Vm, args: &[JsValue], end: &str) -> JsValue {
    let document = vm.current_this.clone();
    if !matches!(document.get_property(TEXT), JsValue::String(_)) {
        open(vm, &[]);
    }
    let mut text = document.get_property(TEXT).to_js_string();
    for index in 0..args.len() {
        text.push_str(&arg_string(vm, args, index));
    }
    text.push_str(end);
    frame_dom::populate(vm, &document, &text);
    document.set_property("readyState".into(), JsValue::String("loading".into()));
    document.set_hidden_property(TEXT.into(), JsValue::String(text.into()));
    JsValue::Undefined
}

fn close(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let document = vm.current_this.clone();
    if !matches!(document.get_property(TEXT), JsValue::String(_)) {
        return JsValue::Undefined;
    }
    document.set_hidden_property(TEXT.into(), JsValue::Undefined);
    document.set_property("readyState".into(), JsValue::String("complete".into()));
    let window = document.get_property("defaultView");
    let event = crate::js::build_event_object(vm, "load", &crate::js::EventData::None, window.clone(), false, false);
    // The attribute of the body is a handler of the window.
    if let JsValue::String(code) = iframe_get_attribute_from(&document.get_property("body"), "onload") {
        if get_bridge(vm).is_some_and(|bridge| bridge.dom().html_clicks) {
            let names = ["window", "document", "self", "event"].map(|name| JsValue::String(name.into()));
            let [a, b, c, d] = names;
            let handler = libjs::vm::native_globals::ctor_function(vm, &[a, b, c, d, JsValue::String(code)]);
            if matches!(handler, JsValue::Function(_)) {
                vm.call_value(&handler, &[window.clone(), document.clone(), window.clone(), event.clone()], window.clone());
            }
            crate::js::errors::settle(vm, "handler");
        }
    }
    let this = core::mem::replace(&mut vm.current_this, window);
    frame_dom::dispatch(vm, &[event]);
    vm.current_this = this;
    JsValue::Undefined
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;

    #[track_caller]
    fn check(script: &str, expected: &str) {
        let mut page = WebView::new_headless(400, 300);
        page.set_url("https://site.test/");
        page.set_html_no_js("<body></body>");
        page.enable_html_clicks("");
        page.execute_js(&["var f = document.createElement('iframe'); document.body.append(f)".into()]);
        let start = "const d = f.contentDocument, w = f.contentWindow;";
        let script = alloc::format!("(() => {{ {start} {script} }})()");
        let value = page.js_runtime.eval_with_dom(&script, page.dom_val.as_ref().unwrap());
        assert_eq!(value.to_js_string(), expected, "{script}");
    }

    #[test]
    fn text_becomes_the_document_of_the_frame() {
        check("d.open(); d.write('<p id=a>on', 'e'); d.writeln('</p><b>two'); d.close(); return [d.getElementById('a').textContent, d.querySelector('b').tagName, d.readyState].join()", "one,B,complete");
        check("d.write('<i></i>'); d.write('<u></u>'); return [d.body.children.length, d.readyState].join()", "2,loading");
        check("d.write('<i></i>'); d.close(); d.write('<u></u>'); return [d.querySelector('i'), d.querySelector('u').tagName].join()", ",U");
        check("return [d.open() === d, d.body.children.length, d.domain, typeof d.cookie, d.URL].join()", "true,0,site.test,string,about:blank");
    }

    /// The limit named at the top.
    #[test]
    fn each_write_builds_the_document_again() {
        check("d.write('<i></i>'); const old = d.querySelector('i'); d.write('<b></b>'); return [d.querySelector('i') === old, d.querySelectorAll('i').length].join()", "false,1");
        check("d.write('<i></i>'); const kept = d.querySelector('i'); kept.x = 1; d.close(); return [d.querySelector('i') === kept, kept.x].join()", "true,1");
    }

    #[test]
    fn closing_loads_the_document_once() {
        // How boomerang and other measuring scripts make their loader.
        check("let n = 0; d.open()._l = function () { n += this === d; this.body.appendChild(this.createElement('script')) };
            d.write('<body onload=\"document._l();\">'); d.close(); d.close(); return [n, d.scripts, d.querySelector('script').tagName].join()", "1,,SCRIPT");
        check("let n = 0; w.addEventListener('load', () => n++); d.open(); d.close(); d.close(); return n", "1");
        check("w.addEventListener('load', e => { d.heard = e; d.times = (d.times || 0) + 1 });
            d.write('<body onload=\"document.seen = event; document.calls = (document.calls || 0) + 1\">'); d.close(); d.close();
            return [d.seen.type, d.seen === d.heard, d.calls, d.times].join()", "load,true,1,1");
        check("d.write('<body onload=\"throw 1\">'); d.close(); return 'on'", "on");
    }
}
