//! Documents without a browsing context: DOMParser, createHTMLDocument and
//! createDocument. Their nodes are ordinary detached nodes, so every DOM
//! method works on them. A private container above the root element stands
//! for the document; its script object is the document itself.
use super::super::{document, get_bridge, node_iterator, this_node_id, DomMutation, VirtualNode};
use super::{arg_string, components, extract_node_id, make_element, native_fn};
use crate::dom::{Dom, NodeType, Tag};
use alloc::{collections::BTreeMap, format, rc::Rc, string::String, vec::Vec};
use libjs::{value::Property, JsValue, Vm};

/// `new DOMParser().parseFromString(source, type)`
pub(in crate::js) fn parse_from_string(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let source = arg_string(vm, args, 0);
    let kind = arg_string(vm, args, 1);
    match kind.as_str() {
        "text/html" => parse(vm, &source),
        "text/xml" | "application/xml" | "application/xhtml+xml" | "image/svg+xml" => {
            let (dom, comments) = crate::xml::parse(&source).unwrap_or_else(|error| {
                let mut dom = Dom::new();
                let root = dom.add_node(crate::xml::element("parsererror", Vec::new()), None);
                dom.add_node(NodeType::Text(format!("This page contains the following errors: {error}")), Some(root));
                (dom, BTreeMap::new())
            });
            create(vm, &dom, comments, &kind)
        }
        _ => {
            let message = format!("'{kind}' is not a valid value for the type of a document");
            vm.throw_native(vm.make_type_error(&message));
            JsValue::Undefined
        }
    }
}

pub(super) fn parse(vm: &mut Vm, source: &str) -> JsValue {
    let dom = crate::html::parse(source);
    create(vm, &dom, BTreeMap::new(), "text/html")
}

/// `document.implementation.createHTMLDocument(title)`
pub(in crate::js) fn create_html_document(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let owner = parse(vm, "<!DOCTYPE html><html><head></head><body></body></html>");
    if args.first().is_some_and(|title| !title.is_undefined()) {
        let title = arg_string(vm, args, 0);
        set_title(vm, &owner, title);
    }
    owner
}

/// `document.implementation.createDocument(namespace, name, doctype)`
fn create_document(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let owner = create(vm, &Dom::new(), BTreeMap::new(), "application/xml");
    let name = if args.get(1).is_none_or(JsValue::is_nullish) { String::new() } else { arg_string(vm, args, 1) };
    if !name.is_empty() {
        let space = args.first().filter(|space| !space.is_nullish()).cloned().unwrap_or(JsValue::Null);
        let root = call(vm, &owner, "createElementNS", &[space, JsValue::String(name.into())]);
        call(vm, &owner, "appendChild", &[root]);
    }
    owner
}

/// The `implementation` object of a document.
pub(in crate::js) fn implementation() -> JsValue {
    let object = JsValue::new_object();
    object.set_property("hasFeature".into(), native_fn("hasFeature", |_, _| JsValue::Bool(true)));
    object.set_property("createHTMLDocument".into(), native_fn("createHTMLDocument", create_html_document));
    object.set_property("createDocument".into(), native_fn("createDocument", create_document));
    object
}

fn call(vm: &mut Vm, target: &JsValue, name: &str, args: &[JsValue]) -> JsValue {
    let method = vm.get_property_invoking_getter(target, name);
    vm.call_value(&method, args, target.clone())
}

const OWNER: &str = "\0owner";

/// Nodes created for another document name it as their owner.
fn owned(vm: &mut Vm, args: &[JsValue], create: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let owner = vm.current_this.clone();
    let node = create(vm, args);
    if node.is_object() {
        node.set_hidden_property(OWNER.into(), owner);
    }
    node
}

/// `node` is about to lose its parent or was copied from `source`: it stays
/// with the document it belongs to.
pub(super) fn remember(vm: &mut Vm, node: &JsValue, source: &JsValue) {
    if !node.is_object() || !get_bridge(vm).is_some_and(|bridge| bridge.has_documents) {
        return;
    }
    let this = core::mem::replace(&mut vm.current_this, source.clone());
    let owner = owner(vm, &[]);
    vm.current_this = this;
    node.set_hidden_property(OWNER.into(), owner);
}

/// `document.importNode(node, deep)`
pub(in crate::js) fn import_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    owned(vm, args, components::import_node)
}

/// `document.adoptNode(node)`
pub(in crate::js) fn adopt_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let Some(node) = args.first().filter(|node| node.is_object()).cloned() else {
        vm.throw_native(vm.make_type_error("adoptNode needs a node"));
        return JsValue::Undefined;
    };
    let remove = vm.get_property_invoking_getter(&node, "remove");
    if remove.is_function() {
        vm.call_value(&remove, &[], node.clone());
    }
    node.set_hidden_property(OWNER.into(), owner);
    node
}

fn create(vm: &mut Vm, dom: &Dom, mut comments: BTreeMap<usize, String>, kind: &str) -> JsValue {
    let Some(bridge) = get_bridge(vm) else { return JsValue::Null };
    let id = bridge.alloc_virtual_id();
    bridge.mutations.push(DomMutation::CreateElement { virtual_id: id, tag: "#document".into() });
    bridge.virtual_nodes.push(VirtualNode {
        id, tag: "#document".into(), attrs: Vec::new(), text_content: String::new(),
        child_ids: Vec::new(), parent_id: None,
    });
    bridge.has_documents = true;
    let owner = make_element(vm, id);
    if !dom.nodes.is_empty() {
        components::build(vm, dom, &mut |id| dom.nodes[id].node_type.clone(), alloc::vec![0], Some(id), &mut comments, kind != "text/html");
    }
    let JsValue::Object(object) = &owner else { return owner };
    let prototype = match vm.get_global(if kind == "text/html" { "HTMLDocument" } else { "XMLDocument" }) {
        JsValue::Function(constructor) => constructor.borrow().prototype.clone(),
        _ => None,
    };
    {
        let mut doc = object.borrow_mut();
        // Queries and tree methods of an element also fit its container.
        // They are copied from the prototype about to be replaced.
        let mut inherited = Vec::new();
        let mut class = doc.prototype.clone();
        while let Some(current) = class {
            let current = current.borrow();
            for name in [
                "querySelector", "querySelectorAll", "getElementsByTagName", "getElementsByTagNameNS",
                "getElementsByClassName", "appendChild", "append", "prepend", "insertBefore",
                "replaceChildren", "replaceChild", "removeChild", "contains", "childNodes", "children",
                "firstChild", "lastChild", "firstElementChild", "lastElementChild", "childElementCount",
                "hasChildNodes", "normalize", "compareDocumentPosition",
            ] {
                if let Some(property) = current.properties.get(name) {
                    if !doc.properties.contains_key(name) && inherited.iter().all(|(known, _)| *known != name) {
                        inherited.push((name, property.clone()));
                    }
                }
            }
            class = current.prototype.clone();
        }
        for (name, mut property) in inherited {
            property.enumerable = false;
            doc.properties.insert(name.into(), property);
        }
        for name in ["tagName", "localName", "shadowRoot", "namespaceURI", "id", "className", "style"] {
            doc.delete(name);
        }
        if let Some(prototype) = prototype {
            doc.prototype = Some(prototype);
        }
        doc.set("nodeType".into(), JsValue::Number(9.));
        doc.set("nodeName".into(), JsValue::String("#document".into()));
        for name in ["defaultView", "ownerDocument", "parentNode", "parentElement", "activeElement", "doctype", "currentScript"] {
            doc.set(name.into(), JsValue::Null);
        }
        // Values of their own would count as a text written by the page.
        for name in ["textContent", "nodeValue"] {
            doc.properties.insert(name.into(), Property::accessor(
                Some(native_fn("get", |_, _| JsValue::Null)),
                Some(native_fn("set", |_, _| JsValue::Undefined)),
            ));
        }
        doc.set("isConnected".into(), JsValue::Bool(true));
        doc.set("readyState".into(), JsValue::String("complete".into()));
        doc.set("contentType".into(), JsValue::String(kind.into()));
        doc.set("compatMode".into(), JsValue::String(if kind == "text/html" && !dom.has_doctype { "BackCompat" } else { "CSS1Compat" }.into()));
        for name in ["characterSet", "charset", "inputEncoding"] {
            doc.set(name.into(), JsValue::String("UTF-8".into()));
        }
        doc.set("implementation".into(), implementation());
        doc.set("getElementById".into(), native_fn("getElementById", by_id));
        doc.set("createElement".into(), native_fn("createElement", |vm, args| {
            let node = owned(vm, args, document::doc_create_element);
            // Nothing in this document runs scripts.
            node.set_hidden_property("__freshScript".into(), JsValue::Undefined);
            node
        }));
        doc.set("createElementNS".into(), native_fn("createElementNS", |vm, args| owned(vm, args, document::doc_create_element_ns)));
        doc.set("createTextNode".into(), native_fn("createTextNode", |vm, args| owned(vm, args, document::doc_create_text_node)));
        doc.set("createComment".into(), native_fn("createComment", |vm, args| owned(vm, args, document::doc_create_comment)));
        doc.set("createDocumentFragment".into(), native_fn("createDocumentFragment", |vm, args| owned(vm, args, document::doc_create_document_fragment)));
        doc.set("importNode".into(), native_fn("importNode", import_node));
        doc.set("adoptNode".into(), native_fn("adoptNode", adopt_node));
        doc.set("createNodeIterator".into(), native_fn("createNodeIterator", node_iterator::create));
        let part = native_fn("get part", part);
        for name in ["documentElement", "head", "body"] {
            doc.properties.insert(name.into(), Property::accessor(Some(part.clone()), None));
        }
        doc.properties.insert("title".into(), Property::accessor(
            Some(native_fn("get title", |vm, _| {
                let title = call(vm, &vm.current_this.clone(), "querySelector", &[JsValue::String("title".into())]);
                if !title.is_object() { return JsValue::String(String::new().into()) }
                let text = vm.get_property_invoking_getter(&title, "textContent").to_js_string();
                JsValue::String(text.split_ascii_whitespace().collect::<Vec<_>>().join(" ").into())
            })),
            Some(native_fn("set title", |vm, args| {
                let (owner, title) = (vm.current_this.clone(), arg_string(vm, args, 0));
                set_title(vm, &owner, title);
                JsValue::Undefined
            })),
        ));
        doc.invalidate_shape();
    }
    owner
}

fn set_title(vm: &mut Vm, owner: &JsValue, title: String) {
    let mut element = call(vm, owner, "querySelector", &[JsValue::String("title".into())]);
    if !element.is_object() {
        let head = vm.get_property_invoking_getter(owner, "head");
        if !head.is_object() {
            return;
        }
        element = call(vm, owner, "createElement", &[JsValue::String("title".into())]);
        call(vm, &head, "appendChild", &[element.clone()]);
    }
    let text = call(vm, owner, "createTextNode", &[JsValue::String(title.into())]);
    call(vm, &element, "replaceChildren", &[text]);
}

/// documentElement, head and body.
fn part(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let children = |vm: &mut Vm, id| {
        super::read_all_child_ids(vm, id).into_iter().map(|child| (child, super::read_tag_name(vm, child))).collect::<Vec<_>>()
    };
    let container = this_node_id(vm);
    let Some(root) = children(vm, container).into_iter().find(|(_, tag)| !tag.starts_with('#')).map(|(id, _)| id) else {
        return JsValue::Null;
    };
    let found = if name == "documentElement" {
        Some(root)
    } else {
        children(vm, root).into_iter().find(|(_, tag)| tag.eq_ignore_ascii_case(&name)).map(|(id, _)| id)
    };
    found.map_or(JsValue::Null, |id| make_element(vm, id))
}

fn by_id(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let wanted = arg_string(vm, args, 0);
    let mut pending = alloc::vec![this_node_id(vm)];
    while let Some(id) = pending.pop() {
        if matches!(super::read_attribute(vm, id, "id"), JsValue::String(value) if value == wanted.as_str() && !wanted.is_empty()) {
            return make_element(vm, id);
        }
        pending.extend(super::read_all_child_ids(vm, id).into_iter().rev());
    }
    JsValue::Null
}

/// `ownerDocument`: the document at the top of the tree. A detached node
/// remembers the document that created it.
pub(super) fn owner(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    if get_bridge(vm).is_some_and(|bridge| bridge.has_documents) {
        let mut root = vm.current_this.clone();
        // Limits the walk in case of a broken tree.
        for _ in 0..100_000 {
            let parent = super::live_parent(vm, &root);
            if !parent.is_object() {
                break;
            }
            root = parent;
            if root.get_property("nodeType").to_number() == 9. {
                return root;
            }
        }
        let owner = root.get_property(OWNER);
        if owner.is_object() {
            return owner;
        }
    }
    vm.get_global("document")
}

/// The document a borrowed Document method was applied to, if not the page.
pub(in crate::js) fn receiver(vm: &mut Vm) -> bool {
    matches!(&vm.current_this, JsValue::Object(object) if {
        let object = object.borrow();
        object.properties.get("nodeType").is_some_and(|p| p.value.to_number() == 9.)
            && object.properties.get("__nodeId").is_some_and(|p| p.value.to_number() < 0.)
    }) && extract_node_id(&vm.current_this) != -9999
}

#[test]
fn inert_styles_can_be_cloned_and_adopted_after_their_content() {
    use crate::js::selector;
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<html><head></head><body><main></main></body></html>");
    page.execute_js(&[String::from(r#"
        const doc=new DOMParser().parseFromString(
            '<style id="rule">#tip{display:none}</style><div><span id="tip">tip</span></div>', 'text/html');
        document.querySelector('main').appendChild(doc.querySelector('div'));
        const style=doc.querySelector('style');
        const shallow=style.cloneNode(), deep=style.cloneNode(true);
        globalThis.pass=shallow.id==='rule' && shallow.textContent==='' &&
            deep!==style && deep.parentNode===null && deep.ownerDocument===doc &&
            deep.firstChild!==style.firstChild && deep.textContent===style.textContent &&
            doc.querySelectorAll('style').length===1;
        document.head.appendChild(deep);
    "#)]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
    page.relayout();
    let dom = page.dom().unwrap();
    let style = selector::find_first(dom, "head > style").unwrap();
    assert_eq!(dom.text_content(style), "#tip{display:none}");
    let tip = selector::find_first(dom, "main #tip").unwrap();
    assert_eq!(page.resolved_style_ref(tip).unwrap().display, crate::style::Display::None);
}

#[test]
fn borrowed_tag_lookup_uses_the_receiving_document() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body></body>");
    page.execute_js(&[alloc::string::String::from(r#"
        const doc=new DOMParser().parseFromString('<body><strong>hello</strong></body>', 'text/html');
        const get=document.getElementsByTagName;
        globalThis.pass=get.call(doc,'body')[0]===doc.body &&
            doc.getElementsByTagName('strong').length===1 && get.call(document,'strong').length===0;
    "#)]);
    assert!(page.js_runtime.engine.vm().get_global("pass").to_boolean());
}

#[cfg(test)]
fn check(script: &str) {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<html><head></head><body><main></main></body></html>");
    page.execute_js(&[format!("globalThis.result='no result';try{{result=(()=>{{{script}}})()}}catch(e){{result=String(e)}}")]);
    assert_eq!(page.js_runtime.engine.vm().get_global("result").to_js_string(), "ok");
}

#[test]
fn detached_documents_offer_the_whole_dom() {
    check(r#"
        const doc=document.implementation.createHTMLDocument('T');
        doc.body.innerHTML='<p id="a">x<!--c--><b>y</b></p>';
        const p=doc.getElementById('a'), li=doc.createElement('i');
        doc.body.insertBefore(li,p);
        const got=[doc.title,doc.nodeType,doc instanceof HTMLDocument,p.childNodes.length,p.childNodes[1].nodeType,
            li.ownerDocument===doc,p.ownerDocument===doc,doc.body.firstChild===li,document.getElementById('a'),
            document.createElement('p').ownerDocument===document].join();
        p.remove();
        const kept=p.ownerDocument===doc, copy=document.importNode(p,true);
        document.body.append(p);
        const moved=[kept,copy.ownerDocument===document,p.ownerDocument===document,p.cloneNode().ownerDocument===document].join();
        return got==='T,9,true,3,8,true,true,true,,true'&&moved==='true,true,true,true'?'ok':got+' '+moved;
    "#);
}

#[test]
fn xml_documents_keep_names_and_report_errors() {
    check(r#"
        const parse=text=>new DOMParser().parseFromString(text,'text/xml');
        const doc=parse('<Root><Item k="1"/><Item k="2">t</Item></Root>');
        const got=[doc.documentElement.nodeName,doc.getElementsByTagName('Item').length,
            doc.querySelector('[k="2"]').textContent,parse('<a><b></a>').getElementsByTagName('parsererror').length].join();
        return got==='Root,2,t,1'?'ok':got;
    "#);
}

#[test]
fn node_accessors_and_token_lists_live_on_the_prototypes() {
    check(r#"
        const get=(proto,name)=>Object.getOwnPropertyDescriptor(proto,name).get;
        const e=document.createElement('p');
        e.part.add('a','b'); e.part.remove('a');
        const got=[get(Node.prototype,'nodeName').call(e),get(Node.prototype,'nodeType').call(e),
            get(Element.prototype,'localName').call(e),e.getAttribute('part'),e.part.length].join();
        return got==='P,1,p,b,1'?'ok':got;
    "#);
}

#[test]
fn borrowed_document_getters_use_the_receiving_document() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body><p></p></body>");
    page.execute_js(&[String::from(r#"
        const of = name => Object.getOwnPropertyDescriptor(Document.prototype, name);
        const root = document.documentElement, doc = document.implementation.createHTMLDocument('T');
        const xml = document.implementation.createDocument(null, 'a', null);
        console.log(of('documentElement').get.call(doc) === doc.documentElement, of('body').get.call(doc) === doc.body,
            of('firstElementChild').get.call(xml) === xml.documentElement, of('title').get.call(doc),
            of('documentElement').get.call(document) === root, of('body').get.call(document) === document.body,
            of('children').get.call(document).length, of('childNodes').get.call(document).length);
        of('title').set.call(doc, 'U');
        Node.prototype.removeChild.call(xml, of('documentElement').get.call(xml));
        console.log(doc.title, document.title, xml.documentElement, root.isConnected);
    "#)]);
    assert_eq!(page.js_console().join("|"), "true true true T true true 1 1|U  null true");
}

#[test]
fn parsed_documents_keep_their_content_after_the_script() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_dom_only("<body></body>");
    page.execute_js(&[String::from(r#"
        var sheet=new DOMParser().parseFromString('<svg xmlns="http://www.w3.org/2000/svg"><symbol id="a"><path/></symbol></svg>', 'image/svg+xml');
        var text=new DOMParser().parseFromString('<b>x</b>', 'text/html');
    "#)]);
    page.relayout();
    page.execute_js(&[String::from(r#"
        text.textContent='gone';
        globalThis.seen=[sheet.querySelectorAll('symbol').length, sheet.querySelector('#a').innerHTML.length>0,
            sheet.documentElement.nodeName, sheet.textContent, text.querySelector('b').textContent, text.childNodes.length].join();
    "#)]);
    assert_eq!(page.js_runtime.engine.vm().get_global("seen").to_js_string(), "1,true,svg,,x,1");
}
