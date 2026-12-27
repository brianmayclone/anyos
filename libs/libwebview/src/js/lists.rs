//! NodeList and HTMLCollection (DOM, 4.2.10). Both are arrays with a
//! prototype of their own, so scripts and the engine index them directly.
use super::*;
use libjs::vm::native_symbol;

#[derive(Clone, Copy)]
pub(super) enum List {
    Nodes,
    Collection,
    /// NamedNodeMap
    Attributes,
}

pub(super) fn make(vm: &Vm, list: List, nodes: Vec<JsValue>) -> JsValue {
    let mut array = JsArray::from_vec(nodes);
    array.prototype = vm.list_prototypes[list as usize].clone();
    JsValue::Array(Rc::new(RefCell::new(array)))
}

pub(super) fn retag(vm: &Vm, list: List, nodes: JsValue) -> JsValue {
    if let JsValue::Array(nodes) = &nodes {
        nodes.borrow_mut().prototype = vm.list_prototypes[list as usize].clone();
    }
    nodes
}

/// Lets `for (x of object)` read `length` and the numbered entries, as every
/// interface with an indexed getter does (Web IDL, 3.7.10).
pub(super) fn iterate_by_index(object: &mut JsObject, interface: &str) {
    object.properties.insert(native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), libjs::value::Property::class_name(interface));
    object.set_hidden(
        native_symbol::WELL_KNOWN_ITERATOR.into(),
        native_fn("values", libjs::vm::native_array::array_values),
    );
}

pub(super) fn install(vm: &mut Vm, list: List, ctor: &JsValue) {
    let JsValue::Object(proto) = vm.get_property_with_proto(ctor, "prototype") else { return };
    {
        let mut proto = proto.borrow_mut();
        proto.prototype = Some(vm.object_proto.clone());
        let shared: &[&str] = match list {
            List::Nodes => &["entries", "forEach", "keys", "values", native_symbol::WELL_KNOWN_ITERATOR],
            _ => &[native_symbol::WELL_KNOWN_ITERATOR],
        };
        for &name in shared {
            let method = vm.array_proto.borrow().get(name);
            proto.set(name.into(), method);
        }
        proto.set("item".into(), native_fn("item", |vm, args| {
            let index = args.first().map_or(0., JsValue::to_number);
            match &vm.current_this {
                JsValue::Array(nodes) if index >= 1. || !(index <= -1.) => {
                    nodes.borrow().elements.get(&(index as usize)).cloned().unwrap_or(JsValue::Null)
                }
                _ => JsValue::Null,
            }
        }));
        if matches!(list, List::Collection) {
            proto.set("namedItem".into(), native_fn("namedItem", |vm, args| {
                let name = args.first().map(JsValue::to_js_string).unwrap_or_default();
                let JsValue::Array(nodes) = vm.current_this.clone() else { return JsValue::Null };
                if name.is_empty() {
                    return JsValue::Null;
                }
                let nodes = nodes.borrow().to_dense_vec();
                let known = |vm: &mut Vm, node: &JsValue, attribute: &str| {
                    let id = element::extract_node_id_pub(node);
                    matches!(live_attribute(vm, id, attribute), JsValue::String(value) if value.as_str() == name)
                };
                nodes.into_iter()
                    .find(|node| known(vm, node, "id") || known(vm, node, "name"))
                    .unwrap_or(JsValue::Null)
            }));
        }
        let tag = if matches!(list, List::Nodes) { "NodeList" } else { "HTMLCollection" };
        proto.properties.insert(native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), libjs::value::Property::class_name(tag));
        if matches!(list, List::Collection) {
            proto.internal_tag = Some(libjs::vm::NAMED_TAG.into());
        }
    }
    vm.list_prototypes[list as usize] = Some(proto);
}

pub(super) fn install_attributes(vm: &mut Vm) {
    let mut proto = element::attribute_map_prototype(vm);
    let iterator = vm.array_proto.borrow().get(native_symbol::WELL_KNOWN_ITERATOR);
    proto.set_hidden(native_symbol::WELL_KNOWN_ITERATOR.into(), iterator);
    proto.properties.insert(native_symbol::WELL_KNOWN_TO_STRING_TAG.into(), libjs::value::Property::class_name("NamedNodeMap"));
    vm.list_prototypes[List::Attributes as usize] = Some(Rc::new(RefCell::new(proto)));
}

/// `<p id=note>` answers to `note`, unless a variable or a property of the
/// window has this name.
pub(super) fn named_global(vm: &mut Vm, name: &str) -> Option<JsValue> {
    document::named::Of::Window.find(vm, name)
}

/// What the document, the window, a collection or a form has under a name
/// without a property of its own.
pub(super) fn named_property(vm: &mut Vm, holder: &JsValue, name: &str) -> Option<JsValue> {
    use document::named::Of;
    if matches!(holder, JsValue::Array(_)) {
        let mut find = vm.get_property_with_proto(holder, "namedItem");
        if find.is_undefined() {
            find = vm.get_property_with_proto(holder, "getNamedItem");
        }
        let found = vm.call_value(&find, &[JsValue::String(name.into())], holder.clone());
        return (!found.is_nullish()).then_some(found);
    }
    if holder.strict_eq(&vm.get_global("window")) {
        return Of::Window.find(vm, name);
    }
    if holder.strict_eq(&vm.get_global("document")) {
        return Of::Document.find(vm, name);
    }
    if holder.get_property("tagName").is_undefined() {
        return None;
    }
    form_field(vm, holder, name)
}

/// The fields of a form by name or number (HTML, 4.10.3). What the form has
/// itself wins, unlike in the standard, as scripts here rely on it.
fn form_field(vm: &mut Vm, form: &JsValue, name: &str) -> Option<JsValue> {
    if name.is_empty() || name.starts_with(['\0', '#']) || name.starts_with("__") {
        return None;
    }
    // This also loads the script that answers.
    let fields = vm.get_property_invoking_getter(form, "elements");
    let find = vm.get_property_with_proto(form, "\0field");
    if !matches!(find, JsValue::Function(_)) {
        return None;
    }
    let found = vm.call_value(&find, &[fields, JsValue::String(name.into())], form.clone());
    (!found.is_nullish()).then_some(found)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn lists_and_named_elements_follow_the_document() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<form name=order><input name=city></form><p id=note>x</p><p>y</p><a href=/a>a</a><a name=b>b</a>");
    page.execute_js(&[r#"
        const all = document.querySelectorAll('p'), tags = document.getElementsByTagName('p'), kids = document.body.children;
        console.log(all instanceof NodeList, all instanceof HTMLCollection, tags instanceof HTMLCollection, String(all), String(kids),
            all.item(0) === tags[0], all.item(9), tags.namedItem('note') === tags[0], all.namedItem, [].item);
        console.log(note === tags[0], order === document.forms[0], typeof missing, document.links.length, document.anchors.length);
        const late = document.createElement('i'); late.id = 'late'; document.body.append(late);
        console.log(late === window.document.getElementById('late'), document.scripts.length);
        try { missing } catch (error) { console.log(error.message) }
        var note2 = 1; console.log('onload' in window, onload, typeof nothing);
        class Items extends Array { last() { return this[this.length - 1] } push(v) { return super.push(v * 2) } }
        const items = new Items(); items.push(3);
        console.log(items.last(), items.length, items instanceof Items, Array.isArray(items), JSON.stringify(items));
    "#.into()]);
    assert_eq!(page.js_console(), [
        "true false true [object NodeList] [object HTMLCollection] true null true undefined undefined",
        "true true undefined 1 1", "true 0", "missing is not defined", "true null undefined", "6 1 true true [6]",
    ]);
}

#[cfg(all(test, feature = "host"))]
#[test]
fn inline_elements_cover_their_text() {
    let mut page = crate::WebView::new_headless(600, 200);
    page.set_html_no_js("<!DOCTYPE html><body style='margin:0'><p style='margin:10px'>aa <span id=o>bb <b id=i>cc</b></span> <a id=l href=x>dd</a><i id=e></i></p>");
    page.relayout();
    page.execute_js(&["const box=n=>document.getElementById(n).getBoundingClientRect(), o=box('o'), i=box('i'), l=box('l');\
        console.log(o.left>10, o.top>=10, i.left>o.left, i.right===o.right, l.left>o.right, i.top===o.top, o.height>5, l.width<o.width)".into()]);
    assert_eq!(page.js_console(), ["true true true true true true true true"]);
}
