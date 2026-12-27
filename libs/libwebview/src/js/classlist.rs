//! Native classList host object.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libjs::value::JsObject;
use libjs::vm::native_fn;
use libjs::JsValue;
use libjs::Vm;

use super::{arg_string, get_bridge, this_node_id, DomMutation};

/// DOMTokenList methods are shared by all classList views in a realm.
pub(super) fn token_list_constructor(vm: &Vm) -> JsValue {
    let ctor = super::window::make_native_constructor(
        vm,
        "DOMTokenList",
        super::window::illegal_constructor,
        None,
    );
    if let JsValue::Object(proto) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = proto.borrow_mut();
        proto.set("add".into(), native_fn("add", cl_add));
        proto.set("remove".into(), native_fn("remove", cl_remove));
        proto.set("toggle".into(), native_fn("toggle", cl_toggle));
        proto.set("replace".into(), native_fn("replace", cl_replace));
        proto.set("supports".into(), native_fn("supports", |vm, args| {
            if vm.current_this.get_property(ATTRIBUTE).to_js_string() == "rel" {
                let token = arg_string(vm, args, 0).to_ascii_lowercase();
                return JsValue::Bool(matches!(token.as_str(), "stylesheet" | "preload" | "modulepreload" | "icon"));
            }
            vm.throw_native(vm.make_type_error("DOMTokenList has no supported tokens"));
            JsValue::Undefined
        }));
        proto.set("keys".into(), native_fn("keys", |vm, _| {
            let count = tokens(&get_class_value(vm)).len();
            vm.make_internal_iterator((0..count).map(|i| JsValue::Number(i as f64)).collect())
        }));
        proto.set("entries".into(), native_fn("entries", |vm, _| {
            let text = get_class_value(vm);
            let pairs = tokens(&text).into_iter().enumerate()
                .map(|(i, token)| JsValue::new_array(alloc::vec![JsValue::Number(i as f64), JsValue::String(token.into())]))
                .collect();
            vm.make_internal_iterator(pairs)
        }));
        proto.set("contains".into(), native_fn("contains", cl_contains));
        proto.set("forEach".into(), native_fn("forEach", cl_for_each));
        proto.set("item".into(), native_fn("item", cl_item));
        proto.set("toString".into(), native_fn("toString", cl_to_string));
        proto.properties.insert(
            "length".into(),
            libjs::value::Property::accessor(
                Some(native_fn("get length", |vm, _| {
                    JsValue::Number(tokens(&get_class_value(vm)).len() as f64)
                })),
                None,
            ),
        );
        proto.properties.insert(
            "value".into(),
            libjs::value::Property::accessor(
                Some(native_fn("get value", cl_to_string)),
                Some(native_fn("set value", |vm, args| {
                    let argument = arg_string(vm, args, 0);
                    set_class_value(vm, &argument);
                    JsValue::Undefined
                })),
            ),
        );
        let values = native_fn("values", |vm, _| {
            let text = get_class_value(vm);
            let items = tokens(&text)
                .into_iter()
                .map(|s| JsValue::String(s.into()))
                .collect();
            vm.make_internal_iterator(items)
        });
        proto.set("values".into(), values.clone());
        proto.set(libjs::vm::native_symbol::WELL_KNOWN_ITERATOR.into(), values);
    }
    ctor
}

/// Create a classList object bound to the given node/class.
pub fn make_class_list(vm: &mut Vm, node_id: i64, initial_class: &str) -> JsValue {
    let mut obj = JsObject::new();
    let ctor = vm.get_global("DOMTokenList");
    if let JsValue::Object(prototype) = vm.get_property_with_proto(&ctor, "prototype") {
        obj.prototype = Some(prototype);
    }
    obj.internal_tag = Some("DOMTokenList".into());
    obj.set(String::from("__nodeId"), JsValue::Number(node_id as f64));
    obj.set(
        String::from("__value"),
        JsValue::String(String::from(initial_class).into()),
    );
    JsValue::Object(Rc::new(RefCell::new(obj)))
}

/// Names the attribute of a list for something other than classes.
const ATTRIBUTE: &str = "\0attribute";

/// `part`, `relList` and `sandbox`: views of their attribute.
pub(super) fn attribute_list_get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let element = vm.current_this.clone();
    let name = vm.current_property_name.clone();
    let key = alloc::format!("\0{name}");
    let known = element.get_property(&key);
    if known.is_object() {
        return known;
    }
    let id = super::element::extract_node_id(&element);
    let list = make_class_list(vm, id, "");
    let attribute = if name == "relList" { "rel" } else { name.as_str() };
    list.set_hidden_property(ATTRIBUTE.into(), JsValue::String(attribute.into()));
    element.set_hidden_property(key, list.clone());
    list
}

/// Assigning text replaces the whole list.
pub(super) fn attribute_list_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    let element = vm.current_this.clone();
    let list = attribute_list_get(vm, &[]);
    vm.current_this = list;
    set_class_value(vm, &value);
    vm.current_this = element;
    JsValue::Undefined
}

/// Read the current class string from the classList's __value.
fn get_class_value(vm: &mut Vm) -> String {
    if let name @ JsValue::String(_) = vm.current_this.get_property(ATTRIBUTE) {
        let id = this_node_id(vm);
        let element = super::element::make_element(vm, id);
        let get = vm.get_property_invoking_getter(&element, "getAttribute");
        return match vm.call_value(&get, &[name], element) {
            JsValue::String(value) => value.into(),
            _ => String::new(),
        };
    }
    if let JsValue::Object(obj) = &vm.current_this {
        if let Some(p) = obj.borrow().properties.get("__value") {
            return p.value.to_js_string();
        }
    }
    String::new()
}

/// Write class string back and record mutation.
fn set_class_value(vm: &mut Vm, new_val: &str) {
    let nid = this_node_id(vm);
    if let name @ JsValue::String(_) = vm.current_this.get_property(ATTRIBUTE) {
        let element = super::element::make_element(vm, nid);
        let set = vm.get_property_invoking_getter(&element, "setAttribute");
        vm.call_value(&set, &[name, JsValue::String(new_val.into())], element);
        return;
    }
    if nid != -9999 {
        let owner = super::element::make_element(vm, nid);
        let old = super::live_attribute(vm, nid, "class");
        super::mutation_observer::attribute(vm, &owner, "class", &old);
    }
    if let JsValue::Object(obj) = &vm.current_this {
        obj.borrow_mut().set(
            String::from("__value"),
            JsValue::String(String::from(new_val).into()),
        );
    }
    if let Some(bridge) = get_bridge(vm) {
        // document.createElement uses a negative ID until the next DOM
        // commit. Keep the pending element and the mutation stream in sync.
        if nid == -9999 {
            return;
        }
        let owner_id = bridge.resolve_node_id(nid).map_or(nid, |id| id as i64);
        if let Some(element) = bridge.element_wrappers.get(&owner_id) {
            super::element::cache_class(element, &JsValue::String(String::from(new_val).into()));
        }
        if nid < 0 {
            if let Some(node) = bridge.get_virtual_mut(nid) {
                if let Some((_, value)) = node.attrs.iter_mut().find(|(k, _)| k == "class") {
                    *value = String::from(new_val);
                } else {
                    node.attrs
                        .push((String::from("class"), String::from(new_val)));
                }
            }
        }
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id: nid,
            name: String::from("class"),
            value: String::from(new_val),
        });
    }
}

/// The arguments as tokens, or None after throwing for an invalid one
/// (DOM, 7.1). Empty tokens are reported before those with whitespace.
fn valid_tokens(vm: &mut Vm, args: &[JsValue]) -> Option<Vec<String>> {
    let words = args.iter().map(|word| vm.string_of(word)).collect::<Option<Vec<String>>>()?;
    let error = if words.iter().any(String::is_empty) {
        ("The token provided must not be empty.", "SyntaxError")
    } else if words.iter().any(|word| word.contains(|c: char| c.is_ascii_whitespace())) {
        ("The token provided contains whitespace, which is not valid in tokens.", "InvalidCharacterError")
    } else {
        return Some(words);
    };
    let error = super::window::exception::make(vm, error.0, error.1);
    vm.throw_native(error);
    None
}

fn cl_replace(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let pair = [args.first().cloned().unwrap_or(JsValue::Undefined), args.get(1).cloned().unwrap_or(JsValue::Undefined)];
    let Some(words) = valid_tokens(vm, &pair) else { return JsValue::Undefined };
    let current = get_class_value(vm);
    let mut list = tokens(&current);
    let Some(at) = list.iter().position(|token| *token == words[0]) else { return JsValue::Bool(false) };
    list[at] = &words[1];
    set_class_value(vm, &tokens(&list.join(" ")).join(" "));
    JsValue::Bool(true)
}

fn cl_add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(words) = valid_tokens(vm, args) else { return JsValue::Undefined };
    let mut current = get_class_value(vm);
    let mut changed = false;
    for class in words {
        if !current.split_ascii_whitespace().any(|c| c == class) {
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(&class);
            changed = true;
        }
    }
    if changed {
        set_class_value(vm, &current);
    }
    JsValue::Undefined
}

fn cl_remove(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(remove) = valid_tokens(vm, args) else { return JsValue::Undefined };
    let current = get_class_value(vm);
    let parts: Vec<_> = current
        .split_ascii_whitespace()
        .filter(|class| !remove.iter().any(|token| token == class))
        .collect();
    set_class_value(vm, &parts.join(" "));
    JsValue::Undefined
}

fn cl_toggle(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(mut words) = valid_tokens(vm, &[args.first().cloned().unwrap_or(JsValue::Undefined)]) else { return JsValue::Undefined };
    let class = words.remove(0);
    let force = args.get(1).cloned();
    let current = get_class_value(vm);
    let has = current.split_ascii_whitespace().any(|c| c == class);

    let should_add = match force {
        Some(JsValue::Undefined) | None => !has,
        Some(value) => value.to_boolean(),
    };

    if should_add && !has {
        let new_val = if current.is_empty() {
            class
        } else {
            alloc::format!("{} {}", current, class)
        };
        set_class_value(vm, &new_val);
        JsValue::Bool(true)
    } else if !should_add && has {
        let parts: Vec<&str> = current
            .split_ascii_whitespace()
            .filter(|c| *c != class)
            .collect();
        set_class_value(vm, &parts.join(" "));
        JsValue::Bool(false)
    } else {
        JsValue::Bool(has)
    }
}

fn cl_contains(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let class = arg_string(vm, args, 0);
    let current = get_class_value(vm);
    JsValue::Bool(current.split_ascii_whitespace().any(|c| c == class))
}

/// DOMTokenList is an ordered set even for classes from an unnormalized
/// HTML attribute. Keep the original attribute intact until a mutation.
fn tokens(value: &str) -> Vec<&str> {
    let mut seen = alloc::collections::BTreeSet::new();
    value
        .split_ascii_whitespace()
        .filter(|s| seen.insert(*s))
        .collect()
}

fn cl_for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(callback) = args.first().filter(|f| f.is_function()) else {
        vm.throw_native(vm.make_type_error("DOMTokenList.forEach requires a callback"));
        return JsValue::Undefined;
    };
    let list = vm.current_this.clone();
    let this_arg = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    // Like Array.forEach, snapshot the original length, but consult the live
    // list for each index. Never keep a RefCell borrow during the callback.
    let mut value = get_class_value(vm);
    let mut parts = tokens(&value);
    for index in 0..parts.len() {
        let Some(&token) = parts.get(index) else {
            break;
        };
        vm.call_value(
            callback,
            &[
                JsValue::String(token.into()),
                JsValue::Number(index as f64),
                list.clone(),
            ],
            this_arg.clone(),
        );
        if let Some(exc) = vm.last_exception.take() {
            vm.throw_native(exc);
        }
        if vm.pending_exception.is_some() {
            break;
        }
        let current = get_class_value(vm);
        if current != value {
            value = current;
            parts = tokens(&value);
        }
    }
    JsValue::Undefined
}

fn cl_item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let idx = args.first().map(|v| v.to_number() as usize).unwrap_or(0);
    let current = get_class_value(vm);
    let parts = tokens(&current);
    match parts.get(idx) {
        Some(s) => JsValue::String(String::from(*s).into()),
        None => JsValue::Null,
    }
}

fn cl_to_string(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(get_class_value(vm).into())
}

#[cfg(test)]
mod tests {
    use crate::{html, js::JsRuntime};

    #[test]
    fn token_list_for_each_observes_reentrant_edits_and_callback_errors() {
        let mut runtime = JsRuntime::new();
        runtime.execute_script_sources(
            &html::parse("<body class='one one two three'></body>"),
            "https://example.test/",
            &[r#"
            const c = document.body.classList, ctx = {}, log = [c.length];
            const result = c.forEach(function (item, index, list) {
                log.push(item, index, this === ctx, c === list);
                if (index === 0) list.remove('one');
                list.add('four');
            }, ctx);
            log.push(result === undefined, c.item(0), c.length);
            try { c.forEach(null); } catch (e) { log.push(e.name); }
            try { c.forEach(value => { throw value; }); } catch (e) { log.push(e); }
            globalThis.observed = log.join("/");
        "#
            .into()],
        );
        assert_eq!(
            runtime.engine.vm().get_global("observed").to_js_string(),
            "3/one/0/true/true/three/1/true/true/four/2/true/true/true/two/3/TypeError/two"
        );
    }
}

#[test]
fn interfaces_convert_objects_with_their_own_methods() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html(r#"<div id=t></div><script>
        const n = () => 1; n.toString = () => 'OK';
        const log = [], bad = {toString() { throw new Error('no') }};
        for (const v of [n, {toString() { return 'OK' }}]) {
            t.textContent = v; log.push(t.textContent);
            t.setAttribute('a', v); log.push(t.getAttribute('a'));
            t.innerHTML = v; log.push(t.innerHTML);
            t.textContent = ''; t.append(v); log.push(t.textContent);
            t.className = v; log.push(t.className);
            t.className = ''; t.classList.add(v); log.push(t.className);
            t.dataset.q = v; log.push(t.dataset.q);
            t.style.setProperty('--x', v); log.push(t.style.getPropertyValue('--x'));
            t.style['--y'] = v; log.push(t.style.getPropertyValue('--y'));
            log.push(document.createTextNode(v).data, new URLSearchParams({OK: v}).get(v));
        }
        for (const f of [() => { t.title = bad }, () => { t.dataset.q = bad }, () => t.setAttribute('a', bad)])
            try { f(); log.push('silent') } catch (e) { log.push(e.message) }
        window.seen = [...new Set(log)].join() + t.dataset.q;
    </script>"#);
    let seen = page.js_runtime().engine.vm().get_global("window").get_property("seen").to_js_string();
    assert_eq!(seen, "OK,noOK");
}

#[test]
fn text_assigned_to_class_list_becomes_the_class() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html(r#"<p id=t class=a></p><script>
        const made = document.createElement('i'), log = [];
        for (const e of [t, made]) {
            e.classList = 'b c';
            const list = e.classList;
            log.push(list.length + e.className, list === e.classList);
            e.classList = 'd';
            log.push(list.contains('d') + e.getAttribute('class'), list === e.classList);
            list.add('x'); log.push(e.className);
            e.className = 'y'; log.push(list.value);
        }
        window.seen = log.join();
    </script>"#);
    let seen = page.js_runtime().engine.vm().get_global("window").get_property("seen").to_js_string();
    assert_eq!(seen, "2b c,true,trued,true,d x,y,2b c,true,trued,true,d x,y");
}
