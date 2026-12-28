use super::*;
use crate::WebView;

fn load(context: &mut BrowsingContext, url: &str, headers: &str) -> WebView {
    let mut view = WebView::new_headless(400, 300);
    view.set_url(url);
    view.set_html_dom_only("<p>Test</p>");
    context.attach(view.js_runtime(), url, headers);
    view
}

fn script(page: &mut WebView, source: &str) {
    page.execute_js(&[source.into()]);
}

fn launch(context: &mut BrowsingContext, parent: &mut WebView, features: &str) -> BrowsingContext {
    parent.js_runtime().activate_popup(true);
    script(parent, &alloc::format!("var child = open('https://b.test:8443/path','_blank','{features}'); console.log(open('/second')===null);"));
    parent.js_runtime().activate_popup(false);
    let (url, child) = context.take_popup(parent.js_runtime()).unwrap();
    assert_eq!(url, "https://b.test:8443/path");
    assert_eq!(parent.js_console().last().unwrap(), "true");
    child
}

#[test]
fn one_click_and_bidirectional_delivery_with_exact_origins() {
    let mut context = BrowsingContext::default();
    let mut parent = load(&mut context, "https://a.test/", "");
    script(
        &mut parent,
        r#"
        console.log(open('/blocked')===null);
        window.addEventListener('message', e=>{
            console.log(e.origin,e.source===child,e.data.test,child.closed);
            e.source.postMessage('reply','https://b.test:8443');
        });
    "#,
    );
    assert!(context.take_popup(parent.js_runtime()).is_none());
    let mut popup = launch(&mut context, &mut parent, "");
    let mut child = load(&mut popup, "https://b.test:8443/path", "");
    script(
        &mut child,
        r#"
        window.addEventListener('message', e=>console.log(e.data,e.origin,e.source===opener));
        opener.postMessage('wrong','https://a.test:8080');
        opener.postMessage('default');
        opener.postMessage({test:42},{targetOrigin:'https://A.test:443/foo'});
    "#,
    );
    for _ in 0..3 {
        parent.run_timers(10);
    }
    assert_eq!(
        parent.js_console().join(" "),
        "true true https://b.test:8443 true 42 false"
    );
    child.run_timers(10);
    assert_eq!(child.js_console().join(" "), "reply https://a.test true");
    script(&mut child, "window.close()");
    assert!(popup.close_requested());
    script(&mut parent, "console.log(child.closed)");
    assert_eq!(parent.js_console().last().unwrap(), "true");
}

#[test]
fn opener_isolation_and_manual_close() {
    for (features, headers) in [
        ("noopener", ""),
        ("noreferrer", ""),
        ("", "Cross-Origin-Opener-Policy: same-origin"),
    ] {
        let mut context = BrowsingContext::default();
        let mut parent = load(&mut context, "https://a.test/", "");
        let mut popup = launch(&mut context, &mut parent, features);
        let mut child = load(&mut popup, "https://b.test:8443/path", headers);
        script(&mut child, "console.log(opener===null)");
        assert_eq!(child.js_console().last().unwrap(), "true");
        drop(popup);
        script(&mut parent, "console.log(child===null || child.closed)");
        assert_eq!(parent.js_console().last().unwrap(), "true");
    }
}

#[test]
fn parent_reload_rebuilds_source_and_checks_the_current_recipient() {
    let mut context = BrowsingContext::default();
    let mut parent = load(&mut context, "https://a.test/", "");
    let mut popup = launch(&mut context, &mut parent, "");
    let mut child = load(&mut popup, "https://b.test:8443/path", "");
    drop(parent);
    for site in ["https://a.test/", "https://c.test/"] {
        let mut current = load(&mut context, site, "");
        script(
            &mut current,
            "window.onmessage=e=>console.log(e.data,e.origin,e.source.closed)",
        );
        script(&mut child, "opener.postMessage('first','https://a.test'); opener.postMessage('second','https://c.test')");
        current.run_timers(10);
        current.run_timers(10);
        let expected = if site.contains("a.test") {
            "first"
        } else {
            "second"
        };
        assert_eq!(
            current.js_console().join(" "),
            alloc::format!("{expected} https://b.test:8443 false")
        );
    }
}
