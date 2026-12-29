//! Report an exception (HTML, 8.1.4.6): console, `onerror`, error event.
use super::*;

const ACTIVE: &str = "\0reporting";

/// Report what the last callback left uncaught, if anything.
pub(super) fn settle(vm: &mut Vm, source: &str) {
    if let Some(error) = vm.last_exception.take().or(vm.pending_exception.take()) {
        vm.pending_exception = None;
        report(vm, source, &error);
    }
}

pub(super) fn report(vm: &mut Vm, source: &str, error: &JsValue) {
    let line = alloc::format!("[{source}] {}", js_exception_summary(error));
    let window = vm.get_global("window");
    // An error inside an error handler must not report itself again.
    if !matches!(window, JsValue::Object(_)) || window.get_property(ACTIVE).to_boolean() {
        vm.console_output.push(line);
        return;
    }
    window.set_hidden_property(ACTIVE.into(), JsValue::Bool(true));
    let text = |key: &str| match error.get_property(key) {
        JsValue::Undefined => None,
        value => Some(value.to_js_string()),
    };
    let message = match (error, text("message")) {
        (JsValue::Object(_), Some(message)) => {
            let name = vm.get_property_with_proto(error, "name").to_js_string();
            alloc::format!("Uncaught {name}: {message}")
        }
        _ => alloc::format!("Uncaught {}", error.to_js_string()),
    };
    let address = window.get_property("location").get_property("href").to_js_string();
    let event = build_event_object(vm, "error", &EventData::None, window.clone(), false, true);
    let details = [
        ("message", JsValue::String(message.into())),
        ("filename", JsValue::String(address.clone().into())),
        ("lineno", JsValue::Number(0.)),
        ("colno", JsValue::Number(0.)),
        ("error", error.clone()),
    ];
    for (name, value) in &details {
        event.set_property(String::from(*name), value.clone());
    }
    let saved = get_bridge(vm).map(|b| (b.propagation_stopped, b.immediate_stopped));
    let handler = window.get_property("onerror");
    let mut handled = false;
    if matches!(handler, JsValue::Function(_)) {
        let args = details.map(|(_, value)| value);
        handled = matches!(vm.call_value(&handler, &args, window.clone()), JsValue::Bool(true));
        settle(vm, "onerror");
    }
    for listener in element::synthetic_event_callbacks(vm, usize::MAX, "error", None) {
        listener.invoke(vm, &event, &window);
        if get_bridge(vm).is_some_and(|b| b.immediate_stopped) {
            break;
        }
    }
    if let (Some(bridge), Some(flags)) = (get_bridge(vm), saved) {
        (bridge.propagation_stopped, bridge.immediate_stopped) = flags;
    }
    window.set_hidden_property(ACTIVE.into(), JsValue::Bool(false));
    if !handled && !event.get_property("defaultPrevented").to_boolean() {
        let name = match error {
            JsValue::Object(_) => vm.get_property_with_proto(error, "name").to_js_string(),
            _ => String::new(),
        };
        problems::uncaught(&address, &name, error);
        vm.console_output.push(line);
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;

    #[test]
    fn uncaught_errors_reach_the_window_and_the_console() {
        let mut page = crate::WebView::new(400, 300);
        page.set_url("https://site.test/");
        page.set_html_no_js("<body></body>");
        page.execute_js(&[
            "window.onerror = (m, f, l, c, e) => { console.log('on', m, f, e.name); return e.name === 'RangeError' };\
             window.addEventListener('error', e => { console.log('ev', e.message, e.error.name); undefinedCall() });\
             missing.x".to_string(),
            "throw new RangeError('quiet')".to_string(),
            "document.addEventListener('go', () => { throw 'text' });\
             document.addEventListener('go', () => console.log('second'));\
             document.dispatchEvent(new Event('go')); console.log('after');\
             window.onerror = null; setTimeout(() => { throw new Error('late') }, 0)".to_string(),
        ]);
        page.run_timers(5);
        let out = page.js_console().join("\n");
        for part in ["on Uncaught ReferenceError: missing is not defined https://site.test/ ReferenceError",
            "ev Uncaught ReferenceError: missing is not defined ReferenceError", "[script] ReferenceError: missing",
            "on Uncaught RangeError: quiet", "on Uncaught text", "second\nafter", "ev Uncaught Error: late Error"] {
            assert!(out.contains(part), "{part}\n---\n{out}");
        }
        assert!(!out.contains("[script] RangeError"), "{out}");
    }
}
