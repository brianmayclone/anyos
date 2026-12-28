//! Tests of scripts that a page inserts or prepares itself.
use crate::{html, js::{JsRuntime, ScriptRequest, ScriptResponse}};

#[test]
fn script_async_preserves_forced_and_reflected_states() {
    let dom = html::parse("<html><head><script id='parsed'>void 0</script></head></html>");
    let mut rt = JsRuntime::new();
    rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var d = document.createElement('script');
            var p = document.getElementById('parsed');
            var states = ['async' in HTMLScriptElement.prototype, p.async, d.async, d.hasAttribute('async')];
            d.removeAttribute('async');
            states.push(d.async);
            d.setAttribute('ASYNC', 'false');
            states.push(d.async);
            d.removeAttribute('async');
            states.push(d.async);
            d.async = 1;
            states.push(d.getAttribute('async') === '');
            d.async = 0;
            states.push(d.async, d.hasAttribute('async'));
            var e = document.createElement('script');
            e.async = false;
            states.push(e.async);
        "#)]);
    assert_eq!(rt.eval_with_dom("states.join(',')", &dom).to_js_string(),
               "true,false,true,false,true,true,false,true,false,false,false");
}

#[test]
fn scripts_start_when_an_empty_one_gets_its_text() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<body><p>x</p></body>");
    page.execute_js(&[String::from(r#"
            window.seen = [];
            const empty = () => document.body.appendChild(document.createElement('script'));
            empty().textContent = 'seen.push("text")';
            empty().append('seen.push("child")');
            empty().text = 'seen.push("attribute")';
            const once = empty(); once.textContent = 'seen.push("once")'; once.textContent = 'seen.push("twice")';
            document.createElement('script').textContent = 'seen.push("detached")';
            const spaced = document.createElementNS('http://www.w3.org/1999/xhtml', 'script');
            spaced.textContent = 'seen.push("namespace")'; document.body.append(spaced);
            const other = document.createElementNS('urn:x', 'script');
            other.textContent = 'seen.push("foreign")'; document.body.append(other);
            console.log(seen.join(), spaced instanceof HTMLScriptElement, spaced.namespaceURI, other.namespaceURI);
        "#)]);
    assert_eq!(page.js_console().join(" "), "text,child,attribute,once,namespace true http://www.w3.org/1999/xhtml urn:x");
}

#[test]
fn inserted_scripts_do_not_block_timers_and_respect_explicit_order() {
    use crate::js::XhrJob;
    use core::cell::RefCell;
    std::thread_local! {
        static WORK: RefCell<Vec<XhrJob>> = const { RefCell::new(Vec::new()) };
    }
    let mut dom = html::parse("<html><head></head><body></body></html>");
    let mut rt = JsRuntime::new();
    let url = "https://example.test/";
    rt.set_script_transport(url, |req| {
        let code = if req.url.ends_with("one.js") {
            "window.log += document.currentScript === one ? '1' : '?'"
        } else if req.url.ends_with("two.js") {
            "window.log += '2'"
        } else {
            "window.log += '3'"
        };
        let mime = if req.url.ends_with("bad.js") { "text/html" } else { "text/javascript" };
        Some(ScriptResponse {
            status: 200,
            headers: vec![("Content-Type".into(), mime.into()), ("X-Content-Type-Options".into(), "nosniff".into())],
            body: code.into(),
            ..Default::default()
        })
    });
    rt.set_xhr_worker(|job| WORK.with(|q| q.borrow_mut().push(job)));
    rt.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "";
            function attach(src, ordered) {
                var s = document.createElement('script');
                if (ordered) s.async = false;
                s.src = src;
                s.onload = function() { window.log += 'L' };
                s.onerror = function() { window.log += 'E' };
                document.head.appendChild(s);
                return s;
            }
            var one = attach('/one.js', true);
            attach('/two.js', true);
            attach('/three.js', false);
            attach('/bad.js', false);
            setTimeout(() => window.log += 'T', 0);
        "#)]);
    rt.apply_mutations(&mut dom);
    rt.tick_with_budget(&dom, 16, 10);
    assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T");
    let mut jobs = WORK.with(|q| core::mem::take(&mut *q.borrow_mut()));
    assert_eq!(jobs.len(), 4);
    jobs.remove(1).run();
    jobs.remove(1).run();
    rt.tick_with_budget(&dom, 16, 10);
    assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T3L");
    jobs.remove(0).run();
    jobs.remove(0).run();
    rt.tick_with_budget(&dom, 16, 10);
    rt.tick_with_budget(&dom, 16, 10);
    assert_eq!(rt.eval_with_dom("log", &dom).to_js_string(), "T3L1L2LE");
    assert!(rt.eval_with_dom("document.currentScript === null", &dom).to_boolean());
}

#[test]
fn connected_scripts_start_when_their_first_source_is_set() {
    let mut dom = html::parse("<html><head></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    let url = "https://example.test/";
    runtime.set_script_transport(url, |req| {
        assert!(["/ok.js", "/bad.js", "/protected.js"].iter().any(|name| req.url.ends_with(name)));
        let mime = if req.url.ends_with("/bad.js") {
            "text/html"
        } else {
            "application/x-javascript; charset=utf-8"
        };
        Some(ScriptResponse {
            status: 200,
            headers: vec![("Content-Type".into(), mime.into()), ("X-Content-Type-Options".into(), "nosniff".into())],
            body: "window.log += 'B'".into(),
            ..Default::default()
        })
    });
    runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "A";
            function script() {
                const s = document.createElement('script');
                s.addEventListener('load', () => window.log += 'L');
                s.onerror = () => window.log += 'E';
                document.head.appendChild(s);
                return s;
            }
            var good = script(), bad = script(), integrity = script();
        "#)]);
    runtime.apply_mutations(&mut dom);
    runtime.eval_with_dom(r#"
            good.src = '/ok.js';
            good.src = '/repeat.js';
            bad.setAttribute('src', '/bad.js');
            integrity.setAttribute('integrity', 'sha256-AAAA');
            integrity.src = '/protected.js';
        "#, &dom);
    runtime.apply_mutations(&mut dom);
    assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "A");
    runtime.tick_with_budget(&dom, 1, 10);
    assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "ABLEE");
}

#[test]
fn scripts_run_inside_inserted_trees_and_copies_of_templates() {
    let mut dom = html::parse(r#"<body><template id=t><p><script>log += 'T'</script></p></template>
            <script id=old type=none>log += 'x'</script></body>"#);
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.log = '';
            const inline = text => { const s = document.createElement('script'); s.text = text; return s };
            const box = document.createElement('div');
            box.append(inline("log += 'A'"), inline("log += document.currentScript.parentNode === box ? 'B' : '?'"));
            log += '-';
            document.body.append(box);
            document.body.append(box);
            log += '|';
            const t = document.getElementById('t');
            document.body.append(document.importNode(t.content, true));
            document.body.append(t.content.cloneNode(true));
            document.body.append(t.content.querySelector('script').cloneNode(true));
            log += '|';
            const made = document.createElement('template');
            made.innerHTML = "<div><script>log += 'M'<\/script></div>";
            document.body.append(document.importNode(made.content, true));
            document.body.append(document.createRange().createContextualFragment("<script>log += 'R'<\/script>"));
            log += '|';
            const inert = document.createElement('div');
            inert.innerHTML = "<script>log += '?'<\/script>";
            document.body.append(inert, inert.firstChild.cloneNode(true));
            document.body.append(box.firstChild.cloneNode(true));
        "#)]);
    runtime.apply_mutations(&mut dom);
    assert_eq!(runtime.eval_with_dom("log", &dom).to_js_string(), "-AB|TTT|MR|");
}

#[test]
fn inserted_module_scripts_load_their_imports_and_report_the_result() {
    let mut dom = html::parse("<html><head></head><body><b></b></body></html>");
    let mut runtime = JsRuntime::new();
    let url = "https://example.test/dir/page";
    runtime.set_script_transport(url, |req| {
        let body = match req.url.rsplit('/').next()? {
            "main.js" => "import { part } from './part.js'; log.push('main' + part + (document.currentScript === null))",
            "part.js" => "export const part = 7;",
            "throws.js" => "log.push('throws'); throw new Error('on purpose')",
            "html.js" => "",
            _ => return Some(ScriptResponse { status: 404, ..Default::default() }),
        };
        let mime = if req.url.ends_with("html.js") { "text/html" } else { "text/javascript" };
        Some(ScriptResponse {
            status: 200,
            headers: vec![("content-type".into(), mime.into())],
            body: body.into(),
            ..Default::default()
        })
    });
    runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = [];
            document.addEventListener('load', e => e.target.id && log.push('capture ' + e.target.id), true);
            const module = (name, src) => {
                const s = document.createElement('script');
                s.type = 'module'; s.id = name;
                if (src) s.src = src; else s.textContent = "import { part } from './part.js'; log.push('inline' + part)";
                s.onload = () => log.push('load ' + name);
                s.onerror = () => log.push('error ' + name);
                return s;
            };
            document.head.appendChild(module('main', 'main.js'));
            document.body.firstChild.replaceWith(module('again', '/dir/main.js'));
            document.head.append(module('gone', '/missing.js'), module('mime', '/html.js'), module('throws', '/throws.js'), module('inline'));
            log.push('sync');
        "#)]);
    runtime.apply_mutations(&mut dom);
    for _ in 0..12 {
        runtime.tick_with_budget(&dom, 16, 10);
    }
    assert_eq!(runtime.eval_with_dom("log[0]", &dom).to_js_string(), "sync");
    assert_eq!(runtime.eval_with_dom("log.sort().join()", &dom).to_js_string(),
        "capture again,capture main,capture throws,error gone,error mime,inline7,load again,load main,load throws,main7true,sync,throws");
}

#[test]
fn foreign_scripts_need_a_permission_only_when_the_page_wants_to_look() {
    let mut dom = html::parse("<html><head></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    let url = "https://example.test/";
    runtime.set_script_transport(url, |req| {
        assert_eq!(req.origin.is_some(), !req.no_cors);
        let field = |name: &str, value: &str| (String::from(name), String::from(value));
        let mut headers = match req.url.rsplit('/').next()? {
            "untyped.js" => vec![],
            "html.js" => vec![field("content-type", "text/html")],
            "sniff.js" => vec![field("content-type", "text/html"), field("x-content-type-options", "nosniff")],
            "image.js" => vec![field("content-type", "image/png")],
            _ => vec![field("content-type", "text/javascript")],
        };
        if req.url.contains("open") {
            headers.push(field("access-control-allow-origin", "*"));
        }
        Some(ScriptResponse { status: 200, headers, body: "ran.push(1)".into(), ..Default::default() })
    });
    runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.ran = []; window.log = [];
            const add = (name, cors, integrity) => {
                const s = document.createElement('script');
                if (cors) s.crossOrigin = 'anonymous';
                if (integrity) s.integrity = integrity;
                s.src = 'https://cdn.test/' + name;
                s.onload = () => log.push('+' + ran.splice(0).length); s.onerror = () => log.push('-' + ran.length);
                document.head.append(s);
            };
            const good = 'sha256-HASH', bad = 'sha256-AAAA';
            add('a.js'); add('untyped.js'); add('html.js'); add('sniff.js'); add('image.js');
            add('a.js', true); add('open.js', true);
            add('open.js', true, bad + ' ' + good); add('open.js', true, bad); add('open.js', false, good);
            add('open.js', true, bad + ' sha999-x sha512-AAAA'); add('a.js', false, 'nonsense');
            fetch('https://cdn.test/a.js', {mode: 'no-cors'}).then(r => r.text()).then(t => window.seen = [t]);
        "#).replace("HASH", &crate::js::websocket::base64_encode(&crate::js::webapi::sha256_of(b"ran.push(1)")))]);
    runtime.apply_mutations(&mut dom);
    for _ in 0..12 {
        runtime.tick_with_budget(&dom, 16, 10);
    }
    assert_eq!(runtime.eval_with_dom("log.join()", &dom).to_js_string(), "+1,+1,+1,-0,-0,-0,+1,+1,-0,-0,-0,+1");
    assert_eq!(runtime.eval_with_dom("JSON.stringify(seen)", &dom).to_js_string(), r#"[""]"#);
}

#[test]
fn head_inner_html_replacement_is_queryable_before_commit() {
    let mut dom = html::parse("<html><head><link rel=icon href='old'></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "http://example.test/", &[String::from(r#"
            const old = document.querySelector('link');
            document.head.innerHTML += '<meta name="viewport">';
            const link = document.querySelector("link[rel~='icon']");
            link.setAttribute('href', 'new');
            globalThis.replaced = link !== old && link === document.head.firstChild &&
                document.head.lastChild.getAttribute('name') === 'viewport';
        "#)]);
    assert!(runtime.eval_with_dom("replaced", &dom).to_boolean());
    runtime.apply_mutations(&mut dom);
    assert!(runtime.eval_with_dom("document.querySelector('link') === link && link.getAttribute('href') === 'new'", &dom).to_boolean());
}

#[test]
fn inserted_scripts_run_once_on_a_later_turn_with_response_checks() {
    let mut dom = html::parse("<html><head></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    let url = "https://example.test/";
    runtime.set_script_transport(url, |req: &ScriptRequest| {
        assert_eq!(req.method, "GET");
        let mime = if req.url.ends_with("bad.js") { "text/html" } else { "text/javascript; charset=utf-8" };
        Some(ScriptResponse {
            status: 200,
            headers: vec![("content-type".into(), mime.into()), ("x-content-type-options".into(), "nosniff".into())],
            body: "window.log += document.currentScript === active ? 'B' : 'unexpected'".into(),
            ..Default::default()
        })
    });
    runtime.execute_script_sources(&dom, url, &[String::from(r#"
            window.log = "";
            function attach(url, sri, cors) {
                const node = document.createElement('script');
                node.src = url;
                if (sri) node.integrity = 'sha384-AAAA';
                if (cors) node.crossOrigin = 'anonymous';
                node.text = "window.log += 'inline'";
                node.onload = () => window.log += 'C';
                node.onerror = () => window.log += 'E';
                document.head.appendChild(node);
                document.head.appendChild(node);
                return node;
            }
            var active = attach('/good.js', false);
            attach('/bad.js', false);
            attach('https://elsewhere.test/other.js', false, true);
            attach('/integrity.js', true);
            document.body.innerHTML = '<script src="/inert.js"></script>';
            window.log += 'A';
        "#)]);
    runtime.apply_mutations(&mut dom);
    assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "A");
    runtime.tick_with_budget(&dom, 1, 10);
    assert_eq!(runtime.eval_with_dom("window.log", &dom).to_js_string(), "ABCEEE");
    assert!(runtime.eval_with_dom("document.currentScript === null", &dom).to_boolean());
}
