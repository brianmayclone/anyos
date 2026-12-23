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
}

/// The addresses a registered module imports statically.
fn imports(vm: &Vm, address: &str) -> Option<Vec<String>> {
    let source = vm.module_sources.get(address)?;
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
    let window = vm.get_global("window");
    if window.get_property("__loadModule").is_undefined() {
        let tools = JsValue::new_object();
        tools.set_property("fetch".into(), native_fn("fetch", fetch::native_fetch));
        tools.set_property("register".into(), native_fn("register", register));
        tools.set_property("evaluate".into(), native_fn("evaluate", |vm, args| {
            let source = arg_string(vm, args, 0);
            modules::evaluate(vm, &source)
        }));
        window.set_hidden_property("__moduleTools".into(), tools);
        if let Err(error) = libjs::vm::builtins::run_inserted_script(vm, include_str!("modules.js")) {
            vm.log_engine(&alloc::format!("[modules] {error}"));
            return None;
        }
    }
    let loader = window.get_property("__loadModule");
    Some(vm.call_value(&loader, &[JsValue::String(address.into())], JsValue::Undefined))
}

/// `register(address, text, finalAddress)` stores a module. The result lists
/// its imports, or is null when the module is unknown and has no text.
fn register(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let address = arg_string(vm, args, 0);
    if args.len() > 1 && !vm.module_sources.contains_key(&address) {
        let text = arg_string(vm, args, 1);
        // The same text under another name is the same module.
        let known = vm.module_sources.values().find(|source| ***source == text).cloned();
        let source = known.unwrap_or_else(|| Rc::new(text));
        let target = arg_string(vm, args, 2);
        if target.contains("://") && !vm.module_sources.contains_key(&target) {
            vm.module_sources.insert(target, source.clone());
        }
        vm.module_sources.insert(address.clone(), source);
    }
    match imports(vm, &address) {
        Some(list) => JsValue::new_array(list.into_iter().map(JsValue::string).collect()),
        None => JsValue::Null,
    }
}
