//! HTML click attributes on documents explicitly opted in by the host.
use super::{Dom, JsValue, Vm};
use alloc::string::String;

fn restricts_handlers(policies: &str) -> bool {
    policies.split([';', ',']).any(|directive| {
        directive
            .split_ascii_whitespace()
            .next()
            .is_some_and(|name| {
                ["default-src", "script-src", "script-src-attr", "sandbox"]
                    .iter()
                    .any(|key| name.eq_ignore_ascii_case(key))
            })
    })
}

impl crate::WebView {
    /// Enable HTML click attributes only for this document. Until CSP
    /// source lists are supported, decline every applicable script policy.
    pub fn enable_html_clicks(&mut self, headers: &str) {
        let blocked = headers.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, value)| {
                name.trim().eq_ignore_ascii_case("content-security-policy")
                    && restricts_handlers(value)
            })
        });
        if let Some(dom) = self.dom_val.as_mut() {
            dom.html_clicks = !blocked
                && !(0..dom.nodes.len()).any(|id| {
                    dom.tag(id) == Some(crate::dom::Tag::Meta)
                        && dom.attr(id, "http-equiv").is_some_and(|v| {
                            v.trim().eq_ignore_ascii_case("content-security-policy")
                        })
                        && dom.attr(id, "content").is_some_and(restricts_handlers)
                });
        }
    }
}

pub(super) fn source(dom: &Dom, id: usize) -> Option<&str> {
    dom.nodes.get(id)?;
    dom.attr(id, "onclick")
        .filter(|s| !s.is_empty() && s.len() <= 16 * 1024)
}

pub(super) fn invoke(vm: &mut Vm, text: &str, target: &JsValue, event: &JsValue) {
    // An IDL assignment (including onclick = null) replaces the HTML handler.
    if !target
        .get_property("__event_handler_onclick")
        .is_undefined()
    {
        return;
    }
    let callback = libjs::vm::native_globals::ctor_function(
        vm,
        &[
            JsValue::String(String::from("event").into()),
            JsValue::String(String::from(text).into()),
        ],
    );
    if matches!(callback, JsValue::Function(_))
        && matches!(
            vm.call_value(&callback, &[event.clone()], target.clone()),
            JsValue::Bool(false)
        )
    {
        event.set_property("defaultPrevented".into(), JsValue::Bool(true));
    }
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
