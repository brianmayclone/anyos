//! What a browser may write into its log about errors of a page: enough to
//! find a fault, but nothing that the page or its visitor entered.

use core::sync::atomic::{AtomicPtr, Ordering};

static SINK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Receive the kind of each uncaught error of all pages, on their threads.
pub fn on_problem(sink: fn(&str)) {
    SINK.store(sink as *mut (), Ordering::Release);
}

/// An error that no handler of the page took care of.
pub(super) fn uncaught(name: &str) {
    let sink = SINK.load(Ordering::Acquire);
    if sink.is_null() {
        return;
    }
    // SAFETY: `on_problem` is the only place that stores something here.
    let sink: fn(&str) = unsafe { core::mem::transmute(sink) };
    sink(known(name));
}

/// Scripts can throw anything under any name and with any message. Only names
/// that the standards define are passed on.
fn known(name: &str) -> &'static str {
    const NAMES: &[&str] = &[
        "Error", "TypeError", "ReferenceError", "RangeError", "SyntaxError", "URIError", "EvalError", "AggregateError",
        "AbortError", "DataCloneError", "HierarchyRequestError", "InvalidCharacterError", "InvalidStateError",
        "NetworkError", "NotAllowedError", "NotFoundError", "NotSupportedError", "QuotaExceededError", "SecurityError",
        "TimeoutError",
    ];
    NAMES.iter().find(|known| **known == name).copied().unwrap_or("unknown error")
}

#[cfg(test)]
mod tests {
    use alloc::string::ToString;
    use std::{string::String, sync::Mutex, vec::Vec};

    static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    #[test]
    fn nothing_a_page_says_is_passed_on() {
        super::on_problem(|line| LINES.lock().unwrap().push(line.to_string()));
        let mut page = crate::WebView::new(400, 300);
        page.set_url("https://secret.test/Erika");
        page.set_html_no_js("<body></body>");
        for script in ["throw new TypeError('Erika Mustermann geheim')", "throw 'Erika'",
            "const e = new Error('geheim'); e.name = 'Erika'; throw e", "throw new DOMException('Erika', 'AbortError')"] {
            page.execute_js(&[script.into()]);
        }
        // Other tests may add errors of their own at the same time.
        let lines = LINES.lock().unwrap().clone();
        for expected in ["TypeError", "unknown error", "AbortError"] {
            assert!(lines.iter().any(|line| line == expected), "{lines:?}");
        }
        assert!(!lines.iter().any(|line| ["Erika", "geheim", "secret"].iter().any(|word| line.contains(word))), "{lines:?}");
    }
}
