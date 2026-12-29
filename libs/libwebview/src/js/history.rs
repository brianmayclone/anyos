// SPDX-License-Identifier: MIT
//! History entries owned by a single document. UI traversal supplies only a
//! direction and an expected URL. State never moves to a different realm.

use super::{
    call_event_listener, element, native_fn, window, JsRuntime, PendingNavigationRequest,
    PendingTimer, MAX_PENDING_TIMERS,
};
use alloc::{string::String, vec::Vec};
use libjs::{JsValue, Vm};

#[derive(Default)]
pub(super) struct History {
    pub(super) url: String,
    pub(super) frozen_base: Option<(i64, String, String)>,
    pub(super) changes: Vec<PendingNavigationRequest>,
    entries: Vec<(String, JsValue)>,
    index: usize,
    discarded: usize,
    requested: Option<isize>,
}

impl History {
    pub(super) fn new(url: &str) -> Self {
        Self {
            url: url.into(),
            entries: alloc::vec![(url.into(), JsValue::Null)],
            ..Default::default()
        }
    }

    pub(super) fn record(&mut self, url: &str, state: JsValue, replace: bool) {
        self.requested = None;
        if !replace || url != self.url {
            self.changes.push(PendingNavigationRequest { download: None,
                url: url.into(),
                replace,
            });
            if !replace {
                self.entries.truncate(self.index + 1);
                // Old entries remain available through normal URL navigation.
                if self.entries.len() >= 128 {
                    self.entries.remove(0);
                    self.discarded += 1;
                }
                self.index = self.entries.len();
                self.entries.push((url.into(), state));
                self.url = url.into();
                return;
            }
            self.url = url.into();
        }
        self.entries[self.index] = (url.into(), state);
    }

    pub(super) fn length(&self) -> usize {
        self.discarded + self.entries.len()
    }
}

impl crate::WebView {
    /// Translate Surf's tab offset to a document offset. A callback can be
    /// the current document route but has no slot in the tab's URL list.
    /// Count visits, including repeated URLs, before verifying the target.
    pub fn traverse_visible_document_history_by(&mut self, url: &str, offset: isize) -> bool {
        let delta = {
            let history = self.js_runtime.history.borrow();
            let step = offset.signum();
            let mut index = history.index;
            let mut remaining = offset;
            while remaining != 0 {
                let Some(next) = index.checked_add_signed(step) else { return false };
                let Some((route, _)) = history.entries.get(next) else { return false };
                index = next;
                if !crate::url_privacy::sign_in(route) {
                    remaining -= step;
                }
            }
            index as isize - history.index as isize
        };
        self.traverse_document_history_by(url, delta)
    }
}

// Copy ordinary route data, limiting the amount of work and stack space for
// graphs with cycles or extensively repeated subtrees. Never retain callbacks.
pub(super) fn snapshot(value: &JsValue) -> Option<JsValue> {
    fn copy(value: &JsValue, depth: u32, budget: &mut usize) -> Option<JsValue> {
        if depth == 0 {
            return None;
        }
        *budget = budget.checked_sub(1)?;
        match value {
            JsValue::Function(_) => None,
            JsValue::Object(o) => {
                let result = JsValue::new_object();
                for (key, prop) in &o.borrow().properties {
                    if prop.enumerable {
                        *budget = budget.checked_sub(key.len())?;
                        result.set_property(key.clone().into(), copy(&prop.value, depth - 1, budget)?);
                    }
                }
                Some(result)
            }
            JsValue::Array(a) => {
                let a = a.borrow();
                if a.length as usize > *budget {
                    return None;
                }
                let mut values = Vec::new();
                for i in 0..a.length {
                    values.push(copy(&a.get(i), depth - 1, budget)?);
                }
                Some(JsValue::new_array(values))
            }
            JsValue::String(s) => {
                *budget = budget.checked_sub(s.len())?;
                Some(value.clone())
            }
            _ => Some(value.clone()),
        }
    }
    copy(value, 64, &mut 1_048_576)
}

/// Only request an offset in this realm. Surf verifies its own tab history
/// before moving, and ordinary document navigations cancel stale requests.
pub(super) fn request(vm: &mut Vm, offset: isize) -> JsValue {
    if let Some(bridge) = super::get_bridge(vm) {
        let mut history = bridge.history.borrow_mut();
        if offset != 0
            && history
                .index
                .checked_add_signed(offset)
                .is_some_and(|target| target < history.entries.len())
        {
            history.requested = Some(offset);
        }
    }
    JsValue::Undefined
}

impl JsRuntime {
    pub(crate) fn take_history_offset(&mut self) -> Option<isize> {
        self.history.borrow_mut().requested.take()
    }

    pub(crate) fn traverse_history(&mut self, current: &str, url: &str, offset: isize) -> bool {
        let mut history = self.history.borrow_mut();
        let Some(index) = history.index.checked_add_signed(offset) else {
            return false;
        };
        let Some((target, state)) = history.entries.get(index) else {
            return false;
        };
        if offset == 0
            || target != url
            || history.url != current
            || !history.changes.is_empty()
            || self.timers.len() >= MAX_PENDING_TIMERS
        {
            return false;
        }
        let id = self.next_timer_id;
        self.next_timer_id += 1;
        self.timers.insert(
            0,
            PendingTimer {
                id,
                callback: native_fn("popstate", deliver),
                this_arg: JsValue::Undefined,
                args: alloc::vec![JsValue::String(url.into()), state.clone()],
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            },
        );
        history.requested = None;
        history.index = index;
        history.url = url.into();
        self.native_api_url = url.into();
        true
    }
}

fn deliver(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [JsValue::String(url), saved] = args else {
        return JsValue::Undefined;
    };
    let Some(bridge) = super::get_bridge(vm) else {
        return JsValue::Undefined;
    };
    if bridge.history.borrow().url != *url {
        return JsValue::Undefined;
    }
    let state = snapshot(saved).unwrap_or(JsValue::Null);
    let win = vm.get_global("window");
    super::document::base_uri(vm, &[]);
    window::update_location_object(&win.get_property("location"), url);
    vm.get_global("document")
        .set_property("URL".into(), JsValue::String(url.clone()));
    win.get_property("history")
        .set_property("state".into(), state.clone());
    let event = super::build_event_object(
        vm,
        "popstate",
        &super::EventData::None,
        win.clone(),
        false,
        false,
    );
    event.set_property("composed".into(), JsValue::Bool(false));
    event.set_property("eventPhase".into(), JsValue::Number(2.0));
    event.set_property("state".into(), state);
    let listeners = element::synthetic_event_callbacks(vm, usize::MAX, "popstate", None);
    call_event_listener(vm, &win.get_property("onpopstate"), &event, &win);
    for listener in listeners {
        listener.invoke(vm, &event, &win);
    }
    event.set_property("currentTarget".into(), JsValue::Null);
    event.set_property("eventPhase".into(), JsValue::Number(0.0));
    JsValue::Undefined
}

#[test]
fn traversal_matches_adjacent_entries_and_copies_route_data() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_url("https://example.test/a");
    page.set_html_no_js("<main>Routes</main>");
    page.execute_js(&[String::from(
        r#"
        var data={names:['one']}, trace='';
        history.replaceState(data, '', '/results');
        data.names[0]='edit';
        const current = history.state;
        trace += current !== data && current === history.state &&
            current.names[0] === 'one' ? 'copy:' : 'alias:';
        current.names[0] = 'local';
        var next = {names:['two']};
        history.pushState(next, '', '/watch');
        next.names[0] = 'edit';
        trace += history.state.names[0] + ':';
        history.state.names[0] = 'local';
        window.onpopstate=e=>trace += e.state.names[0] + location.pathname;
        window.addEventListener('popstate', e=>trace += e.state===history.state ? '!' : '?');
    "#,
    )]);
    assert_eq!(page.take_history_changes().len(), 2);
    assert!(!page.traverse_document_history("https://other.test/results", false));
    assert!(page.traverse_document_history("https://example.test/results", false));
    page.tick(16);
    assert!(page.traverse_document_history("https://example.test/watch", true));
    page.tick(16);
    page.execute_js(&["console.log(trace)".into()]);
    assert!(
        page.js_console()
            .join(" ")
            .contains("copy:two:one/results!two/watch!"),
        "{:?}",
        page.js_console()
    );
}

#[test]
fn traversal_dispatches_at_target_and_releases_current_target() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_url("https://example.test/a");
    page.set_html_no_js("<main>Routes</main>");
    page.execute_js(&[String::from(
        r#"
        var last, trace = [], init={n:1};
        history.replaceState(init, "", "/one");
        history.pushState({n:2}, "", "/two");
        window.onpopstate=e=>{
            last=e;
            trace.push(e instanceof PopStateEvent && e instanceof Event &&
                !e.composed && !e.bubbles && !e.cancelable &&
                e.target===window && e.currentTarget===window &&
                e.eventPhase===2 && e.state===history.state ? e.state.n : 'error');
        };
        "#,
    )]);
    assert_eq!(page.take_history_changes().len(), 2);
    for (url, forward) in [
        ("https://example.test/one", false),
        ("https://example.test/two", true),
    ] {
        assert!(page.traverse_document_history(url, forward));
        page.tick(16);
        page.execute_js(&["trace.push(last.currentTarget===null && last.eventPhase===0)".into()]);
    }
    page.execute_js(&[String::from(
        r#"
        const e = new PopStateEvent('custom', {state:init, bubbles:true});
        trace.push(e.state===init && e.bubbles && !e.isTrusted,
            new PopStateEvent('popstate').state===null);
        console.log(trace.join(','));
        "#,
    )]);
    assert!(
        page.js_console()
            .join(" ")
            .contains("1,true,2,true,true,true"),
        "{:?}",
        page.js_console()
    );
}

#[test]
fn script_history_requests_validate_offset_and_tab_destination() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_url("https://example.test/a");
    page.set_html_no_js("<main>Routes</main>");
    page.execute_js(&[String::from(
        r#"
        history.pushState({n:1}, "", "/b");
        history.pushState({n:2}, "", "/c");
        history.go(-2);
        console.log(location.pathname);
        "#,
    )]);
    assert!(page.js_console().join(" ").contains("/c"));
    assert_eq!(page.take_history_changes().len(), 2);
    assert_eq!(page.take_history_offset(), Some(-2));
    assert_eq!(page.take_history_offset(), None);
    assert!(!page.traverse_document_history_by("https://example.test/b", -2));
    assert!(page.traverse_document_history_by("https://example.test/a", -2));
    page.tick(16);
    page.execute_js(&["history.back(); history.go(5);".into()]);
    assert_eq!(page.take_history_offset(), None);
    page.execute_js(&["history.forward()".into()]);
    assert_eq!(page.take_history_offset(), Some(1));
    assert!(page.traverse_document_history_by("https://example.test/b", 1));
    page.tick(16);
    page.execute_js(&["history.back()".into()]);
    assert_eq!(page.take_history_offset(), Some(-1));
}

#[test]
fn push_state_distinguishes_entries_at_the_same_url() {
    let mut page = crate::WebView::new_headless(400, 200);
    let url = "https://example.test/section/list";
    page.set_url(url);
    page.set_html_no_js("<main>Routes</main>");
    page.execute_js(&[String::from(
        r#"
        const n = history.length;
        history.replaceState({page:1}, '');
        history.pushState({page:2}, '');
        history.pushState({page:3}, '', location.href);
        var trace = [history.length - n, history.state.page];
        window.addEventListener('popstate', e => trace.push(e.state.page));
    "#,
    )]);
    let changes = page.take_history_changes();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().all(|c| c.url == url && !c.replace));
    for forward in [false, false, true] {
        assert!(page.traverse_document_history(url, forward));
        page.tick(16);
    }
    page.execute_js(&["console.log(trace.join(','))".into()]);
    assert!(page.js_console().join(" ").contains("2,3,2,1,2"));
}

#[test]
fn base_uri_follows_the_first_connected_base_and_preserves_document_identity() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_url("https://example.test/section/list");
    page.set_html_no_js("<head><base></head><body><main>Routes</main></body>");
    page.execute_js(&[String::from(r#"
        const el=document.createElement('a');
        const base=document.createElement('base');
        base.setAttribute('href','assets/');
        const trace=[document.documentURI,document.baseURI,el.baseURI,new URL('a',document.baseURI).href];
        document.head.appendChild(base);
        trace.push(document.baseURI);
        history.pushState(null,'','/new/page');
        trace.push(document.baseURI,el.baseURI,document.documentURI);
        base.setAttribute('href','https://static.example.test/items/');
        trace.push(el.baseURI,location.origin);
        base.remove();
        trace.push(document.baseURI);
        console.log(trace.join('|'));
    "#)]);
    let expected = [
        "https://example.test/section/list", "https://example.test/section/list",
        "https://example.test/section/list", "https://example.test/section/a",
        "https://example.test/section/assets/", "https://example.test/section/assets/",
        "https://example.test/section/assets/", "https://example.test/new/page",
        "https://static.example.test/items/", "https://example.test", "https://example.test/new/page",
    ];
    assert!(page.js_console().join(" ").contains(&expected.join("|")), "{:?}", page.js_console());
}

#[test]
fn parsed_and_inserted_bases_survive_history_and_dom_commits() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_url("https://example.test/section/list");
    page.set_html_no_js(r#"<head><base href="first/"><base href="second/"></head><body><main>Routes</main></body>"#);
    page.execute_js(&[String::from(r#"
        const t=[document.baseURI];
        document.querySelector("base").remove();
        t.push(document.baseURI);
        document.querySelector("base").remove();
        const dynamic=document.createElement("base");
        dynamic.setAttribute("href","assets/");
        document.head.appendChild(dynamic);
        history.pushState(null, "", "/new/page");
    "#)]);
    page.execute_js(&[String::from(r#"
        t.push(document.baseURI);
        dynamic.remove();
        t.push(document.baseURI);
        console.log(t.join('|'));
    "#)]);
    let expected = [
        "https://example.test/section/first/",
        "https://example.test/section/second/",
        "https://example.test/section/assets/",
        "https://example.test/new/page",
    ];
    assert!(page.js_console().join(" ").contains(&expected.join("|")), "{:?}", page.js_console());
}

#[test]
fn tab_offsets_skip_private_routes_but_still_count_repeated_urls() {
    let mut page = crate::WebView::new_headless(400, 200);
    let a = "https://example.test/a";
    let b = "https://example.test/b";
    page.set_url(a);
    page.set_html_no_js("<main>Routes</main>");
    page.execute_js(&[String::from(r#"
        var seen = [];
        window.onpopstate = e => seen.push(e.state);
        history.replaceState(1, "", "/a");
        history.pushState(2, "", "/callback");
        history.pushState(3, "", "/signin");
        history.pushState(4, "", "/b");
        history.pushState(5, "", "/b");
    "#)]);
    assert_eq!(page.take_history_changes().len(), 4);
    assert!(!page.traverse_visible_document_history_by(a, -1));
    assert!(!page.traverse_visible_document_history_by(a, isize::MIN));
    assert!(!page.traverse_visible_document_history_by(b, 0));
    for (url, offset) in [(b, -1), (a, -1), (b, 2), (a, -2), (b, 1)] {
        assert!(page.traverse_visible_document_history_by(url, offset));
        page.tick(16);
    }
    page.execute_js(&["console.log(seen.join(','))".into()]);
    assert!(page.js_console().join(" ").contains("4,1,5,1,4"));
}
