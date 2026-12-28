//! `document.body` (HTML, section 3.1.4).
use super::{element, get_bridge, JsValue, Vm};
use crate::js::{read_tag_name, window::exception};
use alloc::string::String;

pub(super) fn get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let Some(id) = get_bridge(vm).and_then(|bridge| bridge.dom().find_body()) else {
        return added(vm);
    };
    let body = element::make_element(vm, id as i64);
    // Taken out by the running script. The new one is not committed yet.
    if matches!(body.get_property("parentNode"), JsValue::Null) { added(vm) } else { body }
}

fn is_body(vm: &mut Vm, id: i64) -> bool {
    let tag = read_tag_name(vm, id);
    tag.eq_ignore_ascii_case("body") || tag.eq_ignore_ascii_case("frameset")
}

/// The first body among the live children of the root element.
fn added(vm: &mut Vm) -> JsValue {
    let root = super::doc_get_document_element(vm, &[]);
    if !root.is_object() {
        return JsValue::Null;
    }
    let children = element::read_all_child_ids(vm, element::extract_node_id_pub(&root));
    match children.into_iter().find(|&id| is_body(vm, id)) {
        Some(id) => element::make_element(vm, id),
        None => JsValue::Null,
    }
}

pub(super) fn set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let new = args.first().cloned().unwrap_or(JsValue::Null);
    let id = element::extract_node_id_pub(&new);
    if !new.is_object() || !is_body(vm, id) {
        exception::throw(vm, "HierarchyRequestError", "The new body is neither a body nor a frameset element.");
        return JsValue::Undefined;
    }
    let old = get(vm, &[]);
    if old.strict_eq(&new) {
        return JsValue::Undefined;
    }
    let root = super::doc_get_document_element(vm, &[]);
    if !root.is_object() {
        exception::throw(vm, "HierarchyRequestError", "The document has no root element.");
        return JsValue::Undefined;
    }
    let (name, args) = if old.is_object() {
        ("replaceChild", alloc::vec![new, old])
    } else {
        ("appendChild", alloc::vec![new])
    };
    let method = root.get_property(name);
    vm.call_value(&method, &args, root);
    JsValue::Undefined
}

#[test]
fn a_new_body_takes_the_place_of_the_old_one() {
    let mut page = crate::WebView::new_headless(500, 300);
    page.set_html("<title>x</title><body id=old><p id=p style='width:70px'>old");
    page.execute_js(&[String::from("
        const make=(id,width)=>{const b=document.createElement('body');b.id=id;b.innerHTML='<p id=p style=\"width:'+width+'px\">'+id;return b};
        const note=()=>console.log([document.body.id,document.querySelectorAll('body').length,
            document.getElementById('p').offsetWidth,document.body.textContent].join());
        note(); document.body=make('one',80); note();
        document.body.replaceWith(make('two',90)); note();
        try { document.body=document.createElement('div') } catch (e) { console.log(e.name) }
        document.body=document.body; note()")]);
    page.eval_js_for_devtools("note()");
    page.execute_js(&[String::from("document.body=make('three',60); note()")]);
    page.eval_js_for_devtools("note()");
    let lines = page.js_console();
    let lines: alloc::vec::Vec<_> = lines.iter().filter(|line| !line.starts_with(['<', '>'])).map(String::as_str).collect();
    assert_eq!(lines, ["old,1,70,old", "one,1,80,one", "two,1,90,two", "HierarchyRequestError", "two,1,90,two",
        "two,1,90,two", "three,1,60,three", "three,1,60,three"]);
}
