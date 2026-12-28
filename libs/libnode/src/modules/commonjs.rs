//! CommonJS lookup for Node scripts. Rust resolves filenames and built-ins.
//! The JavaScript wrapper keeps each caller's directory and executes modules
//! in the running VM, including nested and cyclic requires.

use alloc::format;
use alloc::string::String;
use libjs::value::{JsObject, JsValue};
use libjs::vm::{native_fn, Vm};

use super::util::object;
use crate::resolver::{ModuleKind, ModuleResolver};

pub fn install(engine: &mut libjs::JsEngine, cwd: &str) {
    let factory = engine.eval(include_str!("commonjs.js"));
    let require = engine.vm().call_value(
        &factory,
        &[
            native_fn("lookup", lookup),
            JsValue::String(String::from(cwd).into()),
            native_fn("registered", registered),
        ],
        JsValue::Undefined,
    );
    engine.set_global("require", require);
}

fn registered(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = args[0].to_js_string();
    JsValue::Bool(vm.module_registry.contains_key(&name) || vm.module_sources.contains_key(&name))
}

fn lookup(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = args[0].to_js_string();
    let result = JsValue::new_object();
    if let Some(value) = vm.module_registry.get(&id) {
        result.set_property(String::from("builtin"), value.clone());
        return result;
    }
    let dir = args[1].to_js_string();
    let cwd = args[2].to_js_string();
    let Some(file) = ModuleResolver::new(&cwd).resolve(&id, &dir) else {
        vm.pending_exception = Some(vm.make_type_error(&format!("Cannot find module '{}'", id)));
        return JsValue::Undefined;
    };
    let source = match file.kind {
        ModuleKind::JavaScript => crate::runtime::strip_hashbang(&file.source),
        ModuleKind::Json => file.source,
    };
    result.set_property(
        String::from("filename"),
        JsValue::String(file.filename.into()),
    );
    result.set_property(String::from("path"), JsValue::String(file.dirname.into()));
    result.set_property(String::from("source"), JsValue::String(source.into()));
    result.set_property(
        String::from("json"),
        JsValue::Bool(file.kind == ModuleKind::Json),
    );
    result
}

pub fn module_object(filename: &str, dirname: &str) -> JsValue {
    let mut module = JsObject::new();
    module.set(
        String::from("id"),
        JsValue::String(String::from(filename).into()),
    );
    module.set(
        String::from("filename"),
        JsValue::String(String::from(filename).into()),
    );
    module.set(
        String::from("path"),
        JsValue::String(String::from(dirname).into()),
    );
    module.set(String::from("loaded"), JsValue::Bool(false));
    module.set(String::from("exports"), JsValue::new_object());
    object(module)
}
