//! Reading, writing and deleting properties.
use super::*;

impl Vm {
    /// Named and computed assignments both invoke [[Set]]. A falsy trap
    /// result only becomes a TypeError in strict mode. A thrown error always
    /// propagates at the assignment site.
    pub(super) fn proxy_assignment_error(
        &mut self,
        proxy: &JsValue,
        key: &str,
        value: &JsValue,
        receiver: &JsValue,
        strict: bool,
    ) -> Option<JsValue> {
        let written = native_proxy::proxy_set_for(self, proxy, key, value, receiver);
        if let Some(error) = self.pending_exception.take() {
            return Some(error);
        }
        match written {
            None => Some(self.make_type_error("Cannot set a property of a revoked proxy")),
            Some(false) if strict => Some(self.make_type_error("Proxy set trap returned false")),
            _ => None,
        }
    }

    pub(super) fn coerce_property_key(&mut self, val: JsValue) -> Option<JsStr> {
        let key_val = match &val {
            JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_) => {
                self.to_primitive_for_op(val, "string")
            }
            _ => val,
        };
        if self.pending_exception.is_some() {
            return None;
        }
        Some(match key_val {
            JsValue::String(s) => s,
            other => other.to_js_string().into(),
        })
    }

    /// Get a property value, automatically invoking getters if the property is an accessor.
    /// Unlike `get_property_with_proto` which returns the getter function, this method
    /// calls the getter and returns its result. Exceptions from getters are propagated
    /// via `pending_exception` / `last_exception`.
    pub fn get_property_invoking_getter(&mut self, obj: &JsValue, key: &str) -> JsValue {
        self.get_for_receiver(obj, key, obj)
    }

    /// `O.[[Get]](key, receiver)`.
    pub fn get_for_receiver(&mut self, obj: &JsValue, key: &str, receiver: &JsValue) -> JsValue {
        if let Found::Value(value) = self.find_named(obj, key) {
            return value;
        }
        if native_proxy::is_proxy(obj) {
            // A direct access reports the proxy itself to its trap.
            return native_proxy::proxy_get_for(self, obj, key, receiver).unwrap_or(JsValue::Undefined);
        }
        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return native_proxy::proxy_get_for(self, &proxy, key, receiver).unwrap_or(JsValue::Undefined);
        }
        if let Some(getter) = self.find_getter(obj, key) {
            let previous_property_name =
                core::mem::replace(&mut self.current_property_name, String::from(key).into());
            let result = self.call_value(&getter, &[], receiver.clone());
            self.current_property_name = previous_property_name;
            // Propagate unhandled exceptions from getter call
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            result
        } else {
            self.get_or_named(obj, key)
        }
    }

    /// `O.[[Set]](key, value, receiver)`. None leaves an exception pending.
    pub fn set_for_receiver(
        &mut self,
        obj: &JsValue,
        key: &str,
        value: &JsValue,
        receiver: &JsValue,
    ) -> Option<bool> {
        if let Some(proxy) = native_proxy::is_proxy(obj)
            .then(|| obj.clone())
            .or_else(|| self.inherited_proxy(obj, key))
        {
            return native_proxy::proxy_set_for(self, &proxy, key, value, receiver);
        }
        if let Some(setter) = self.find_setter(obj, key) {
            let previous = core::mem::replace(&mut self.current_property_name, String::from(key).into());
            self.call_value(&setter, &[value.clone()], receiver.clone());
            self.current_property_name = previous;
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            return self.pending_exception.is_none().then_some(true);
        }
        if self.assignment_target_rejects_set(obj, key) {
            return Some(false);
        }
        // Integer-indexed objects swallow writes outside their bounds.
        if let (JsValue::Object(o), Some(index)) = (obj, try_parse_index(key)) {
            let o = o.borrow();
            if o.internal_tag.as_deref() == Some(native_typed_array::TYPED_ARRAY_TAG)
                && native_typed_array::typed_array_get_index(&o, index).is_none_or(|v| v.is_undefined())
            {
                return Some(true);
            }
        }
        // The property is created on the receiver. A receiving proxy without
        // a defineProperty trap stores it on its target.
        let mut target = receiver.clone();
        while let Some(next) = native_proxy::proxy_target(&target) {
            target = next;
        }
        if !matches!(target, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_)) {
            return Some(false);
        }
        if Self::refuses_own_value(&target, key) {
            return Some(false);
        }
        target.set_property(String::from(key), value.clone());
        Some(true)
    }

    /// Whether the object itself, without its prototypes, can not take a
    /// value under this name.
    pub(super) fn refuses_own_value(target: &JsValue, key: &str) -> bool {
        let refuses = |properties: &crate::table::Table<Property>, exists: bool| match properties.get(key) {
            Some(own) => own.is_accessor() || !own.writable,
            None => !exists && properties.has(&crate::table::NON_EXTENSIBLE),
        };
        match target {
            JsValue::Object(object) => refuses(&object.borrow().properties, false),
            JsValue::Array(array) => {
                let array = array.borrow();
                let exists = key == "length" || try_parse_index(key).is_some_and(|index| array.has(index));
                refuses(&array.properties, exists)
            }
            JsValue::Function(function) => {
                let own = &function.borrow().own_props;
                !own.contains_key(key) && matches!(own.get("__non_extensible__"), Some(JsValue::Bool(true)))
            }
            _ => true,
        }
    }

    /// The Proxy that takes over a lookup of `key` in the prototype chain,
    /// unless an object before it owns the key.
    pub(crate) fn inherited_proxy(&self, obj: &JsValue, key: &str) -> Option<JsValue> {
        if !self.proxies {
            return None;
        }
        let mut current = obj.clone();
        for _ in 0..1024 {
            let next = match &current {
                JsValue::Object(o) => {
                    let o = o.borrow();
                    if o.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG)
                        || o.properties.contains_key(key)
                    {
                        return None;
                    }
                    JsValue::Object(o.prototype.clone()?)
                }
                JsValue::Array(a) => {
                    let a = a.borrow();
                    if key == "length"
                        || a.properties.contains_key(key)
                        || try_parse_index(key).is_some_and(|index| a.has(index))
                    {
                        return None;
                    }
                    native_array::array_effective_proto_value(self, &a)
                }
                JsValue::Function(f) => {
                    let f = f.borrow();
                    if native_object::function_has_own(&f, key) {
                        return None;
                    }
                    f.object_proto.clone()?
                }
                _ => return None,
            };
            if native_proxy::is_proxy(&next) {
                return Some(next);
            }
            current = next;
        }
        None
    }

    /// Whether a list of the document that computes its entries has the one
    /// with this index. None for everything else.
    pub(crate) fn lists_index(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        let JsValue::Object(list) = obj else { return None };
        if !matches!(list.borrow().internal_tag.as_deref(), Some("StyleSheetList" | "CSSRuleList")) {
            return None;
        }
        let index = try_parse_index(key)?;
        Some((index as f64) < self.get_property_invoking_getter(obj, "length").to_number())
    }

    pub fn has_property(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        Some(self.has_ordinary_property(obj, key)?
            || self.pending_exception.is_none() && self.find_named_property(obj, key).is_some())
    }

    pub(super) fn has_ordinary_property(&mut self, obj: &JsValue, key: &str) -> Option<bool> {
        if let Some(listed) = self.lists_index(obj, key) {
            return Some(listed);
        }
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                // Private names pass by the handler and its target.
                if key.starts_with(PRIVATE_SLOT) {
                    return Some(o.borrow().has(key));
                }
                return native_proxy::proxy_has(self, obj, key);
            }
        }
        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return native_proxy::proxy_has(self, &proxy, key);
        }
        if let Some(foreign) = native_object::foreign_prototype(self, obj) {
            let own = matches!(obj, JsValue::Object(o) if o.borrow().has(key));
            return if own { Some(true) } else { self.has_ordinary_property(&foreign, key) };
        }
        let has = match obj {
            JsValue::Object(o) => {
                let borrowed = o.borrow();
                if borrowed.internal_tag.as_deref()
                    == Some(crate::vm::native_typed_array::TYPED_ARRAY_TAG)
                {
                    if let Some(idx) = try_parse_index(key) {
                        crate::vm::native_typed_array::typed_array_get_index(&borrowed, idx)
                            .is_some()
                            || borrowed.has(key)
                    } else {
                        borrowed.has(key)
                    }
                } else {
                    borrowed.has(key)
                }
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if let Some(idx) = try_parse_index(key) {
                    a.has(idx)
                        || a.properties.contains_key(key)
                        || !crate::vm::native_array::array_effective_proto_value(self, &a)
                            .get_property(key)
                            .is_undefined()
                } else {
                    key == "length"
                        || a.properties.contains_key(key)
                        || !crate::vm::native_array::array_effective_proto_value(self, &a)
                            .get_property(key)
                            .is_undefined()
                }
            }
            JsValue::Function(_) if key.starts_with(PRIVATE_SLOT) => self.has_private_member(obj, key),
            JsValue::Function(f) => {
                // A static accessor exists even when its getter returns
                // undefined. Inspect descriptors without running user code.
                let mut current = f.clone();
                for _ in 0..1024 {
                    let parent = {
                        let func = current.borrow();
                        if native_object::function_has_own(&func, key) {
                            return Some(true);
                        }
                        func.object_proto.clone()
                    };
                    match parent {
                        Some(JsValue::Function(next)) => current = next,
                        Some(parent) => return self.has_ordinary_property(&parent, key),
                        None => return Some(self.function_proto.borrow().has(key)),
                    }
                }
                false
            }
            JsValue::String(s) => {
                key == "length" || try_parse_index(key).is_some_and(|idx| idx < s.unit_len())
            }
            _ => false,
        };
        Some(has)
    }

    pub fn set_property_or_throw(&mut self, obj: &JsValue, key: &str, value: JsValue) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return match native_proxy::proxy_set(self, obj, key, &value) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot assign to property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }

        if let Some(proxy) = self.inherited_proxy(obj, key) {
            return match native_proxy::proxy_set_for(self, &proxy, key, &value, obj) {
                Some(true) => true,
                Some(false) => {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    false
                }
                None => false,
            };
        }
        if let Some(setter) = self.find_setter(obj, key) {
            let previous_property_name =
                core::mem::replace(&mut self.current_property_name, String::from(key).into());
            let _ = self.call_value(&setter, &[value], obj.clone());
            self.current_property_name = previous_property_name;
            if let Some(exc) = self.last_exception.take() {
                self.pending_exception = Some(exc);
            }
            return self.pending_exception.is_none();
        }

        match obj {
            JsValue::Object(o) => {
                if let Some(prim) = o.borrow().primitive_value.as_deref() {
                    if let JsValue::String(s) = prim {
                        let is_index =
                            try_parse_index(key).is_some_and(|idx| idx < s.unit_len());
                        if key == "length" || is_index {
                            let err = self.make_type_error("Cannot assign to property");
                            self.throw_native(err);
                            return false;
                        }
                    }
                }
                let borrowed = o.borrow();
                let exists = borrowed.properties.contains_key(key);
                let accessor_without_setter = borrowed
                    .properties
                    .get(key)
                    .map(|p| p.is_accessor() && p.setter().is_none())
                    .unwrap_or(false);
                let readonly = borrowed
                    .properties
                    .get(key)
                    .map(|p| !p.writable && !p.is_accessor())
                    .unwrap_or(false);
                let non_extensible = borrowed.properties.has(&crate::table::NON_EXTENSIBLE);
                drop(borrowed);
                if accessor_without_setter || readonly || (!exists && non_extensible) {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            JsValue::Array(arr) => {
                let borrowed = arr.borrow();
                let exists = if let Some(idx) = try_parse_index(key) {
                    borrowed.has(idx) || borrowed.properties.contains_key(key)
                } else {
                    key == "length" || borrowed.properties.contains_key(key)
                };
                let accessor_without_setter = borrowed
                    .properties
                    .get(key)
                    .map(|p| p.is_accessor() && p.setter().is_none())
                    .unwrap_or(false);
                let readonly = borrowed
                    .properties
                    .get(key)
                    .map(|p| !p.writable && !p.is_accessor())
                    .unwrap_or(false);
                let non_extensible = borrowed.properties.has(&crate::table::NON_EXTENSIBLE);
                drop(borrowed);
                if accessor_without_setter || readonly || (!exists && non_extensible) {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            JsValue::Function(f) => {
                let borrowed = f.borrow();
                if key == "length" && !borrowed.own_props.contains_key("length") {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
                let exists = borrowed.own_props.contains_key(key)
                    || key == "name"
                    || key == "length"
                    || (key == "prototype" && borrowed.has_prototype());
                let non_extensible = matches!(
                    borrowed.own_props.get("__non_extensible__"),
                    Some(JsValue::Bool(true))
                );
                drop(borrowed);
                if !exists && non_extensible {
                    let err = self.make_type_error("Cannot assign to property");
                    self.throw_native(err);
                    return false;
                }
            }
            _ => {}
        }

        obj.set_property(String::from(key), value);
        true
    }

    /// A class field becomes an own property. Setters and read-only values of
    /// the prototypes do not matter. False leaves an exception pending.
    pub(super) fn define_field(&mut self, obj: &JsValue, key: JsStr, value: JsValue) -> bool {
        if let JsValue::Object(object) = obj {
            let mut object = object.borrow_mut();
            if object.internal_tag.is_none()
                && object.primitive_value.is_none()
                && !object.properties.contains_key(&key)
                && !object.properties.has(&crate::table::NON_EXTENSIBLE)
            {
                object.properties.insert(key.into(), crate::value::Property::data(value));
                return true;
            }
            if object.internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                drop(object);
                return self.create_data_property_or_throw(obj, &key, value);
            }
        }
        let descriptor = JsValue::new_object();
        descriptor.set_property("value".into(), value);
        for name in ["writable", "enumerable", "configurable"] {
            descriptor.set_property(name.into(), JsValue::Bool(true));
        }
        native_object::object_define_property(self, &[obj.clone(), JsValue::String(key), descriptor]);
        self.pending_exception.is_none()
    }

    /// Implements the `CreateDataPropertyOrThrow(O, P, V)` abstract operation.
    /// For Proxy receivers this dispatches the `defineProperty` trap so that
    /// rejections from user-defined handlers propagate.
    pub fn create_data_property_or_throw(
        &mut self,
        obj: &JsValue,
        key: &str,
        value: JsValue,
    ) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                // Build a minimal data descriptor object for the trap.
                let desc = JsValue::new_object();
                desc.set_property(alloc::string::String::from("value"), value);
                desc.set_property(alloc::string::String::from("writable"), JsValue::Bool(true));
                desc.set_property(
                    alloc::string::String::from("enumerable"),
                    JsValue::Bool(true),
                );
                desc.set_property(
                    alloc::string::String::from("configurable"),
                    JsValue::Bool(true),
                );
                return match native_proxy::proxy_define_property(self, obj, key, &desc) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot define property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }
        // Non-proxy: defining a brand-new own data property is equivalent to a
        // simple set for our model.
        obj.set_property(alloc::string::String::from(key), value);
        true
    }

    /// CopyDataProperties (ECMAScript 7.3.25). An error is left pending.
    pub(super) fn copy_data_properties(&mut self, target: &Rc<RefCell<JsObject>>, source: &JsValue, excluded: &[JsStr]) {
        if is_symbol_value(source) {
            return;
        }
        if let JsValue::Object(from) = source {
            if !Rc::ptr_eq(from, target) && from.borrow().is_record() {
                target.borrow_mut().copy_record(&from.borrow(), excluded);
                return;
            }
        }
        // A proxy is asked about one key at a time.
        let proxy = native_proxy::is_proxy(source);
        let keys = if proxy {
            native_proxy::proxy_own_keys(self, source).unwrap_or_default()
        } else {
            native_object::enumerable_own(self, source, true)
        };
        for key in keys.into_iter().filter(|key| !excluded.contains(key)) {
            if self.pending_exception.is_some() {
                return;
            }
            if proxy {
                let descriptor = native_proxy::proxy_descriptor(self, source, &key);
                if self.pending_exception.is_some() {
                    return;
                }
                if !descriptor.get_property("enumerable").to_boolean() {
                    continue;
                }
            }
            let value = self.get_property_invoking_getter(source, &key);
            if self.pending_exception.is_some() {
                return;
            }
            target.borrow_mut().set_key(key, value);
        }
    }

    /// Implements the `?O.[[OwnPropertyKeys]]()` operation, dispatching to
    /// the `ownKeys` proxy trap when applicable. Propagates trap exceptions.
    pub fn own_property_keys(&mut self, obj: &JsValue) -> alloc::vec::Vec<JsStr> {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return native_proxy::proxy_own_keys(self, obj).unwrap_or_default();
            }
            return o.borrow().keys();
        }
        if let JsValue::Array(arr) = obj {
            let a = arr.borrow();
            let mut keys: alloc::vec::Vec<JsStr> =
                (0..a.length).map(|i| alloc::format!("{}", i).into()).collect();
            for k in a.properties.keys() {
                if !keys.contains(k) {
                    keys.push(k.clone());
                }
            }
            return keys;
        }
        alloc::vec::Vec::new()
    }

    pub fn delete_property_or_throw(&mut self, obj: &JsValue, key: &str) -> bool {
        if let JsValue::Object(o) = obj {
            if o.borrow().internal_tag.as_deref() == Some(native_proxy::PROXY_TAG) {
                return match native_proxy::proxy_delete(self, obj, key) {
                    Some(true) => true,
                    Some(false) => {
                        let err = self.make_type_error("Cannot delete property");
                        self.throw_native(err);
                        false
                    }
                    None => false,
                };
            }
        }
        let ok = obj.delete_property(key);
        self.forget_global(obj, key, ok);
        if !ok {
            let err = self.make_type_error("Cannot delete property");
            self.throw_native(err);
        }
        ok
    }

    pub(super) fn has_private_member(&self, val: &JsValue, key: &str) -> bool {
        match val {
            JsValue::Object(obj) => obj.borrow().has(key),
            JsValue::Function(fn_rc) => {
                let f = fn_rc.borrow();
                f.own_props.contains_key(key)
                    || f.own_props.contains_key(&alloc::format!("__get_{}", key))
                    || f.own_props.contains_key(&alloc::format!("__set_{}", key))
            }
            JsValue::Array(array) => {
                let array = array.borrow();
                array.properties.get(key).is_some() || array.prototype.as_ref().is_some_and(|proto| proto.borrow().has(key))
            }
            _ => false,
        }
    }

    /// Get property with prototype chain lookup.
    /// Check for a getter in an object's property and return it (without invoking).
    /// Returns `Some(getter_fn)` if found, `None` if it's a data property or not found.
    pub fn find_getter(&self, val: &JsValue, key: &str) -> Option<JsValue> {
        if let JsValue::String(text) = val {
            // String exotic objects own length and in-bounds indices.
            // A prototype accessor must run with the original receiver
            // before a following method call evaluates its arguments.
            if key == "length" || try_parse_index(key).is_some_and(|i| i < text.unit_len()) {
                return None;
            }
            return self.find_getter(&JsValue::Object(self.string_proto.clone()), key);
        }
        if let JsValue::Object(obj) = val {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(key) {
                if prop.is_accessor() {
                    return prop.getter().cloned();
                }
                return None; // data property found, no getter
            }
            if matches!(o.internal_tag.as_deref(), Some(crate::value::HTML_DDA_TAG | "StyleSheetList" | "CSSRuleList" | "CSSStyleDeclaration"))
                && try_parse_index(key).is_some()
            {
                return o.properties.get("\0index").map(|p| p.value.clone());
            }
            // Walk prototype chain
            if let Some(ref proto) = o.prototype {
                let proto_val = JsValue::Object(proto.clone());
                drop(o);
                return self.find_getter(&proto_val, key);
            }
            // Natives create plain objects without a link; data properties
            // fall back to Object.prototype and accessors have to as well.
            if !Rc::ptr_eq(obj, &self.object_proto) && !o.properties.has(&crate::table::NULL_PROTO) {
                drop(o);
                return self.find_getter(&JsValue::Object(self.object_proto.clone()), key);
            }
        }
        if let JsValue::Array(arr) = val {
            let a = arr.borrow();
            if let Some(prop) = a.properties.get(key) {
                if prop.is_accessor() {
                    return prop.getter().cloned();
                }
                return None;
            }
            let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
            drop(a);
            if !proto.is_null() {
                return self.find_getter(&proto, key);
            }
            return None;
        }
        // Static getters on Function objects (class constructors).
        if let JsValue::Function(fn_rc) = val {
            let f = fn_rc.borrow();
            if let Some(getter) = f.own_props.getter(key) {
                return Some(getter.clone());
            }
            if f.own_props.contains_key(key) || matches!(key, "name" | "length" | "prototype") {
                return None;
            }
            let proto_val = f.object_proto.clone()
                .unwrap_or_else(|| JsValue::Object(self.function_proto.clone()));
            drop(f);
            return self.find_getter(&proto_val, key);
        }
        None
    }

    /// Check for a setter in an object's property chain.
    /// Check if the prototype chain has a read-only data property or
    /// an accessor property without a setter for the given key.
    pub(super) fn proto_has_readonly_or_setter_undef(&self, val: &JsValue, key: &str) -> bool {
        if let JsValue::Object(obj) = val {
            let o = obj.borrow();
            if let Some(prop) = o.properties.get(key) {
                if prop.is_accessor() && prop.setter().is_none() {
                    return true;
                }
                if !prop.is_accessor() && !prop.writable {
                    return true;
                }
                return false;
            }
            if let Some(ref proto) = o.prototype {
                let proto_val = JsValue::Object(proto.clone());
                drop(o);
                return self.proto_has_readonly_or_setter_undef(&proto_val, key);
            }
        }
        false
    }

    /// Ordinary [[Set]] rejection cases shared by bytecode assignment ops.
    ///
    /// In sloppy mode these writes are ignored but the assignment expression
    /// still evaluates to the right-hand side. In strict mode the caller turns
    /// the rejection into a TypeError. This matters for inherited accessor
    /// descriptors: assigning through a prototype getter without a setter must
    /// not create a shadowing own property.
    pub(super) fn assignment_target_rejects_set(&self, val: &JsValue, key: &str) -> bool {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                if let Some(JsValue::String(text)) = o.primitive_value.as_deref() {
                    if key == "length" || try_parse_index(key).is_some_and(|index| index < text.unit_len()) {
                        return true;
                    }
                }
                if let Some(prop) = o.properties.get(key) {
                    return prop.is_accessor() || !prop.writable;
                }
                if o.properties.has(&crate::table::NON_EXTENSIBLE) {
                    return true;
                }
                if let Some(ref proto) = o.prototype {
                    let proto_val = JsValue::Object(proto.clone());
                    drop(o);
                    return self.proto_has_readonly_or_setter_undef(&proto_val, key);
                }
                false
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if let Some(prop) = a.properties.get(key) {
                    return prop.is_accessor() || !prop.writable;
                }
                a.properties.has(&crate::table::NON_EXTENSIBLE)
            }
            JsValue::Function(func) => {
                let f = func.borrow();
                if key == "name" || key == "length" {
                    return !f.own_props.contains_key(key);
                }
                false
            }
            _ => false,
        }
    }

    pub fn find_setter(&self, val: &JsValue, key: &str) -> Option<JsValue> {
        if let JsValue::Object(obj) = val {
            let hash = crate::table::hash(key);
            let mut current = obj.clone();
            loop {
                let next = {
                    let o = current.borrow();
                    if let Some(prop) = o.properties.get_hashed(key, hash) {
                        return prop.setter().cloned();
                    }
                    match &o.prototype {
                        Some(proto) => proto.clone(),
                        // Natives create plain objects without a link; data properties
                        // fall back to Object.prototype and accessors have to as well.
                        None if !Rc::ptr_eq(&current, &self.object_proto) && !o.properties.has(&crate::table::NULL_PROTO) =>
                            self.object_proto.clone(),
                        None => return None,
                    }
                };
                current = next;
            }
        }
        if let JsValue::Array(arr) = val {
            let a = arr.borrow();
            if let Some(prop) = a.properties.get(key) {
                if prop.is_accessor() {
                    return prop.setter().cloned();
                }
                return None;
            }
            let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
            drop(a);
            if !proto.is_null() {
                return self.find_setter(&proto, key);
            }
            return None;
        }
        // Static setters on Function objects (class constructors).
        if let JsValue::Function(fn_rc) = val {
            let f = fn_rc.borrow();
            let setter_key = alloc::format!("__set_{}", key);
            if let Some(setter) = f.own_props.get(&setter_key) {
                return Some(setter.clone());
            }
            if f.own_props.contains_key(key) || matches!(key, "name" | "length" | "prototype") {
                return None;
            }
            let proto_val = f.object_proto.clone()
                .unwrap_or_else(|| JsValue::Object(self.function_proto.clone()));
            drop(f);
            return self.find_setter(&proto_val, key);
        }
        None
    }

    pub fn get_property_with_proto(&self, val: &JsValue, key: &str) -> JsValue {
        match val {
            JsValue::Object(obj) => {
                let o = obj.borrow();
                if let Some(idx) = try_parse_index(key) {
                    if let Some(value) =
                        crate::vm::native_typed_array::typed_array_get_index(&o, idx)
                    {
                        return value;
                    }
                }
                if let Some(prop) = o.properties.get(key) {
                    if prop.is_accessor() {
                        // Getter needs to be invoked by caller (VM run loop)
                        // Return undefined here; the VM will detect and call the getter
                        return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                    }
                    return prop.value.clone();
                }
                if let Some(prim) = &o.primitive_value {
                    if let JsValue::String(s) = prim.as_ref() {
                        if key == "length" {
                            return JsValue::Number(s.unit_len() as f64);
                        }
                        if let Some(idx) = try_parse_index(key) {
                            if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                            return JsValue::Undefined;
                        }
                    }
                }
                let proto_override = o.properties.get("__proto__").map(|p| p.value.clone());
                let proto_obj = o.prototype.clone();
                let has_null_proto = matches!(
                    o.properties.get("__null_proto__").map(|p| &p.value),
                    Some(JsValue::Bool(true))
                );
                drop(o);
                if let Some(proto) = proto_override {
                    return if proto.is_null() {
                        JsValue::Undefined
                    } else {
                        self.get_property_with_proto(&proto, key)
                    };
                }
                if let Some(proto_rc) = proto_obj {
                    let found = get_proto_prop_rc(&proto_rc, key);
                    return match native_object::foreign_prototype(self, val) {
                        Some(foreign) if found.is_undefined() => self.get_property_with_proto(&foreign, key),
                        _ => found,
                    };
                }
                if has_null_proto {
                    JsValue::Undefined
                } else {
                    get_proto_prop_rc(&self.object_proto, key)
                }
            }
            JsValue::Array(arr) => {
                let a = arr.borrow();
                if key == "length" {
                    return JsValue::Number(a.len() as f64);
                }
                if let Some(idx) = try_parse_index(key) {
                    if let Some(prop) = a.properties.get(key) {
                        if prop.is_accessor() {
                            return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                        }
                        return prop.value.clone();
                    }
                    if a.has(idx) {
                        return a.get(idx);
                    }
                    let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
                    drop(a);
                    return if proto.is_null() {
                        JsValue::Undefined
                    } else {
                        self.get_property_with_proto(&proto, key)
                    };
                }
                if let Some(prop) = a.properties.get(key) {
                    if prop.is_accessor() {
                        return prop.getter().cloned().unwrap_or(JsValue::Undefined);
                    }
                    return prop.value.clone();
                }
                let proto = crate::vm::native_array::array_effective_proto_value(self, &a);
                drop(a);
                if proto.is_null() {
                    JsValue::Undefined
                } else {
                    self.get_property_with_proto(&proto, key)
                }
            }
            JsValue::String(s) => {
                if is_symbol_value(val) && key == "description" {
                    return native_symbol::symbol_description_from_raw(s);
                }
                if key == "length" {
                    return JsValue::Number(s.unit_len() as f64);
                }
                if let Some(idx) = try_parse_index(key) {
                    if let Some(unit) = s.char_at(idx) {
                                return JsValue::String(unit.into());
                            }
                }
                get_proto_prop_rc(&self.string_proto, key)
            }
            JsValue::Number(_) => get_proto_prop_rc(&self.number_proto, key),
            JsValue::Bool(_) => get_proto_prop_rc(&self.boolean_proto, key),
            JsValue::Function(f) => {
                let func = f.borrow();
                let constructable = match &func.kind {
                    FnKind::Bytecode(chunk) => chunk.is_constructable(),
                    FnKind::Native(_) => matches!(
                        func.own_props.get("__constructable__"),
                        Some(JsValue::Bool(true))
                    ),
                };
                let builtin_deleted = |name: &str| {
                    matches!(
                        func.own_props
                            .get(&alloc::format!("__deleted_builtin_{}", name)),
                        Some(JsValue::Bool(true))
                    )
                };
                // Check own properties first (static methods etc.)
                if let Some(v) = func.own_props.get(key) {
                    return v.clone();
                }
                if key == "name" && !builtin_deleted("name") {
                    return func
                        .name
                        .as_ref()
                        .map(|n| JsValue::String(n.clone().into()))
                        .unwrap_or(JsValue::String(String::new().into()));
                }
                if key == "length" && !builtin_deleted("length") {
                    let len = func.arity.map_or(func.params.len(), |n| n as usize);
                    return JsValue::Number(len as f64);
                }
                if key == "prototype" && !builtin_deleted("prototype") {
                    let generator = match &func.kind {
                        FnKind::Bytecode(chunk) if chunk.is_generator => Some(chunk.is_async),
                        _ => None,
                    };
                    if !constructable && generator.is_none() {
                        return JsValue::Undefined;
                    }
                    // Arrow functions have no .prototype (ES2023 §14.2.17)
                    if func.kind.is_arrow() {
                        return JsValue::Undefined;
                    }
                    // Bound functions have no own .prototype (ES2023 §10.4.1.3)
                    if func.this_binding.is_some() && func.prototype.is_none() {
                        drop(func);
                        return get_proto_prop_rc(&self.function_proto, key);
                    }
                    // Return the stored prototype object (shared across new calls).
                    if let Some(ref proto) = func.prototype {
                        return JsValue::Object(proto.clone());
                    }
                    // Create and cache a new prototype on first access.
                    // Set constructor back to the function (ES2023 §10.2.4).
                    drop(func);
                    let proto = Rc::new(RefCell::new(JsObject::new()));
                    proto.borrow_mut().prototype = Some(match generator {
                        Some(true) => self.async_generator_proto.clone(),
                        Some(false) => self.generator_proto.clone(),
                        None => self.object_proto.clone(),
                    });
                    if generator.is_none() {
                        proto
                            .borrow_mut()
                            .set_hidden(String::from("constructor"), JsValue::Function(f.clone()));
                    }
                    f.borrow_mut().prototype = Some(proto.clone());
                    return JsValue::Object(proto);
                }
                drop(func);
                if let Some(proto) = f.borrow().object_proto.clone() {
                    self.get_property_with_proto(&proto, key)
                } else {
                    get_proto_prop_rc(&self.function_proto, key)
                }
            }
            JsValue::BigInt(_) => get_proto_prop_rc(&self.bigint_proto, key),
            _ => JsValue::Undefined,
        }
    }
}
