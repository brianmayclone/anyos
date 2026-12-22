//! Module bindings and the parts of a module that know its address.
use super::{builtins, native_fn, LocalSlot, Vm};
use crate::compiler::modules::EXPORT_GETTER;
use crate::value::*;
use alloc::string::String;
use alloc::vec::Vec;

impl Vm {
    /// The exporting module's own cell, or the value of a host's object.
    pub(super) fn import_binding(&mut self, module: &JsValue, name: &str) -> LocalSlot {
        if let JsValue::Object(module) = module {
            let module = module.borrow();
            if let Some(JsValue::Function(getter)) = module.properties.get(name).and_then(|p| p.getter.as_ref()) {
                let getter = getter.borrow();
                if getter.name.as_ref().is_some_and(|name| name.as_str() == EXPORT_GETTER) {
                    if let Some(cell) = getter.upvalues.first() {
                        return LocalSlot::Cell(cell.clone());
                    }
                }
            }
        }
        LocalSlot::Direct(self.get_property_invoking_getter(module, name))
    }
}

/// `export { from as to } from` the module that is the receiver.
pub(super) fn reexport(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let [from, to] = args else { return JsValue::Undefined };
    let (from, to) = (from.to_js_string(), to.to_js_string());
    let source = vm.current_this.clone();
    let JsValue::Object(exports) = vm.get_global("__exports__") else { return JsValue::Undefined };
    let copied: Vec<(String, Property)> = match &source {
        _ if from == "*" && to != "*" => [(to, Property::data(source.clone()))].into(),
        JsValue::Object(module) => {
            let module = module.borrow();
            if from == "*" {
                let own = exports.borrow();
                module.properties.iter()
                    .filter(|(name, property)| {
                        property.enumerable && name.as_str() != "default" && !own.properties.contains_key(name)
                    })
                    .map(|(name, property)| (String::from(name.as_str()), property.clone()))
                    .collect()
            } else {
                module.properties.get(&from).map(|property| (to, property.clone())).into_iter().collect()
            }
        }
        _ => Vec::new(),
    };
    let mut exports = exports.borrow_mut();
    for (name, property) in copied {
        exports.properties.insert(name, property);
    }
    JsValue::Undefined
}

/// `import(...)` written in the module at `args[0]`.
pub(super) fn import_from(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    bound_to(args, "import", |vm, args| {
        let base = args.first().map(JsValue::to_js_string).unwrap_or_default();
        vm.module_base_stack.push(base);
        let result = builtins::dynamic_module_import_fn(vm, args.get(1..).unwrap_or(&[]));
        vm.module_base_stack.pop();
        result
    })
}

fn bound_to(args: &[JsValue], name: &str, native: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let function = native_fn(name, native);
    if let JsValue::Function(function) = &function {
        function.borrow_mut().bound_args = args.to_vec();
    }
    function
}

/// The address an import map gives `specifier`: an exact entry, or else the
/// longest entry ending in `/` it starts with (HTML, 8.1.6.2).
pub fn map_specifier(map: &[(String, String)], specifier: &str) -> Option<String> {
    let exact = map.iter().find(|(key, _)| key == specifier);
    if let Some((_, address)) = exact {
        return Some(address.clone());
    }
    map.iter()
        .filter(|(key, address)| key.ends_with('/') && address.ends_with('/') && specifier.starts_with(key.as_str()))
        .max_by_key(|(key, _)| key.len())
        .map(|(key, address)| alloc::format!("{address}{}", &specifier[key.len()..]))
}

/// Read the text of `<script type=importmap>`. Scopes are not supported.
pub fn read_import_map(vm: &mut Vm, text: &str, base: &str) -> Vec<(String, String)> {
    let json = super::native_json::json_parse(vm, &[JsValue::String(text.into())]);
    if vm.pending_exception.take().is_some() {
        return Vec::new();
    }
    let imports = json.get_property("imports");
    let mut map = Vec::new();
    if let JsValue::Object(entries) = &imports {
        for key in entries.borrow().keys() {
            if let JsValue::String(address) = entries.borrow().get(&key) {
                if let Some(address) = builtins::resolve_specifier_against_base(base, &address) {
                    map.push((key.clone().into(), address));
                }
            }
        }
    }
    map
}

/// The `import.meta` object of the module at `args[0]` (HTML, 8.1.6.7.2).
pub(super) fn import_meta(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut url = args.first().map(JsValue::to_js_string).unwrap_or_default();
    if let Some(meta) = vm.module_metas.get(&url) {
        return meta.clone();
    }
    let key = url.clone();
    if url.is_empty() {
        let location = vm.get_global("location");
        url = vm.get_property_invoking_getter(&location, "href").to_js_string();
    }
    let address = JsValue::String(url.into());
    let meta = JsValue::new_object();
    meta.set_property("url".into(), address.clone());
    meta.set_property("resolve".into(), bound_to(&[address], "resolve", |vm, args| {
        let [base, specifier, ..] = args else { return JsValue::Undefined };
        let specifier = specifier.to_js_string();
        match builtins::resolve_specifier_against_base(&base.to_js_string(), &specifier) {
            Some(url) => JsValue::String(url.into()),
            None => {
                let error = vm.make_type_error(&alloc::format!("Failed to resolve module specifier '{specifier}'"));
                vm.throw_native(error);
                JsValue::Undefined
            }
        }
    }));
    vm.module_metas.insert(key, meta.clone());
    meta
}

#[cfg(all(test, feature = "host"))]
mod tests {
    fn run(modules: &[(&str, &str)], script: &str) -> String {
        let mut engine = crate::JsEngine::new();
        for (url, source) in modules {
            engine.register_module_source(url, source);
        }
        engine.eval(script).to_js_string()
    }
    use alloc::string::String;

    #[test]
    fn exports_are_live_bindings() {
        assert_eq!(run(&[
            ("https://t.test/m/count.js", "export let n=1; export const add=()=>{n++}; export {late, late as 'x'}; const late='L';\
                export const {p, q:[r]}={p:5,q:[6]}; export default function twice(v){return v*2} export async function wait(){}"),
            ("https://t.test/m/star.js", "export * from './count.js'; export * as all from './count.js'; export {add as plus} from './count.js'; export const p='own'"),
            ("https://t.test/m/main.js", "import twice,{n,add,late,r} from './count.js'; import * as star from './star.js'; import {n as m, plus} from './star.js';\
                const before=n; add(); const see=()=>[n,m,star.n,star.all.n]; plus();\
                export const out=[before,see().join(),late,r,twice(4),star.p,star.r,star.default,typeof star.wait].join('|')"),
        ], "__import__('https://t.test/m/main.js').out"), "1|3,3,3,3|L|6|8|own|6||function");
    }

    #[test]
    fn import_cycles_evaluate_each_module_once() {
        assert_eq!(run(&[
            ("https://t.test/a.js", "import {b} from './b.js'; globalThis.log=(globalThis.log||'')+'a'; export const a='A'; export const both=()=>a+b()"),
            ("https://t.test/b.js", "import {a} from './a.js'; globalThis.log=(globalThis.log||'')+'b'; let early; try{early=a}catch(e){early=e.name}\
                export const b=()=>a+early"),
        ], "__import__('https://t.test/a.js').both()+log"), "AAReferenceErrorba");
    }

    #[test]
    fn a_module_knows_its_address() {
        assert_eq!(run(&[
            ("https://t.test/x/one.js", "export const url=import.meta.url, same=import.meta===import.meta, up=import.meta.resolve('../y.js');\
                export const later=()=>import('./sub/two.js')"),
            ("https://t.test/x/sub/two.js", "export default import.meta.url"),
        ], "var m=__import__('https://t.test/x/one.js'),got=''; m.later().then(v=>{got=v.default}); [m.url,m.same,m.up].join()"),
            "https://t.test/x/one.js,true,https://t.test/y.js");
    }
}

#[cfg(test)]
#[test]
fn import_maps_name_modules() {
    let mut engine = crate::JsEngine::new();
    let map = read_import_map(engine.vm(), r##"{"imports":{"#entry":"/js/main.js","lib/":"https://cdn.test/lib/","x":"bare"}}"##, "https://site.test/a/b");
    assert_eq!(map_specifier(&map, "#entry").as_deref(), Some("https://site.test/js/main.js"));
    assert_eq!(map_specifier(&map, "lib/a/b.js").as_deref(), Some("https://cdn.test/lib/a/b.js"));
    assert_eq!(map_specifier(&map, "x"), None);
    assert!(read_import_map(engine.vm(), "{", "https://site.test/").is_empty());
    engine.vm().import_map = Some(map);
    engine.register_module_source("https://site.test/js/main.js", "export const n = 4;");
    engine.register_module_source("https://site.test/js/use.js", "import { n } from '#entry'; console.log(n)");
    engine.eval("import 'https://site.test/js/use.js'");
    assert_eq!(engine.console_output(), ["4"]);
}
