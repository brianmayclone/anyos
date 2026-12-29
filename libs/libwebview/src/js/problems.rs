//! What a browser may write into its log about errors of a page: enough to
//! find a fault, but nothing that the page or its visitor entered.

use alloc::{format, string::String};
use core::sync::atomic::{AtomicPtr, Ordering};
use libjs::JsValue;

static SINK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Receive one line for each uncaught error of all pages, on their threads.
pub fn on_problem(sink: fn(&str)) {
    SINK.store(sink as *mut (), Ordering::Release);
}

/// An error that no handler of the page took care of.
pub(super) fn uncaught(address: &str, name: &str, error: &JsValue) {
    let sink = SINK.load(Ordering::Acquire);
    if sink.is_null() {
        return;
    }
    let message = match error {
        JsValue::Object(_) => error.get_property("message").to_js_string(),
        _ => String::new(),
    };
    // SAFETY: `on_problem` is the only place that stores something here.
    let sink: fn(&str) = unsafe { core::mem::transmute(sink) };
    sink(&line(address, name, &message));
}

fn line(address: &str, name: &str, message: &str) -> String {
    let host = host(address);
    match name {
        // The engine writes these messages. All others can quote anything.
        "TypeError" | "ReferenceError" | "RangeError" => format!("{host}: {name}: {}", harmless(message)),
        "" => format!("{host}: uncaught value"),
        _ if plain(name) => format!("{host}: {name}"),
        _ => format!("{host}: uncaught error"),
    }
}

/// The server of an address, without port, path and user.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or("", |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default();
    if host.is_empty() { "page" } else { host }
}

fn plain(word: &str) -> bool {
    word.len() <= 32 && word.bytes().all(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'$' | b'.'))
}

/// Pages can throw errors of these kinds too. Whatever could be a number, an
/// address or a token is left out.
fn harmless(message: &str) -> String {
    let mut out = String::new();
    for word in message.split_whitespace().take(24) {
        if !out.is_empty() {
            out.push(' ');
        }
        let core = word.trim_matches(['\'', '"', '`', '(', ')', ',', ':', ';', '.']);
        out.push_str(if plain(core) { word } else { "…" });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_name_the_fault_but_no_addresses_or_values() {
        assert_eq!(
            line("https://user:SECRET@site.test:8443/a?code=SECRET", "TypeError", "Cannot read properties of null (reading 'form')"),
            "site.test: TypeError: Cannot read properties of null (reading 'form')");
        for (name, message) in [
            ("Error", "SECRET"),
            ("SyntaxError", "SECRET is not JSON"),
            ("SECRET=1", ""),
            ("TypeError", "https://a.test/SECRET?SECRET=1 a@SECRET SECRET-1 eyJSECRET.x1 'SECRET/x'"),
        ] {
            let line = line("https://site.test/#SECRET", name, message);
            assert!(!line.contains("SECRET"), "{line}");
        }
        assert_eq!(host("about:blank"), "page");
    }
}
