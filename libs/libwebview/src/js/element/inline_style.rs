//! Element.style is a [SameObject, PutForwards=cssText] attribute.
//! Keep the lazy declaration cached on the element for native readers too.
use super::*;

pub(super) fn install(element: &mut JsObject) {
    element.properties.insert(
        "style".into(),
        Property::accessor(
            Some(native_fn("get style", get)),
            Some(native_fn("set style", set)),
        ),
    );
}

pub(super) fn install_text(style: &mut JsObject) {
    style.properties.insert(
        "cssText".into(),
        Property::accessor(
            Some(native_fn("get cssText", text)),
            Some(native_fn("set cssText", set_text)),
        ),
    );
}

pub(in crate::js) fn cached(owner: &JsValue) -> JsValue {
    let value = owner.get_property("\0inlineStyle");
    if value.is_undefined() {
        owner.get_property("style")
    } else {
        value
    }
}

pub(super) fn get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let cached = cached(&vm.current_this);
    if cached.is_object() {
        return cached;
    }
    let id = this_node_id(vm);
    if id == -9999 {
        return JsValue::Undefined;
    }
    let view = make_css_style_declaration(vm, id);
    vm.current_this
        .set_hidden_property("\0inlineStyle".into(), view.clone());
    if let JsValue::String(source) = super::super::live_attribute(vm, id, "style") {
        refresh(&vm.current_this, &source);
    }
    view
}

fn set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = match args.first() {
        Some(JsValue::Null) => String::new(),
        _ => arg_string(vm, args, 0),
    };
    el_set_attribute(
        vm,
        &[JsValue::String("style".into()), JsValue::String(value.into())],
    )
}

fn set_text(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !check_style_receiver(vm, true) {
        return JsValue::Undefined;
    }
    let owner = make_element(vm, this_node_id(vm));
    let previous = core::mem::replace(&mut vm.current_this, owner);
    let result = set(vm, args);
    vm.current_this = previous;
    result
}

fn text(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let inline = matches!(&vm.current_this, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("CSSStyleDeclaration"));
    if !inline {
        // A computed style has no text.
        return JsValue::String(String::new().into());
    }
    let id = this_node_id(vm);
    let raw = super::super::live_attribute(vm, id, "style");
    let mut css = match raw {
        JsValue::String(s) => s,
        _ => String::new().into(),
    };
    if let Some(b) = get_bridge(vm) {
        if let Some(real) = b.resolve_node_id(id) {
            let replaced = b.mutations.iter().rposition(|m| match m {
                DomMutation::SetAttribute { node_id, name, .. }
                | DomMutation::RemoveAttribute { node_id, name } => {
                    name.eq_ignore_ascii_case("style") && b.resolve_node_id(*node_id) == Some(real)
                }
                _ => false,
            });
            for change in &b.mutations[replaced.map_or(0, |i| i + 1)..] {
                if let DomMutation::SetStyleProperty {
                    node_id,
                    property,
                    value,
                } = change
                {
                    if b.resolve_node_id(*node_id) == Some(real) {
                        css = crate::css::update_inline_style(&css, property, value).into();
                    }
                }
            }
        }
    }
    let mut result = String::new();
    crate::css::visit_declarations(&css, |name, value| {
        if supported(name) && !value.is_empty() {
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(name);
            result.push_str(": ");
            result.push_str(value);
            result.push(';');
        }
    });
    JsValue::String(result.into())
}

fn supported(name: &str) -> bool {
    name.starts_with("--") || crate::css::parse_property(name).is_some()
}

pub(super) fn refresh(owner: &JsValue, source: &str) {
    let JsValue::Object(view) = cached(owner) else {
        return;
    };
    let mut view = view.borrow_mut();
    // Refresh without triggering individual SetStyleProperty writes.
    let hook = view.set_hook.take();
    for (name, property) in view.properties.iter_mut() {
        if supported(&css_prop_from_camel(name)) && !property.is_accessor() {
            property.value = JsValue::String(String::new().into());
        }
    }
    let mut count = 0;
    crate::css::visit_declarations(source, |name, value| {
        if supported(name) && !value.is_empty() {
            let key = if name.starts_with("--") {
                name.into()
            } else {
                camel_case(&name.to_ascii_lowercase())
            };
            view.set(key, JsValue::String(value.into()));
            count += 1;
        }
    });
    view.set("length".into(), JsValue::Number(count as f64));
    view.set_hook = hook;
}

#[test]
fn assignments_forward_to_the_same_inline_declaration() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head></head><body></body>");
    page.execute_js(&[String::from(
        r#"
        "use strict";
        const box=document.createElement("div");
        document.body.appendChild(box);
        box.style="width: 50px; background-color: red;";
        const live=box.style;
        const values=[live.width,live.backgroundColor,live.cssText];
        box.style="height: 12px";
        values.push(live===box.style,live.width==="",live.height);
        live.cssText="width: 91px";
        values.push(live.height==="",live.width);
        box.setAttribute("style","width: 96px");
        values.push(live.width);
        box.style=null;
        values.push(live.cssText==="",live.width==="");
        console.log(values.join("|"));
    "#,
    )]);
    assert_eq!(
        page.js_console().join(" "),
        "50px|red|width: 50px; background-color: red;|true|true|12px|true|91px|96px|true|true"
    );
}

#[test]
fn replacing_inline_css_updates_the_committed_box_and_clears_old_rules() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<body><div id=x style='width: 46px; color: red'>A</div></body>");
    page.execute_js(&[String::from(r#"
        const x = document.getElementById("x");
        const old = x.style;
        const before = old.width;
        x.style = "width: 81px; --message: 'a;b'";
        console.log(before, old === x.style, old.width, old.color === "", old.getPropertyValue("--message"));
    "#)]);
    let dom = page.dom().unwrap();
    let id = (0..dom.nodes.len())
        .find(|&n| dom.attr(n, "id") == Some("x"))
        .unwrap();
    assert_eq!(page.node_bounds(id).unwrap().2, 81);
    assert_eq!(page.js_console().join(" "), "46px true 81px true 'a;b'");
    page.execute_js(&[String::from(
        "document.getElementById('x').style.cssText='width: 99px'",
    )]);
    assert_eq!(page.node_bounds(id).unwrap().2, 99);
}
