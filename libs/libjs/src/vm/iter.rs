//! Iterator handling for for-of / for-in loops and array destructuring.
//!
//! Implements the ES2023 Iterator Protocol:
//! - `GetIterator(val)`: calls `val[Symbol.iterator]()` to get an iterator object
//! - `IteratorNext(iter)`: see `iterators.rs`

use alloc::collections::BTreeSet;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::cell::RefCell;

use super::native_proxy;
use super::native_symbol::WELL_KNOWN_ITERATOR;
use super::Vm;
use crate::value::*;

/// Whether nothing in this prototype chain is enumerable.
fn inherits_no_keys(mut link: Option<Rc<RefCell<JsObject>>>) -> bool {
    while let Some(object) = link {
        let object = object.borrow();
        if object.properties.values().any(|property| property.enumerable) {
            return false;
        }
        link = object.prototype.clone();
    }
    true
}

impl Vm {
    fn collect_for_in_keys_from_object(
        &self,
        obj: &Rc<RefCell<JsObject>>,
        seen: &mut BTreeSet<JsStr>,
        out: &mut Vec<JsValue>,
    ) {
        let borrowed = obj.borrow();
        for key in borrowed.keys() {
            if seen.insert(key.clone()) {
                out.push(JsValue::String(key));
            }
        }
        // A property hides inherited ones of its name, enumerable or not.
        seen.extend(borrowed.properties.iter().filter(|(_, p)| !p.enumerable).map(|(key, _)| key.clone()));
        if let Some(ref proto) = borrowed.prototype {
            let proto = proto.clone();
            drop(borrowed);
            self.collect_for_in_keys_from_object(&proto, seen, out);
        }
    }

    /// The keys `for (key in val)` visits (ECMAScript, 14.7.5.9).
    pub(super) fn collect_for_in_keys(&mut self, val: &JsValue) -> Vec<JsValue> {
        if self.proxies {
            let mut link = val.clone();
            while let JsValue::Object(object) = &link {
                if native_proxy::is_proxy(&link) {
                    return self.collect_proxied_keys(val);
                }
                let Some(proto) = object.borrow().prototype.clone() else { break };
                link = JsValue::Object(proto);
            }
        }
        let mut keys = self.collect_plain_keys(val);
        if let Some(foreign) = super::native_object::foreign_prototype(self, val) {
            for key in self.collect_for_in_keys(&foreign) {
                let own = matches!(val, JsValue::Object(object) if object.borrow().has(&key.to_js_string()));
                if !own && !keys.iter().any(|known| known.strict_eq(&key)) {
                    keys.push(key);
                }
            }
        }
        keys
    }

    /// The same with a proxy in the prototype chain: its traps decide.
    fn collect_proxied_keys(&mut self, val: &JsValue) -> Vec<JsValue> {
        let (mut seen, mut out) = (BTreeSet::new(), Vec::new());
        let mut link = val.clone();
        while link.is_object() {
            if !native_proxy::is_proxy(&link) {
                let JsValue::Object(object) = &link else {
                    // Arrays and functions end the chain with their own keys.
                    for key in self.collect_plain_keys(&link) {
                        if seen.insert(key.to_js_string()) {
                            out.push(key);
                        }
                    }
                    break;
                };
                let object = object.clone();
                for key in object.borrow().keys() {
                    if seen.insert(key.clone().into()) {
                        out.push(JsValue::String(key.into()));
                    }
                }
                seen.extend(object.borrow().properties.keys().map(|key| String::from(key.as_str())));
                let Some(proto) = object.borrow().prototype.clone() else { break };
                link = JsValue::Object(proto);
                continue;
            }
            for key in native_proxy::proxy_own_keys(self, &link).unwrap_or_default() {
                if key.starts_with("__symbol_") || seen.contains(key.as_str()) {
                    continue;
                }
                let descriptor = native_proxy::proxy_descriptor(self, &link, &key);
                if self.pending_exception.is_some() {
                    return out;
                }
                if descriptor.is_undefined() {
                    continue;
                }
                seen.insert(String::from(key.as_str()));
                if descriptor.get_property("enumerable").to_boolean() {
                    out.push(JsValue::String(key));
                }
            }
            if self.pending_exception.is_some() {
                break;
            }
            link = native_proxy::proxy_get_prototype_of(self, &link).unwrap_or(JsValue::Undefined);
        }
        out
    }

    fn collect_plain_keys(&self, val: &JsValue) -> Vec<JsValue> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        match val {
            JsValue::Object(obj) => {
                // Own keys are already unique. Most objects inherit only
                // methods that no loop visits, from classes too.
                let o = obj.borrow();
                if inherits_no_keys(o.prototype.clone()) {
                    return o.keys().into_iter().map(JsValue::string).collect();
                }
                drop(o);
                self.collect_for_in_keys_from_object(obj, &mut seen, &mut out);
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                for idx in a.elements.keys() {
                    let key = JsStr::from(idx.to_string());
                    if seen.insert(key.clone()) {
                        out.push(JsValue::String(key));
                    }
                }
                for (key, prop) in &a.properties {
                    if prop.enumerable && seen.insert(key.clone()) {
                        out.push(JsValue::String(key.clone()));
                    }
                }
                if let JsValue::Object(proto) = super::native_array::array_effective_proto_value(self, &a) {
                    if !inherits_no_keys(Some(proto.clone())) {
                        self.collect_for_in_keys_from_object(&proto, &mut seen, &mut out);
                    }
                }
            }
            JsValue::Function(func) => {
                let f = func.borrow();
                for (key, val) in f.own_props.iter() {
                    if key.starts_with("__get_")
                        || key.starts_with("__set_")
                        || key.starts_with("__desc_")
                    {
                        continue;
                    }
                    let enumerable = match f
                        .own_props
                        .get(&alloc::format!("__desc_enumerable_{}", key))
                    {
                        Some(JsValue::Bool(v)) => *v,
                        _ => true,
                    };
                    if enumerable && seen.insert(key.clone()) {
                        out.push(JsValue::String(key.clone()));
                    }
                    let _ = val;
                }
            }
            JsValue::String(s) => {
                for idx in 0..s.unit_len() {
                    out.push(JsValue::String(idx.to_string().into()));
                }
            }
            _ => {}
        }
        out
    }

    pub fn create_for_in_iterator(&mut self, val: &JsValue) -> JsValue {
        let keys = self.collect_for_in_keys(val);
        self.make_internal_iterator(keys)
    }

    /// ES2023 §7.4.1 GetIterator(obj).
    ///
    /// 1. Look up `obj[Symbol.iterator]`.
    /// 2. Call it with `this = obj` to get the iterator.
    /// 3. If no Symbol.iterator, fall back to internal iteration for Arrays/Strings.
    ///
    /// The result is an iterator object that has a `.next()` method.
    pub fn create_iterator(&mut self, val: &JsValue) -> JsValue {
        // Symbols are not iterable by default. Since symbols are internally
        // encoded as strings in libjs, guard them here before string-like
        // prototype lookup can accidentally expose String iteration semantics.
        if super::is_symbol_value(val) {
            self.pending_exception = Some(self.make_type_error("Symbol is not iterable"));
            return self.make_internal_iterator(Vec::new());
        }

        // 1. Try Symbol.iterator method
        let iter_fn = self.get_property_invoking_getter(val, WELL_KNOWN_ITERATOR);
        if matches!(iter_fn, JsValue::Empty) {
            return JsValue::Empty;
        }
        if self.pending_exception.is_some() {
            return self.make_internal_iterator(Vec::new());
        }
        if let Some(exc) = self.last_exception.take() {
            self.pending_exception = Some(exc);
            return self.make_internal_iterator(Vec::new());
        }
        if iter_fn.is_function() {
            // Call val[Symbol.iterator]() with this=val
            let iterator = self.call_value(&iter_fn, &[], val.clone());
            // Propagate exceptions from Symbol.iterator() call
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            if self.pending_exception.is_some() {
                return self.make_internal_iterator(Vec::new());
            }
            // The iterator result must be an object with a callable `.next()`.
            match &iterator {
                JsValue::Object(obj) => {
                    let has_next = {
                        let o = obj.borrow();
                        matches!(o.get("next"), JsValue::Function(_))
                    };
                    let is_internal = obj.borrow().internal_tag.as_deref() == Some("__iterator__");
                    if has_next || is_internal {
                        return iterator;
                    }
                    let exc = self.make_type_error(
                        "Symbol.iterator returned an object without a callable next method",
                    );
                    self.pending_exception = Some(exc);
                    return self.make_internal_iterator(Vec::new());
                }
                JsValue::Array(_) | JsValue::Function(_) => {
                    let next = self.get_property_invoking_getter(&iterator, "next");
                    if matches!(next, JsValue::Empty) {
                        return JsValue::Empty;
                    }
                    if self.pending_exception.is_some() {
                        return self.make_internal_iterator(Vec::new());
                    }
                    if let Some(exc) = self.last_exception.take() {
                        self.pending_exception = Some(exc);
                        return self.make_internal_iterator(Vec::new());
                    }
                    if next.is_function() {
                        return iterator;
                    }
                    let exc = self.make_type_error(
                        "Symbol.iterator returned an object without a callable next method",
                    );
                    self.pending_exception = Some(exc);
                    return self.make_internal_iterator(Vec::new());
                }
                _ => {
                    let exc = self.make_type_error("Symbol.iterator returned a non-object value");
                    self.pending_exception = Some(exc);
                    return self.make_internal_iterator(Vec::new());
                }
            }
        }

        // Built-in array/string iteration. These fallbacks keep iteration
        // robust even if a page overwrites or shadows @@iterator somewhere in
        // the prototype chain.
        if let JsValue::Array(arr) = val {
            return self.make_internal_iterator(arr.borrow().to_dense_vec());
        }
        if let JsValue::String(s) = val {
            let items = s.chars().map(|ch| JsValue::String(ch.into())).collect();
            return self.make_internal_iterator(items);
        }

        // Web bundles frequently spread or destructure `arguments`.
        // It is array-like in older JavaScript, and modern engines expose it
        // through the iterator protocol as well.
        if let JsValue::Object(obj) = val {
            if obj.borrow().internal_tag.as_deref() == Some("__arguments__") {
                let len = match obj.borrow().get("length") {
                    JsValue::Number(n) if n > 0.0 => n as usize,
                    _ => 0,
                };
                let mut items = Vec::new();
                for idx in 0..len {
                    items.push(obj.borrow().get(&alloc::format!("{}", idx)));
                }
                return self.make_internal_iterator(items);
            }
        }

        // 2. ES2023 §7.4.1: without a callable @@iterator, the value is not iterable.
        let val_str = val.to_js_string();
        #[cfg(feature = "host")]
        if crate::debug_flag!("LIBJS_DEBUG_ITER") {
            let detail = match val {
                JsValue::Object(obj) => {
                    let o = obj.borrow();
                    let keys = o
                        .properties
                        .keys()
                        .take(12)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(",");
                    alloc::format!("object tag={:?} keys=[{}]", o.internal_tag.as_deref(), keys)
                }
                JsValue::Array(arr) => alloc::format!("array len={}", arr.borrow().length),
                _ => alloc::format!("type={} value={}", val.type_of(), val_str),
            };
            std::eprintln!("[libjs-iter] non-iterable {}", detail);
        }
        let msg = alloc::format!("{} is not iterable", val_str);
        let exc = self.make_type_error(&msg);
        self.pending_exception = Some(exc);
        self.make_internal_iterator(Vec::new())
    }
}

#[cfg(test)]
#[test]
fn for_in_visits_proxies_and_inherited_keys() {
    let mut engine = crate::JsEngine::new();
    engine.eval(r#"
        const keys = o => { const all = []; for (const key in o) all.push(key); return all.join() };
        const target = { a: 1, b: 2, [Symbol('s')]: 3 };
        Object.defineProperty(target, 'hidden', { value: 1 });
        const base = { a: 0, base: 1, hidden: 1 };
        class List extends Array {}
        List.prototype.extra = 1;
        console.log([
            keys(new Proxy(target, {})),
            keys(new Proxy(target, { ownKeys: t => Reflect.ownKeys(t).reverse() })),
            keys(Object.create(new Proxy(target, {}), { own: { value: 1, enumerable: true }, b: { value: 1 } })),
            keys(new Proxy(Object.create(base, { hidden: { value: 1 } }), {})),
            keys(Object.create(base, { hidden: { value: 1 } })),
            keys(List.of(5, 6)), keys([7]), keys(new Proxy([8, 9], {})),
        ].join('|'));
        try { keys(new Proxy({}, { ownKeys() { throw new Error('trap') } })) } catch (error) { console.log(error.message) }
    "#);
    assert_eq!(engine.console_output(), ["a,b|b,a|own,a|a,base|a,base|0,1,extra|0|0,1", "trap"]);
}
