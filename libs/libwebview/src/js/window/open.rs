//! Resolve window.open targets in the current browsing context. Navigation
//! stays on the same path as location.assign, including fragment changes.
use super::{exception, url, JsValue, Vm};
use crate::js::document;

pub(super) fn window_open(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Web IDL converts the arguments in order, even for an unavailable target.
    let mut text = |index: usize| match args.get(index) {
        None | Some(JsValue::Undefined) => Some(alloc::string::String::new()),
        Some(value) => vm.string_of(value),
    };
    let Some(input) = text(0) else {
        return JsValue::Undefined;
    };
    let Some(target) = text(1) else {
        return JsValue::Undefined;
    };
    let Some(features) = text(2) else {
        return JsValue::Undefined;
    };

    let address = if input.is_empty() {
        None
    } else {
        let base = document::base_uri(vm, &[]).to_js_string();
        let base = url::Record::parse(&base, None);
        let Some(record) = url::Record::parse(&input, base.as_ref()) else {
            return exception::throw(vm, "SyntaxError", "Invalid URL");
        };
        // Do not hand non-web schemes to the HTTP navigation queue.
        if !matches!(record.scheme.as_str(), "http" | "https") {
            return JsValue::Null;
        }
        Some(record.href())
    };

    let window = vm.get_global("window");
    let here = target.eq_ignore_ascii_case("_self")
        || target.eq_ignore_ascii_case("_parent")
            && window.get_property("parent").strict_eq(&window)
        || target.eq_ignore_ascii_case("_top") && window.get_property("top").strict_eq(&window);
    if !here {
        if target.eq_ignore_ascii_case("_parent") || target.eq_ignore_ascii_case("_top") {
            return JsValue::Null;
        }
        return super::popups::open(vm, address, &features);
    }
    if let Some(address) = address {
        document::navigate_location(vm, address, false);
    }
    window
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use crate::WebView;
    use alloc::string::String;

    #[test]
    fn current_window_uses_the_document_base_and_preserves_the_query() {
        let mut page = WebView::new_headless(400, 300);
        page.set_url("https://a.test/start");
        page.set_html("<base href='/pages/'><p>start</p>");
        for target in ["_Self", "_TOP", "_parent"] {
            page.execute_js(&[alloc::format!(
                "console.log(window.open('next?q=a%2Bb&n=2#end', '{target}') === window)"
            )]);
            let requests = page.take_pending_navigation_requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].url, "https://a.test/pages/next?q=a%2Bb&n=2#end");
            assert!(!requests[0].replace);
            assert_eq!(page.js_console().last().unwrap(), "true");
        }
    }

    #[test]
    fn fragments_and_other_targets_do_not_reload_the_caller() {
        let mut page = WebView::new_headless(400, 300);
        page.set_url("https://a.test/start");
        page.set_html("<p id='here'>start</p>");
        page.execute_js(&[String::from(r#"
            console.log(open('', '_self') === window, open('#here', '_self') === window, location.hash);
            open('/other', '_blank');
            open('/other');
            open('/other', 'another');
            open('file:///other', '_self');
            try { open('https://[', '_self'); } catch (e) { console.log(e.name); }
        "#)]);
        assert_eq!(page.js_console().join(" "), "true true #here SyntaxError");
        assert!(page.take_pending_navigation_requests().is_empty());
    }
}
