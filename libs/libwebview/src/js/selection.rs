//! Document selection and its single active DOM range. Boundaries in text
//! nodes use UTF-16 offsets, as do String.prototype.charCodeAt and text editors.
use super::{element, make_array};
use alloc::{string::String, vec::Vec};
use libjs::{vm::native_fn, JsValue, Vm};

fn offset(v: Option<&JsValue>) -> usize {
    v.map_or(0, |v| v.to_number() as usize)
}

fn set_limits(range: &JsValue, a: JsValue, x: usize, b: JsValue, y: usize) {
    range.set_property("collapsed".into(), JsValue::Bool(a.strict_eq(&b) && x == y));
    range.set_property("startContainer".into(), a);
    range.set_property("startOffset".into(), JsValue::Number(x as f64));
    range.set_property("endContainer".into(), b);
    range.set_property("endOffset".into(), JsValue::Number(y as f64));
}

fn endpoints(range: &JsValue) -> (JsValue, usize, JsValue, usize) {
    (
        range.get_property("startContainer"),
        range.get_property("startOffset").to_number() as usize,
        range.get_property("endContainer"),
        range.get_property("endOffset").to_number() as usize,
    )
}

fn set_boundary(vm: &mut Vm, args: &[JsValue], start: bool) -> JsValue {
    let Some(node) = args.first() else {
        return JsValue::Undefined;
    };
    let pos = offset(args.get(1));
    let range = &vm.current_this;
    let (a, x, b, y) = endpoints(range);
    if start && !b.is_nullish() && (!node.strict_eq(&b) || pos <= y) {
        set_limits(range, node.clone(), pos, b, y);
    } else if !start && !a.is_nullish() && (!node.strict_eq(&a) || pos >= x) {
        set_limits(range, a, x, node.clone(), pos);
    } else {
        set_limits(range, node.clone(), pos, node.clone(), pos);
    }
    JsValue::Undefined
}

fn text_content(vm: &mut Vm, node: &JsValue) -> Option<String> {
    if node.get_property("nodeType").to_number() != 3. {
        return None;
    }
    match vm.get_property_invoking_getter(node, "nodeValue") {
        JsValue::String(value) => Some(value.into()),
        _ => None,
    }
}

fn selected_text(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let range = vm.current_this.get_property("__range");
    let (a, x, b, y) = endpoints(&range);
    if a.strict_eq(&b) {
        if let Some(text) = text_content(vm, &a) {
            let units: Vec<_> = text
                .encode_utf16()
                .skip(x)
                .take(y.saturating_sub(x))
                .collect();
            return JsValue::String(String::from_utf16_lossy(&units).into());
        }
    }
    JsValue::String(String::new().into())
}

fn range_rect(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let (a, x, b, y) = endpoints(&vm.current_this);
    let text = text_content(vm, &a);
    let parent = if text.is_some() {
        vm.get_property_invoking_getter(&a, "parentElement")
    } else {
        a.clone()
    };
    let get = parent.get_property("getBoundingClientRect");
    let rect = if get.is_function() {
        vm.call_value(&get, &[], parent.clone())
    } else {
        let r = JsValue::new_object();
        for key in [
            "top", "left", "bottom", "right", "x", "y", "height", "width",
        ] {
            r.set_property(key.into(), JsValue::Number(0.));
        }
        r
    };
    if let Some(text) = text.filter(|_| a.strict_eq(&b)) {
        let prefix = |n| String::from_utf16_lossy(&text.encode_utf16().take(n).collect::<Vec<_>>());
        let (before, _) = element::measure_element_text(&parent, &prefix(x));
        let (through, height) = element::measure_element_text(&parent, &prefix(y));
        let left = rect.get_property("left").to_number() + before;
        let width = (through - before).max(0.);
        let top = rect.get_property("top").to_number();
        for (key, n) in [
            ("left", left),
            ("x", left),
            ("width", width),
            ("right", left + width),
            ("height", height),
            ("bottom", top + height),
        ] {
            rect.set_property(key.into(), JsValue::Number(n));
        }
    }
    rect
}

pub(super) fn create_range(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let r = JsValue::new_object();
    let ctor = vm.get_global("Range");
    let proto = vm.get_property_with_proto(&ctor, "prototype");
    if let (JsValue::Object(instance), JsValue::Object(prototype)) = (&r, proto) {
        instance.borrow_mut().prototype = Some(prototype);
    }
    let doc = vm.get_global("document");
    set_limits(&r, doc.clone(), 0, doc, 0);
    r
}

/// The characters between the boundaries (DOM §5.5, stringification).
fn range_text(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let (start, from, end, to) = endpoints(&vm.current_this);
    let mut out = String::new();
    // Walk the tree below the nearest ancestor that holds both boundaries.
    let mut ancestors = alloc::vec![end.clone()];
    while let Some(node) = ancestors.last().cloned() {
        let parent = element::live_parent(vm, &node);
        if !parent.is_object() || ancestors.len() > 4096 {
            break;
        }
        ancestors.push(parent);
    }
    let mut root = start.clone();
    while !ancestors.iter().any(|node| node.strict_eq(&root)) {
        root = element::live_parent(vm, &root);
        if !root.is_object() {
            return JsValue::String(out.into());
        }
    }
    let mut active = false;
    let mut stack: Vec<(JsValue, Vec<JsValue>, usize)> = Vec::new();
    let mut next = Some(root);
    loop {
        if let Some(node) = next.take() {
            if let Some(text) = text_content(vm, &node) {
                let first = node.strict_eq(&start);
                let last = node.strict_eq(&end);
                active |= first;
                if active && node.get_property("nodeType").to_number() == 3. {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    let hi = if last { to.min(units.len()) } else { units.len() };
                    let lo = if first { from.min(hi) } else { 0 };
                    out.push_str(&String::from_utf16_lossy(&units[lo..hi]));
                }
                if last {
                    break;
                }
            } else {
                element::ensure_children(vm, &node);
                let children = match node.get_property("childNodes") {
                    JsValue::Array(list) => list.borrow().values_vec(),
                    _ => Vec::new(),
                };
                stack.push((node, children, 0));
            }
        }
        let Some((node, children, index)) = stack.last_mut() else { break };
        active |= node.strict_eq(&start) && *index == from;
        if node.strict_eq(&end) && *index == to {
            break;
        }
        match children.get(*index).cloned() {
            Some(child) => {
                *index += 1;
                next = Some(child);
            }
            None => {
                stack.pop();
            }
        }
    }
    JsValue::String(out.into())
}

pub(super) fn range_constructor(vm: &Vm) -> JsValue {
    let ctor = super::window::make_native_constructor(vm, "Range", create_range, None);
    let r = vm.get_property_with_proto(&ctor, "prototype");
    for (i, key) in ["START_TO_START", "START_TO_END", "END_TO_END", "END_TO_START"]
        .iter().enumerate()
    {
        ctor.set_property((*key).into(), JsValue::Number(i as f64));
        r.set_property((*key).into(), JsValue::Number(i as f64));
    }
    r.set_property(
        "setStart".into(),
        native_fn("setStart", |vm, args| set_boundary(vm, args, true)),
    );
    r.set_property(
        "setEnd".into(),
        native_fn("setEnd", |vm, args| set_boundary(vm, args, false)),
    );
    r.set_property(
        "collapse".into(),
        native_fn("collapse", |vm, args| {
            let (a, x, b, y) = endpoints(&vm.current_this);
            let (node, pos) = if args.first().is_some_and(JsValue::to_boolean) {
                (a, x)
            } else {
                (b, y)
            };
            set_limits(&vm.current_this, node.clone(), pos, node, pos);
            JsValue::Undefined
        }),
    );
    r.set_property(
        "createContextualFragment".into(),
        native_fn("createContextualFragment", |vm, args| {
            let Some(source) = args.first() else {
                let error = vm.make_type_error("createContextualFragment requires markup");
                vm.throw_native(error);
                return JsValue::Undefined;
            };
            // Ordinary HTML contexts share the template parser and its
            // detached node identities. Keep parsing separate from insertion.
            let fragment = element::components::parse_template(vm, &source.to_js_string());
            // Unlike innerHTML, its scripts run once they are inserted.
            element::mark_template_scripts(vm, &fragment);
            fragment
        }),
    );
    r.set_property(
        "cloneRange".into(),
        native_fn("cloneRange", |vm, _| {
            let copy = create_range(vm, &[]);
            let (a, x, b, y) = endpoints(&vm.current_this);
            set_limits(&copy, a, x, b, y);
            copy
        }),
    );
    r.set_property(
        "selectNodeContents".into(),
        native_fn("selectNodeContents", |vm, args| {
            if let Some(node) = args.first() {
                let len = text_content(vm, node).map_or_else(
                    || {
                        element::ensure_children(vm, node);
                        node.get_property("childNodes")
                            .get_property("length")
                            .to_number() as usize
                    },
                    |text| text.encode_utf16().count(),
                );
                set_limits(&vm.current_this, node.clone(), 0, node.clone(), len);
            }
            JsValue::Undefined
        }),
    );
    r.set_property(
        "selectNode".into(),
        native_fn("selectNode", |vm, args| {
            if let Some(node) = args.first() {
                let parent = vm.get_property_invoking_getter(node, "parentNode");
                element::ensure_children(vm, &parent);
                if let JsValue::Array(list) = parent.get_property("childNodes") {
                    if let Some(i) = list
                        .borrow()
                        .elements
                        .values()
                        .position(|v| v.strict_eq(node))
                    {
                        set_limits(&vm.current_this, parent.clone(), i, parent, i + 1);
                    }
                }
            }
            JsValue::Undefined
        }),
    );
    r.set_property("toString".into(), native_fn("toString", range_text));
    r.set_property(
        "getBoundingClientRect".into(),
        native_fn("getBoundingClientRect", range_rect),
    );
    r.set_property(
        "getClientRects".into(),
        native_fn("getClientRects", |vm, args| {
            let rect = range_rect(vm, args);
            if rect.get_property("height").to_number() > 0. {
                make_array(alloc::vec![rect])
            } else {
                make_array(Vec::new())
            }
        }),
    );
    ctor
}

#[cfg(all(test, feature = "host"))]
#[test]
fn range_constructor_shares_document_and_clone_prototype() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main>example</main>");
    page.execute_js(&[String::from(r#"
        const r = new Range();
        console.log("new", window.Range === Range, r instanceof Range, r.collapsed,
                    r.startContainer === document, r.endContainer === document);
        const s = document.createRange();
        s.selectNodeContents(document.querySelector("main"));
        console.log("doc", s instanceof Range, s.setStart === Range.prototype.setStart,
                    s.cloneRange() instanceof Range, s.collapsed);
    "#)]);
    assert_eq!(page.js_console().join(" "), "new true true true true true doc true true true false");
}

fn select(sel: &JsValue, range: JsValue, reverse: bool) -> JsValue {
    let (a, x, b, y) = endpoints(&range);
    let (a, x, b, y) = if reverse { (b, y, a, x) } else { (a, x, b, y) };
    let empty = range.is_nullish();
    sel.set_property(
        "rangeCount".into(),
        JsValue::Number(if empty { 0. } else { 1. }),
    );
    sel.set_property(
        "isCollapsed".into(),
        JsValue::Bool(empty || range.get_property("collapsed").to_boolean()),
    );
    sel.set_property("anchorNode".into(), if empty { JsValue::Null } else { a });
    sel.set_property("anchorOffset".into(), JsValue::Number(x as f64));
    sel.set_property("focusNode".into(), if empty { JsValue::Null } else { b });
    sel.set_property("focusOffset".into(), JsValue::Number(y as f64));
    sel.set_hidden_property("__range".into(), range);
    JsValue::Undefined
}

fn select_limits(vm: &mut Vm, a: JsValue, x: usize, b: JsValue, y: usize) -> JsValue {
    if a.is_nullish() {
        return select(&vm.current_this, JsValue::Null, false);
    }
    let r = create_range(vm, &[]);
    let reverse = a.strict_eq(&b) && x > y;
    if reverse {
        set_limits(&r, b, y, a, x);
    } else {
        set_limits(&r, a, x, b, y);
    }
    select(&vm.current_this, r, reverse)
}

pub(super) fn get_selection(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let doc = vm.get_global("document");
    let cached = doc.get_property("__selection");
    if cached.is_object() {
        return cached;
    }
    let sel = JsValue::new_object();
    select(&sel, JsValue::Null, false);
    sel.set_property("toString".into(), native_fn("toString", selected_text));
    sel.set_property(
        "getRangeAt".into(),
        native_fn("getRangeAt", |vm, args| {
            let r = vm.current_this.get_property("__range");
            if offset(args.first()) > 0 || r.is_nullish() {
                vm.throw_native(vm.make_range_error("IndexSizeError"));
                return JsValue::Undefined;
            }
            r
        }),
    );
    sel.set_property(
        "removeAllRanges".into(),
        native_fn("removeAllRanges", |vm, _| {
            select(&vm.current_this, JsValue::Null, false)
        }),
    );
    sel.set_property(
        "addRange".into(),
        native_fn("addRange", |vm, args| {
            select(
                &vm.current_this,
                args.first().cloned().unwrap_or(JsValue::Null),
                false,
            )
        }),
    );
    sel.set_property(
        "collapse".into(),
        native_fn("collapse", |vm, args| {
            let node = args.first().cloned().unwrap_or(JsValue::Null);
            let pos = offset(args.get(1));
            select_limits(vm, node.clone(), pos, node, pos)
        }),
    );
    sel.set_property(
        "extend".into(),
        native_fn("extend", |vm, args| {
            let a = vm.current_this.get_property("anchorNode");
            let x = vm.current_this.get_property("anchorOffset").to_number() as usize;
            select_limits(
                vm,
                a,
                x,
                args.first().cloned().unwrap_or(JsValue::Null),
                offset(args.get(1)),
            )
        }),
    );
    sel.set_property(
        "setBaseAndExtent".into(),
        native_fn("setBaseAndExtent", |vm, args| {
            select_limits(
                vm,
                args.first().cloned().unwrap_or(JsValue::Null),
                offset(args.get(1)),
                args.get(2).cloned().unwrap_or(JsValue::Null),
                offset(args.get(3)),
            )
        }),
    );
    doc.set_hidden_property("__selection".into(), sel.clone());
    sel
}

#[test]
fn range_parses_detached_html_before_insertion() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main></main>");
    page.execute_js(&[String::from(r#"
        const range = document.createRange();
        const fragment = range.createContextualFragment('<a href="details"><b>Details</b></a><!--next--><span></span>');
        const link = fragment.querySelector('a');
        const host = document.querySelector('main');
        console.log(fragment.nodeType, fragment.childNodes.length,
                    fragment.firstChild === link, link.querySelector('b').textContent,
                    document.querySelector('a') === null);
        host.appendChild(fragment);
        console.log(host.firstChild === link, fragment.childNodes.length, range.collapsed);
    "#)]);
    assert_eq!(page.js_console().join(" "), "11 3 true Details true true 0 true");
}
