//! Document.createNodeIterator over live wrapper identities. Keep the order
//! at creation so removing the current node does not lose its next sibling.
use alloc::{collections::BTreeSet, rc::Rc, vec, vec::Vec};
use libjs::{vm::native_fn, JsValue, Vm};

pub(super) fn create(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some(root @ JsValue::Object(_)) = args.first() else {
        vm.pending_exception = Some(vm.make_type_error("NodeIterator requires a root node"));
        return JsValue::Undefined;
    };
    let mask = args
        .get(1)
        .filter(|v| !v.is_undefined())
        .map_or(u32::MAX, |v| v.to_number() as i64 as u32);
    let mut pending = vec![root.clone()];
    let mut seen = BTreeSet::new();
    let mut nodes = Vec::new();
    while let Some(node) = pending.pop() {
        let JsValue::Object(handle) = &node else {
            continue;
        };
        if !seen.insert(Rc::as_ptr(handle) as usize) {
            continue;
        }
        let kind = vm
            .get_property_invoking_getter(&node, "nodeType")
            .to_number() as u32;
        if let JsValue::Array(list) = vm.get_property_invoking_getter(&node, "childNodes") {
            pending.extend(list.borrow().elements.values().rev().cloned());
        }
        if (1..=32).contains(&kind) && mask & (1 << (kind - 1)) != 0 {
            nodes.push(node);
        }
    }
    let it = JsValue::new_object();
    it.set_hidden_property("__nodes".into(), JsValue::new_array(nodes));
    it.set_hidden_property("__cursor".into(), JsValue::Number(0.));
    it.set_property("root".into(), root.clone());
    it.set_property("referenceNode".into(), root.clone());
    it.set_property("pointerBeforeReferenceNode".into(), JsValue::Bool(true));
    it.set_property("whatToShow".into(), JsValue::Number(mask as f64));
    it.set_property(
        "filter".into(),
        args.get(2).cloned().unwrap_or(JsValue::Null),
    );
    it.set_property(
        "nextNode".into(),
        native_fn("nextNode", |vm, _| step(vm, true)),
    );
    it.set_property(
        "previousNode".into(),
        native_fn("previousNode", |vm, _| step(vm, false)),
    );
    it.set_property(
        "detach".into(),
        native_fn("detach", |_, _| JsValue::Undefined),
    );
    it
}

fn step(vm: &mut Vm, forward: bool) -> JsValue {
    let it = vm.current_this.clone();
    let JsValue::Array(nodes) = it.get_property("__nodes") else {
        return JsValue::Null;
    };
    let mut cursor = it.get_property("__cursor").to_number() as usize;
    let filter = it.get_property("filter");
    loop {
        if !forward {
            let Some(prev) = cursor.checked_sub(1) else {
                return JsValue::Null;
            };
            cursor = prev;
        }
        let Some(node) = nodes.borrow().elements.get(&cursor).cloned() else {
            return JsValue::Null;
        };
        if forward {
            cursor += 1;
        }
        if !matches!(filter, JsValue::Undefined | JsValue::Null) {
            let cb = if filter.is_function() {
                filter.clone()
            } else {
                vm.get_property_invoking_getter(&filter, "acceptNode")
            };
            let result = vm.call_value(&cb, core::slice::from_ref(&node), filter.clone());
            if vm.pending_exception.is_some() {
                return JsValue::Undefined;
            }
            if result.to_number() != 1.0 {
                continue;
            }
        }
        it.set_hidden_property("__cursor".into(), JsValue::Number(cursor as f64));
        it.set_property("referenceNode".into(), node.clone());
        it.set_property("pointerBeforeReferenceNode".into(), JsValue::Bool(!forward));
        return node;
    }
}

#[test]
fn detached_iterator_keeps_root_and_skips_rejected_nodes_but_not_children() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body></body>");
    page.execute_js(&[alloc::string::String::from(
        r#"
        const root = document.createElement('section');
        root.innerHTML='<div><b>hello</b></div><i>end</i>';
        const it=document.createNodeIterator.call(document,root,NodeFilter.SHOW_ELEMENT,
            {acceptNode: n => n.tagName==='DIV'?2:1});
        globalThis.pass=it.nextNode()===root && it.nextNode().tagName==='B' &&
          it.nextNode().tagName==='I' && it.nextNode()===null &&
          it.previousNode().tagName==='I' && it.previousNode().tagName==='B';
    "#,
    )]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
}

#[test]
fn parsed_nodes_support_attribute_and_child_removal() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body></body>");
    page.execute_js(&[alloc::string::String::from(r#"
        const doc=new DOMParser().parseFromString('<body><div title="one"><b>x</b></div></body>', 'text/html');
        const el=doc.querySelector('div');
        const a=el.getAttributeNode('title');
        let ok=el.hasChildNodes() && a.value==='one' && a.ownerElement===el;
        el.removeAttribute('title');
        el.setAttribute('class','test');
        el.removeChild(el.firstChild);
        globalThis.pass=ok && !el.hasChildNodes() && el.getAttributeNode('title')===null && el.getAttribute('class')==='test';
    "#)]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
}
