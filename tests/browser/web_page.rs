//! The service for web pages in other programs, seen from such a program.
use libwebpage::{exchange, Canvas, Connection, Decoder, ScriptRequest, ScriptResponse};
use libwebwire::*;
use std::{cell::RefCell, rc::Rc};

// The real fonts
extern crate libfont;

const WIDTH: u32 = 200;
const HEIGHT: u32 = 100;

struct Shared(Rc<RefCell<Vec<u32>>>);

impl Canvas for Shared {
    fn write(&mut self, at: usize, pixels: &[u32]) {
        self.0.borrow_mut()[at..at + pixels.len()].copy_from_slice(pixels);
    }
}

/// The other side: a program with one view.
struct Program {
    connection: Connection,
    pixels: Rc<RefCell<Vec<u32>>>,
    memory: Memory,
}

impl Program {
    fn new() -> Self {
        Self::open(Connection::default())
    }

    fn open(connection: Connection) -> Self {
        let memory = Memory { memory: 0, width: 0, height: 0, stride: 0, count: 0 };
        let mut program = Self { connection, pixels: Default::default(), memory };
        assert_eq!(program.ask(Hello { version: VERSION }), Ok(vec![Welcome { version: VERSION }.into()]));
        program.ask(Open { width: WIDTH, height: HEIGHT, scale: 1000, background: 0xffff_ffff }).unwrap();
        program
    }

    fn send(&mut self, frame: &Frame) -> Result<Vec<Frame>, Broken> {
        let mut out = Vec::new();
        self.connection.receive(frame, &mut out)?;
        Ok(out)
    }

    fn ask(&mut self, request: impl Into<Request>) -> Result<Vec<Report>, Broken> {
        let out = self.send(&request.into().frame(1, 9, 0))?;
        assert!(out.iter().all(|frame| (frame.view, frame.task, frame.flags) == (1, 9, ANSWER)));
        Ok(reports(&out))
    }

    fn step(&mut self) -> Vec<Report> {
        let mut out = Vec::new();
        self.connection.step(16, &mut out);
        let new = reports(&out);
        for report in &new {
            if let Report::Memory(memory) = report {
                self.pixels = Rc::new(RefCell::new(vec![0; libwebpage::bytes(memory) / 4]));
                self.memory = memory.clone();
                self.connection.share(1, memory.memory, Box::new(Shared(self.pixels.clone())));
            }
        }
        new
    }

    /// Until nothing happens any more. Gives every picture back.
    fn settle(&mut self) -> Vec<Report> {
        let mut all = Vec::new();
        for _ in 0..20 {
            let new = self.step();
            for report in &new {
                if let Report::Picture(picture) = report {
                    self.ask(PictureRead { memory: picture.memory, number: picture.number }).unwrap();
                }
            }
            all.extend(new);
        }
        all
    }

    fn load(&mut self, text: &str) -> Vec<Report> {
        self.ask(LoadText { text: text.into(), base: "https://example.test/a/".into(), mime: "text/html".into() }).unwrap();
        self.settle()
    }

    fn script(&mut self, source: &str) -> ScriptResult {
        match self.ask(RunScript { source: source.into() }).unwrap().remove(0) {
            Report::ScriptResult(result) => result,
            other => panic!("{other:?}"),
        }
    }

    fn navigation(&mut self) -> Vec<Navigation> {
        self.settle().into_iter().filter_map(|report| match report {
            Report::Navigation(target) => Some(target),
            _ => None,
        }).collect()
    }

    fn pixel(&self, number: u32, x: u32, y: u32) -> u32 {
        self.pixels.borrow()[((number * self.memory.height + y) * self.memory.stride / 4 + x) as usize]
    }
}

fn reports(out: &[Frame]) -> Vec<Report> {
    out.iter().map(|frame| Report::read(frame).unwrap().unwrap()).collect()
}

#[track_caller]
fn last_picture(reports: &[Report]) -> Picture {
    let picture = reports.iter().rev().find_map(|report| match report {
        Report::Picture(picture) => Some(picture.clone()),
        _ => None,
    });
    picture.unwrap_or_else(|| panic!("no picture in {reports:?}"))
}

#[track_caller]
fn last_state(reports: &[Report]) -> State {
    let state = reports.iter().rev().find_map(|report| match report {
        Report::State(state) => Some(state.clone()),
        _ => None,
    });
    state.expect("no state")
}

const PAGE: &str = "<!doctype html><title>First</title><style>body{margin:0;height:500px;background:#0000ff}
    div{width:100px;height:50px;background:#ff0000}</style><div onclick='this.style.background=\"#00ff00\"'></div>";

#[test]
fn a_page_is_drawn_clicked_and_scrolled() {
    let mut program = Program::new();
    let shown = program.load(PAGE);
    let state = last_state(&shown);
    assert_eq!((&*state.title, &*state.address), ("First", "https://example.test/a/"));
    assert_eq!((state.content_width, state.content_height, state.progress), (WIDTH, 500, 1000));
    let number = last_picture(&shown).number;
    assert_eq!([(50, 25), (150, 25), (50, 75)].map(|(x, y)| program.pixel(number, x, y)), [0xffff0000, 0xff0000ff, 0xff0000ff]);

    for action in [0, 1, 2] {
        program.ask(Pointer { action, button: 0, x: 50_000, y: 25_000, time: 5 }).unwrap();
    }
    let picture = last_picture(&program.settle());
    assert_eq!(program.pixel(picture.number, 50, 25), 0xff00ff00);
    assert_eq!(picture.changed, [Rect { x: 0, y: 0, width: WIDTH, height: 50 }], "only what changed");

    program.ask(Scroll { x: 0, y: 30, relative: true }).unwrap();
    let shown = program.settle();
    assert_eq!(last_state(&shown).scroll_y, 30);
    let number = last_picture(&shown).number;
    assert_eq!([10, 30].map(|y| program.pixel(number, 50, y)), [0xff00ff00, 0xff0000ff]);
    program.ask(Scroll { x: 0, y: i32::MAX, relative: true }).unwrap();
    assert_eq!(last_state(&program.settle()).scroll_y, 400);
}

#[test]
fn a_quiet_page_sends_nothing() {
    let mut program = Program::new();
    program.load(PAGE);
    assert_eq!(program.settle(), []);
    assert!(!program.connection.is_busy());
}

#[test]
fn scripts_answer_and_change_the_page() {
    let mut program = Program::new();
    program.load(PAGE);
    assert_eq!(program.script("location.href").json, "\"https://example.test/a/\"");
    assert_eq!(program.script("document.title = 'Second'").json, "\"Second\"");
    assert_eq!(last_state(&program.settle()).title, "Second");
    let failed = program.script("missing()");
    assert!(failed.json.is_empty() && failed.error.contains("missing"), "{failed:?}");
    program.script("setTimeout(() => document.title = 'Later', 50)");
    assert!(program.connection.is_busy());
    assert_eq!(last_state(&program.settle()).title, "Later");
}

#[test]
fn scripts_of_the_page_run() {
    let mut program = Program::new();
    let shown = program.load(
        "<!doctype html><title>Old</title><body style='margin:0'><script>document.title = 'New';
        document.body.style.background = '#00ff00';
        addEventListener('load', () => window.loaded = document.readyState)</script>",
    );
    assert_eq!(last_state(&shown).title, "New");
    assert_eq!(program.pixel(last_picture(&shown).number, 5, 5), 0xff00ff00);
    assert_eq!(program.script("loaded").json, "\"complete\"");
}

#[test]
fn watching_links_reports_only_uncancelled_clicks_and_keeps_the_page() {
    let mut program = Program::new();
    assert!(program.ask(WatchNavigation { enabled: true }).unwrap().is_empty());
    program.load("<title>Here</title><body style='margin:0'>\
        <a style='display:block;width:100px;height:50px' href='next'>Next</a>");
    let click = |program: &mut Program| {
        for action in [0, 1, 2] {
            assert!(program.ask(Pointer { action, button: 0, x: 50_000, y: 25_000, time: 5 }).unwrap().is_empty());
        }
        program.navigation()
    };
    assert_eq!(click(&mut program), [Navigation { address: "https://example.test/a/next".into(), replace: false }]);
    assert_eq!(program.script("[document.title, location.href]").json, r#"["Here","https://example.test/a/"]"#);
    // A client can issue several commands before the next rendering step.
    assert!(program.script("location.replace('/old')").error.is_empty());
    assert_eq!(click(&mut program), [Navigation { address: "https://example.test/a/next".into(), replace: false }]);
    let setup = program.script("document.querySelector('a').addEventListener('click', e => {\
        e.preventDefault(); document.title = 'Cancelled'; })");
    assert!(setup.error.is_empty(), "{setup:?}");
    assert!(click(&mut program).is_empty());
    assert_eq!(program.script("document.title").json, r#""Cancelled""#);
}

#[test]
fn a_download_does_not_displace_a_pending_navigation() {
    let mut program = Program::new();
    program.ask(WatchNavigation { enabled: true }).unwrap();
    program.load("<a href='file.zip' download onclick=\"document.title='Download'\">Save</a>");
    let result = program.script("location.replace('/keep'); document.querySelector('a').click()");
    assert!(result.error.is_empty(), "{result:?}");
    assert_eq!(program.navigation(), [Navigation { address: "https://example.test/keep".into(), replace: true }]);
    assert_eq!(program.script("document.title").json, r#""Download""#);
    assert!(program.script("document.querySelector('a').click()").error.is_empty());
    assert!(program.navigation().is_empty());
}

#[test]
fn a_button_without_a_destination_preserves_the_previous_link_click() {
    let mut program = Program::new();
    program.ask(WatchNavigation { enabled: true }).unwrap();
    program.load("<body style='margin:0'><a style='display:block;height:40px' href='next'>Next</a>\
        <button style='display:block;width:100px;height:40px' onclick=\"document.title='Button'\">Press</button>");
    for y in [20_000, 60_000] {
        for action in [0, 1, 2] {
            program.ask(Pointer { action, button: 0, x: 15_000, y, time: 5 }).unwrap();
        }
    }
    assert_eq!(program.navigation(), [Navigation { address: "https://example.test/a/next".into(), replace: false }]);
    assert_eq!(program.script("document.title").json, r#""Button""#);
}

#[test]
fn unsubscribing_or_replacing_the_document_discards_pending_navigation() {
    let mut program = Program::new();
    program.load("<title>Old</title>");
    program.ask(WatchNavigation { enabled: true }).unwrap();
    for reload in [false, true] {
        assert!(program.script("location.replace('/stale')").error.is_empty());
        if reload {
            program.ask(LoadStatic { text: "<title>New</title>".into(), base: String::new(), mime: String::new() }).unwrap();
        } else {
            program.ask(WatchNavigation { enabled: false }).unwrap();
            program.ask(WatchNavigation { enabled: true }).unwrap();
        }
        assert!(program.navigation().is_empty());
    }
}

#[test]
fn script_replacements_are_reported_only_while_watching() {
    let mut program = Program::new();
    program.load("<title>Here</title>");
    for (enabled, path) in [(None, "before"), (Some(true), "during"), (Some(false), "after")] {
        if let Some(enabled) = enabled {
            assert!(program.ask(WatchNavigation { enabled }).unwrap().is_empty());
        }
        let result = program.script(&format!("location.replace('/{path}')"));
        assert!(result.error.is_empty(), "{result:?}");
        let requests = program.navigation();
        if enabled == Some(true) {
            assert_eq!(requests, [Navigation { address: "https://example.test/during".into(), replace: true }]);
        } else {
            assert!(requests.is_empty(), "{path}: {requests:?}");
        }
    }
}

#[test]
fn local_html_uses_the_broker_for_fetch_and_xhr() {
    let mut program = Program::open(Connection::with_broker(|request| {
        assert!(!request.cross_origin && request.first_party.is_none());
        let response = exchange(request, |wire| {
            let body = match (wire.method.as_str(), wire.url.as_str()) {
                ("GET", "https://example.test/a/item") => "first",
                ("POST", "https://example.test/save") => {
                    assert_eq!(wire.body, b"sent");
                    "second"
                }
                other => panic!("unexpected request {other:?}"),
            };
            let headers = vec![
                ("Content-Type".into(), "text/plain".into()),
                ("sEt-CoOkIe".into(), "a=1".into()),
                ("Set-Cookie2".into(), "b=2".into()),
            ];
            Some(broker::Response { status: 200, headers, body: body.into() })
        }).unwrap();
        // Check before fetch and XHR apply their own response header filters.
        assert_eq!(response.headers, [("Content-Type".into(), "text/plain".into())]);
        Some(response)
    }));
    program.load(r#"<script>
        fetch('item').then(r => r.text()).then(text => window.item = text);
        const x = new XMLHttpRequest();
        x.open('POST', '/save');
        x.onload = () => window.saved = x.responseText;
        x.send('sent');
    </script>"#);
    assert_eq!(program.script("[window.item, window.saved]").json, r#"["first","second"]"#);
}

#[test]
fn broker_drops_cookie_headers_and_uses_the_engine_origin() {
    let request = ScriptRequest {
        method: "POST".into(),
        url: "https://example.test/save".into(),
        headers: ["cOoKiE", "Cookie2", "Origin", "Referer"].map(|name| (name.into(), "ignored".into())).into(),
        body: vec![],
        origin: Some("https://example.test".into()),
        referrer: Default::default(),
        first_party: None,
        cross_origin: false,
        no_cors: false,
        allow_cache: false,
        destination: Default::default(),
    };
    let mut called = false;
    let answer = exchange(&request, |wire| {
        called = true;
        assert_eq!(wire.headers, [("Origin".into(), "https://example.test".into())]);
        None
    });
    assert!(called && answer.is_none());
}

#[test]
fn a_redirect_needs_a_new_broker_decision() {
    thread_local! { static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }
    let mut program = Program::open(Connection::with_broker(|request| exchange(request, |wire| {
        CALLS.with(|calls| calls.borrow_mut().push(wire.url.clone()));
        match wire.url.as_str() {
            "https://example.test/a/start" => Some(broker::Response {
                status: 302,
                headers: vec![("Location".into(), "/denied".into())],
                body: vec![],
            }),
            "https://example.test/denied" => Some(broker::Response { status: 0, headers: vec![], body: vec![] }),
            other => panic!("unexpected request {other}"),
        }
    })));
    let shown = program.load("<title>Waiting</title><script>fetch('start').then(() => document.title = 'Loaded',\
        () => document.title = 'Denied')</script>");
    assert_eq!(last_state(&shown).title, "Denied");
    assert_eq!(CALLS.take(), ["https://example.test/a/start", "https://example.test/denied"]);
}

#[test]
fn without_a_launcher_fetch_rejects() {
    let mut program = Program::new();
    let shown = program.load("<title>Waiting</title><script>fetch('item').then(() => document.title = 'Loaded', \
        () => document.title = 'Offline')</script>");
    assert_eq!(last_state(&shown).title, "Offline");
}

#[test]
fn parser_script_uses_the_document_base_and_runs_in_order() {
    let mut program = Program::open(Connection::with_broker(|request| {
        assert_eq!(request.destination, libwebview::js::Destination::Script);
        assert_eq!(request.method, "GET");
        assert_eq!(request.url, "https://example.test/a/main.js");
        Some(ScriptResponse {
            status: 200,
            headers: vec![("Content-Type".into(), "text/javascript".into())],
            body: "log.push(document.currentScript.id)".into(),
            ..Default::default()
        })
    }));
    program.load(r#"<script>var log = ['before']</script>
        <script id=main src="main.js" onload="log.push(event.type)"></script>
        <script>log.push('after')</script>"#);
    assert_eq!(program.script("log").json, r#"["before","main","load","after"]"#);
}

#[test]
fn refused_and_nosniff_parser_scripts_report_errors_and_continue() {
    thread_local! { static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }
    let mut program = Program::open(Connection::with_broker(|request| {
        CALLS.with(|calls| calls.borrow_mut().push(request.url.clone()));
        if request.url.ends_with("/denied.js") {
            return None;
        }
        Some(ScriptResponse {
            status: 200,
            headers: vec![("Content-Type".into(), "text/plain".into()), ("X-Content-Type-Options".into(), "nosniff".into())],
            body: "log.push('unexpected')".into(),
            ..Default::default()
        })
    }));
    program.load(r#"<script>var log = []</script>
        <script src="denied.js" onerror="log.push('denied ' + event.type)"></script>
        <script src="plain.js" onerror="log.push('plain ' + event.type)"></script>
        <script>log.push('after')</script>"#);
    assert_eq!(CALLS.take(), ["https://example.test/a/denied.js", "https://example.test/a/plain.js"]);
    assert_eq!(program.script("log").json, r#"["denied error","plain error","after"]"#);
}

#[test]
fn parser_scripts_require_matching_integrity_and_omit_credentials() {
    thread_local! { static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }
    let mut program = Program::open(Connection::with_broker(|request| {
        CALLS.with(|calls| calls.borrow_mut().push(request.url.clone()));
        Some(ScriptResponse {
            status: 200,
            body: "log.push('unexpected')".into(),
            ..Default::default()
        })
    }));
    program.load(r#"<script>var log = []</script>
        <script src="login.js" crossorigin="use-credentials" onerror="log.push('credentials')"></script>
        <script src="changed.js" integrity="sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
                onerror="log.push('integrity')"></script>"#);
    assert_eq!(CALLS.take(), ["https://example.test/a/changed.js"]);
    assert_eq!(program.script("log").json, r#"["credentials","integrity"]"#);
}

fn module_source(source: &str) -> ScriptResponse {
    ScriptResponse {
        status: 200,
        headers: vec![("Content-Type".into(), "text/javascript".into())],
        body: source.into(),
        ..Default::default()
    }
}

#[test]
fn repeated_module_entries_evaluate_once_and_both_report_load() {
    let mut program = Program::open(Connection::with_broker(|request| {
        Some(module_source(match request.url.as_str() {
            "https://example.test/a/pkg/main.js" => "import { part } from './part.js'; log.push(part + 1)",
            "https://example.test/a/pkg/part.js" => "log.push('part'); export const part = 41;",
            other => panic!("unexpected module {other}"),
        }))
    }));
    program.load(r#"<script>window.log = []</script>
        <script type=module src="pkg/main.js" onload="log.push('first')"></script>
        <script type=module src="/a/pkg/main.js" onload="log.push('second')"></script>"#);
    assert_eq!(program.script("log").json, r#"["part",42,"first","second"]"#);
}

#[test]
fn redirected_module_imports_are_relative_to_the_response_url() {
    let mut program = Program::open(Connection::with_broker(redirected_module));
    program.load(r#"<script>window.log = []</script><script type=module src="start.js"></script>"#);
    assert_eq!(MODULE_GETS.take(), [
        "GET https://example.test/a/start.js",
        "GET https://example.test/vendor/main.js",
        "GET https://example.test/vendor/part.js",
    ]);
    assert_eq!(program.script("log").json, "[42]");
}

#[test]
fn direct_and_redirected_entries_are_distinct_but_share_their_dependency() {
    for (first, second) in [("start.js", "/vendor/main.js"), ("/vendor/main.js", "start.js")] {
        let mut program = Program::open(Connection::with_broker(redirected_module));
        program.load(&format!(r#"<script>window.log = []</script>
            <script type=module src="{first}"></script>
            <script type=module src="{second}"></script>
            <script type=module src="{first}"></script>
            <script type=module src="{second}"></script>"#));
        let mut expected = vec![
            "GET https://example.test/vendor/main.js",
            "GET https://example.test/vendor/part.js",
            "GET https://example.test/vendor/main.js",
        ];
        expected.insert(if first == "start.js" { 0 } else { 2 }, "GET https://example.test/a/start.js");
        assert_eq!(MODULE_GETS.take(), expected, "first entry {first}");
        assert_eq!(program.script("log").json, "[42,42]", "first entry {first}");
    }
}

#[test]
fn identical_redirected_sources_keep_separate_module_bases() {
    let mut program = Program::open(Connection::with_broker(redirected_module));
    program.load(r#"<script>window.log = []</script>
        <script type=module src="start.js"></script>
        <script type=module src="other.js"></script>"#);
    assert_eq!(MODULE_GETS.take(), [
        "GET https://example.test/a/start.js",
        "GET https://example.test/vendor/main.js",
        "GET https://example.test/vendor/part.js",
        "GET https://example.test/a/other.js",
        "GET https://example.test/second/main.js",
        "GET https://example.test/second/part.js",
    ]);
    assert_eq!(program.script("log").json, "[42,7]");
}

#[test]
fn dynamic_import_in_a_redirected_module_uses_the_response_url() {
    let mut program = Program::open(Connection::with_broker(redirected_module));
    program.load(r#"<script type=module src="lazy.js"></script>"#);
    assert_eq!(MODULE_GETS.take(), [
        "GET https://example.test/a/lazy.js",
        "GET https://example.test/vendor/lazy.js",
        "GET https://example.test/vendor/part.js",
    ]);
    assert_eq!(program.script("window.answer").json, "42");
}

thread_local! { static MODULE_GETS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }

fn redirected_module(request: &ScriptRequest) -> Option<ScriptResponse> {
    MODULE_GETS.with(|calls| calls.borrow_mut().push(format!("{} {}", request.method, request.url)));
    let redirect = |target: &str| ScriptResponse {
        status: 302,
        headers: vec![("Location".into(), target.into())],
        ..Default::default()
    };
    Some(match request.url.strip_prefix("https://example.test")? {
        "/a/start.js" => redirect("/vendor/main.js"),
        "/a/other.js" => redirect("/second/main.js"),
        "/a/lazy.js" => redirect("/vendor/lazy.js"),
        "/vendor/lazy.js" => module_source("import('./part.js').then(m => window.answer = m.part);"),
        "/vendor/main.js" | "/second/main.js" => module_source("import { part } from './part.js'; log.push(part);"),
        "/vendor/part.js" => module_source("export const part = 42;"),
        "/second/part.js" => module_source("export const part = 7;"),
        _ => return None,
    })
}

#[test]
fn inline_module_imports_from_the_document_base() {
    let mut program = Program::open(Connection::with_broker(|request| {
        assert_eq!(request.url, "https://example.test/a/part.js");
        Some(module_source("export const part = 7;"))
    }));
    program.load("<script type=module>import { part } from './part.js'; window.answer = part * 6;</script>");
    assert_eq!(program.script("window.answer").json, "42");
}

#[test]
fn import_maps_use_the_html_base_and_keep_the_first_mapping() {
    let mut program = Program::open(Connection::with_broker(|request| {
        Some(module_source(match request.url.as_str() {
            "https://example.test/assets/first.js" => "export const part = 40;",
            "https://example.test/assets/extra.js" => "export const extra = 2;",
            other => panic!("unexpected module {other}"),
        }))
    }));
    program.load(r#"<base href="/assets/">
        <script type=importmap>{"imports":{"part":"./first.js"}}</script>
        <script type=importmap>{"imports":{"part":"./second.js","extra":"./extra.js"}}</script>
        <script type=module>
          import { part } from 'part';
          import { extra } from 'extra';
          window.answer = part + extra;
        </script>"#);
    assert_eq!(program.script("window.answer").json, "42");
}

#[test]
fn module_scope_depends_on_the_importer_and_ignores_template_and_external_maps() {
    let mut program = Program::open(Connection::with_broker(|request| {
        Some(module_source(match request.url.as_str() {
            "https://example.test/a/pkg/main.js" => "import { part } from 'part'; window.local = part;",
            "https://example.test/a/local.js" => "export const part = 7;",
            "https://example.test/a/global.js" => "export const part = 3;",
            other => panic!("unexpected module {other}"),
        }))
    }));
    program.load(r#"<template><script type=importmap>{"imports":{"part":"./template.js"}}</script></template>
        <script type=importmap src="map.json">{"imports":{"part":"./external.js"}}</script>
        <script type=importmap>{"imports":{"part":"./global.js"},"scopes":{"./pkg/":{"part":"./local.js"}}}</script>
        <script type=module src="pkg/main.js"></script>
        <script type=module>import { part } from 'part'; window.outer = part;</script>"#);
    assert_eq!(program.script("[window.local, window.outer]").json, "[7,3]");
}

#[test]
fn replacing_the_document_starts_a_fresh_import_map() {
    let mut program = Program::open(Connection::with_broker(|request| {
        Some(module_source(match request.url.as_str() {
            "https://example.test/a/old.js" => "export const part = 1;",
            "https://example.test/a/new.js" => "export const part = 2;",
            other => panic!("unexpected module {other}"),
        }))
    }));
    for (name, expected) in [("old", "1"), ("new", "2")] {
        program.load(&format!(r#"<script type=importmap>{{"imports":{{"part":"./{name}.js"}}}}</script>
            <script type=module>import {{ part }} from 'part'; window.answer = part;</script>"#));
        assert_eq!(program.script("window.answer").json, expected);
    }
}

#[test]
fn unavailable_module_dependencies_prevent_evaluation() {
    thread_local! { static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }
    let mut program = Program::open(Connection::with_broker(|request| {
        let path = request.url.strip_prefix("https://example.test/a/").unwrap();
        CALLS.with(|calls| calls.borrow_mut().push(path.into()));
        match path {
            "main.js" => Some(module_source("import './part.js'; log.push('main')")),
            "part.js" => None,
            other => panic!("unexpected module {other}"),
        }
    }));
    program.load(r#"<script>window.log = []; document.addEventListener('DOMContentLoaded', () => log.push('ready'))</script>
        <script type=module src="main.js" onload="log.push('load')" onerror="log.push(event.type)"></script>"#);
    assert_eq!(CALLS.take(), ["main.js", "part.js"]);
    assert_eq!(program.script("log").json, r#"["error","ready"]"#);
}

#[test]
fn anonymous_parser_scripts_require_a_single_matching_origin() {
    let mut program = Program::open(Connection::with_broker(|request| exchange(request, |wire| {
        assert_eq!(wire.method, "GET");
        let origins: Vec<_> = wire.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("Origin"))
            .map(|(_, v)| v.as_str()).collect();
        assert_eq!(origins, ["https://example.test"]);
        let allow = |value: &str| ("Access-Control-Allow-Origin".into(), String::from(value));
        let headers = match wire.url.strip_prefix("https://example.test:8443/").unwrap() {
            "missing.js" => vec![],
            "wrong.js" => vec![allow("https://example.test:8443")],
            "twice.js" => vec![allow("*"), allow("https://example.test")],
            "exact.js" => vec![allow("https://example.test")],
            "any.js" => vec![allow("*")],
            other => panic!("unexpected script {other}"),
        };
        Some(broker::Response { status: 200, headers, body: "log.push(document.currentScript.id)".into() })
    })));
    program.load(r#"<script>var log=[]</script>
        <script id=a crossorigin="anonymous" src="https://example.test:8443/missing.js" onerror="log.push('missing')"></script>
        <script id=b crossorigin="anonymous" src="https://example.test:8443/wrong.js" onerror="log.push('wrong')"></script>
        <script id=c crossorigin="anonymous" src="https://example.test:8443/twice.js" onerror="log.push('twice')"></script>
        <script id=exact crossorigin="anonymous" src="https://example.test:8443/exact.js"></script>
        <script id=any crossorigin src="https://example.test:8443/any.js"></script>"#);
    assert_eq!(program.script("log").json, r#"["missing","wrong","twice","exact","any"]"#);
}

#[test]
fn static_html_never_calls_the_broker() {
    let mut program = Program::open(Connection::with_broker(|request| panic!("unexpected request {}", request.url)));
    program.ask(LoadStatic {
        text: "<title>Static</title><script src='main.js'></script><script>fetch('item')</script>".into(),
        base: "https://example.test/a/".into(),
        mime: "text/html".into(),
    }).unwrap();
    assert_eq!(last_state(&program.settle()).title, "Static");
}

#[test]
fn static_pages_render_without_running_scripts() {
    let mut program = Program::new();
    program.load("<title>Old</title>");
    let setup = program.script("window.oldPage = 1; setTimeout(() => document.title = 'Old timer', 100); window.oldPage");
    assert_eq!(setup.json, "1", "{setup:?}");
    let page = format!("{PAGE}<script>document.title = 'Script ran'</script>");
    program.ask(LoadStatic {
        text: page.clone(),
        base: "https://example.test/static/".into(),
        mime: "text/html".into(),
    }).unwrap();
    let shown = program.settle();
    let state = last_state(&shown);
    assert_eq!((&*state.title, &*state.address), ("First", "https://example.test/static/"));
    assert_eq!(program.pixel(last_picture(&shown).number, 50, 25), 0xffff0000);

    let denied = program.script("document.title = 'Changed'");
    assert!(denied.json.is_empty() && !denied.error.is_empty(), "{denied:?}");
    let click = |program: &mut Program| {
        for action in [0, 1, 2] {
            program.ask(Pointer { action, button: 0, x: 50_000, y: 25_000, time: 5 }).unwrap();
        }
    };
    click(&mut program);
    // Scrolling gives us a fresh picture even when the click changed nothing.
    program.ask(Scroll { x: 0, y: 30, relative: true }).unwrap();
    let shown = program.settle();
    let state = last_state(&shown);
    assert_eq!((&*state.title, state.scroll_y), ("First", 30));
    assert_eq!(program.pixel(last_picture(&shown).number, 50, 10), 0xffff0000);

    let shown = program.load(&page);
    assert_eq!(last_state(&shown).title, "Script ran");
    assert_eq!(program.script("typeof window.oldPage").json, "\"undefined\"");
    assert_eq!(program.script("6 * 7").json, "42");
    click(&mut program);
    let shown = program.settle();
    assert_eq!(program.pixel(last_picture(&shown).number, 50, 25), 0xff00ff00);
}

#[test]
fn pictures_that_are_being_read_stay_as_they_are() {
    let mut program = Program::new();
    program.load(PAGE);
    let mut numbers = Vec::new();
    for color in ["#111111", "#222222", "#333333"] {
        program.script(&format!("document.body.style.background = '{color}'"));
        let shown = (0..4).flat_map(|_| program.step()).collect::<Vec<_>>();
        numbers.extend(shown.iter().filter_map(|report| match report {
            Report::Picture(picture) => Some(picture.number),
            _ => None,
        }));
    }
    assert_eq!(numbers.len(), 2, "two pictures, none was given back");
    assert_eq!([0, 1].map(|at| program.pixel(numbers[at], 150, 75)), [0xff111111, 0xff222222]);
    program.ask(PictureRead { memory: program.memory.memory, number: numbers[0] }).unwrap();
    let shown = program.step();
    assert_eq!(last_picture(&shown).number, numbers[0]);
    assert_eq!(program.pixel(numbers[0], 150, 75), 0xff333333, "the newest one");
}

#[test]
fn another_size_gets_other_memory() {
    let mut program = Program::new();
    program.load(PAGE);
    let old = (program.memory.memory, program.pixels.clone());
    let before = old.1.borrow().clone();
    program.ask(Resize { width: 100, height: 60, scale: 1000 }).unwrap();
    program.step();
    assert_eq!((program.memory.memory, program.memory.width, program.memory.height), (old.0 + 1, 100, 60));
    let shown = last_picture(&program.step());
    assert_eq!((shown.memory, shown.changed), (old.0 + 1, vec![Rect { x: 0, y: 0, width: 100, height: 60 }]));
    assert_eq!(*old.1.borrow(), before, "the old memory stays as it was");
    // The first picture is still being read. One of the old memory with the
    // same number does not change that.
    program.ask(PictureRead { memory: old.0, number: shown.number }).unwrap();
    program.script("document.body.style.background = '#111111'");
    assert_ne!(last_picture(&program.step()).number, shown.number);
}

#[test]
fn wrong_messages_end_the_connection_and_unknown_ones_do_not() {
    let mut fresh = Connection::default();
    let early = Request::from(Close {}).frame(1, 0, 0);
    assert_eq!(fresh.receive(&early, &mut Vec::new()), Err(Broken), "before the greeting");
    let other = Request::from(Hello { version: VERSION + 1 }).frame(0, 0, 0);
    assert_eq!(fresh.receive(&other, &mut Vec::new()), Err(Broken));

    let mut program = Program::new();
    assert_eq!(program.ask(Hello { version: VERSION }), Err(Broken), "twice");
    assert_eq!(program.ask(Open { width: 1, height: 1, scale: 1000, background: 0 }), Err(Broken), "the same view");
    let mut open = |view, width, scale| {
        let request = Request::from(Open { width, height: 10, scale, background: 0 });
        program.send(&request.frame(view, 0, 0)).map(|out| reports(&out))
    };
    assert_eq!(open(2, 0, 1000), Err(Broken));
    assert_eq!(open(2, u32::MAX, 1000), Err(Broken));
    assert_eq!(open(2, 10, 2000), Ok(vec![Unsupported {}.into()]));
    let mut large = |view, width, height| {
        let request = Request::from(Open { width, height, scale: 1000, background: 0 });
        program.connection.receive(&request.frame(view, 0, 0), &mut Vec::new())
    };
    assert_eq!((large(3, 3840, 2160), large(4, 5120, 2160)), (Ok(()), Err(Broken)));
    let unknown = Frame { kind: 999, flags: 0, view: 1, task: 3, content: Vec::new() };
    assert_eq!(program.send(&unknown).map(|out| reports(&out)), Ok(vec![Unsupported {}.into()]));
    program.ask(Close {}).unwrap();
    assert_eq!(program.ask(Close {}), Ok(vec![Unsupported {}.into()]));
}

#[test]
fn unknown_load_does_not_replace_the_current_document() {
    let mut program = Program::new();
    program.load(PAGE);
    let mut request = Request::from(LoadStatic {
        text: "<title>Other</title><script>document.title = 'Ran'</script>".into(),
        base: "https://example.test/other/".into(),
        mime: "text/html".into(),
    }).frame(1, 23, 0);
    // Model a service that does not know this request yet.
    request.kind = 999;
    let answer = program.send(&request).unwrap();
    assert_eq!(answer, [Report::from(Unsupported {}).frame(1, 23, ANSWER)]);
    assert_eq!(program.script("[document.title, location.href]").json, r#"["First","https://example.test/a/"]"#);
}

#[test]
fn static_layout_follows_the_viewport_without_enabling_scripts() {
    let mut program = Program::new();
    program.ask(LoadStatic {
        text: "<title>Static</title><style>body{background:#008080}
               @media (min-width: 300px){body{background:#800080}}</style>
               <script>document.title='Ran'</script>".into(),
        base: String::new(),
        mime: "text/html".into(),
    }).unwrap();
    let shown = program.settle();
    assert_eq!(program.pixel(last_picture(&shown).number, 10, 90), 0xff008080);
    for (width, color) in [(301, 0xff800080), (299, 0xff008080)] {
        program.ask(Resize { width, height: 121, scale: 1000 }).unwrap();
        let shown = program.settle();
        assert_eq!(program.pixel(last_picture(&shown).number, width - 1, 120), color);
        assert!(!program.script("document.title").error.is_empty());
    }
}

#[test]
fn only_html_documents_replace_the_page() {
    let mut program = Program::new();
    program.load(PAGE);
    for mime in ["text/plain", "image/png", "text/htmlx", "application/json; charset=utf-8"] {
        let text = "<title>Other</title><script>document.title = 'Ran'</script>";
        for request in [
            Request::from(LoadText { text: text.into(), base: String::new(), mime: mime.into() }),
            Request::from(LoadStatic { text: text.into(), base: String::new(), mime: mime.into() }),
        ] {
            assert_eq!(program.ask(request), Ok(vec![Unsupported {}.into()]), "{mime}");
            assert_eq!(program.script("document.title").json, "\"First\"");
        }
    }
    for mime in ["", "Text/HTML", " text/html ; charset=UTF-8"] {
        let page = LoadStatic { text: "<title>Next</title>".into(), base: String::new(), mime: mime.into() };
        assert_eq!(program.ask(page), Ok(Vec::new()));
        assert_eq!(last_state(&program.settle()).title, "Next");
    }
}

#[test]
fn embedded_modules_finish_in_order_before_defer_and_dom_ready() {
    let mut program = Program::open(Connection::with_broker(|request| {
        Some(module_source(match request.url.as_str() {
            "https://example.test/a/main.js" => "import './part.js'; log.push('main')",
            "https://example.test/a/part.js" => "log.push('part')",
            "https://example.test/a/other.js" => "log.push('other')",
            "https://example.test/a/end.js" => "log.push('defer')",
            other => panic!("unexpected script {other}"),
        }))
    }));
    program.load(r#"<script>
          window.log = [];
          document.addEventListener('DOMContentLoaded', () => log.push('ready'));
          window.addEventListener('load', () => log.push('window'));
        </script>
        <script type=module src="main.js"></script>
        <script type=module src="other.js"></script>
        <script defer src="end.js"></script>"#);
    assert_eq!(program.script("log").json, r#"["part","main","other","defer","ready","window"]"#);
}

#[test]
fn unsupported_module_options_fail_before_requesting_source() {
    let mut program = Program::open(Connection::with_broker(|request| panic!("unexpected fetch {}", request.url)));
    program.load(r#"<script>window.log = []</script>
        <script type=module src="first.js" crossorigin="use-credentials" onerror="log.push('credentials')"></script>
        <script type=module src="second.js" integrity="required" onerror="log.push('integrity')"></script>"#);
    assert_eq!(program.script("log").json, r#"["credentials","integrity"]"#);
}

#[test]
fn surf_and_embedded_pages_resolve_scopes_against_the_document_base() {
    let mut view = libwebview::WebView::new_headless(200, 100);
    let page = "https://example.test/a/page.html";
    view.set_url(page);
    view.set_html_no_js(r#"<base href="/assets/">
        <script type=importmap>{"imports":{"part":"./default.js"},
          "scopes":{"./js/":{"part":"./bindings/part.js"}}}</script>"#);
    for (path, expected) in [("js/main.js", "bindings/part.js"), ("js2/main.js", "default.js")] {
        let root = "https://example.test/assets/";
        assert_eq!(view.mapped_module(page, &format!("{root}{path}"), "part"), Some(format!("{root}{expected}")));
    }
}

#[test]
fn template_base_does_not_redirect_import_map_targets() {
    let mut view = libwebview::WebView::new_headless(200, 100);
    let page = "https://example.test/a/page.html";
    view.set_url(page);
    view.set_html_no_js(r#"<body><template><base href="/inactive/"></template>
        <base href="/visible/"><script type=importmap>{"imports":{"part":"./part.js"}}</script>"#);
    assert_eq!(view.mapped_module(page, page, "part").as_deref(), Some("https://example.test/visible/part.js"));
}

/// Before the service gives up its access, it has drawn with everything once.
#[test]
fn a_service_prepares_itself_by_drawing() {
    assert!(libwebpage::prepare(None));
}

/// A page of text has links too. Following one needs no script.
#[test]
fn links_work_without_scripts() {
    let mut program = Program::new();
    program.ask(WatchNavigation { enabled: true }).unwrap();
    program.ask(LoadStatic {
        text: "<body style='margin:0'><a href='b' onclick='document.title=1' style='display:block;height:40px'><b>Link</b></a>
            <a href='player://time/5' style='display:block;height:40px'>1:00</a>
            <a href='JavaScript:alert(1)' style='display:block;height:40px'>No</a>
            <a href='file:///etc/passwd' style='display:block;height:40px'>No</a>
            <p style='height:900px'>Text".into(),
        base: "https://example.test/a".into(),
        mime: "text/html".into(),
    }).unwrap();
    program.settle();
    let mut release = |program: &mut Program, y: i32, end: i32| {
        for (action, y) in [(1, y), (2, end)] {
            program.ask(Pointer { action, button: 0, x: 10_000, y: y * 1000, time: 5 }).unwrap();
        }
        program.navigation().into_iter().map(|n| n.address).collect::<Vec<_>>()
    };
    assert_eq!(release(&mut program, 10, 12), ["https://example.test/b"]);
    assert!(release(&mut program, 10, 30).is_empty(), "dragged");
    assert_eq!(release(&mut program, 50, 50), ["player://time/5"]);
    assert!(release(&mut program, 95, 95).is_empty(), "script");
    program.ask(Scroll { x: 0, y: 80, relative: false }).unwrap();
    assert!(release(&mut program, 50, 50).is_empty(), "file");
    assert!(release(&mut program, 95, 95).is_empty(), "text");
    assert!(release(&mut program, 95, 50).is_empty(), "began outside");
}

/// The service for texts runs no script, not even in the empty first page.
#[test]
fn a_service_for_texts_refuses_scripts() {
    let mut program = Program::open(Connection::text_only());
    let refused = |reports: Vec<Report>| assert!(matches!(reports[..], [Report::Unsupported(_)]), "{reports:?}");
    refused(program.ask(RunScript { source: "document.title = 'Ran'".into() }).unwrap());
    let page = "<title>Text</title><script>document.title = 'Ran'</script>";
    program.ask(LoadStatic { text: page.into(), base: String::new(), mime: String::new() }).unwrap();
    assert_eq!(last_state(&program.settle()).title, "Text");
    refused(program.ask(LoadText { text: page.into(), base: String::new(), mime: String::new() }).unwrap());
    refused(program.ask(RunScript { source: "1".into() }).unwrap());
    program.ask(LoadStatic { text: "<title>Next</title>".into(), base: String::new(), mime: String::new() }).unwrap();
    assert_eq!(last_state(&program.settle()).title, "Next");
}

/// Pictures inside the text are part of it. Others would need the network.
#[test]
fn text_shows_the_pictures_that_it_contains() {
    fn size(content: &[u8]) -> Option<(u32, u32)> {
        match content {
            b"GREEN" => Some((10, 10)),
            b"RED" => Some((10, 20)),
            _ => None,
        }
    }
    fn pixels(content: &[u8]) -> Option<Vec<u32>> {
        Some(if content == b"GREEN" { vec![0xff00ff00; 100] } else { vec![0xffff0000; 200] })
    }
    let mut program = Program::open(Connection::text_only().decoding(Decoder { size, pixels }));
    program.ask(LoadStatic {
        text: "<style>body{margin:0}img{display:block}div{height:10px;background:#0000ff}</style>
            <img src='data:image/png;base64,UkVE'><div></div><img src='https://example.test/a.png' width=9 height=5>
            <div style='background:url(data:,GREEN)'></div>".into(),
        base: String::new(),
        mime: String::new(),
    }).unwrap();
    let number = last_picture(&program.settle()).number;
    let colors = [5, 19, 25, 40].map(|y| program.pixel(number, 5, y));
    assert_eq!(colors, [0xffff0000, 0xffff0000, 0xff0000ff, 0xff00ff00]);
}

/// Nothing else in this text asks for a new layout once its picture is there.
#[test]
fn text_shows_a_picture_that_is_only_a_background() {
    let decoder = Decoder { size: |_| Some((10, 10)), pixels: |_| Some(vec![0xff00ff00; 100]) };
    let mut program = Program::open(Connection::text_only().decoding(decoder));
    program.ask(LoadStatic {
        text: "<style>body{margin:0}div{height:10px;background:url(data:,GREEN)}</style><div></div>".into(),
        base: String::new(),
        mime: String::new(),
    }).unwrap();
    let number = last_picture(&program.settle()).number;
    assert_eq!(program.pixel(number, 5, 5), 0xff00ff00);
}

/// Reading a broken picture costs as much as a good one, so it counts as well.
#[test]
fn broken_pictures_use_up_the_limit_of_a_text() {
    fn size(content: &[u8]) -> Option<(u32, u32)> {
        Some(if content == b"GREEN" { (10, 10) } else { (4096, 4096) })
    }
    fn pixels(content: &[u8]) -> Option<Vec<u32>> {
        (content == b"GREEN").then(|| vec![0xff00ff00; 100])
    }
    // In the order of their addresses, two broken ones fill 32 million pixels.
    for (broken, color) in [("<img src='data:,A'>", 0xff00ff00), ("<img src='data:,A'><img src='data:,B'>", 0xffffffff)] {
        let mut program = Program::open(Connection::text_only().decoding(Decoder { size, pixels }));
        program.ask(LoadStatic {
            text: format!("<style>body{{margin:0}}img{{display:none}}</style>{broken}<div style='height:10px;background:url(data:,GREEN)'></div>"),
            base: String::new(),
            mime: String::new(),
        }).unwrap();
        let number = last_picture(&program.settle()).number;
        assert_eq!(program.pixel(number, 5, 5), color, "{broken}");
    }
}
