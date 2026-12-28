//! Element.style is a [SameObject, PutForwards=cssText] attribute.
//! Keep the lazy declaration cached on the element for native readers too.
use super::*;
use crate::css::longhands;

/// The declarations of a CSS rule. Those of an element are its attribute.
pub(super) const RULE_TEXT: &str = "\0ruleText";
const RULE_EDITED: &str = "\0ruleEdited";

/// The text behind the declaration object that is `this`.
pub(super) fn source(vm: &mut Vm) -> JsValue {
    match vm.current_this.get_property(RULE_TEXT) {
        text @ JsValue::String(_) => text,
        _ => {
            let id = this_node_id(vm);
            super::super::live_attribute(vm, id, "style")
        }
    }
}

/// `style` of a CSS rule with these declarations.
pub(in crate::js) fn of_rule(vm: &mut Vm, text: &str) -> JsValue {
    let view = make_css_style_declaration(vm, -9999);
    if let JsValue::Object(object) = &view {
        let mut object = object.borrow_mut();
        refresh_view(&mut object, text);
        object.set_hidden(RULE_TEXT.into(), JsValue::String(text.into()));
    }
    view
}

pub(in crate::js) fn set_rule_text(vm: &mut Vm, style: JsValue, text: String) {
    let previous = core::mem::replace(&mut vm.current_this, style);
    set_text(vm, &[JsValue::String(text.into())]);
    vm.current_this = previous;
}

/// The declarations if a script changed them.
pub(in crate::js) fn edited_rule_text(style: &JsValue) -> Option<String> {
    style.get_property(RULE_EDITED).to_boolean().then(|| style.get_property(RULE_TEXT).to_js_string())
}

pub(super) fn declare_in_rule(style: &mut JsObject, name: &str, text: &str) {
    let Some(Property { value: JsValue::String(old), .. }) = style.properties.get(RULE_TEXT) else { return };
    let new = crate::css::update_inline_style(old, name, text);
    store_rule_text(style, new);
}

fn store_rule_text(style: &mut JsObject, text: String) {
    style.set_hidden(RULE_TEXT.into(), JsValue::String(text.into()));
    style.set_hidden(RULE_EDITED.into(), JsValue::Bool(true));
    super::super::document::stylesheets::rule_edited();
}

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
    style.properties.insert(
        "length".into(),
        Property::accessor(Some(native_fn("get length", |vm, _| {
            let mut count = 0;
            visit_names(vm, |_| count += 1);
            JsValue::Number(count as f64)
        })), None),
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
    if let JsValue::String(_) = vm.current_this.get_property(RULE_TEXT) {
        let text = match args.first() {
            Some(JsValue::Null) => String::new(),
            _ => arg_string(vm, args, 0),
        };
        if let JsValue::Object(view) = vm.current_this.clone() {
            let mut view = view.borrow_mut();
            refresh_view(&mut view, &text);
            store_rule_text(&mut view, crate::css::update_inline_style(&text, "", ""));
        }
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
    let css = match source(vm) {
        JsValue::String(s) => s,
        _ => String::new().into(),
    };
    let mut result = String::new();
    crate::css::visit_declarations(&css, |name, value| {
        if supported(name) && !value.is_empty() {
            if !result.is_empty() {
                result.push(' ');
            }
            result.push_str(name);
            result.push_str(": ");
            result.push_str(longhands::with_leading_zeros(name, value).as_deref().unwrap_or(value));
            result.push(';');
        }
    });
    JsValue::String(result.into())
}

/// The names of the declarations in order.
fn visit_names(vm: &mut Vm, mut visit: impl FnMut(&str)) {
    let inline = matches!(&vm.current_this, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("CSSStyleDeclaration"));
    if !inline {
        return;
    }
    let JsValue::String(css) = source(vm) else { return };
    crate::css::visit_declarations(&css, |name, value| {
        if supported(name) && !value.is_empty() {
            visit(name);
        }
    });
}

fn name_at(vm: &mut Vm, index: usize) -> Option<String> {
    let (mut at, mut found) = (0, None);
    visit_names(vm, |name| {
        if at == index {
            found = Some(String::from(name));
        }
        at += 1;
    });
    found
}

pub(super) fn item(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let index = args.first().map_or(0, |v| v.to_number() as i64 as u32 as usize);
    JsValue::String(name_at(vm, index).unwrap_or_default().into())
}

pub(super) fn indexed(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let index = vm.current_property_name.parse().ok();
    index.and_then(|index| name_at(vm, index)).map_or(JsValue::Undefined, |name| JsValue::String(name.into()))
}

fn supported(name: &str) -> bool {
    name.starts_with("--") || crate::css::parse_property(name).is_some()
}

pub(super) fn refresh(owner: &JsValue, source: &str) {
    let JsValue::Object(view) = cached(owner) else {
        return;
    };
    refresh_view(&mut view.borrow_mut(), source);
}

fn refresh_view(view: &mut JsObject, source: &str) {
    // Refresh without triggering individual SetStyleProperty writes.
    let hook = view.set_hook.take();
    for (name, property) in view.properties.iter_mut() {
        if supported(&css_prop_from_camel(name)) && !property.is_accessor() {
            property.value = JsValue::String(String::new().into());
        }
    }
    crate::css::visit_declarations(source, |name, value| {
        if supported(name) && !value.is_empty() {
            let key = if name.starts_with("--") {
                name.into()
            } else {
                camel_case(&name.to_ascii_lowercase())
            };
            let value = crate::css::strip_important(value).0;
            let full = longhands::with_leading_zeros(name, value);
            let value = full.as_deref().unwrap_or(value);
            super::style_writes::follow(view, name, value);
            view.set(key, JsValue::String(value.into()));
        }
    });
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

/// The style attribute with the properties that scripts have set since it was
/// last written as a whole. None if there are none. `raw` is its value apart
/// from those.
pub(in crate::js) fn with_writes(bridge: &super::super::DomBridge, node: usize, raw: &str) -> Option<String> {
    let mut css = None;
    for change in &bridge.mutations {
        match change {
            DomMutation::SetAttribute { node_id, name, .. } | DomMutation::RemoveAttribute { node_id, name }
                if name.eq_ignore_ascii_case("style") && bridge.resolve_node_id(*node_id) == Some(node) => css = None,
            DomMutation::SetStyleProperty { node_id, property, value } if bridge.resolve_node_id(*node_id) == Some(node) => {
                css = Some(crate::css::update_inline_style(css.as_deref().unwrap_or(raw), property, value));
            }
            _ => {}
        }
    }
    css
}
