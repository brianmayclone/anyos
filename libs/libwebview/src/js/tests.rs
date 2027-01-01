//! Tests of scripts together with the document they change.
use super::{
    extract_module_specifiers_for_page_with_page_id, extract_vike_page_id_from_dom, JsRuntime,
};
use crate::html;
use alloc::string::String;
use libjs::JsValue;

#[test]
fn web_animation_handles_drive_frames_and_signal_completion() {
    let dom = html::parse("<main id='box'></main>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var box = document.getElementById('box'), trace = '';
            var effect = new KeyframeEffect(box, [{opacity:0}, {opacity:1}], {duration:100,fill:'forwards'});
            var a = new Animation(effect, document.timeline);
            a.finished.then(v => { if (v === a) trace += 'p'; });
            a.onfinish = e => { if (e.target === a) trace += 'f'; };
            a.play();
        "#)]);
    assert_eq!(runtime.eval_with_dom(
        "a instanceof Animation && a.effect instanceof KeyframeEffect && a.effect.target === box && a.timeline === document.timeline && a.playState",
        &dom).to_js_string(), "running");
    assert_eq!(runtime.advance_style_animations(25), 1);
    assert!(matches!(runtime.mutations.last(), Some(super::DomMutation::SetStyleProperty { property, value, .. })
        if property == "opacity" && value == "0.25"));
    runtime.eval_with_dom("a.pause()", &dom);
    assert_eq!(runtime.advance_style_animations(50), 0);
    assert_eq!(runtime.eval_with_dom("a.currentTime", &dom).to_js_string(), "25");
    runtime.eval_with_dom("a.play()", &dom);
    assert_eq!(runtime.advance_style_animations(75), 1);
    runtime.tick(&dom, 16);
    assert_eq!(runtime.eval_with_dom("a.playState + ':' + trace", &dom).to_js_string(), "finished:pf");
    runtime.eval_with_dom(r#"
            var b = box.animate([{opacity:0}, {opacity:1}], 200);
            b.finished.catch(e => trace += e.name);
            b.addEventListener('cancel', () => trace += 'c');
            b.cancel();
        "#, &dom);
    runtime.advance_style_animations(16);
    runtime.tick(&dom, 16);
    assert_eq!(runtime.eval_with_dom(
        "(b instanceof Animation) + ':' + b.playState + ':' + trace", &dom
    ).to_js_string(), "true:idle:pfAbortErrorc");
}

#[test]
fn elements_of_one_kind_start_with_their_own_attributes() {
    let dom = html::parse(
        "<form id='one'><input required min='3' maxlength='9' checked><button disabled>a</button></form>\
             <form id='two'><input pattern='x' multiple><button>b</button></form><p>c</p><p>d</p>",
    );
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from("0")]);
    let state = runtime.eval_with_dom(
        r#"(function() { try {
            var inputs = document.getElementsByTagName('input');
            inputs[0].extra = 1;
            inputs[0].checked = false;
            var fields = ['required', 'min', 'maxLength', 'checked', 'pattern', 'multiple', 'extra'];
            var out = [];
            for (var i = 0; i < 2; i++) {
                out.push(fields.map(name => String(inputs[i][name])).join() + ':' + inputs[i].form.id);
            }
            var buttons = document.getElementsByTagName('button');
            out.push(String(buttons[0].disabled) + buttons[1].disabled + (buttons[0] !== buttons[1]));
            var p = document.getElementsByTagName('p');
            p[1].id = 'last';
            out.push(p[0].id + p[1].id + p[0].textContent + p[1].textContent + Object.keys(p[1]).length);
            out.push(String(p[1] instanceof HTMLParagraphElement) + (document.getElementById('last') === p[1]));
            return out.join('|');
            } catch (e) { return String(e); } })()"#,
        &dom,
    );
    assert_eq!(
        state.to_js_string(),
        "true,3,9,false,,false,1:one|false,,-1,false,x,true,undefined:two|truefalsetrue|lastcd0|truetrue",
    );
}

#[test]
fn strict_assignment_can_replace_a_callback_created_through_a_window_alias() {
    let dom = html::parse("<body><script></script><script></script><script></script>");
    let mut runtime = JsRuntime::new();
    for (slot, source) in [
        r#""use strict";var hostWindow=window;"#,
        r#""use strict";hostWindow.sampleHandler=function(){return 42;};"#,
        r#""use strict";(function(){
                let saved=sampleHandler;
                sampleHandler=function(){return saved()+1;};
                window.sample=sampleHandler()===43 && window.sampleHandler===sampleHandler;
                try{unknownName=1;}catch(e){window.rejected=e.name==='ReferenceError';}
            })();"#,
    ].iter().enumerate() {
        runtime.execute_indexed_sources(
            &dom, "https://example.test/", &[String::from(*source)],
            super::ScriptExecutionLimits::default(), &[Some(slot)],
        );
    }
    let window = runtime.engine.vm().get_global("window");
    assert!(window.get_property("sample").to_boolean());
    assert!(window.get_property("rejected").to_boolean());
}

#[test]
fn script_bootstrap_can_locate_its_configuration_by_partial_url() {
    let dom = html::parse(
        r#"<html lang="de_CH"><head><script src="/other.js"></script>
            <script src="https://cdn.example/notice.js?v=2" data-config="de-CH" class="one two"></script>
            </head><body></body></html>"#,
    );
    let mut runtime = JsRuntime::new();
    let script = r#"
            const node = document.querySelector("script[src*='notice.js']");
            var found = document.documentElement.lang.replace("_", "-") === "de-CH"
                && node && node.hasAttribute('data-config')
                && node.matches("script[SRC^='HTTPS' i][src$='?v=2'][class~='two'][data-config|=de]")
                && !node.matches("[src^='HTTPS']") && !node.matches("[src*='']")
                && !node.matches("[src$='']") && !node.matches("[src^='']")
                && document.querySelectorAll("head > script[src*='.js']").length === 2;
            const tmp = document.createElement('span');
            tmp.setAttribute('data-label', 'Süden, Westen');
            var pending = tmp.matches("[data-label*='üden, W']") && !tmp.matches("[data-label$='en,']");
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    assert!(runtime.engine.vm().get_global("found").to_boolean());
    assert!(runtime.engine.vm().get_global("pending").to_boolean());
}

#[test]
fn component_selectors_match_compound_ids_classes_and_attributes_before_commit() {
    let dom = html::parse("<main></main>");
    let mut runtime = JsRuntime::new();
    let script = r##"
            const t = document.createElement('template');
            t.innerHTML = '<section><button id="button" class="style-scope test-control" title="open"></button></section>';
            const d = t.content.cloneNode(true);
            const b = d.querySelector("#button");
            const q = "button#button.style-scope.test-control[title=open]";
            var outcome = b.matches(q) && d.querySelector(q) === b
                && d.firstChild.querySelectorAll(".other," + q).length === 1
                && !b.matches("#button.missing") && !b.matches("a#button")
                && !b.matches(".test-control[title=close]") && b.matches(".test-control:not([hidden])");
        "##;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    assert!(runtime.engine.vm().get_global("outcome").to_boolean());
}

#[test]
fn detached_inner_html_is_traversable_and_commits_the_same_children() {
    let mut dom = html::parse("<!doctype html><body><main></main></body>");
    let mut runtime = JsRuntime::new();
    let script = r##"
            const container = document.createElement("section");
            container.innerHTML = "<div id='old'></div>";
            const old = container.firstChild;
            container.innerHTML = "<div><button id='guide'>Guide</button></div>";
            const button = container.querySelector("#guide");
            var outcome = old !== null && old.parentNode === null
                && container.childNodes.length === 1 && !container.querySelector("#old")
                && container.firstElementChild.firstChild === button && button !== null;
            document.querySelector("main").appendChild(container);
        "##;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    assert!(runtime.engine.vm().get_global("outcome").to_boolean());
    runtime.apply_mutations(&mut dom);
    assert_eq!(super::selector::find_all(&dom, "main > section > div > #guide").len(), 1);
    assert!(super::selector::find_all(&dom, "main #old").is_empty());
}

#[test]
fn matches_and_closest_work_before_committing_detached_nodes() {
    let dom = html::parse("<!doctype html><body><main><span></span></main></body>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const main = document.querySelector("main");
            const span = main.querySelector("span");
            const parent = document.createElement("section");
            const card = document.createElement("test-card");
            card.setAttribute("class", "tile selected");
            parent.appendChild(card);
            const detached = card.matches("test-card") && card.matches("*")
                && card.matches(".selected") && !card.matches(".other")
                && card.closest("section") === parent && card.closest("main") === null;
            main.appendChild(parent);
            var outcome = detached && card.closest("main") === main
                && span.matches("main > span") && span.closest("main") === main;
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    assert!(runtime.engine.vm().get_global("outcome").to_boolean());
}

#[test]
fn node_contains_tracks_virtual_children_and_fragments() {
    let dom = html::parse("<!doctype html><body><main><span></span></main></body>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const main = document.querySelector("main");
            const span = document.querySelector("span");
            const frag = document.createDocumentFragment();
            const check = Node.prototype.contains;
            const btn = document.createElement("button");
            const parsed = check.call(main, span) && !check.call(span, main)
                && check.call(document, span) && !check.call(main, null);
            frag.appendChild(btn);
            const detached = check.call(frag, btn) && check.call(btn, btn)
                && !check.call(document, btn) && btn.getRootNode() === frag;
            main.appendChild(btn);
            var outcome = parsed && detached && !frag.contains(btn)
                && main.contains(btn) && btn.getRootNode() === document;
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    assert!(runtime.engine.vm().get_global("outcome").to_boolean());
}

#[test]
fn fragment_insert_before_refreshes_siblings_after_mutation() {
    let dom = html::parse("<!doctype html><body></body>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const frag = document.createDocumentFragment();
            const one = document.createElement('span');
            const two = document.createElement('button');
            frag.appendChild(two);
            frag.insertBefore(one, two);
            var linked = frag.firstChild === one && frag.lastChild === two
                && one.nextSibling === two && two.previousSibling === one
                && one.parentNode === frag && one.parentElement === null
                && frag.childElementCount === 2;
            frag.insertBefore(one, null);
            var moved = frag.firstChild === two && frag.lastChild === one
                && frag.childElementCount === 2;
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    let vm = runtime.engine.vm();
    assert!(vm.get_global("linked").to_boolean());
    assert!(vm.get_global("moved").to_boolean());
}

#[test]
fn readiness_callbacks_receive_event_target_and_phase() {
    let dom = html::parse("<!doctype html><body></body>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const seen = [];
            function record(e) {
                seen.push([e.type, e instanceof Event, e.target===document,
                    e.currentTarget===this, e.eventPhase, e.bubbles].join("/"));
            }
            document.addEventListener("DOMContentLoaded", record);
            document.addEventListener("readystatechange", {
                handleEvent(e) { record.call(document, e); }
            });
            window.addEventListener("load", record);
            window.addEventListener("DOMContentLoaded", record, true);
            var results = seen.join("|");
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    let vm = runtime.engine.vm();
    assert_eq!(
        vm.get_global("results").to_js_string(),
        concat!(
            "DOMContentLoaded/true/true/true/2/true|",
            "readystatechange/true/true/true/2/false|",
            "load/true/true/true/2/false|",
            "DOMContentLoaded/true/true/true/1/true"
        )
    );
}

#[test]
fn hydration_comments_preserve_sibling_order_without_rendering_as_text() {
    let dom = html::parse("<!doctype html><body><div id='root'><!--$--><b>A</b><!--/$-->B</div></body>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            var parent = document.getElementById('root');
            var start = parent.firstChild, end = start.nextSibling.nextSibling;
            var markers = [
                parent.textContent, parent.children.length, parent.childNodes.length,
                start.nodeType, start.nodeName, start.data, start.nodeValue,
                end.data, end.nextSibling.nodeValue, start.nextElementSibling.tagName
            ].join('|');
        "#;
    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);
    let vm = runtime.engine.vm();
    assert!(vm.last_exception.is_none(), "JS failure: {:?}", vm.last_exception);
    assert_eq!(
        vm.get_global("markers").to_js_string(),
        "AB|1|4|8|#comment|$|$|/$|B|B"
    );
}

#[test]
fn vike_page_id_is_extracted_from_json_script() {
    let dom = html::parse(
        r#"<script id="vike_pageContext" type="application/json">{"pageId":"\/src\/frontend\/pages\/generated-module-pages\/channel-1\/focus"}</script>"#,
    );

    assert_eq!(
        extract_vike_page_id_from_dom(&dom).as_deref(),
        Some("/src/frontend/pages/generated-module-pages/channel-1/focus")
    );
}

#[test]
fn imports_are_found_behind_regular_expressions_and_templates() {
    let source = "a=b/2;c=/['\"`]/g.test(x);d=`q${e(`r${{f:1}.f}`)}import\"./no.js\"`;return/[/']/;import*as g from\"/yes.js\";h=`import'./never.js'`;import'./last.js'";
    assert_eq!(super::extract_module_specifiers(source), ["/yes.js", "./last.js"]);
}

#[test]
fn scripts_know_their_address() {
    let dom = html::parse("<!doctype html><body><script src='/static/app.js'></script><script>inline()</script></body>");
    let mut runtime = JsRuntime::new();
    for name in ["https://example.com/static/part.js", "https://example.com/part.js"] {
        runtime.register_module_source(name, &alloc::format!("export default '{name}'"));
    }
    runtime.execute_script_sources(&dom, "https://example.com/", &[
        "const load = () => import('./part.js').then(m => console.log(m.default)); load(); const own = Error().stack;".to_string(),
        "load(); import('./part.js').then(m => console.log(m.default)); console.log(own.split('at ')[1]);".to_string(),
    ]);
    runtime.tick(&dom, 20);
    let mut out = runtime.console.clone();
    out.sort();
    assert_eq!(out, ["https://example.com/part.js", "https://example.com/static/app.js:1:1",
        "https://example.com/static/part.js", "https://example.com/static/part.js"]);
}

#[test]
fn imports_may_take_several_lines() {
    let source = "import {\n  one, // from './no.js'\n  from as two, /* } */\n  'a b' as three,\n} from './a.js';\nimport d, * as e\n from\n './b.js'\nexport {\n f }\nfrom './c.js'\nexport * from './d.js'\nexport const x = 1\nconst from = './no.js'\nexport { x }\n'./no.js'";
    assert_eq!(super::extract_module_specifiers(source), ["./a.js", "./b.js", "./c.js", "./d.js"]);
}

#[test]
fn page_aware_module_scan_prefetches_only_current_vike_route() {
    let source = r#"
            const pageFilesLazy = {
                "/src/frontend/pages/generated-module-pages/channel-0/focus": () => import("./src_frontend_pages_generated-module-pages_channel-0_focus.A.js"),
                "/src/frontend/pages/generated-module-pages/channel-1/focus": () => import("./src_frontend_pages_generated-module-pages_channel-1_focus.B.js"),
                "/src/frontend/pages/generated-module-pages_news-article-0/focus": () => import("./src_frontend_pages_generated-module-pages_news-article-0_focus.C.js")
            };
            import "./chunk-static.js";
        "#;

    let specs = extract_module_specifiers_for_page_with_page_id(
        source,
        "https://www.focus.de/",
        Some("/src/frontend/pages/generated-module-pages/channel-1/focus"),
    );

    assert!(specs.iter().any(|s| s == "./chunk-static.js"));
    assert!(specs
        .iter()
        .any(|s| s == "./src_frontend_pages_generated-module-pages_channel-1_focus.B.js"));
    assert!(!specs
        .iter()
        .any(|s| s.contains("channel-0_focus") || s.contains("news-article-0_focus")));
}

#[test]
fn browser_native_constructors_are_constructable() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            var smokeOk = true;
            var smokeCount = 0;
            var smokeFailures = '';
            function checkSmoke(name, fn) {
              smokeCount++;
              var ok = false;
              try {
                ok = !!fn();
              } catch (e) {
                ok = false;
              }
              if (!ok) {
                smokeOk = false;
                if (smokeFailures.length) smokeFailures += ',';
                smokeFailures += name;
              }
            }
            checkSmoke('event', function(){ return new Event('x').type === 'x'; });
            checkSmoke('customEvent', function(){ return new CustomEvent('y', { detail: 7 }).detail === 7; });
            checkSmoke('mouseEvent', function(){ return new MouseEvent('click').type === 'click'; });
            checkSmoke('keyboardEvent', function(){ return new KeyboardEvent('keydown').type === 'keydown'; });
            checkSmoke('inputEvent', function(){ return new InputEvent('input').type === 'input'; });
            checkSmoke('focusEvent', function(){ return new FocusEvent('focus').type === 'focus'; });
            checkSmoke('wheelEvent', function(){ return new WheelEvent('wheel').type === 'wheel'; });
            checkSmoke('pointerEvent', function(){ return new PointerEvent('pointerdown').type === 'pointerdown'; });
            checkSmoke('mutationObserver', function(){ return typeof new MutationObserver(function(){}).observe === 'function'; });
            checkSmoke('resizeObserver', function(){ return typeof new ResizeObserver(function(){}).observe === 'function'; });
            checkSmoke('intersectionObserver', function(){ return typeof new IntersectionObserver(function(){}).observe === 'function'; });
            checkSmoke('messageChannel', function(){ return !!new MessageChannel().port1; });
            checkSmoke('url', function(){ return new URL('https://example.com/path').href === 'https://example.com/path'; });
            checkSmoke('urlSearchParams', function(){ return new URL('https://example.com/path?q=test#x').searchParams.get('q') === 'test'; });
            checkSmoke('searchParams', function(){ return new URLSearchParams('a=1').get('a') === '1'; });
            checkSmoke('searchParamsIterator', function(){ return Array.from(new URLSearchParams('a=1&b=2'))[1][0] === 'b'; });
            var smokeBlob = new Blob(['ab', 'c'], { type: 'TEXT/PLAIN' });
            checkSmoke('blobSize', function(){ return smokeBlob.size === 3; });
            checkSmoke('blobType', function(){ return smokeBlob.type === 'text/plain'; });
            checkSmoke('blobArrayBuffer', function(){ return typeof smokeBlob.arrayBuffer === 'function'; });
            checkSmoke('blobObjectUrl', function(){
              var url = URL.createObjectURL(smokeBlob);
              return typeof url === 'string' && url.indexOf('blob:anyos/') === 0;
            });
            checkSmoke('blobRevokeObjectUrl', function(){ return URL.revokeObjectURL(URL.createObjectURL(smokeBlob)) === undefined; });
            smokeBlob.text().then(function(text){ globalThis.__blob_text = text; });
            checkSmoke('textEncoder', function(){ return typeof new TextEncoder().encode === 'function'; });
            checkSmoke('textDecoder', function(){ return typeof new TextDecoder().decode === 'function'; });
            checkSmoke('abortController', function(){ return !!new AbortController().signal; });
            checkSmoke('abortSignal', function(){ return typeof AbortSignal.abort === 'function' && AbortSignal.abort().aborted === true; });
            checkSmoke('domParser', function(){ return typeof new DOMParser().parseFromString === 'function'; });
            checkSmoke('xhr', function(){ return typeof new XMLHttpRequest().open === 'function'; });
            checkSmoke('headers', function(){ return new Headers({ Foo: 'Bar' }).get('foo') === 'Bar'; });
            checkSmoke('image', function(){ return typeof new Image().addEventListener === 'function'; });
            checkSmoke('formData', function(){ return typeof new FormData().append === 'function'; });
            checkSmoke('nodeList', function(){ return typeof NodeList === 'function' && !!NodeList.prototype; });
            checkSmoke('htmlCollection', function(){ return typeof HTMLCollection === 'function' && !!HTMLCollection.prototype; });
            globalThis.__ctor_smoke_ok = smokeOk;
            globalThis.__ctor_smoke_count = smokeCount;
            globalThis.__ctor_smoke_failures = smokeFailures;
            globalThis.__ws_ctor_ok = new WebSocket('wss://example.com/socket').url === 'wss://example.com/socket';
        "#;

    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__ctor_smoke_ok"),
            JsValue::Bool(true)
        ),
        "constructor smoke test failed: {}",
        runtime
            .engine
            .vm()
            .get_global("__ctor_smoke_failures")
            .to_js_string()
    );
    runtime.run_microtask_checkpoint(&dom);
    assert_eq!(
        runtime.engine.vm().get_global("__blob_text").to_js_string(),
        "abc"
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__ws_ctor_ok"),
            JsValue::Bool(true)
        ),
        "websocket constructor smoke test failed"
    );
    assert_eq!(runtime.take_socket_connects().len(), 1);
}

#[test]
fn browser_window_properties_are_global_names() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            window.google = { marker: 42 };
            globalThis.__window_to_global_ok = google.marker === 42;
            bareAssignmentFromScript = 'visible-on-window';
            globalThis.__global_to_window_ok = window.bareAssignmentFromScript === 'visible-on-window';
        "#;

    runtime.execute_script_sources(&dom, "https://www.google.de/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__window_to_global_ok"),
            JsValue::Bool(true)
        ),
        "window property was not readable as a global name"
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__global_to_window_ok"),
            JsValue::Bool(true)
        ),
        "global assignment was not mirrored to window"
    );
}

#[test]
fn xhr_and_fetch_share_the_navigation_origin() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let base = "https://example.test/a/page.html#home";
    runtime.set_same_origin_get(base, |url| {
        assert_eq!(url, "https://example.test/data.json");
        Some((200, br#"{"ok":true}"#.to_vec()))
    });
    runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const xhr = new XMLHttpRequest();
            xhr.open("GET", "../data.json");
            xhr.send();
            window.xhrOK = xhr.status === 200 && JSON.parse(xhr.responseText).ok;
            fetch(" /data.json ").then(r => r.json()).then(data => window.fetchOK = data.ok);
            window.rejected = 0;
            for (const address of ["https://another.test/", "http://example.test/",
                                    "https://example.test:444/", "https://user@example.test/"]) {
                fetch(address).catch(() => { window.rejected++; });
            }
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    assert!(win.get_property("xhrOK").to_boolean());
    assert!(win.get_property("fetchOK").to_boolean());
    assert_eq!(win.get_property("rejected").to_number(), 4.);
    assert!(runtime.pending_http_requests.is_empty());
    runtime.reset();
    assert!(runtime.http_get.is_none());
}

#[test]
fn default_get_cache_respects_fetch_and_xhr_bypasses() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let base = "https://example.test/a/page.html";
    runtime.set_same_origin_get(base, |_| Some((200, b"network".to_vec())));
    runtime.set_cacheable_same_origin_get(|_| Some((200, b"cache".to_vec())));
    runtime.execute_script_sources(&dom, base, &[String::from(r#"
            const x = new XMLHttpRequest();
            x.open("GET", "data");
            x.setRequestHeader("Cache-Control", "no-cache");
            x.send();
            window.custom = x.responseText;
            x.open("GET", "data");
            x.send();
            window.plain = x.responseText;
            fetch("data").then(r => r.text()).then(t => window.normal = t);
            fetch("data", {cache:"no-store"}).then(r => r.text()).then(t => window.nostore = t);
            fetch("data", {headers:{"Pragma":"no-cache"}}).then(r => r.text()).then(t => window.pragma = t);
            fetch(new Request("data", {cache:"reload"})).then(r => r.text()).then(t => window.reloadResult = t);
            fetch("https://other.test/").catch(() => window.blocked = true);
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    for key in ["custom", "nostore", "pragma", "reloadResult"] {
        assert_eq!(win.get_property(key).to_js_string(), "network", "{}", key);
    }
    for key in ["plain", "normal"] {
        assert_eq!(win.get_property(key).to_js_string(), "cache", "{}", key);
    }
    assert!(win.get_property("blocked").to_boolean());
}

#[test]
fn fetch_returns_internal_promise_when_page_wraps_promise_resolve() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            Promise.resolve = function(value) { return value; };
            var p = fetch('/gen_204');
            globalThis.__fetch_thenable_ok = typeof p.then === 'function';
            globalThis.__fetch_rejection_seen = false;
            p.then(
              function() { globalThis.__fetch_rejection_seen = 'unexpected'; },
              function() { globalThis.__fetch_rejection_seen = true; }
            );
        "#;

    runtime.execute_script_sources(&dom, "https://www.google.de/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__fetch_thenable_ok"),
            JsValue::Bool(true)
        ),
        "fetch did not return a thenable"
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__fetch_rejection_seen"),
            JsValue::Bool(true)
        ),
        "fetch rejection callback did not run"
    );
}

#[test]
fn btoa_encodes_binary_string_code_units() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            globalThis.__btoa_ascii = btoa(String.fromCharCode(0x8a, 0xb6, 0xba));
            globalThis.__btoa_roundtrip =
                btoa(atob('ira6')) === 'ira6';
        "#;

    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert_eq!(
        runtime
            .engine
            .vm()
            .get_global("__btoa_ascii")
            .to_js_string(),
        "ira6"
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__btoa_roundtrip"),
            JsValue::Bool(true)
        ),
        "atob/btoa did not preserve binary string bytes"
    );
}

#[test]
fn browser_global_functions_are_window_properties() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            globalThis.__global_parse_float_ok = window.parseFloat('12.5px') === 12.5;
            globalThis.__global_parse_int_ok = globalThis.parseInt('10', 10) === 10;
            globalThis.__global_is_finite_ok = window.isFinite(4) === true;
            globalThis.__global_is_nan_ok = window.isNaN(NaN) === true;
            globalThis.__global_eval_type_ok = typeof window.eval === 'function';
            globalThis.__global_eval_ok = window.eval('1 + 2') === 3;
            globalThis.__global_uri_ok =
                window.decodeURIComponent(encodeURIComponent('ä')) === 'ä';
            globalThis.__global_function_window_ok =
                globalThis.__global_parse_float_ok &&
                globalThis.__global_parse_int_ok &&
                globalThis.__global_is_finite_ok &&
                globalThis.__global_is_nan_ok &&
                globalThis.__global_eval_type_ok &&
                globalThis.__global_eval_ok &&
                globalThis.__global_uri_ok;
        "#;

    runtime.execute_script_sources(&dom, "https://example.com/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert!(
        matches!(
            runtime
                .engine
                .vm()
                .get_global("__global_function_window_ok"),
            JsValue::Bool(true)
        ),
        "browser global functions were not visible through window/globalThis"
    );
}

#[test]
fn pair_lists_share_their_methods_and_plain_objects_have_none() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const out = [];
            out.push(["keys", "values", "entries"].filter(name => name in {}).length);
            const {keys} = {}; out.push(typeof keys);
            for (const C of [URLSearchParams, Headers, FormData]) {
                const list = new C(); list.append("b", "1"); list.append("a", "2");
                const seen = []; list.forEach((v, k, l) => seen.push(k + v + (l === list)));
                out.push([C.name, list instanceof C, list.append === C.prototype.append, Object.keys(list).length,
                    [...list].join("/"), [...list.keys()].join(""), [...C.prototype.values.call(list)].join(""),
                    seen.join(","), String(list).slice(0, 16)].join(" "));
            }
            out.push(new Headers([["x-a", "1"], ["X-A", "2"]]).get("x-a"), new URL("https://a.b/?q=1").searchParams.get("q"));
            globalThis.report = out.join("|");
        "#)]);
    assert_eq!(runtime.engine.vm().get_global("report").to_js_string(),
        "0|undefined|URLSearchParams true true 0 b,1/a,2 ba 12 b1true,a2true b=1&a=2\
             |Headers true true 0 a,2/b,1 ab 21 a2true,b1true [object Headers]\
             |FormData true true 0 b,1/a,2 ba 12 b1true,a2true [object FormData|1, 2|1");
}

#[test]
fn formdata_iterators_preserve_order_and_observe_new_entries() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const form = new FormData();
            form.append("a", "1"); form.append("b", "2"); form.append("a", "3");
            const it = form.entries(), first = it.next().value;
            first[0] = "changed";
            form.append("c", "4");
            let values = [];
            for (const pair of it) values.push(pair.join(""));
            const names = Array.from(form.keys()).join("");
            const all = Array.from(form.values()).join("");
            form.set("a", "5");
            let last = [];
            for (const pair of form) last.push(pair.join(""));
            form.append("d", "6");
            let invalid = false;
            try { it.next.call({}); } catch (e) { invalid = e instanceof TypeError; }
            globalThis.observed = [names, all, values.join(""), last.join(""),
                it.next().done, form.entries === form[Symbol.iterator], invalid].join(":");
        "#;
    runtime.execute_script_sources(&dom, "https://example.test/", &[script.to_string()]);
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "abac:1234:b2a3c4:a5b2c4:true:true:true"
    );
}

#[test]
fn navigation_timing_entries_have_their_own_interface_chain() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            const nav = performance.getEntriesByType("navigation")[0];
            const mark = performance.mark("m");
            const measurement = performance.measure("elapsed", "m");
            const seq = [
                nav instanceof PerformanceNavigationTiming,
                nav instanceof PerformanceResourceTiming,
                nav instanceof PerformanceEntry,
                nav.constructor === PerformanceNavigationTiming,
                nav.initiatorType === "navigation",
                nav.name === document.URL,
                mark instanceof PerformanceEntry,
                measurement instanceof PerformanceEntry,
                !(mark instanceof PerformanceResourceTiming)
            ];
            try { new PerformanceNavigationTiming(); } catch (e) { seq.push(e instanceof TypeError); }
            globalThis.observed = seq.join(",");
        "#;
    runtime.execute_script_sources(&dom, "https://example.test/one", &[script.to_string()]);
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true,true,true,true,true,true,true,true,true,true"
    );
}

#[test]
fn performance_timeline_records_marks_and_measures() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    let script = r#"
            performance.mark('start');
            performance.mark('end');
            const measure = performance.measure('total', 'start', 'end');
            const marks = performance.getEntriesByName('start', 'mark');
            const measures = performance.getEntriesByType('measure');
            performance.clearMarks('start');
            globalThis.__performance_timeline_ok =
                marks.length === 1 &&
                measures.length === 1 &&
                measures[0].name === 'total' &&
                measure.entryType === 'measure' &&
                performance.getEntriesByName('start', 'mark').length === 0;
        "#;

    runtime.execute_script_sources(&dom, "https://browserbench.org/", &[script.to_string()]);

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert!(
        matches!(
            runtime.engine.vm().get_global("__performance_timeline_ok"),
            JsValue::Bool(true)
        ),
        "performance timeline API did not retain mark/measure entries"
    );
}

#[test]
fn class_name_property_assignment_updates_virtual_node_attribute() {
    let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const el = document.createElement('div');
                el.className = 'text-white bg-dark';
                el.textContent = 'CoreVM';
                document.getElementById('root').appendChild(el);
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    assert!(
        dom.nodes.iter().any(|node| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "class" && a.value == "text-white bg-dark")
            )
        }),
        "className assignment should become a real class attribute"
    );
}

#[test]
fn insert_before_null_appends_virtual_node_to_real_dom() {
    let mut dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const frame = document.createElement('iframe');
                frame.id = 'bench-frame';
                document.body.insertBefore(frame, null);
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    let body_id = dom.find_body().expect("body should exist");
    assert!(
        dom.nodes[body_id].children.iter().any(|&child_id| {
            matches!(
                &dom.nodes[child_id].node_type,
                crate::dom::NodeType::Element { tag: crate::dom::Tag::Iframe, attrs }
                    if attrs.iter().any(|a| a.name == "id" && a.value == "bench-frame")
            )
        }),
        "insertBefore(node, null) should append the virtual node into the real DOM"
    );
}

#[test]
fn progress_max_property_assignment_updates_real_dom_attribute() {
    let mut dom = html::parse(
        "<html><body><progress id=\"progress-completed\"></progress></body></html>",
    );
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://browserbench.org/Speedometer3.1/",
        &[String::from(
            r#"
                const progress = document.getElementById('progress-completed');
                progress.max = 580;
                progress.value = 290;
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    let progress_id = dom
        .nodes
        .iter()
        .enumerate()
        .find_map(|(idx, node)| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element {
                    tag: crate::dom::Tag::Progress,
                    ..
                }
            )
            .then_some(idx)
        })
        .expect("progress element should exist");

    assert_eq!(dom.attr(progress_id, "max"), Some("580"));
    assert_eq!(dom.attr(progress_id, "value"), Some("290"));
}

#[test]
fn moving_node_detaches_from_previous_js_parent() {
    let mut dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const a = document.createElement('section');
                const b = document.createElement('section');
                const frame = document.createElement('iframe');
                document.body.appendChild(a);
                document.body.appendChild(b);
                a.appendChild(frame);
                b.appendChild(frame);
                globalThis.__move_status = [
                    a.children.length,
                    a.firstChild === null,
                    frame.parentNode === b,
                    b.firstChild === frame,
                    b.children.length
                ].join('|');
                globalThis.__move_detached_old =
                    a.children.length === 0 &&
                    a.firstChild === null &&
                    frame.parentNode === b &&
                    b.firstChild === frame;
                frame.parentNode.removeChild(frame);
                globalThis.__move_removed_current =
                    b.children.length === 0 &&
                    b.firstChild === null &&
                    frame.parentNode === null;
                "#,
        )],
    );

    let window = runtime.engine.vm().get_global("window");
    assert!(
        matches!(
            window.get_property("__move_detached_old"),
            JsValue::Bool(true)
        ),
        "move status: {}",
        window.get_property("__move_status").to_js_string()
    );
    assert!(matches!(
        window.get_property("__move_removed_current"),
        JsValue::Bool(true)
    ));

    runtime.apply_mutations(&mut dom);
    let body_id = dom.find_body().expect("body should exist");
    let live_iframe_count = dom.nodes[body_id]
        .children
        .iter()
        .filter(|&&child_id| matches!(dom.tag(child_id), Some(crate::dom::Tag::Iframe)))
        .count();
    assert_eq!(
        live_iframe_count, 0,
        "moved iframe should not remain attached after current-parent removeChild"
    );
}

#[test]
fn revoked_image_url_cannot_replay_a_cached_load_on_a_new_node() {
    let mut dom = html::parse("<body><img><img></body>");
    let mut rt = JsRuntime::new();
    rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.uri = URL.createObjectURL(new Blob(["pixels"]));
            window.items = document.querySelectorAll("img");
            for (let i=0; i<items.length; ++i) {
                items[i].addEventListener("load", () => {});
                items[i].addEventListener("error", () => {});
            }
            items[0].src = uri;
        "#)]);
    rt.apply_mutations(&mut dom);
    rt.notify_images(&dom, |_| Some(true));
    assert_eq!(rt.image_outcomes.len(), 1);
    let first = *rt.image_outcomes.keys().next().unwrap();
    assert_eq!(rt.image_outcomes[&first].1, "load");
    rt.eval_with_dom("URL.revokeObjectURL(uri); items[1].src = uri", &dom);
    rt.apply_mutations(&mut dom);
    rt.notify_images(&dom, |_| Some(true));
    assert_eq!(rt.image_outcomes.len(), 2);
    for (&id, (_, event)) in &rt.image_outcomes {
        assert_eq!(*event, if id == first { "load" } else { "error" });
        assert_eq!(dom.image_url(id).is_some(), id == first);
        assert!(dom.attr(id, "src").unwrap().starts_with("blob:"));
    }
}

fn image_burst_with_timers(count: usize) -> (crate::dom::Dom, JsRuntime) {
    let dom = html::parse(&format!("<body>{}</body>", "<img src='item.png'>".repeat(12)));
    let mut rt = JsRuntime::new();
    rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = "";
            const items = document.querySelectorAll("img");
            for (let i=0; i<items.length; ++i) {
                items[i].addEventListener("load", () => window.trace += "i");
            }
        "#), format!("for (let i=0; i<{count}; ++i) setTimeout(() => window.trace += 't', 10);")]);
    rt.notify_images(&dom, |_| Some(true));
    (dom, rt)
}

#[cfg(feature = "host")]
#[test]
fn worker_shares_a_single_burst_budget_between_fetch_and_images() {
    // A burst also ends after 8 ms, which a busy computer can use up.
    let trace = (0..50).find_map(|_| {
        let (dom, mut rt) = image_burst_with_timers(1);
        let url = "https://example.test/";
        rt.set_script_transport(url, |_| Some(super::ScriptResponse {
            status: 204,
            ..Default::default()
        }));
        rt.set_xhr_worker(super::XhrJob::run);
        rt.execute_script_sources(&dom, url, &[String::from(
            "for (let i=0; i<5; ++i) fetch('/ok').then(() => window.trace += 'f');",
        )]);
        let fired = rt.tick_with_http_burst(&dom, 10, 4, 6);
        assert!(fired <= 10);
        (fired == 10).then(|| rt.eval_with_dom("trace", &dom).to_js_string())
    }).expect("a whole burst");
    assert_eq!(trace.matches('f').count(), 5);
    assert_eq!(trace.matches('i').count(), 4);
    assert!(trace.ends_with('t'));
}

#[cfg(feature = "host")]
#[test]
fn worker_batches_short_image_handlers_without_spending_timer_slots() {
    let (dom, mut rt) = image_burst_with_timers(4);
    assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 10);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiit");
    assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 4);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiitiiit");
    assert_eq!(rt.tick_with_http_burst(&dom, 10, 4, 6), 2);
}

#[cfg(feature = "host")]
#[test]
fn detached_worker_catches_up_late_timers_without_unbounded_work() {
    let dom = html::parse("<body></body>");
    let mut rt = JsRuntime::new();
    rt.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = "";
            for (let i=0; i<8; ++i) setInterval(()=>window.trace += "i", 100);
            setTimeout(()=>window.trace += "h", 3000);
            for (let i=0; i<12; ++i) setTimeout(()=>window.trace += "t", 3200);
        "#)]);
    // The worker is returning from a long task with stale intervals.
    assert_eq!(rt.tick_with_http_burst(&dom, 3400, 4, 6), 10);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiiiht");
    assert_eq!(rt.tick_with_budget(&dom, 1, 4), 4);
    assert_eq!(rt.tick_with_http_burst(&dom, 0, 4, 6), 7);
    // No acceleration for newly due intervals.
    assert_eq!(rt.tick_with_http_burst(&dom, 100, 4, 6), 4);
}

#[test]
fn due_timers_progress_during_an_image_completion_burst() {
    let (dom, mut rt) = image_burst_with_timers(1);
    assert_eq!(rt.image_events.len(), 12);
    assert_eq!(rt.tick_with_budget(&dom, 5, 4), 4);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiii");
    assert_eq!(rt.tick_with_budget(&dom, 5, 4), 4);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiit");
    rt.tick(&dom, 16);
    assert_eq!(rt.eval_with_dom("trace", &dom).to_js_string(), "iiiiiiitiiiii");
}

#[test]
fn timer_mutations_keep_virtual_node_identity_after_initial_insert() {
    let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const el = document.createElement('div');
                el.className = 'before';
                document.getElementById('root').appendChild(el);
                setTimeout(() => {
                    el.setAttribute('class', 'after');
                    el.textContent = 'updated';
                }, 1);
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    assert_eq!(runtime.tick(&dom, 1), 1);
    runtime.apply_mutations(&mut dom);

    assert!(
        dom.nodes.iter().any(|node| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "class" && a.value == "after")
            )
        }),
        "timer mutation should resolve the original virtual element to its real DOM node"
    );
    assert!(
        dom.nodes.iter().enumerate().any(|(idx, node)| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "class" && a.value == "after")
                        && dom.text_content(idx) == "updated"
            )
        }),
        "timer textContent mutation should update the inserted element"
    );
}

#[test]
fn set_immediate_runs_as_zero_delay_macrotask_with_args() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                globalThis.__immediate_value = 'pending';
                setImmediate((a, b) => {
                    globalThis.__immediate_value = a + ':' + b;
                }, 'core', 'vm');
                "#,
        )],
    );

    assert_eq!(runtime.tick(&dom, 0), 1);
    assert!(matches!(
        runtime.engine.vm().get_global("__immediate_value"),
        JsValue::String(ref s) if s == "core:vm"
    ));
}

#[test]
fn prefers_reduced_motion_reports_no_preference() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                globalThis.__reduced_motion_bool = matchMedia('(prefers-reduced-motion)').matches;
                globalThis.__reduced_motion_reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
                globalThis.__reduced_motion_none = matchMedia('(prefers-reduced-motion: no-preference)').matches;
                "#,
        )],
    );

    assert!(matches!(
        runtime.engine.vm().get_global("__reduced_motion_bool"),
        JsValue::Bool(false)
    ));
    assert!(matches!(
        runtime.engine.vm().get_global("__reduced_motion_reduce"),
        JsValue::Bool(false)
    ));
    assert!(matches!(
        runtime.engine.vm().get_global("__reduced_motion_none"),
        JsValue::Bool(true)
    ));
}

#[test]
fn request_animation_frame_can_drive_style_frames() {
    let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const el = document.createElement('div');
                el.style.opacity = '0';
                document.getElementById('root').appendChild(el);
                let frames = 0;
                function step() {
                    frames++;
                    el.style.opacity = frames >= 2 ? '1' : '0.5';
                    if (frames < 2) requestAnimationFrame(step);
                }
                requestAnimationFrame(step);
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    assert_eq!(runtime.tick(&dom, 16), 1);
    runtime.apply_mutations(&mut dom);
    assert!(runtime.timers.len() >= 1);
    assert_eq!(runtime.tick(&dom, 16), 1);
    runtime.apply_mutations(&mut dom);

    assert!(dom.nodes.iter().any(|node| {
        matches!(
            &node.node_type,
            crate::dom::NodeType::Element { attrs, .. }
                if attrs.iter().any(|a| a.name == "style" && a.value.contains("opacity: 1"))
        )
    }));
}

#[test]
fn object_assign_class_name_updates_virtual_node_attribute() {
    let mut dom = html::parse("<html><body><div id=\"root\"></div></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const el = document.createElement('div');
                Object.assign(el, { className: 'relative mx-auto max-w-7xl px-6' });
                document.getElementById('root').appendChild(el);
                "#,
        )],
    );
    runtime.apply_mutations(&mut dom);

    assert!(
        dom.nodes.iter().any(|node| {
            matches!(
                &node.node_type,
                crate::dom::NodeType::Element { attrs, .. }
                    if attrs.iter().any(|a| a.name == "class" && a.value == "relative mx-auto max-w-7xl px-6")
            )
        }),
        "Object.assign should route className writes through the DOM property hook"
    );
}

#[test]
fn lazy_collections_share_identity_and_discard_replaced_wrappers() {
    let mut dom = html::parse("<html><body><main><b>a</b>text<i>b</i></main></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const main = document.querySelector("main");
               const held = main.firstChild;
               window.shared = held === main.children[0] &&
                   held === document.querySelector("b") &&
                   main.childNodes.length === 3 && main.children.length === 2 &&
                   held.nextElementSibling === main.lastElementChild &&
                   main.childNodes[1].previousSibling === held;
               held.custom = "kept";
               main.innerHTML = "<u>new</u>";"#,
    )]);
    assert!(runtime.engine.vm().get_global("window").get_property("shared").to_boolean());
    let old = super::selector::find_first(&dom, "main > i").unwrap();
    runtime.apply_mutations(&mut dom);
    assert!(!runtime.element_wrappers.contains_key(&(old as i64)));
    assert!(runtime.eval_with_dom(
        "held.custom === 'kept' && held.parentNode === null && main.firstChild.tagName === 'U'",
        &dom
    ).to_boolean());
}

#[test]
fn window_inherits_event_target_and_dispatches_without_document() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(r#"
                const seq = [window instanceof Window, window instanceof EventTarget];
                EventTarget.prototype.emitLocal = EventTarget.prototype.dispatchEvent;
                Window.prototype.signal = function() { return this.emitLocal(new Event("ping")); };
                document.addEventListener("ping", () => seq.push("wrong"));
                window.addEventListener("ping", function(e) {
                    seq.push(this === window && e.target === window && e.currentTarget === window);
                });
                seq.push(window.signal(), window.dispatchEvent(new Event("ping")));
                globalThis.observed = seq.join(",");
            "#)],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true,true,true,true,true,true"
    );
}

#[test]
fn event_target_instrumentation_includes_existing_and_new_nodes() {
    let dom = html::parse("<html><body><input></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const field = document.querySelector("input");
                const install = EventTarget.prototype.addEventListener;
                let calls = "";
                EventTarget.prototype.addEventListener = function(name, fn) {
                    calls += this.tagName;
                    return install.call(this, name, fn);
                };
                field.addEventListener("input", () => { calls += "!"; });
                document.createElement("button").addEventListener("click", () => {});
                field.dispatchEvent(new Event("input"));
                globalThis.observed = calls;
                "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "INPUTBUTTON!"
    );
}

#[test]
fn inserted_classic_scripts_run_synchronously_once_and_restore_current_script() {
    let dom = html::parse("<html><head><script></script></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                window.log = "";
                const previous = document.currentScript;
                const js = document.createElement('script');
                js.textContent = "window.log += document.currentScript === js ? '1' : '0';";
                const detached = document.createElement("div");
                detached.appendChild(js);
                window.log += "A";
                document.head.appendChild(js);
                window.log += "B";
                document.head.appendChild(js);
                const second = document.createElement("script");
                second.text = "window.log += '2';";
                document.head.insertBefore(second, js);
                const data = document.createElement("script");
                data.type = "application/json";
                data.text = "window.log += 'bad';";
                document.head.appendChild(data);
                const remote = document.createElement("script");
                remote.src = "/separate.js"; remote.text = "window.log += 'bad';";
                document.head.appendChild(remote);
                window.log += document.currentScript === previous ? "C" : "D";
            "#,
        )],
    );
    let win = runtime.engine.vm().get_global("window");
    assert_eq!(win.get_property("log").to_js_string(), "A1B2C");
}

#[test]
fn crypto_fills_only_integer_view_and_formats_version_four_uuids() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const bytes = new Uint8Array(1028);
                const view = bytes.subarray(2, 1026);
                const same = crypto.getRandomValues(view) === view;
                let mixed = 0, rejected = 0;
                for(let i=2;i<1026;i++) mixed |= bytes[i];
                for(const invalid of [new Float32Array(2), new Uint8Array(65537), {}]) {
                    try {crypto.getRandomValues(invalid);} catch(e) { rejected++; }
                }
                const id = crypto.randomUUID();
                globalThis.observed = [crypto instanceof Crypto, same, bytes[0],bytes[1],
                    bytes[1026],bytes[1027], mixed>0, rejected, id.length,id[14],
                    "89ab".includes(id[19])].join("/");
            "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/0/0/0/0/true/3/36/4/true"
    );
}

#[test]
fn window_messages_have_event_ancestry_and_an_independent_payload() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const init = new MessageEvent('message', {data:7, origin:'https://example.test'});
            var valid = init instanceof Event && init instanceof MessageEvent && init.data===7 &&
                init.ports.length===0 && init.origin==='https://example.test';
            var received = false;
            window.addEventListener('message', function(e) {
                received = e instanceof MessageEvent && e.data===42 && e.target===window &&
                    e.source===window && this===window && e.ports!==init.ports;
            });
            window.postMessage(41, 'https://elsewhere.test');
            window.postMessage(42, '*');
            valid = valid && !received;
            try { postMessage(43, 'nowhere'); valid = false; } catch (e) { valid = valid && e.name === 'SyntaxError'; }
        "#)]);
    assert!(runtime.engine.vm().get_global("valid").to_boolean());
    runtime.tick(&dom, 1);
    assert!(runtime.engine.vm().get_global("received").to_boolean());
}

#[test]
fn message_ports_dispatch_in_order_after_start_and_stop_on_close() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const channel = new MessageChannel();
                const port = channel.port1;
                const post = MessagePort.prototype.postMessage;
                window.observed = [channel instanceof MessageChannel, port instanceof MessagePort,
                    port instanceof EventTarget, port.postMessage === post].join("/");
                const data = {n:1};
                post.call(channel.port2, data);
                data.n = 2;
                port.addEventListener("message", event => { if(event instanceof MessageEvent) window.observed += "+" + event.data.n; });
                port.onmessage = event => window.observed += "-" + event.data.n;
                channel.port2.postMessage(data);
                channel.port2.close();
                channel.port2.postMessage({n:3});
            "#,
        )],
    );
    let win = runtime.engine.vm().get_global("window");
    assert_eq!(
        win.get_property("observed").to_js_string(),
        "true/true/true/true"
    );
    runtime.tick(&dom, 16);
    assert_eq!(
        win.get_property("observed").to_js_string(),
        "true/true/true/true-1+1-2+2"
    );
}

#[test]
fn class_list_views_share_token_list_methods() {
    let dom = html::parse("<body class='first'></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const tokens = document.body.classList;
                const add = DOMTokenList.prototype.add;
                add.call(tokens, "second", "third");
                tokens.remove("second");
                globalThis.observed = [tokens instanceof DOMTokenList,
                    tokens.add === add, tokens.length, tokens.value,
                    tokens.contains("third"), Array.from(tokens).join(",")].join("/");
            "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/2/first third/true/first,third"
    );
}

#[test]
fn inline_and_computed_styles_share_css_declaration_methods() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"
                const node = document.body;
                const style = node.style;
                style.setProperty("background-color","red");
                const computed = getComputedStyle(node);
                const get = CSSStyleDeclaration.prototype.getPropertyValue;
                let locked = false;
                try { computed.removeProperty("color"); } catch (e) { locked = e.name === 'NoModificationAllowedError'; }
                globalThis.observed = [style instanceof CSSStyleDeclaration,
                    computed instanceof CSSStyleDeclaration,
                    style.getPropertyValue === get, computed.getPropertyValue === get,
                    get.call(style, "background-color"), get.call(computed, "display"),
                    style.removeProperty("background-color"), locked].join("/");
            "#,
    )]);
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/true/true/red/block/red/true"
    );
}

#[test]
fn plugin_lists_match_browser_capabilities_and_consent_is_page_owned() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                globalThis.observed = [navigator.plugins instanceof PluginArray,
                    navigator.plugins === navigator.plugins,
                    navigator.plugins.length, navigator.plugins.item(0) === null,
                    navigator.mimeTypes instanceof MimeTypeArray,
                    navigator.mimeTypes.namedItem("application/pdf") === null,
                    navigator.pdfViewerEnabled,
                    typeof window.__tcfapi, typeof window.__cmp, typeof window.__uspapi,
                    typeof window.__tcfapiLocator].join("/");
            "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/0/true/true/true/false/undefined/undefined/undefined/undefined"
    );
}

#[test]
fn window_reflect_preserves_constructor_dispatch_during_feature_detection() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const same = window.Reflect === Reflect;
            const reflect = globalThis.Reflect || (globalThis.Reflect = {});
            function Packet(version) { this.version = version; }
            const packet = reflect.construct(Packet, [7]);
            globalThis.observed = [same, packet instanceof Packet, packet.version].join('/');
        "#)]);
    assert_eq!(runtime.engine.vm().get_global("observed").to_js_string(), "true/true/7");
}

#[test]
fn navigator_does_not_advertise_unavailable_service_workers() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                globalThis.observed = "serviceWorker" in navigator
                    ? "registration" : typeof navigator.serviceWorker;
                "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "undefined"
    );
}

#[test]
fn navigator_interface_exposes_readonly_web_idl_attributes() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const get = Object.getOwnPropertyDescriptor(Navigator.prototype, "userAgent").get;
                let illegal = false;
                try { new Navigator(); } catch (e) { illegal = e instanceof TypeError; }
                globalThis.observed = [navigator instanceof Navigator,
                    Navigator === window.Navigator,
                    navigator.constructor === Navigator,
                    get.call(navigator) === navigator.userAgent,
                    typeof navigator.userAgent, navigator.languages[0] === navigator.language,
                    typeof Navigator.prototype.sendBeacon, illegal].join("/");
            "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/true/true/string/true/function/true"
    );
}

#[test]
fn xhr_exposes_event_target_chain_and_prototype_methods() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                const xhr = new XMLHttpRequest();
                const state = [];
                const open = XMLHttpRequest.prototype.open;
                XMLHttpRequest.prototype.open = function(method, url) {
                    state.push(method); return open.call(this, method, url);
                };
                xhr.addEventListener("readystatechange", e => state.push(e.target.readyState));
                xhr.upload.addEventListener("progress", e => state.push(e.type));
                xhr.upload.dispatchEvent(new Event("progress"));
                xhr.open("GET", "file");
                globalThis.observed = [xhr instanceof XMLHttpRequest,
                    XMLHttpRequest === window.XMLHttpRequest,
                    xhr instanceof XMLHttpRequestEventTarget, xhr instanceof EventTarget,
                    xhr.upload instanceof XMLHttpRequestUpload,
                    xhr.upload instanceof XMLHttpRequestEventTarget,
                    XMLHttpRequest.DONE, xhr.OPENED, state.join(",")].join("/");
            "#,
        )],
    );
    assert_eq!(
        runtime.engine.vm().get_global("observed").to_js_string(),
        "true/true/true/true/true/true/4/1/progress,GET,1"
    );
}

#[test]
fn once_is_consumed_before_nested_dispatch_and_does_not_replace_an_existing_listener() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const log=[],b=document.body;
            function first(){
                log.push("first");
                if (log.length===1) b.dispatchEvent(new Event("tick"));
            }
            function last(){log.push("last");}
            b.addEventListener("tick",first,{once:true});
            b.addEventListener("tick",last);
            b.addEventListener("tick",last,{once:true});
            b.dispatchEvent(new Event("tick"));
            b.dispatchEvent(new Event("tick"));
            globalThis.result=log.join(",");
            window.addEventListener("click",()=>log.push("window"),{once:true,capture:true});
            document.addEventListener("click",()=>log.push("document"),{once:true});
            b.addEventListener("click",()=>{ log.push("body");globalThis.order=log.join(","); });
        "#.into()]);
    assert_eq!(runtime.engine.vm().get_global("result").to_js_string(), "first,last,last,last");
    for _ in 0..2 {
        assert!(runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None));
    }
    assert_eq!(runtime.engine.vm().get_global("order").to_js_string(),
               "first,last,last,last,window,body,document,body");
}

#[test]
fn stopped_events_leave_unreached_once_listeners_and_readded_callbacks_for_later() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const log=[],b=document.body;
            function tick(){log.push('tick');}
            b.addEventListener("click", e => {
                log.push("stop");e.stopImmediatePropagation();
            }, {get once(){return true;}});
            b.addEventListener("click", () => {
                log.push("replace");
                b.removeEventListener("click",tick);
                b.addEventListener("click",tick,{once:true});
            },{once:true});
            b.addEventListener("click",tick);
            b.addEventListener("click",()=>globalThis.result=log.join(","));
        "#.into()]);
    for _ in 0..4 {
        runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None);
    }
    assert_eq!(runtime.engine.vm().get_global("result").to_js_string(), "stop,replace,tick");
}

#[test]
fn prevent_default_is_immediate_cancelable_and_local_to_the_event() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[r#"
            const e=document.createElement('button'),trace=[];
            e.addEventListener('test',x=>{
                const side=new Event('side',{cancelable:true});
                side.preventDefault();
                trace.push(side.defaultPrevented,x.defaultPrevented);
                x.preventDefault();
                trace.push(x.defaultPrevented);
            });
            for (const cancelable of [false,true]) {
                const x=new Event('test',{cancelable});
                trace.push(e.dispatchEvent(x),x.defaultPrevented);
            }
            globalThis.result=trace.join(',');
            document.body.addEventListener('click',ev=>{
                const other = new Event('side',{cancelable:true});
                other.preventDefault();
                globalThis.canceled=ev.defaultPrevented;
            });
        "#.into()]);
    assert_eq!(runtime.engine.vm().get_global("result").to_js_string(),
               "true,false,false,true,false,true,false,true,false,true");
    assert!(runtime.dispatch_event(&dom, dom.find_body().unwrap(), "click", &super::EventData::None));
    assert!(matches!(runtime.engine.vm().get_global("canceled"), JsValue::Bool(false)));
}

#[test]
fn script_clicks_on_created_buttons_are_untrusted_and_non_recursive() {
    let mut page = crate::WebView::new_headless(300, 180);
    page.set_html_no_js("<html><body></body></html>");
    page.execute_js(&[r#"
            const button=document.createElement("button"), trace=[];
            document.body.addEventListener("click", e=>trace.push("capture"),true);
            document.body.addEventListener("click", e=>trace.push("bubble"));
            let count=0;
            button.addEventListener("click",e=>{
                trace.push(e.target===button&&!e.isTrusted&&e.composed?"click":"bad");
                if(++count<4)button.click();
            });
            button.click();
            document.body.appendChild(button);
            button.click();
            button.disabled=true;
            button.click();
            button.disabled=false;
            button.click();
            button.setAttribute('disabled','');
            button.click();
        "#.into()]);
    page.execute_js(&["button.removeAttribute('disabled'); button.click(); console.log(trace.join(','))".into()]);
    assert_eq!(page.js_console().join(" "), "click,capture,click,bubble,capture,click,bubble,capture,click,bubble");
}

#[test]
fn element_click_dispatches_listener_and_respects_prevent_default() {
    let dom = html::parse(
        "<html><body><form id=\"f\"><button id=\"b\" name=\"go\" value=\"1\">Go</button></form></body></html>",
    );
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from(
            r#"
                let seen = 0;
                const b = document.getElementById('b');
                b.addEventListener('click', (event) => {
                    seen += 1;
                    event.preventDefault();
                });
                b.click();
                globalThis.__click_seen = seen;
                "#,
        )],
    );

    assert_eq!(
        runtime.engine.vm().get_global("__click_seen").to_number() as i32,
        1
    );
    assert!(
        !runtime
            .mutations
            .iter()
            .any(|m| matches!(m, super::DomMutation::FormSubmit { .. })),
        "preventDefault on a synthetic click must cancel the submit default action"
    );
}

#[test]
fn clicked_links_ask_for_files_even_outside_the_document() {
    let mut page = crate::WebView::new(400, 200);
    page.set_url("https://example.test/");
    page.set_html("<a id=l href=/file.bin download='x y.bin'><b id=b>File</b></a><a id=p href=/page>Page</a>");
    page.execute_js(&[r#"
            const a = document.createElement('a');
            a.href = URL.createObjectURL(new Blob(['a,b\n'], { type: 'text/csv' }));
            a.download = 'table.csv';
            a.click();
            URL.revokeObjectURL(a.href);
            document.getElementById('l').click();
            document.getElementById('p').click();
            console.log(a.getAttribute('download') + ' ' + document.getElementById('l').download);
        "#.into()]);
    assert_eq!(page.js_console().join(""), "table.csv x y.bin");
    let asked = page.take_pending_navigation_requests();
    let file = |name: &str, data: Option<&[u8]>| Some(super::Download { name: name.into(), data: data.map(Vec::from) });
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0].download, file("table.csv", Some(b"a,b\n")));
    assert_eq!((asked[1].url.as_str(), &asked[1].download), ("/file.bin", &file("x y.bin", None)));
    assert_eq!((asked[2].url.as_str(), &asked[2].download), ("/page", &None));
    let dom = page.dom().unwrap();
    let find = |id: &str| (0..dom.nodes.len()).find(|n| dom.attr(*n, "id") == Some(id)).unwrap();
    assert_eq!(page.link_download_for_node(find("b")), file("x y.bin", None));
    assert_eq!(page.link_download_for_node(find("p")), None);
}

#[test]
fn element_click_queues_default_form_submit() {
    let dom = html::parse(
        "<html><body><form id=\"f\"><button id=\"b\" name=\"go\" value=\"1\">Go</button></form></body></html>",
    );
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/",
        &[String::from("document.getElementById('b').click();")],
    );

    assert!(
        runtime
            .mutations
            .iter()
            .any(|m| matches!(m, super::DomMutation::FormSubmit { form_node_id } if dom.attr(*form_node_id, "id") == Some("b"))),
        "programmatic button.click() should perform the browser submit default action"
    );
}

#[test]
fn live_id_document_lookup_tracks_insert_remove_reorder_attributes() {
    let mut dom = html::parse("<body><main id='root'><p id='a'></p></main><template><span id='hidden'></span></template></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const lookup = id => document.getElementById(id);
            const root = lookup("root"), first = lookup("a");
            const el = document.createElement("span");
            el.id = "a";
            window.detached = lookup("a") === first && lookup("hidden") === null;
            root.insertBefore(el, first);
            window.inserted = lookup("a") === el;
            root.appendChild(el);
            window.reordered = lookup("a") === first;
            el.setAttribute("id", "special:name 123");
            window.literal = lookup("special:name 123") === el && el.id === "special:name 123";
            first.id = "x";
            window.renamed = lookup("x") === first && lookup("a") === null &&
                first.getAttribute("id") === "x" && first.hasAttribute("ID");
            first.remove();
            window.removed = lookup("x") === null;
            const frag = document.createDocumentFragment(), box = document.createElement("div");
            box.appendChild(el);
            frag.appendChild(box);
            window.nested = frag.getElementById("special:name 123") === el;
            window.moved = lookup("special:name 123") === null;
            root.appendChild(frag);
            window.reattached = lookup("special:name 123") === el;
            window.inherited = document.getElementById === Document.prototype.getElementById;
            setTimeout(() => {
                window.committed = lookup("special:name 123") === el;
                el.removeAttribute("id");
                window.cleared = lookup("special:name 123") === null &&
                    el.id === "" && !el.hasAttribute("id") && el.getAttribute("id") === null;
            }, 0);
        "#)]);
    runtime.apply_mutations(&mut dom);
    runtime.tick(&dom, 16);
    let win = runtime.engine.vm().get_global("window");
    let checks = ["detached", "inserted", "reordered", "literal", "renamed", "removed", "nested",
        "moved", "reattached", "inherited", "committed", "cleared"];
    let failures: Vec<_> = checks.iter().filter(|key| !win.get_property(key).to_boolean()).collect();
    assert!(failures.is_empty(), "failed checks: {failures:?}");
}

#[test]
fn document_queries_handle_sparse_virtual_ids_and_interleaved_text() {
    let mut dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    // Exercise the reserved -9999 wrapper sentinel without building a huge document.
    runtime.next_virtual_id = -9996;
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const holder = document.createElement("section");
            document.body.appendChild(holder);
            for (let i=0; i<24; i++) holder.appendChild(document.createTextNode("t"));
            const target = document.createElement("button");
            target.id = "end";
            holder.appendChild(target);
            window.found = document.getElementById("end") === target;
        "#)]);
    assert!(runtime.engine.vm().get_global("window").get_property("found").to_boolean());
    runtime.apply_mutations(&mut dom);
    assert!(super::selector::find_first(&dom, "section > button#end").is_some());
}

/// Every search by ID is compared with a walk through the tree.
#[test]
fn ids_are_found_while_nodes_are_on_the_move() {
    let mut dom = html::parse("<body><div id=a><p id=b><i id=c></i></p></div><template id=t><b id=d></b></template><ul id=e></ul></body>");
    let mut runtime = JsRuntime::new();
    let script = String::from(r#"
            var seed = window.seed || 7;
            const rnd = n => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
            window.pool = window.pool || [..."abcet"].map(id => document.getElementById(id));
            for (let step = 0; step < 150; step++) {
                const node = pool[rnd(pool.length)], other = pool[rnd(pool.length)];
                try {
                    switch (rnd(9)) {
                        case 0: { const made = document.createElement(rnd(9) ? "div" : "template"); made.id = "n" + rnd(12); pool.push(made); break; }
                        case 1: case 2: node.appendChild(other); break;
                        case 3: node.insertBefore(other, node.firstChild); break;
                        case 4: other.remove(); break;
                        case 5: if (!rnd(4)) node.innerHTML = `<i id=n${rnd(12)}></i>`; break;
                        case 6: if (!rnd(4)) node.replaceWith(other); break;
                        case 7: if (!rnd(6)) node.replaceChildren(); break;
                        case 8: { const part = document.createDocumentFragment(); part.append(other); document.body.append(part); }
                    }
                } catch (e) {}
                for (const id of ["a", "b", "c", "d", "e", "t", "n" + rnd(12)]) window.hits = (window.hits || 0) + !!document.getElementById(id);
            }
            window.seed = seed;
        "#);
    for _ in 0..12 {
        runtime.execute_script_sources(&dom, "https://example.test/", &[script.clone()]);
        runtime.apply_mutations(&mut dom);
    }
    let hits = runtime.engine.vm().get_global("window").get_property("hits").to_number();
    assert!(hits > 1000.0, "{hits}");
}

#[test]
fn document_queries_share_prototypes_and_observe_pending_changes() {
    let dom = html::parse("<body><div class='one two'></div><template><i id='child'></i></template></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const old = document.querySelector(".one");
            const node = document.createElement("section");
            node.id = "pending";
            node.className = "two one three";
            node.setAttribute("name", "form-field");
            document.body.insertBefore(node, old);
            const pair = document.getElementsByClassName("  one\ttwo ");
            window.classes = pair.length === 2 && pair[0] === node && pair[1] === old;
            old.className = "three";
            window.changed = document.querySelectorAll(".one").length === 1 &&
                document.getElementsByClassName("one two").length === 1 &&
                document.getElementsByClassName("  ").length === 0;
            window.selectors = document.querySelector('#pending') === node &&
                document.querySelector(".three") === node && document.querySelector("section") === node;
            window.collections = document.getElementsByName("form-field")[0] === node &&
                document.getElementsByTagName("SECTION")[0] === node;
            window.methods = ["getElementsByClassName", "querySelector", "querySelectorAll",
                "getElementsByTagName", "createElement", "createTextNode"].every(
                k => document[k] === Document.prototype[k] && !document.hasOwnProperty(k));
            const fragment = document.querySelector("template").content;
            window.scope = fragment.getElementById("pending") === null &&
                fragment.getElementById("child").tagName === "I";
            const shadow = node.attachShadow({mode: "open"});
            const inner = document.createElement("span");
            inner.id = "special:1 #2";
            shadow.appendChild(inner);
            window.isolated = shadow.getElementById(inner.id) === inner &&
                document.getElementById(inner.id) === null;
            document.body.textContent = "";
            window.emptied = document.querySelector(".three") === null;
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    for key in ["classes", "changed", "selectors", "collections", "methods", "scope", "isolated", "emptied"] {
        assert!(win.get_property(key).to_boolean(), "{key}");
    }
}

#[test]
fn component_metadata_does_not_replace_dynamic_classes() {
    let mut dom = html::parse("<body><div class='container'></div></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const node = document.querySelector(".container");
            node.classList.add("ready", "paused");
            node.__reactProps$test = {className:"container"};
        "#)]);
    runtime.apply_mutations(&mut dom);
    assert!(super::selector::find_first(&dom, "div.container.ready.paused").is_some());
}

#[test]
fn class_list_tracks_attribute_writes_across_dom_commits() {
    let mut dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const field = document.createElement("input");
               const tokens = field.classList;
               field.setAttribute("class", "base");
               tokens.add("first", "second");
               window.initial = field.className === "base first second";
               document.body.appendChild(field);
               setTimeout(() => {
                   field.className = "updated";
                   tokens.add("active");
                   window.current = tokens === field.classList &&
                       field.getAttribute("class") === "updated active";
                   field.removeAttribute("class");
                   window.empty = !field.hasAttribute("class") && !tokens.contains("active");
                   tokens.add("last");
               }, 0);"#,
    )]);
    runtime.apply_mutations(&mut dom);
    assert!(super::selector::find_first(&dom, "input.base.second").is_some());
    runtime.tick(&dom, 16);
    runtime.apply_mutations(&mut dom);
    let win = runtime.engine.vm().get_global("window");
    for key in ["initial", "current", "empty"] {
        assert!(win.get_property(key).to_boolean(), "{key}");
    }
    assert!(super::selector::find_first(&dom, "input.last").is_some());
}

#[test]
fn observing_custom_element_receives_one_removal_with_the_previous_value() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            window.trace = '';
            class Entry extends HTMLElement {
                static get observedAttributes() { return ['title']; }
                attributeChangedCallback(name, old, value) {
                    window.trace += old + ':' + value + ';';
                }
            }
            customElements.define('test-entry', Entry);
            const item = document.createElement('test-entry');
            document.body.appendChild(item);
            item.setAttribute('title','ready');
            item.toggleAttribute('title',true);
            item.toggleAttribute('title',false);
            item.removeAttribute('title');
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    assert_eq!(win.get_property("trace").to_js_string(), "null:ready;ready:null;");
}

#[test]
fn text_content_descriptor_outlives_the_invoking_property_name() {
    let dom = html::parse("<main></main>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const pair = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent');
            const host = document.createElement('test-box');
            host.appendChild(document.createTextNode('first'));
            window.trace = String(pair.get.call(host));
            pair.set.call(host, 'next');
            window.trace += ':' + host.textContent;
            const wrapper = {};
            Object.defineProperty(wrapper, 'text', {get: () => pair.get.call(host)});
            window.trace += ':' + wrapper.text;
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    assert_eq!(win.get_property("trace").to_js_string(), "first:next:next");
}

#[test]
fn content_attribute_reads_and_toggles_see_pending_writes() {
    let dom = html::parse("<p data-state='old'>text</p>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            function check(el) {
                el.setAttribute('data-state', 'ready');
                if (!el.hasAttribute('data-state') || el.getAttribute('data-state') !== 'ready') return 'missing';
                if (!el.toggleAttribute('data-state',true) || el.getAttribute('data-state') !== 'ready') return 'lost';
                if (el.toggleAttribute('data-state') || el.hasAttribute('data-state')) return 'retained';
                if (el.toggleAttribute('data-state',false)) return 'forced';
                if (!el.toggleAttribute('data-state') || el.getAttribute('data-state') !== '') return 'absent';
                el.removeAttribute('data-state');
                return el.getAttribute('data-state') === null ? 'ok' : 'stale';
            }
            window.result = check(document.querySelector('p')) + ':' + check(document.createElement('p'));
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    assert_eq!(win.get_property("result").to_js_string(), "ok:ok");
}

#[test]
fn attribute_lists_include_pending_changes_and_text_ranges_use_utf16() {
    let dom = html::parse("<body><p title='old'>a😀z</p></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const p = document.querySelector("p");
            p.setAttribute("title", "new");
            p.setAttribute("lang", "de");
            window.attrs = p.attributes.length === 2;
            p.removeAttributeNode(p.attributes[0]);
            window.removed = p.attributes.length === 1 && p.attributes[0].name === "lang";
            const text = p.firstChild;
            const selection = document.getSelection();
            selection.collapse(text, 3);
            selection.extend(text, 1);
            const range = selection.getRangeAt(0);
            window.rangeOK = selection === window.getSelection() && range.startOffset === 1 &&
                range.endOffset === 3 && selection.toString() === "😀";
        "#)]);
    let win = runtime.engine.vm().get_global("window");
    for key in ["attrs", "removed", "rangeOK"] {
        assert!(win.get_property(key).to_boolean(), "{key}");
    }
}

#[test]
fn element_queries_only_include_own_descendants() {
    let dom = html::parse("<main><span class='a b'></span><div><span class='b'></span></div></main><span class='a b'></span>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const main = document.querySelector("main");
               const detached = document.createElement("div");
               const child = document.createElement("span");
               detached.appendChild(child);
               window.scoped = detached.getElementsByTagName("*").length === 1 &&
                   detached.getElementsByTagName("span")[0] === child &&
                   main.getElementsByTagName("SPAN").length === 2 &&
                   main.getElementsByClassName("a b").length === 1 &&
                   main.querySelectorAll("div > span.b").length === 1;"#,
    )]);
    assert!(runtime.engine.vm().get_global("window").get_property("scoped").to_boolean());
}

#[test]
fn temporary_document_feature_detection_preserves_the_active_page() {
    let mut dom = html::parse("<body><main><input></main></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const separate = document.implementation.createHTMLDocument("Feature test");
               separate.body.innerHTML = "<form></form><form></form>";
               const div = separate.createElement("div");
               separate.head.appendChild(div);
               window.isolated = separate.title === "Feature test" &&
                   separate !== document && separate.defaultView === null &&
                   separate.body.childNodes.length === 2 &&
                   separate.body.firstChild.ownerDocument === separate &&
                   separate.head.lastChild === div &&
                   separate.querySelectorAll("form").length === 2 &&
                   document.querySelectorAll("form").length === 0;"#,
    )]);
    assert!(runtime.engine.vm().get_global("window").get_property("isolated").to_boolean());
    runtime.apply_mutations(&mut dom);
    assert!(super::selector::find_first(&dom, "main > input").is_some());
}

#[test]
fn html_parser_returns_an_inert_document_and_allows_node_adoption() {
    let mut dom = html::parse("<html><body><main></main></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const main = document.querySelector('main');
               const parsed = new DOMParser().parseFromString(
                  '<ul><li class="label">Hello</li></ul>', 'text/html');
               globalThis.separate = parsed !== document &&
                  parsed.querySelector('main') === null &&
                  parsed.querySelector('li').firstChild.data === 'Hello' &&
                  document.querySelector('li') === null;
               main.replaceChildren(...parsed.body.childNodes);"#,
    )]);
    assert!(runtime.engine.vm().get_global("window").get_property("separate").to_boolean());
    runtime.apply_mutations(&mut dom);
    let li = super::selector::find_first(&dom, "main > ul > li.label").unwrap();
    assert_eq!(dom.text_content(li), "Hello");
}

#[test]
fn native_click_exposes_composed_path_only_during_dispatch() {
    let dom = html::parse("<html><body><main><button>Open</button></main></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            var sequence = '', seen;
            const button = document.querySelector('button');
            window.addEventListener('click', e => {
                if(e instanceof MouseEvent && e.composedPath()[0]===button && e.eventPhase===1) sequence+='w';
            }, true);
            button.addEventListener('click', e => {
                if(e.composedPath()[1]===button.parentNode && e.eventPhase===2) sequence+='b';
            });
            document.addEventListener('click', e => {
                const path = e.composedPath();
                if(path[path.length-1]===window && path[path.length-2]===document &&
                   e.currentTarget===document && e.eventPhase===3) sequence+='d';
                seen=e;
            });
        "#)]);
    let id = super::selector::find_first(&dom, "button").unwrap();
    assert!(runtime.dispatch_event(&dom, id, "click", &super::EventData::None));
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        "if(seen && seen.currentTarget===null && !seen.composedPath().length) sequence+='.';"
    )]);
    assert_eq!(runtime.engine.vm().get_global("sequence").to_js_string(), "wbd.");
}

#[test]
fn keyboard_targets_focused_virtual_node_until_blur() {
    let mut dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const input = document.createElement("textarea");
               document.body.appendChild(input);
               input.addEventListener("focus", () => { window.focused = true; });
               input.addEventListener("keydown", e => {
                   window.pressed = e instanceof KeyboardEvent && e.target === input && document.activeElement === input &&
                       e.key === "h" && e.keyCode === 72;
                   input.blur();
                   e.preventDefault();
               });
               input.focus();"#,
    )]);
    runtime.apply_mutations(&mut dom);
    assert!(runtime.engine.get_global("window").get_property("focused").to_boolean());
    let target = runtime.keyboard_target(&dom).unwrap();
    assert_eq!(Some(target), super::selector::find_first(&dom, "textarea"));
    let key = super::EventData::Keyboard {
        key: String::from("h"), code: String::from("KeyH"),
        key_code: 72, which: 72, char_code: 0,
        ctrl_key: false, alt_key: false, shift_key: false, meta_key: false,
        repeat: false, is_composing: false,
    };
    assert!(!runtime.dispatch_event(&dom, target, "keydown", &key));
    assert!(runtime.engine.get_global("window").get_property("pressed").to_boolean());
    assert_eq!(runtime.keyboard_target(&dom), dom.find_body());
}

#[test]
fn move_and_remove_update_live_collections_before_commit() {
    let mut dom = html::parse("<html><body><main><i></i>text<b></b></main><div></div></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const main = document.querySelector("main");
               const div = document.querySelector("div");
               const nodes = main.childNodes, elems = main.children;
               const first = main.firstChild;
               main.insertBefore(first, first);
               window.unchanged = first === main.firstChild && nodes.length === 3;
               const end = document.createElement('span');
               div.appendChild(end);
               for (let i = 0; i < 6 && main.firstChild; i++) {
                   div.insertBefore(main.firstChild, end);
               }
               window.moved = nodes.length === 0 && elems.length === 0 &&
                   main.firstChild === null && main.lastChild === null &&
                   div.childNodes.length === 4 && div.children.length === 3 &&
                   first.parentNode === div && first.nextSibling.nodeType === 3 &&
                   first.nextElementSibling === div.children[1];
               first.remove();
               end.remove();
               window.removed = first.parentNode === null && first.nextSibling === null &&
                   div.childNodes.length === 2 && div.childElementCount === 1 &&
                   div.firstChild.previousSibling === null &&
                   div.lastChild.nextSibling === null && div.lastChild.previousElementSibling === null;"#,
    )]);
    for status in ["unchanged", "moved", "removed"] {
        assert!(runtime.engine.vm().get_global("window").get_property(status).to_boolean(), "{status}");
    }
    runtime.apply_mutations(&mut dom);
    let source = super::selector::find_first(&dom, "main").unwrap();
    let target = super::selector::find_first(&dom, "div").unwrap();
    assert!(dom.nodes[source].children.is_empty());
    assert_eq!(dom.nodes[target].children.len(), 2);
    assert_eq!(dom.text_content(target), "text");
}

#[test]
fn classic_script_types_must_match_a_full_javascript_essence() {
    let dom = html::parse(r#"<body>
            <script type=" Application/X-JavaScript " src="a.js"></script>
            <script type="text/javascript1.5" src="b.js"></script>
            <script type="text/javascript1.6" src="version.js"></script>
            <script type="text/javascript; charset=utf-8" src="parameter.js"></script>
            <script type="application/json" src="data.js"></script>
            <script type="text/plain" src="text.js"></script>
        </body>"#);
    let entries = JsRuntime::collect_script_entries(&dom);
    assert!(matches!(entries.as_slice(), [
        super::ScriptEntry::External { src: a, .. },
        super::ScriptEntry::External { src: b, .. },
    ] if a == "a.js" && b == "b.js"));
}

#[test]
fn legacy_classic_scripts_are_excluded_from_the_module_capable_loader() {
    let dom = html::parse(r#"<body>
            <script noModule="" defer src="old.js"></script>
            <script nomodule="false">throw Error()</script>
            <script id="active" src="main.js"></script>
            <script nomodule type="module">void 0</script>
        </body>"#);
    let entries = JsRuntime::collect_script_entries(&dom);
    assert!(matches!(entries.as_slice(), [
        super::ScriptEntry::External { src, mode: super::ScriptMode::Blocking },
        super::ScriptEntry::Inline { mode: super::ScriptMode::Module, .. }
    ] if src == "main.js"));
    let mut runtime = JsRuntime::new();
    runtime.execute_indexed_sources(
        &dom, "https://example.test/",
        &[String::from("window.active = document.currentScript === document.querySelector('#active');")],
        super::ScriptExecutionLimits::default(), &[Some(0)],
    );
    assert!(runtime.engine.vm().get_global("window").get_property("active").to_boolean());
}

#[test]
fn a_large_program_in_a_frame_runs_to_its_end() {
    let dom = html::parse("<body><script>1</script></body>");
    let mut runtime = JsRuntime::new();
    // More than the start of a consent notice of four megabytes takes.
    runtime.execute_indexed_sources(
        &dom, "https://example.test/",
        &[String::from("var n = 0; for (var i = 0; i < 20000000; i++) n += 1; window.done = n;")],
        super::ScriptExecutionLimits::for_child_document(1), &[Some(0)],
    );
    assert_eq!(runtime.engine.vm().get_global("window").get_property("done").to_number(), 20_000_000.0);
}

#[test]
fn script_no_module_is_a_reflected_boolean() {
    let dom = html::parse(r#"<body><script nomodule="false"></script></body>"#);
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(r#"
            const s = document.querySelector('script');
            window.present = s.noModule === true;
            s.noModule = false;
            window.removed = !s.hasAttribute('nomodule') && s.noModule === false;
            const d = document.createElement('script');
            window.detected = 'noModule' in d && d.noModule === false;
            d.noModule = true;
            window.added = d.getAttribute('nomodule') === '' && d.noModule;
        "#)]);
    let window = runtime.engine.vm().get_global("window");
    for key in ["present", "removed", "detected", "added"] {
        assert!(window.get_property(key).to_boolean(), "{key}");
    }
}

#[test]
fn scripts_keep_their_elements_when_the_page_changes() {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://example.test/");
    page.set_html_no_js("<head><script src=a.js></script></head><body><script defer src=b.js></script><script defer src=c.js></script></body>");
    let run = |page: &mut crate::WebView, slot, text: &str| {
        let mut state = page.take_js_execution_state().unwrap();
        state.execute_script_at(Some(slot), String::from(text));
        page.finish_js_execution_state(state);
    };
    run(&mut page, 0, "window.seen = []; var x = document.createElement('script'); x.text = 'void 0'; document.head.insertBefore(x, document.head.firstChild); document.currentScript.remove();");
    run(&mut page, 1, "seen.push(document.currentScript.getAttribute('src'))");
    run(&mut page, 2, "seen.push(document.currentScript.getAttribute('src'))");
    assert_eq!(page.js_runtime().eval("seen.join()").to_js_string(), "b.js,c.js");
}

#[test]
fn current_script_tracks_the_fetched_node_and_resets_after_execution() {
    let dom = html::parse(r#"<html><body>
            <script type="application/json">{}</script>
            <script src="first.js"></script><script async id="second" src="/second.js"></script>
            <script type="module">void 0</script></body></html>"#);
    let mut runtime = JsRuntime::new();
    runtime.execute_indexed_sources(
        &dom,
        "https://example.test/a/page",
        &[String::from("window.activeScript = document.currentScript; window.absSrc = document.currentScript.src; window.same = document.currentScript === document.querySelector('#second');"),
          String::from("window.isModule = document.currentScript === null")],
        super::ScriptExecutionLimits::default(), &[Some(2), Some(1)]);
    let window = runtime.engine.vm().get_global("window");
    assert_eq!(window.get_property("absSrc").to_js_string(), "https://example.test/second.js");
    assert!(window.get_property("same").to_boolean());
    assert!(window.get_property("isModule").to_boolean());
    assert!(runtime.eval_with_dom("document.currentScript === null", &dom).to_boolean());
}

#[test]
fn only_the_last_replacement_in_a_script_turn_is_visible() {
    let mut dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const title = document.createElement('span');
               title.appendChild(document.createTextNode('old'));
               title.textContent = 'new';
               const row = document.createElement('div');
               row.classList.add('line', 'active', 'old');
               row.classList.remove('old', 'missing');
               document.body.appendChild(row);
               row.replaceChildren(document.createTextNode('a'));
               row.replaceChildren(document.createTextNode('b'));
               row.replaceChildren(title);"#,
    )]);
    runtime.apply_mutations(&mut dom);
    let row = super::selector::find_first(&dom, "div.line.active").unwrap();
    assert_eq!(dom.text_content(row), "new");
    assert_eq!(dom.nodes[row].children.len(), 1);
    assert!(super::selector::find_first(&dom, "div.old").is_none());
}

#[test]
fn stylesheet_events_target_the_original_link_and_skip_obsolete_tasks() {
    let mut dom = html::parse("<html><head></head><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"var hits = '';
               const link = document.createElement('link');
               link.setAttribute('rel','stylesheet');
               link.setAttribute('href','theme.css');
               link.addEventListener('load', function(e) {
                   if (e.target === link && this === link && !e.bubbles) hits += 'L';
               });
               link.onerror = () => hits += 'E';
               document.head.appendChild(link);"#,
    )]);
    runtime.apply_mutations(&mut dom);
    let id = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::Link)).unwrap();
    runtime.queue_stylesheet_event(id, "old.css", true);
    runtime.queue_stylesheet_event(id, "theme.css", true);
    runtime.queue_stylesheet_event(id, "theme.css", false);
    assert_eq!(runtime.eval_with_dom("hits", &dom).to_js_string(), "");
    runtime.tick(&dom, 1);
    assert_eq!(runtime.eval_with_dom("hits", &dom).to_js_string(), "LE");
}

#[test]
fn discarded_document_releases_wrappers_and_unreachable_closures() {
    let dom = html::parse("<main></main>");
    for reset in [true, false] {
        let mut runtime = JsRuntime::new();
        runtime.own_document_realm();
        runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
            "const node = document.querySelector('main'); node.ref = node;",
        )]);
        let weak = |value| {
            let JsValue::Object(obj) = value else { panic!("expected an object") };
            alloc::rc::Rc::downgrade(&obj)
        };
        let node = weak(runtime.eval_with_dom("node", &dom));
        let orphan = weak(runtime.eval_with_dom(
            "(() => { const detached = {}; detached.render = () => detached; return detached; })()",
            &dom,
        ));
        assert!(node.upgrade().is_some() && orphan.upgrade().is_some());
        if reset {
            runtime.reset();
        } else {
            drop(runtime);
        }
        assert!(node.upgrade().is_none() && orphan.upgrade().is_none());
    }
}

#[test]
fn script_created_element_keeps_identity_and_events_after_commit() {
    let mut dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(&dom, "https://example.test/", &[String::from(
        r#"const field = document.createElement('input');
               field.id = 'new-entry';
               field.customData = {hits:0};
               field.addEventListener('keydown', function(ev) {
                  if (ev.target === field && ev.key === 'Enter') this.customData.hits++;
               });
               document.body.appendChild(field);"#,
    )]);
    runtime.apply_mutations(&mut dom);
    let result = runtime.eval_with_dom(
        r#"const again = document.querySelector('#new-entry');
               again.dispatchEvent(new KeyboardEvent('keydown', {key:'Enter'}));
               again === field && field.customData.hits === 1"#, &dom);
    assert!(result.to_boolean());
}

#[test]
fn router_fragment_replace_preserves_the_document() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/a/?q=1",
        &[String::from(
            r#"location.replace('https://example.test/a/?q=1#/active');
                    globalThis.__route = location.hash + ' ' + document.URL;"#,
        )],
    );
    let window = runtime.engine.vm().get_global("window");
    assert_eq!(window.get_property("__route").to_js_string(),
               "#/active https://example.test/a/?q=1#/active");
    assert!(runtime.pending_navigation_requests.is_empty());
}

#[test]
fn router_changes_dispatch_hashchange_after_the_script() {
    let dom = html::parse("<body></body>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://example.test/a/?q=1",
        &[String::from(
            r#"window.events = [];
                   window.onhashchange = e => window.events.push(e.newURL);
                   window.addEventListener("hashchange", e => window.events.push(e.oldURL));
                   location.hash = 'one';
                   location.hash = '#one';
                   location.href = '#two';
                   location.hash = '';
                   window.immediate = location.href + ':' + window.events.length;"#,
        )],
    );
    let window = runtime.engine.vm().get_global("window");
    assert_eq!(window.get_property("immediate").to_js_string(), "https://example.test/a/?q=1:0");
    assert_eq!(runtime.tick(&dom, 16), 3);
    assert_eq!(window.get_property("events").to_js_string(), concat!(
        "https://example.test/a/?q=1#one,https://example.test/a/?q=1,",
        "https://example.test/a/?q=1#two,https://example.test/a/?q=1#one,",
        "https://example.test/a/?q=1,https://example.test/a/?q=1#two"
    ));
    assert!(runtime.pending_navigation_requests.is_empty());
}

#[test]
fn iframe_src_assignment_fires_load_and_keeps_frame_context() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://browserbench.org/Speedometer3.1/",
        &[String::from(
            r#"
                const frame = document.createElement('iframe');
                globalThis.__iframe_loaded = 0;
                globalThis.__iframe_listener_loaded = 0;
                globalThis.__iframe_event_ok = false;
                globalThis.__iframe_setattr_loaded = 0;
                globalThis.__iframe_srcdoc_loaded = 0;
                frame.addEventListener('load', (event) => {
                    globalThis.__iframe_listener_loaded++;
                    globalThis.__iframe_event_ok =
                        event.type === 'load' &&
                        event.target === frame &&
                        event.currentTarget === frame;
                });
                frame.onload = () => {
                    globalThis.__iframe_loaded = 1;
                    globalThis.__iframe_context_ok =
                        frame.contentDocument !== document &&
                        frame.contentWindow !== window &&
                        frame.contentWindow.document === frame.contentDocument &&
                        typeof frame.contentDocument.querySelector === 'function' &&
                        frame.contentWindow.Array.from([1, 2]).length === 2 &&
                        new frame.contentWindow.Map().size === 0 && !Object.keys(frame.contentWindow).includes('Array') &&
                        typeof frame.contentWindow.fetch === 'function' && frame.contentWindow.globalThis === frame.contentWindow &&
                        typeof frame.contentWindow.requestAnimationFrame === 'function';
                    const doc = frame.contentDocument;
                    globalThis.__iframe_query_ok =
                        doc.querySelector('.new-todo') === null &&
                        doc.querySelectorAll('.new-todo').length === 0 &&
                        doc.getElementById('unknown') === null &&
                        typeof frame.contentWindow.startTest === 'undefined';
                    const child = frame.contentDocument.createElement('section');
                    child.setAttribute('id', 'inside-frame');
                    child.setAttribute('class', 'todo active');
                    child.appendChild(frame.contentDocument.createTextNode('ready'));
                    frame.contentDocument.body.appendChild(child);
                    globalThis.__iframe_query_ok = globalThis.__iframe_query_ok &&
                        doc.querySelector('body > section.todo') === child &&
                        doc.querySelectorAll('.todo').length === 1 &&
                        doc.getElementById('inside-frame') === child;
                    globalThis.__iframe_first_child_ok =
                        frame.contentDocument.body.firstChild === child;
                    globalThis.__iframe_parent_ok =
                        child.parentNode === frame.contentDocument.body;
                    globalThis.__iframe_attr_ok =
                        child.getAttribute('class') === 'todo active' &&
                        child.hasAttribute('id');
                    globalThis.__iframe_matches_ok = child.matches('.todo');
                    globalThis.__iframe_closest_ok =
                        child.closest('section') === child;
                    globalThis.__iframe_style_ok =
                        frame.contentWindow.getComputedStyle(child) === child.style;
                    globalThis.__iframe_fragment_ok =
                        frame.contentDocument.createDocumentFragment().nodeType === 11;
                    globalThis.__iframe_dom_ops_ok =
                        globalThis.__iframe_first_child_ok &&
                        globalThis.__iframe_parent_ok &&
                        globalThis.__iframe_attr_ok &&
                        globalThis.__iframe_matches_ok &&
                        globalThis.__iframe_closest_ok &&
                        globalThis.__iframe_style_ok &&
                        globalThis.__iframe_fragment_ok;
                };
                document.body.appendChild(frame);
                frame.src = 'about:blank#local';
                globalThis.__iframe_src = frame.src;

                const frame2 = document.createElement('iframe');
                frame2.addEventListener('load', () => {
                    globalThis.__iframe_setattr_loaded = 1;
                    globalThis.__iframe_setattr_src = frame2.src;
                });
                document.body.appendChild(frame2);
                frame2.setAttribute('src', 'about:blank#attribute');

                const frame3 = document.createElement('iframe');
                frame3.addEventListener('load', () => {
                    const paragraph = frame3.contentDocument.querySelector('p');
                    globalThis.__iframe_srcdoc_loaded =
                        paragraph && paragraph.firstChild.data === 'inline' ? 1 : 0;
                    globalThis.__iframe_srcdoc = frame3.srcdoc;
                });
                document.body.appendChild(frame3);
                frame3.srcdoc = '<p>inline</p>';
                "#,
        )],
    );

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    assert_eq!(runtime.tick(&dom, 0), 3);
    let window = runtime.engine.vm().get_global("window");
    assert_eq!(window.get_property("__iframe_loaded").to_number() as i32, 1);
    assert_eq!(
        window.get_property("__iframe_listener_loaded").to_number() as i32,
        // Once for the empty frame, once for its address.
        2
    );
    assert!(matches!(
        window.get_property("__iframe_event_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_context_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_query_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_first_child_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_parent_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_attr_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_matches_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_closest_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_style_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_fragment_ok"),
        JsValue::Bool(true)
    ));
    assert!(matches!(
        window.get_property("__iframe_dom_ops_ok"),
        JsValue::Bool(true)
    ));
    assert_eq!(
        window.get_property("__iframe_src").to_js_string(),
        "about:blank#local"
    );
    assert_eq!(
        window.get_property("__iframe_setattr_loaded").to_number() as i32,
        1
    );
    assert_eq!(
        window.get_property("__iframe_setattr_src").to_js_string(),
        "about:blank#attribute"
    );
    assert_eq!(
        window.get_property("__iframe_srcdoc_loaded").to_number() as i32,
        1
    );
    assert_eq!(
        window.get_property("__iframe_srcdoc").to_js_string(),
        "<p>inline</p>"
    );
}

#[test]
fn local_iframe_runner_dispatches_events_and_records_raf_callbacks() {
    let dom = html::parse("<html><body></body></html>");
    let mut runtime = JsRuntime::new();
    runtime.execute_script_sources(
        &dom,
        "https://browserbench.org/Speedometer3.1/",
        &[String::from(
            r#"
                const params = {
                    measurementMethod: 'raf',
                    viewport: { width: 800, height: 600 },
                    waitBeforeSync: 0,
                    warmupBeforeSync: 0
                };

                class BenchmarkTestStep {
                    constructor(name, run) {
                        this.name = name;
                        this.run = run;
                    }
                }

                class Page {
                    constructor(frame) {
                        this._frame = frame;
                    }
                    async waitForElement(selector) {
                        return new Promise((resolve) => {
                            const resolveIfReady = () => {
                                const element = this.querySelector(selector);
                                window.requestAnimationFrame(element ? () => resolve(element) : resolveIfReady);
                            };
                            resolveIfReady();
                        });
                    }
                    querySelector(selector) {
                        const element = this._frame.contentDocument.querySelector(selector);
                        return element === null ? null : this._wrapElement(element);
                    }
                    call(functionName) {
                        this._frame.contentWindow[functionName]();
                        return null;
                    }
                    callAsync(functionName) {
                        setTimeout(() => {
                            this._frame.contentWindow[functionName]();
                        }, 0);
                    }
                    callToGetElement(functionName) {
                        return this._wrapElement(this._frame.contentWindow[functionName]());
                    }
                    _wrapElement(element) {
                        return new PageElement(element);
                    }
                }

                class PageElement {
                    #node;
                    constructor(node) {
                        this.#node = node;
                    }
                    dispatchKeyEvent(type, keyCode, key, options) {
                        let eventOptions = { bubbles: true, cancelable: true, keyCode, which: keyCode, key };
                        if (options !== undefined)
                            eventOptions = Object.assign(eventOptions, options);
                        const event = new KeyboardEvent(type, eventOptions);
                        this.#node.dispatchEvent(event);
                    }
                    dispatchMouseEvent(type, offsetX, offsetY, options) {
                        const boundingRect = this.#node.getBoundingClientRect();
                        const clientX = offsetX + boundingRect.x;
                        const clientY = offsetY + boundingRect.y;
                        const contentWindow = this.#node.ownerDocument.defaultView;
                        const screenX = clientX + contentWindow.screenX;
                        const screenY = clientY + contentWindow.screenY;
                        let eventOptions = { bubbles: true, cancelable: true, clientX, clientY, screenX, screenY };
                        if (options !== undefined)
                            eventOptions = Object.assign(eventOptions, options);
                        const event = new contentWindow.MouseEvent(type, eventOptions);
                        this.#node.dispatchEvent(event);
                    }
                }

                class TestInvoker {
                    constructor(syncCallback, asyncCallback, reportCallback) {
                        this._syncCallback = syncCallback;
                        this._asyncCallback = asyncCallback;
                        this._reportCallback = reportCallback;
                    }
                }

                class RAFTestInvoker extends TestInvoker {
                    start() {
                        return new Promise((resolve) => {
                            requestAnimationFrame(() => this._syncCallback());
                            requestAnimationFrame(() => {
                                setTimeout(() => {
                                    this._asyncCallback();
                                    setTimeout(async () => {
                                        await this._reportCallback();
                                        resolve();
                                    }, 0);
                                }, 0);
                            });
                        });
                    }
                }

                class BenchmarkRunner {
                    constructor(suites, client) {
                        this._suites = suites;
                        this._client = client;
                        this._frame = null;
                        this._page = null;
                        this._metrics = null;
                        this._measuredValues = null;
                    }
                    async runMultipleIterations() {
                        try {
                            await this._runAllSuites();
                        } catch (error) {
                            globalThis.__speedometer_error = error && (error.message || String(error));
                            return;
                        }
                        if (this._client?.didFinishLastIteration)
                            await this._client.didFinishLastIteration(this._metrics);
                    }
                    async _runAllSuites() {
                        this._measuredValues = { tests: {}, total: 0, mean: NaN, geomean: NaN, score: NaN };
                        this._removeFrame();
                        await this._appendFrame();
                        this._page = new Page(this._frame);
                        for (const suite of this._suites)
                            await this._runSuite(suite);
                        await this._finishRunAllSuites();
                    }
                    async _appendFrame() {
                        const frame = document.createElement('iframe');
                        const style = frame.style;
                        style.width = `${params.viewport.width}px`;
                        style.height = `${params.viewport.height}px`;
                        style.border = '0px none';
                        frame.className = 'test-runner';
                        document.body.insertBefore(frame, document.body.firstChild);
                        this._frame = frame;
                        return frame;
                    }
                    _removeFrame() {
                        if (this._frame) {
                            this._frame.parentNode.removeChild(this._frame);
                            this._frame = null;
                            globalThis.__speedometer_frame_removed = 1;
                        }
                    }
                    async _finishRunAllSuites() {
                        this._removeFrame();
                        await this._finalize();
                    }
                    async _runSuite(suite) {
                        await this._prepareSuite(suite);
                        for (const test of suite.tests)
                            await this._runTestAndRecordResults(suite, test);
                    }
                    async _prepareSuite(suite) {
                        return new Promise((resolve) => {
                            const frame = this._page._frame;
                            frame.onload = async () => {
                                await suite.prepare(this._page);
                                resolve();
                            };
                            // The test owns its local page and handlers. The
                            // engine must not supply app-specific functions.
                            frame.srcdoc = '<section id="app-is-ready"><canvas></canvas></section>';
                            const w = frame.contentWindow;
                            const section = w.document.querySelector('section');
                            const canvas = section.querySelector('canvas');
                            w.startTest = () => {
                                globalThis.__keys = 0;
                                globalThis.__moves = 0;
                                section.addEventListener('keydown', () => ++globalThis.__keys);
                                section.addEventListener('mousemove', () => ++globalThis.__moves);
                            };
                            w.serviceRAF = () => { canvas.value = globalThis.__keys; };
                            w.openCharts = () => { section.className = 'open'; };
                            w.getChartPane = () => section;
                            w.getChartCanvas = () => canvas;
                        });
                    }
                    async _runTestAndRecordResults(suite, test) {
                        if (this._client?.willRunTest)
                            await this._client.willRunTest(suite, test);
                        let syncTime = 0;
                        let asyncTime = 0;
                        let asyncStartTime = 0;
                        const runSync = () => {
                            const syncStartTime = performance.now();
                            test.run(this._page);
                            syncTime = performance.now() - syncStartTime;
                            asyncStartTime = performance.now();
                        };
                        const measureAsync = () => {
                            const height = this._frame.contentDocument.body.getBoundingClientRect().height;
                            asyncTime = performance.now() - asyncStartTime;
                            this._frame.contentWindow._unusedHeightValue = height;
                        };
                        const report = () => this._recordTestResults(suite, test, syncTime, asyncTime);
                        return new RAFTestInvoker(runSync, measureAsync, report).start();
                    }
                    async _recordTestResults(suite, test, syncTime, asyncTime) {
                        const suiteResults = this._measuredValues.tests[suite.name] || { tests: {}, total: 0 };
                        const total = syncTime + asyncTime;
                        this._measuredValues.tests[suite.name] = suiteResults;
                        suiteResults.tests[test.name] = { tests: { Sync: syncTime, Async: asyncTime }, total };
                        suiteResults.total += total;
                        if (this._client?.didRunTest)
                            await this._client.didRunTest(suite, test);
                    }
                    async _finalize() {
                        const values = [];
                        let product = 1;
                        for (const suiteName in this._measuredValues.tests) {
                            const suiteTotal = this._measuredValues.tests[suiteName].total;
                            product *= suiteTotal;
                            values.push(suiteTotal);
                        }
                        const total = values.reduce((a, b) => a + b);
                        const geomean = Math.pow(product, 1 / values.length);
                        this._measuredValues.total = total;
                        this._measuredValues.mean = total / values.length;
                        this._measuredValues.geomean = geomean;
                        this._measuredValues.score = 1000 / geomean;
                        if (this._client?.didRunSuites)
                            await this._client.didRunSuites(this._measuredValues);
                    }
                }

                const suite = {
                    name: 'Perf-Dashboard',
                    async prepare(page) {
                        await page.waitForElement('#app-is-ready');
                        page.call('startTest');
                        page.callAsync('serviceRAF');
                        await new Promise((resolve) => setTimeout(resolve, 1));
                    },
                    tests: [
                        new BenchmarkTestStep('Render', (page) => {
                            page.call('openCharts');
                            page.call('serviceRAF');
                        }),
                        new BenchmarkTestStep('SelectingPoints', (page) => {
                            const chartPane = page.callToGetElement('getChartPane');
                            for (let i = 0; i < 20; ++i) {
                                chartPane.dispatchKeyEvent('keydown', 39, 'ArrowRight');
                                page.call('serviceRAF');
                            }
                        }),
                        new BenchmarkTestStep('SelectingRange', (page) => {
                            const canvas = page.callToGetElement('getChartCanvas');
                            const startingX = 200;
                            const startingY = 200;
                            const endingX = 600;
                            const endingY = 400;
                            canvas.dispatchMouseEvent('mousedown', startingX, startingY);
                            page.call('serviceRAF');
                            for (let i = 1; i <= 4; ++i) {
                                canvas.dispatchMouseEvent('mousemove', startingX + ((endingX - startingX) * i) / 4, startingY + ((endingY - startingY) * i) / 4);
                                page.call('serviceRAF');
                            }
                            canvas.dispatchMouseEvent('mouseup', endingX, endingY);
                            page.call('serviceRAF');
                        }),
                    ],
                };

                const client = {
                    async willRunTest() {
                        globalThis.__speedometer_will = (globalThis.__speedometer_will || 0) + 1;
                    },
                    async didRunTest() {
                        globalThis.__speedometer_did = (globalThis.__speedometer_did || 0) + 1;
                    },
                    async didRunSuites(values) {
                        globalThis.__speedometer_score = values.score;
                        globalThis.__speedometer_done = 1;
                    },
                    async didFinishLastIteration() {
                        globalThis.__speedometer_finished = 1;
                    }
                };

                globalThis.__speedometer_error = '';
                globalThis.__speedometer_done = 0;
                globalThis.__speedometer_finished = 0;
                globalThis.__speedometer_frame_removed = 0;
                new BenchmarkRunner([suite], client).runMultipleIterations().then(() => {
                    globalThis.__speedometer_resolved = 1;
                }, (error) => {
                    globalThis.__speedometer_error = error && (error.message || String(error));
                });
                "#,
        )],
    );

    assert!(
        runtime.engine.vm().last_exception.is_none(),
        "unexpected JS exception: {:?}",
        runtime.engine.vm().last_exception
    );
    for _ in 0..80 {
        if !runtime.has_pending_js_work() {
            break;
        }
        runtime.tick(&dom, 50);
    }
    assert!(
        !runtime.has_pending_js_work(),
        "speedometer mini-run left JS work pending"
    );

    let window = runtime.engine.vm().get_global("window");
    assert_eq!(
        window.get_property("__speedometer_error").to_js_string(),
        "",
        "speedometer mini-run threw an error"
    );
    assert_eq!(window.get_property("__keys").to_number() as i32, 20);
    assert_eq!(window.get_property("__moves").to_number() as i32, 4);
    assert_eq!(
        window.get_property("__speedometer_will").to_number() as i32,
        3
    );
    assert_eq!(
        window.get_property("__speedometer_did").to_number() as i32,
        3
    );
    assert!(matches!(
        window.get_property("__speedometer_frame_removed"),
        JsValue::Number(1.0)
    ));
    assert!(matches!(
        window.get_property("__speedometer_done"),
        JsValue::Number(1.0)
    ));
    assert!(matches!(
        window.get_property("__speedometer_finished"),
        JsValue::Number(1.0)
    ));
    assert!(matches!(
        window.get_property("__speedometer_resolved"),
        JsValue::Number(1.0)
    ));
    assert!(
        window
            .get_property("__speedometer_score")
            .to_number()
            .is_finite(),
        "score callback should receive a finite score"
    );
}

#[test]
fn template_constructor_can_return_an_existing_node() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head></head><body></body>");
    page.execute_js(&[String::from(r#"
        let selected;
        class Base { constructor() { return selected; } }
        class Layer extends Base {
            constructor() {
                super();
                this.meta = {name: this.id};
            }
            get info() { return this.meta.name; }
        }
        class Forward extends Layer {}
        class Template extends Forward {
            constructor(...args) { super(...args); this.ready = true; }
        }
        Object.setPrototypeOf(Base.prototype, HTMLTemplateElement.prototype);
        const values = [];
        for (let i = 0; i < 2; i++) {
            selected = document.createElement('template');
            selected.id = 't' + i;
            document.body.appendChild(selected);
            Object.setPrototypeOf(selected, Template.prototype);
            const bound = new Template();
            values.push(bound === selected, selected.info, selected.ready);
        }
        console.log(values.join(','));
    "#)]);
    assert_eq!(page.js_console().join(" "), "true,t0,true,true,t1,true");
}

#[test]
fn a_control_keeps_its_text_when_the_default_changes() {
    let mut page = crate::WebView::new_headless(320, 180);
    page.set_html_no_js("<body><form id='f'><input id='a' value='first'><input id='b'><input id='c' type='submit' value='go'></form></body>");
    let read = |page: &mut crate::WebView, script: &str| {
        page.execute_js(&[alloc::format!("var seen = [{script}].join();")]);
        page.js_runtime.engine.vm().get_global("seen").to_js_string()
    };
    page.execute_js(&[String::from("var a = document.getElementById('a'), b = document.getElementById('b'), c = document.getElementById('c');")]);
    assert_eq!(read(&mut page, "a.value, a.defaultValue, b.value, b.getAttribute('value')"), "first,first,,");
    assert_eq!(read(&mut page, "(a.defaultValue = 'second', a.value), Object.hasOwn(a, 'value')"), "second,false");
    assert_eq!(read(&mut page, "(a.value = 'mine', a.defaultValue), (a.setAttribute('value', 'third'), a.value), a.getAttribute('value')"), "second,mine,third");
    assert_eq!(read(&mut page, "(c.value = 'send', c.getAttribute('value'))"), "send");
    let mut dom = page.dom_val.take().unwrap();
    let ids: Vec<usize> = (0..dom.nodes.len()).filter(|&id| dom.tag(id) == Some(super::Tag::Input)).collect();
    page.enter_value(&mut dom, ids[0], "typed");
    page.enter_value(&mut dom, ids[1], "typed too");
    page.dom_val = Some(dom);
    assert_eq!(read(&mut page, "a.value, a.defaultValue, b.value, b.hasAttribute('value')"), "typed,third,typed too,false");
    assert_eq!(read(&mut page, "(b.defaultValue = '', b.value)"), "typed too");
    let mut dom = page.dom_val.take().unwrap();
    for &id in &ids {
        page.js_runtime.reset_value(&mut dom, id);
    }
    page.dom_val = Some(dom);
    assert_eq!(read(&mut page, "a.value, b.value, b.getAttribute('value')"), "third,,");
}

#[test]
fn a_user_editing_a_field_fires_the_usual_events() {
    let mut page = crate::WebView::new_headless(320, 180);
    page.set_html_no_js("<body><input id='a'></body>");
    page.execute_js(&[String::from(
        "var a = document.getElementById('a'), log = [];
         for (const n of ['focus', 'focusin', 'keydown', 'keypress', 'input', 'keyup', 'change', 'blur', 'focusout'])
             a.addEventListener(n, e => log.push(e.type + (e.key || '') + (document.activeElement === a ? '+' : '-') + e.constructor.name));",
    )]);
    let node = (0..).find(|&id| page.dom_val.as_ref().unwrap().tag(id) == Some(super::Tag::Input)).unwrap();
    page.renderer.form_controls.push(crate::renderer::FormControl::test_text(7, node));
    let key = |down| crate::ControlInput::Key { down, data: super::EventData::Keyboard {
        key: "h".into(), code: "KeyH".into(), key_code: 72, which: 72, char_code: 104,
        ctrl_key: false, shift_key: false, alt_key: false, meta_key: false, repeat: false, is_composing: false,
    } };
    for input in [crate::ControlInput::Focus, key(true), crate::ControlInput::Text, key(false), crate::ControlInput::Blur, crate::ControlInput::Focus, crate::ControlInput::Blur] {
        page.control_input(7, input);
    }
    let seen = page.js_runtime.engine.eval("log.join(' ')").to_js_string();
    assert_eq!(seen, "focus+FocusEvent focusin+FocusEvent keydownh+KeyboardEvent keypressh+KeyboardEvent input+InputEvent keyuph+KeyboardEvent change+Event blur-FocusEvent focusout-FocusEvent focus+FocusEvent focusin+FocusEvent blur-FocusEvent focusout-FocusEvent");
}
