use alloc::string::{String, ToString};

/// Run a page and give it and its workers time.
fn run(script: &str) -> String {
    let mut page = crate::WebView::new(400, 300);
    page.set_url("https://site.test/dir/page.html");
    page.js_runtime.set_script_transport("https://site.test/dir/page.html", |request| {
        let body: &[u8] = match request.url.as_str() {
            "https://site.test/dir/w.js" => b"importScripts('lib.js'); onmessage = e => postMessage([lib(e.data), location.pathname, name]);",
            "https://site.test/dir/lib.js" => b"var lib = x => x * 2;",
            _ => return None,
        };
        Some(crate::js::ScriptResponse {
            status: 200, headers: vec![("content-type".into(), "text/javascript".into())], body: body.to_vec(), ..Default::default()
        })
    });
    page.js_runtime.set_xhr_worker(crate::js::XhrJob::run);
    page.set_html_no_js("<body></body>");
    page.execute_js(&[format!(
        "function inline(f) {{ return new Worker(URL.createObjectURL(new Blob(['(' + f + ')()']))); }}\n{script}"
    )]);
    for _ in 0..30 {
        page.run_timers(10);
    }
    page.js_console().join("\n")
}

#[test]
fn a_worker_loads_its_scripts_and_answers() {
    let out = run(r#"
        const w = new Worker('w.js', { name: 'helper' });
        w.onmessage = e => console.log('A', e.data.join(), e instanceof MessageEvent, e.target === w);
        w.postMessage(21);
    "#);
    assert!(out.contains("A 42,/dir/w.js,helper true true"), "{out}");
}

#[test]
fn a_worker_sees_no_document() {
    let out = run(r#"
        const w = inline(function () {
            var top = 5;
            postMessage([typeof window, typeof document, typeof localStorage, typeof HTMLElement, typeof self, typeof importScripts,
                typeof fetch, new DOMRect(1, 2, 3, 4).right, typeof File, self instanceof WorkerGlobalScope, self === globalThis, self.top, 'document' in self].join());
        });
        w.addEventListener('message', e => console.log('A', e.data));
        console.log('B', typeof window, typeof document, typeof importScripts);
    "#);
    assert!(out.contains("A undefined,undefined,undefined,undefined,object,function,function,4,function,true,true,,false"), "{out}");
    assert!(out.contains("B object object undefined"), "{out}");
}

#[test]
fn messages_are_copies_of_every_kind() {
    let out = run(r#"
        const w = inline(function () { onmessage = e => { e.data.seen = true; postMessage(e.data); }; });
        const bytes = new Uint8Array([1, 2, 3, 4]);
        const value = { map: new Map([['k', { deep: 1 }]]), set: new Set([1, 2]), date: new Date(5), re: /a+/gi, un: undefined, nul: null,
            big: 12345678901234567890n, view: bytes.subarray(1, 3), all: bytes, list: [1, , 3], error: new RangeError('no') };
        value.self = value;
        w.onmessage = ({ data }) => {
            console.log('A', data !== value, data.self === data, data.map.get('k').deep, data.set.has(2), data.date.getTime(), String(data.re));
            console.log('B', 'un' in data, data.nul, data.big === value.big, data.view.join(), data.view.buffer === data.all.buffer);
            console.log('C', data.list.length, 1 in data.list, data.error instanceof RangeError, data.error.message, data.seen, value.seen);
        };
        w.postMessage(value, [bytes.buffer]);
        try { w.postMessage(() => 1); } catch (e) { console.log('D', e.name); }
    "#);
    assert!(out.contains("A true true 1 true 5 /a+/gi"), "{out}");
    assert!(out.contains("B true null true 2,3 true"), "{out}");
    assert!(out.contains("C 3 false true no true undefined"), "{out}");
    assert!(out.contains("D DataCloneError"), "{out}");
}

#[test]
fn errors_close_and_terminate_reach_the_page() {
    let out = run(r#"
        const bad = inline(function () { throw new TypeError('early'); });
        bad.onerror = e => console.log('A', e.message);
        const late = inline(function () { setTimeout(() => { throw new Error('late'); }, 5); });
        late.onerror = e => console.log('B', e.message);
        const closing = inline(function () { postMessage('one'); close(); setTimeout(() => postMessage('two'), 5); });
        closing.onmessage = e => console.log('C', e.data);
        const ended = inline(function () { setInterval(() => postMessage('tick'), 5); });
        let n = 0; ended.onmessage = () => { if (++n === 3) { ended.terminate(); console.log('D'); } if (n > 3) console.log('late tick'); };
        new Worker('missing.js').onerror = e => console.log('F', e.type);
        try { new Worker('https://other.test/w.js'); } catch (e) { console.log('G', e.name); }
    "#);
    assert!(out.contains("A Uncaught") && out.contains("early"), "{out}");
    assert!(out.contains("B Uncaught Error: late"), "{out}");
    assert!(out.contains("C one") && !out.contains("C two"), "{out}");
    assert!(out.lines().any(|line| line == "D") && !out.contains("late tick"), "{out}");
    assert!(out.contains("F error") && out.contains("G SecurityError"), "{out}");
}

#[test]
fn modules_and_workers_of_workers_run() {
    let out = run(r#"
        const text = "import { a } from 'data:text/javascript,export const a = 7'; postMessage(a);";
        new Worker(URL.createObjectURL(new Blob([text])), { type: 'module' }).onmessage = e => console.log('A', e.data);
        const outer = inline(function () {
            const inner = new Worker('data:text/javascript,postMessage(3)');
            inner.onmessage = e => postMessage(e.data + 1);
        });
        outer.onmessage = e => console.log('B', e.data);
        outer.onerror = e => console.log('X', e.message);
    "#);
    assert!(out.contains("A 7"), "{out}");
    assert!(out.contains("B 4"), "{out}");
}
