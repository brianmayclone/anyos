//! Loading stages of a document (HTML, 13.2.7 "The end").
//!
//! A host that runs the page's scripts one by one announces the stages:
//! `begin_loading`, `queue_document_ready` after the deferred scripts and
//! `queue_window_load` at the end. Without `begin_loading` the document
//! counts as complete and ready listeners run on registration.
use super::*;

const STAGE: &str = "\0stage";
const LOADING: f64 = 1.;
const INTERACTIVE: f64 = 2.;
const READY: f64 = 3.;
const COMPLETE: f64 = 4.;

fn stage(document: &JsValue) -> f64 {
    match document.get_property(STAGE) {
        JsValue::Number(stage) => stage,
        _ => 0.,
    }
}

fn enter(vm: &mut Vm, next: f64) -> bool {
    let document = vm.get_global("document");
    let now = stage(&document);
    if now == 0. || now >= next {
        return false;
    }
    document.set_hidden_property(STAGE.into(), JsValue::Number(next));
    let state = match next {
        INTERACTIVE => "interactive",
        COMPLETE => "complete",
        _ => return true,
    };
    show(&document, state);
    deliver(vm, "readystatechange");
    true
}

fn show(document: &JsValue, state: &str) {
    if let JsValue::Object(document) = document {
        document.borrow_mut().set_hidden("readyState".into(), JsValue::String(state.into()));
    }
}

/// Take over a ready listener. False: the event is still to come, or it
/// has passed for good, and the listener is stored like any other.
pub(super) fn run_now(vm: &mut Vm, callback: &JsValue, event: &str, on_window: bool, capture: bool) -> bool {
    if !matches!(event, "DOMContentLoaded" | "load" | "readystatechange")
        || event == "readystatechange" && on_window
        // The document only sees the load of the elements in it.
        || event == "load" && !on_window
        || stage(&vm.get_global("document")) != 0.
    {
        return false;
    }
    call_ready_listener(vm, callback, event, on_window, capture);
    true
}

pub(super) fn deliver(vm: &mut Vm, name: &str) {
    let document = vm.get_global("document");
    let window = vm.get_global("window");
    let bubbles = matches!(name, "DOMContentLoaded" | "scroll");
    let event = build_event_object(vm, name, &EventData::None, document.clone(), bubbles, false);
    if let (JsValue::Object(object), JsValue::Function(constructor)) = (&event, vm.get_global("Event")) {
        object.borrow_mut().prototype = constructor.borrow().prototype.clone();
    }
    event.set_property("composed".into(), JsValue::Bool(false));
    // The load event targets the document but only visits the window.
    let mut visits = Vec::new();
    if name == "load" {
        visits.push((&window, usize::MAX, None, 2.));
    } else {
        if bubbles {
            visits.push((&window, usize::MAX, Some(true), 1.));
        }
        visits.push((&document, 0, None, 2.));
        if bubbles {
            visits.push((&window, usize::MAX, Some(false), 3.));
        }
    }
    for (current, key, capture, phase) in visits {
        event.set_property("currentTarget".into(), current.clone());
        event.set_property("eventPhase".into(), JsValue::Number(phase));
        if phase == 2. {
            let handler = current.get_property(&alloc::format!("on{name}"));
            if matches!(handler, JsValue::Function(_)) {
                call_event_listener(vm, &handler, &event, current);
            }
        }
        for listener in element::synthetic_event_callbacks(vm, key, name, capture) {
            if get_bridge(vm).is_some_and(|bridge| bridge.immediate_stopped) {
                break;
            }
            vm.steps = 0;
            listener.invoke(vm, &event, current);
        }
        if get_bridge(vm).is_some_and(|bridge| bridge.propagation_stopped || bridge.immediate_stopped) {
            break;
        }
    }
    event.set_property("currentTarget".into(), JsValue::Null);
    event.set_property("eventPhase".into(), JsValue::Number(0.));
}

/// Deferred scripts run in an interactive document.
pub(super) fn before_script(vm: &mut Vm, mode: &ScriptMode) {
    if !matches!(mode, ScriptMode::Blocking | ScriptMode::Async) {
        enter(vm, INTERACTIVE);
    }
}

impl JsRuntime {
    /// The host is about to run the scripts of a new document.
    pub fn begin_loading(&mut self) {
        self.loading = true;
    }

    /// Whether the scripts of a new document are still to come.
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub(super) fn install_stage(&mut self) {
        if self.loading {
            let document = self.engine.vm().get_global("document");
            document.set_hidden_property(STAGE.into(), JsValue::Number(LOADING));
            show(&document, "loading");
        }
    }

    /// All blocking and deferred scripts have run.
    pub fn queue_document_ready(&mut self) {
        if self.loading {
            self.loading = false;
            self.document_ready_pending = true;
        }
    }

    /// Called by the host after the document's script queue finishes.
    /// The actual property handler must execute on the JS worker.
    pub fn queue_window_load(&mut self) {
        self.queue_document_ready();
        if !self.window_load_fired {
            self.window_load_pending = true;
        }
    }

    /// Deliver the next due stage. The load event waits for scripts that
    /// the page inserted and that are still on their way.
    pub(super) fn deliver_stage(&mut self, dom: &Dom) -> bool {
        if self.document_ready_pending {
            self.document_ready_pending = false;
            self.run_with_dom(dom, |engine| {
                let vm = engine.vm();
                enter(vm, INTERACTIVE);
                if enter(vm, READY) {
                    deliver(vm, "DOMContentLoaded");
                }
                JsValue::Undefined
            });
            return true;
        }
        if !self.window_load_pending || self.xhr_queue().is_some_and(|queue| queue.scripts_pending()) {
            return false;
        }
        self.window_load_pending = false;
        self.window_load_fired = true;
        self.run_with_dom(dom, |engine| {
            enter(engine.vm(), COMPLETE);
            deliver(engine.vm(), "load");
            JsValue::Undefined
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::js::{JsRuntime, ScriptEntry, ScriptMode};
    use alloc::string::{String, ToString};
    use alloc::vec::Vec;

    #[test]
    fn stages_follow_the_scripts_in_order() {
        let mut page = crate::WebView::new(400, 300);
        page.set_url("https://site.test/");
        page.set_html_no_js("<body><script src=a.js></script><script defer src=b.js></script></body>");
        page.js_runtime().begin_loading();
        page.execute_js(&[
            r#"window.seen = [];
            const log = name => event => seen.push(name + ':' + document.readyState + ':' + event.eventPhase);
            document.onreadystatechange = log('state');
            window.addEventListener('DOMContentLoaded', log('win'));
            window.addEventListener('DOMContentLoaded', log('capture'), true);
            document.addEventListener('DOMContentLoaded', log('doc'));
            window.addEventListener('load', log('load'), { once: true });
            window.onload = log('onload');
            seen.push(document.readyState);"#.to_string(),
            "seen.push('defer:' + document.readyState)".to_string(),
        ]);
        page.js_runtime().queue_window_load();
        page.run_timers(1);
        page.execute_js(&["window.addEventListener('load', () => seen.push('late')); console.log(seen.join(' '))".to_string()]);
        page.run_timers(1);
        assert_eq!(page.js_console().join("\n"), "loading state:interactive:2 defer:interactive \
            capture:interactive:1 doc:interactive:2 win:interactive:3 state:complete:2 onload:complete:2 load:complete:2");
    }

    #[test]
    fn deferred_scripts_wait_for_blocking_ones() {
        let dom = crate::html::parse("<script defer src=1></script><script async src=2></script>\
            <script type=module src=3></script><script defer>4</script><script async>5</script><script src=6></script>");
        let order: Vec<String> = JsRuntime::collect_script_entries(&dom).into_iter().map(|entry| match entry {
            ScriptEntry::External { src, mode } => src + if matches!(mode, ScriptMode::Async) { "a" } else { "" },
            ScriptEntry::Inline { text, .. } => text,
        }).collect();
        assert_eq!(order.join(" "), "4 5 6 1 3 2a");
    }

    #[test]
    fn image_load_stays_away_from_the_window() {
        let mut page = crate::WebView::new(400, 300);
        page.set_html_no_js("<body><img src=a></body>");
        page.js_runtime().begin_loading();
        page.execute_js(&["window.addEventListener('load', e => console.log('window', e.target === document), true);\
            document.images[0].onload = () => console.log('image')".to_string()]);
        page.add_image("a", alloc::vec![0; 4], 2, 2);
        page.image_finished("a");
        page.run_timers(1);
        page.js_runtime().queue_window_load();
        page.run_timers(1);
        assert_eq!(page.js_console().join("\n"), "image\nwindow true");
    }
}
