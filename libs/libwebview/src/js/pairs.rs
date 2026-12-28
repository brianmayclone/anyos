//! Lists of names and values, such as headers and form data, as scripts walk
//! through them.
use super::*;

pub(super) type NativeMethod = fn(&mut Vm, &[JsValue]) -> JsValue;

pub(super) fn install_pair_iterators(methods: &JsValue, entries: NativeMethod, keys: NativeMethod, values: NativeMethod) {
    let entries = native_fn("entries", entries);
    methods.set_hidden_property(libjs::vm::native_symbol::WELL_KNOWN_ITERATOR.into(), entries.clone());
    methods.set_hidden_property("entries".into(), entries);
    methods.set_hidden_property("keys".into(), native_fn("keys", keys));
    methods.set_hidden_property("values".into(), native_fn("values", values));
}

pub(super) fn pair_iterator(vm: &mut Vm, pairs: fn(&JsValue) -> Vec<(String, String)>, key: bool, value: bool) -> JsValue {
    let items = pairs(&vm.current_this).into_iter().map(|(k, v)| {
        let (k, v) = (JsValue::String(k.into()), JsValue::String(v.into()));
        match (key, value) {
            (true, true) => JsValue::new_array(vec![k, v]),
            (true, false) => k,
            _ => v,
        }
    }).collect();
    vm.make_internal_iterator(items)
}

pub(super) fn text_values(pairs: Vec<(String, String)>) -> Vec<(String, JsValue)> {
    pairs.into_iter().map(|(name, value)| (name, JsValue::String(value.into()))).collect()
}

pub(super) fn each_pair(vm: &mut Vm, pairs: Vec<(String, JsValue)>, callback: &JsValue, this: Option<&JsValue>, list: &JsValue) -> JsValue {
    if !callback.is_function() {
        vm.throw_native(vm.make_type_error("forEach needs a function"));
        return JsValue::Undefined;
    }
    let this = this.cloned().unwrap_or(JsValue::Undefined);
    for (name, value) in pairs {
        vm.call_value(callback, &[value, JsValue::String(name.into()), list.clone()], this.clone());
        if vm.last_exception.is_some() {
            break;
        }
    }
    JsValue::Undefined
}
