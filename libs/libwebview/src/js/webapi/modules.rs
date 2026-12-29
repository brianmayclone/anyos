//! Loading modules for `import()` while the page runs. Hosts fetch the static
//! graph before scripts start. Everything else is requested here, on demand.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use libjs::vm::modules;
use libjs::{JsValue, Vm};

use super::super::{arg_string, extract_module_specifiers, fetch, native_fn};

pub(in crate::js) fn install(vm: &mut Vm) {
    vm.module_loader = Some(load);
    vm.data_module = Some(|address| {
        let (kind, bytes) = super::super::local::data_url(address)?;
        let kind = kind.split(';').next().unwrap_or("").trim();
        let script = ["text/javascript", "application/javascript", "application/ecmascript", "text/ecmascript", "application/x-javascript"]
            .iter().any(|name| kind.eq_ignore_ascii_case(name));
        script.then(|| String::from_utf8_lossy(&bytes).into_owned())
    });
}

/// The addresses a registered module imports statically.
fn imports(vm: &Vm, address: &str) -> Option<Vec<String>> {
    let source = vm.module_sources.get(address)?;
    let address = vm.module_response_url(address);
    let specifiers = extract_module_specifiers(source);
    Some(specifiers.iter().filter_map(|specifier| modules::address_from(vm, address, specifier)).collect())
}

/// Whether the module can run without loading anything. Modules that already
/// ran have all their parts.
fn complete(vm: &Vm, address: &str) -> bool {
    let mut seen = alloc::collections::BTreeSet::new();
    let mut pending = alloc::vec![String::from(address)];
    while let Some(address) = pending.pop() {
        if vm.module_registry.contains_key(&address) || seen.contains(&address) {
            continue;
        }
        let Some(next) = imports(vm, &address) else { return false };
        pending.extend(next);
        seen.insert(address);
    }
    true
}

fn load(vm: &mut Vm, address: &str) -> Option<JsValue> {
    if complete(vm, address) {
        return None;
    }
    let loader = tool(vm, "__loadModule")?;
    Some(vm.call_value(&loader, &[JsValue::String(address.into())], JsValue::Undefined))
}

/// A parser slot in an embedded document. As with inserted modules, each
/// inline script gets its own address and external graphs share one loader.
pub(in crate::js) fn from_document(vm: &mut Vm, dom: &crate::dom::Dom, id: usize, source: &str) {
    use super::super::{element, http};
    let script = element::make_element(vm, id as i64);
    if dom.attr(id, "crossorigin").is_some_and(|mode| mode.eq_ignore_ascii_case("use-credentials")) {
        return element::script_done(vm, script, "error");
    }
    if let Some(src) = dom.attr(id, "src") {
        let src = src.trim_ascii();
        let address = http::resolve_request_url(vm, src);
        if src.is_empty() || dom.attr(id, "integrity").is_some() || http::serialized_origin(&address).is_none() {
            return element::script_done(vm, script, "error");
        }
        run(vm, &script, &address, None, true);
    } else {
        let base = http::resolve_request_url(vm, "");
        let address = alloc::format!("{base}#inline{id}");
        run(vm, &script, &address, Some(source.into()), true);
    }
}

/// Run a module script the page has inserted. An inline module brings its text.
pub(in crate::js) fn start(vm: &mut Vm, script: &JsValue, address: &str, text: Option<String>) {
    run(vm, script, address, text, false);
}

fn run(vm: &mut Vm, script: &JsValue, address: &str, text: Option<String>, parser: bool) {
    let inline = JsValue::Bool(text.is_some());
    if let Some(text) = text {
        vm.module_sources.insert(address.into(), Rc::new(text));
    }
    let Some(runner) = tool(vm, "__runModule") else { return fail(vm, script) };
    vm.call_value(&runner, &[JsValue::String(address.into()), script.clone(), inline, JsValue::Bool(parser)], JsValue::Undefined);
}

/// Report a script that cannot be loaded, after the current task.
pub(in crate::js) fn fail(vm: &mut Vm, script: &JsValue) {
    if let Some(runner) = tool(vm, "__runModule") {
        vm.call_value(&runner, &[JsValue::Null, script.clone()], JsValue::Undefined);
    }
}

fn tool(vm: &mut Vm, name: &str) -> Option<JsValue> {
    let window = vm.get_global("window");
    if window.get_property("__loadModule").is_undefined() {
        let tools = JsValue::new_object();
        tools.set_property("fetch".into(), native_fn("fetch", fetch::native_fetch));
        tools.set_property("register".into(), native_fn("register", register));
        tools.set_property("evaluate".into(), native_fn("evaluate", |vm, args| {
            let source = arg_string(vm, args, 0);
            modules::evaluate(vm, &source)
        }));
        tools.set_property("done".into(), native_fn("done", |vm, args| {
            let [script, event] = args else { return JsValue::Undefined };
            super::super::element::script_done(vm, script.clone(), &event.to_js_string());
            JsValue::Undefined
        }));
        window.set_hidden_property("__moduleTools".into(), tools);
        if let Err(error) = libjs::vm::builtins::run_inserted_script(vm, include_str!("modules.js")) {
            vm.log_engine(&alloc::format!("[modules] {error}"));
            return None;
        }
    }
    Some(window.get_property(name)).filter(JsValue::is_function)
}

/// `register(address, text, finalAddress)` stores a module. The result lists
/// its imports, or is null when the module is unknown and has no text.
fn register(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let address = arg_string(vm, args, 0);
    if args.len() > 1 && !vm.module_sources.contains_key(&address) {
        let text = arg_string(vm, args, 1);
        // Share identical source text. Each requested URL keeps its own module identity.
        let known = vm.module_sources.values().find(|source| ***source == text).cloned();
        let source = known.unwrap_or_else(|| Rc::new(text));
        let target = arg_string(vm, args, 2);
        if target != address && (target.starts_with("https://") || target.starts_with("http://")) {
            vm.module_response_urls.insert(address.clone(), target);
        }
        vm.module_sources.insert(address.clone(), source);
    }
    match imports(vm, &address) {
        Some(list) => JsValue::new_array(list.into_iter().map(JsValue::string).collect()),
        None => JsValue::Null,
    }
}

#[cfg(test)]
#[test]
fn data_addresses_hold_modules() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.js_runtime().engine.vm().import_map = Some({
        let mut map = modules::ImportMap::default();
        map.read(&mut Vm::new(), r#"{"imports":{"style":"data:application/javascript,",
            "tool":"data:text/javascript;base64,ZXhwb3J0IGRlZmF1bHQgNw=="}}"#, "https://example.test/");
        map
    });
    page.set_html(r#"<script type=module>import 'style'; import tool from 'tool';
        import { two } from "data:text/javascript,export const two = 2"; window.seen = tool + two;
        import('data:text/plain,1').catch(() => window.refused = true);</script>"#);
    for _ in 0..4 {
        page.run_timers_with_budget(16, 8);
    }
    page.eval_js_for_devtools("seen + ' ' + window.refused");
    assert_eq!(page.js_console().last().unwrap(), "< 9 true");
}

#[cfg(test)]
#[test]
fn scripts_of_the_source_text_report_load_and_error() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<script>var log = []</script>
        <script src=a.js onload=\"log.push('load ' + this.id + event.type + document.currentScript)\" id=a></script>
        <script src=b.js onload=\"log.push('wrong')\" onerror=\"log.push(event.type)\"></script>
        <script src=c.js id=c></script><script onload=\"log.push('inline')\">c.onload = () => log.push('c')</script>");
    page.enable_html_clicks("");
    let failed = crate::js::FAILED_SCRIPT;
    for (slot, text) in ["var log = []", "log.push('a runs')", failed, "", "log.push('last')"].iter().enumerate() {
        page.execute_indexed_js(&[(*text).into()], Default::default(), &[Some(slot)]);
    }
    page.eval_js_for_devtools("log.join()");
    assert_eq!(page.js_console().last().unwrap(), "< a runs,load aloadnull,error,last");
}
