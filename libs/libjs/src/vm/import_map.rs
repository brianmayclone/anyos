//! Import maps: which address a name stands for in an import (HTML, 8.1.6.2).
use super::{builtins::resolve_specifier_against_base, Vm};
use crate::value::JsValue;
use alloc::string::String;
use alloc::vec::Vec;

type Entries = Vec<(String, String)>;

/// All import maps of a document.
#[derive(Default)]
pub struct ImportMap {
    imports: Entries,
    /// Entries for the modules below an address, the longest address first.
    scopes: Vec<(String, Entries)>,
}

impl ImportMap {
    /// Add the text of a `<script type=importmap>` of the document at `base`.
    /// What an earlier map says stays.
    pub fn read(&mut self, vm: &mut Vm, text: &str, base: &str) {
        let json = super::native_json::json_parse(vm, &[JsValue::String(text.into())]);
        if vm.pending_exception.take().is_some() {
            return;
        }
        add(&mut self.imports, entries(&json.get_property("imports"), base));
        let scopes = json.get_property("scopes");
        let JsValue::Object(object) = &scopes else { return };
        for name in object.borrow().keys() {
            let Some(address) = resolve(base, &name) else { continue };
            let address = keep_slash(address, &name);
            let new = entries(&object.borrow().get(&name), base);
            match self.scopes.iter_mut().find(|(known, _)| *known == address) {
                Some((_, known)) => add(known, new),
                None => self.scopes.push((address, new)),
            }
        }
        self.scopes.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    }

    /// The address for `specifier` in the module at `base`.
    pub fn find(&self, base: &str, specifier: &str) -> Option<String> {
        if self.imports.is_empty() && self.scopes.is_empty() {
            return None;
        }
        let address = resolve_specifier_against_base(base, specifier);
        let name = address.as_deref().unwrap_or(specifier);
        self.scopes.iter()
            .filter(|(scope, _)| scope == base || scope.ends_with('/') && base.starts_with(scope.as_str()))
            .find_map(|(_, entries)| lookup(entries, name))
            .or_else(|| lookup(&self.imports, name))
    }
}

/// An address, also a path without a leading `./`.
fn resolve(base: &str, text: &str) -> Option<String> {
    resolve_specifier_against_base(base, text)
        .or_else(|| resolve_specifier_against_base(base, &alloc::format!("./{text}")))
}

fn entries(object: &JsValue, base: &str) -> Entries {
    let JsValue::Object(object) = object else { return Vec::new() };
    let object = object.borrow();
    object.keys().iter().filter_map(|key| {
        let JsValue::String(address) = object.get(key) else { return None };
        let address = keep_slash(resolve_specifier_against_base(base, &address)?, &address);
        let name = match resolve_specifier_against_base(base, key) {
            Some(name) => keep_slash(name, key),
            None => String::from(key.as_str()),
        };
        Some((name, address))
    }).collect()
}

/// Resolving drops the slash that makes an entry stand for a directory.
fn keep_slash(mut address: String, text: &str) -> String {
    if text.ends_with('/') && !address.ends_with('/') {
        address.push('/');
    }
    address
}

fn add(known: &mut Entries, new: Entries) {
    for (name, address) in new {
        if !known.iter().any(|(known, _)| *known == name) {
            known.push((name, address));
        }
    }
}

/// An exact entry, or else the longest one ending in `/` the name starts with.
fn lookup(entries: &[(String, String)], name: &str) -> Option<String> {
    if let Some((_, address)) = entries.iter().find(|(key, _)| key == name) {
        return Some(address.clone());
    }
    entries.iter()
        .filter(|(key, address)| key.ends_with('/') && address.ends_with('/') && name.starts_with(key.as_str()))
        .max_by_key(|(key, _)| key.len())
        .map(|(key, address)| alloc::format!("{address}{}", &name[key.len()..]))
}

#[cfg(test)]
mod tests {
    use super::ImportMap;

    #[test]
    fn import_maps_name_modules() {
        let mut engine = crate::JsEngine::new();
        let page = "https://site.test/a/b";
        let mut map = ImportMap::default();
        map.read(engine.vm(), "{", page);
        assert_eq!(map.find(page, "#entry"), None);
        map.read(engine.vm(), r##"{"imports":{"#entry":"/js/main.js","lib/":"https://cdn.test/lib/","x":"bare","./old.js":"./new.js","/dir/":"/other/"},
            "scopes":{"/js/":{"lib/":"/own/"},"/js/deep/":{"lib/":"/deeper/"},"/js/one.js":{"#entry":"/two.js"}}}"##, page);
        map.read(engine.vm(), r##"{"imports":{"#entry":"/late.js","y":"/y.js"}}"##, page);
        for (base, name, address) in [
            (page, "#entry", Some("https://site.test/js/main.js")),
            (page, "y", Some("https://site.test/y.js")),
            (page, "lib/a/b.js", Some("https://cdn.test/lib/a/b.js")),
            (page, "x", None),
            (page, "../a/old.js", Some("https://site.test/a/new.js")),
            (page, "/dir/c.js", Some("https://site.test/other/c.js")),
            ("https://site.test/js/u.js", "lib/a.js", Some("https://site.test/own/a.js")),
            ("https://site.test/js/deep/u.js", "lib/a.js", Some("https://site.test/deeper/a.js")),
            ("https://site.test/js/one.js", "#entry", Some("https://site.test/two.js")),
            ("https://site.test/js/one.js", "y", Some("https://site.test/y.js")),
        ] {
            assert_eq!(map.find(base, name).as_deref(), address, "{name} in {base}");
        }
        engine.vm().import_map = Some(map);
        engine.register_module_source("https://site.test/js/main.js", "export const n = 4;");
        engine.register_module_source("https://site.test/own/m.js", "export const m = 5;");
        engine.register_module_source("https://site.test/js/use.js", "import { n } from '#entry'; import { m } from 'lib/m.js'; console.log(n, m)");
        engine.eval("import 'https://site.test/js/use.js'");
        assert_eq!(engine.console_output(), ["4 5"]);
    }

    #[test]
    fn neighbours_with_the_same_name_stay_apart() {
        let mut engine = crate::JsEngine::new();
        for version in ["v1", "v2"] {
            for name in ["./core.js", &alloc::format!("https://cdn.test/{version}/core.js")] {
                engine.register_module_source(name, &alloc::format!("export const version = '{version}'"));
            }
            engine.register_module_source(&alloc::format!("https://cdn.test/{version}/main.js"),
                "import { version } from './core.js'; console.log(version)");
        }
        engine.eval("import 'https://cdn.test/v1/main.js'; import 'https://cdn.test/v2/main.js'");
        assert_eq!(engine.console_output(), ["v1", "v2"]);
    }
}
