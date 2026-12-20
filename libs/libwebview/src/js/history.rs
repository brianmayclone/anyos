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
    pub(super) changes: Vec<PendingNavigationRequest>,
    entries: Vec<(String, JsValue)>,
    index: usize,
    discarded: usize,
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
        if url != self.url {
            self.changes.push(PendingNavigationRequest {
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
                        result.set_property(key.clone(), copy(&prop.value, depth - 1, budget)?);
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

impl JsRuntime {
    pub(crate) fn traverse_history(&mut self, current: &str, url: &str, forward: bool) -> bool {
        let mut history = self.history.borrow_mut();
        let Some(index) = history
            .index
            .checked_add_signed(if forward { 1 } else { -1 })
        else {
            return false;
        };
        let Some((target, state)) = history.entries.get(index) else {
            return false;
        };
        if target != url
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
                is_raf: false,
            },
        );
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
        call_event_listener(vm, &listener, &event, &win);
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
