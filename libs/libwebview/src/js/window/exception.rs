//! Web IDL DOMException. The legacy constants are one-based. Obsolete
//! constants remain exposed but have no corresponding exception name.
use super::{make_native_constructor, JsValue, Property, String, Vm};

const LEGACY: [(&str, &str); 25] = [
    ("INDEX_SIZE_ERR", "IndexSizeError"),
    ("DOMSTRING_SIZE_ERR", ""),
    ("HIERARCHY_REQUEST_ERR", "HierarchyRequestError"),
    ("WRONG_DOCUMENT_ERR", "WrongDocumentError"),
    ("INVALID_CHARACTER_ERR", "InvalidCharacterError"),
    ("NO_DATA_ALLOWED_ERR", ""),
    ("NO_MODIFICATION_ALLOWED_ERR", "NoModificationAllowedError"),
    ("NOT_FOUND_ERR", "NotFoundError"),
    ("NOT_SUPPORTED_ERR", "NotSupportedError"),
    ("INUSE_ATTRIBUTE_ERR", "InUseAttributeError"),
    ("INVALID_STATE_ERR", "InvalidStateError"),
    ("SYNTAX_ERR", "SyntaxError"),
    ("INVALID_MODIFICATION_ERR", "InvalidModificationError"),
    ("NAMESPACE_ERR", "NamespaceError"),
    ("INVALID_ACCESS_ERR", "InvalidAccessError"),
    ("VALIDATION_ERR", ""),
    ("TYPE_MISMATCH_ERR", "TypeMismatchError"),
    ("SECURITY_ERR", "SecurityError"),
    ("NETWORK_ERR", "NetworkError"),
    ("ABORT_ERR", "AbortError"),
    ("URL_MISMATCH_ERR", "URLMismatchError"),
    ("QUOTA_EXCEEDED_ERR", "QuotaExceededError"),
    ("TIMEOUT_ERR", "TimeoutError"),
    ("INVALID_NODE_TYPE_ERR", "InvalidNodeTypeError"),
    ("DATA_CLONE_ERR", "DataCloneError"),
];

pub(super) fn constructor(vm: &Vm) -> JsValue {
    let ctor = make_native_constructor(vm, "DOMException", construct, Some(vm.error_proto.clone()));
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        proto.set_hidden("constructor".into(), ctor.clone());
        for (index, &(key, _)) in LEGACY.iter().enumerate() {
            let code = JsValue::Number((index + 1) as f64);
            ctor.set_property(key.into(), code.clone());
            proto
                .properties
                .insert(key.into(), Property::readonly(code));
        }
    }
    ctor
}

fn construct(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("DOMException requires new"));
        return JsValue::Undefined;
    }
    let text = |index: usize, default: &str| match args.get(index) {
        Some(value) if !value.is_undefined() => value.to_js_string(),
        _ => String::from(default),
    };
    let message = text(0, "");
    let name = text(1, "Error");
    init(vm, vm.current_this.clone(), name, message)
}

/// Native Web APIs create exceptions independently of a page replacement
/// of the global constructor.
pub(in crate::js) fn create(vm: &Vm, prototype: Option<&JsValue>, name: &str, message: &str) -> JsValue {
    let receiver = JsValue::new_object();
    if let (JsValue::Object(obj), Some(JsValue::Object(proto))) = (&receiver, prototype) {
        obj.borrow_mut().prototype = Some(proto.clone());
    }
    init(vm, receiver, name.into(), message.into())
}

/// An exception with the page's DOMException prototype.
pub(in crate::js) fn make(vm: &mut Vm, message: &str, name: &str) -> JsValue {
    let constructor = vm.get_global("DOMException");
    let prototype = vm.get_property_with_proto(&constructor, "prototype");
    create(vm, Some(&prototype), name, message)
}

pub(in crate::js) fn throw(vm: &mut Vm, name: &str, message: &str) -> JsValue {
    let error = make(vm, message, name);
    vm.throw_native(error);
    JsValue::Undefined
}

fn init(vm: &Vm, receiver: JsValue, name: String, message: String) -> JsValue {
    let code = LEGACY
        .iter()
        .position(|&(_, n)| !n.is_empty() && n == name)
        .map_or(0, |i| i + 1);
    // Keep the receiver's prototype for derived classes. libjs's native
    // Error.toString reads the receiver's own name and message slots.
    if let JsValue::Object(obj) = &receiver {
        let stack = vm.make_error(&message).get_property("stack");
        let mut obj = obj.borrow_mut();
        obj.set_hidden("stack".into(), stack);
        for (key, value) in [
            ("name", JsValue::String(name.into())),
            ("message", JsValue::String(message.into())),
            ("code", JsValue::Number(code as f64)),
        ] {
            let mut field = Property::readonly(value);
            field.enumerable = false;
            obj.properties.insert(key.into(), field);
        }
    }
    receiver
}

#[cfg(test)]
mod tests {
    use crate::{html, js::JsRuntime};

    #[test]
    fn dom_exception_supports_feature_detection_and_legacy_codes() {
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(&html::parse("<body></body>"), "https://example.test/", &[r#"
            const C = window.DOMException, p = C.prototype;
            const e = new C("cancelled", "AbortError"), d = new DOMException();
            let threw = false;
            try { C(); } catch (_) { threw = true; }
            globalThis.observed = [C === DOMException, p.constructor === C, e instanceof Error,
                e instanceof C, 'stack' in e, e.toString(), e.code, e.ABORT_ERR, C.ABORT_ERR,
                d.name, d.message, d.code, new C(null, "NotAllowedError").message,
                new C("", "ValidationError").code, new C("", "DataCloneError").code, threw].join("/");
        "#.into()]);
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "true/true/true/true/true/AbortError: cancelled/20/20/20/Error//0/null/0/25/true"
        );
    }
}
