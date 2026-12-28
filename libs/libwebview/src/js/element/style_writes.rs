//! Writes to `element.style` (CSSOM, section 6.6.1). The declarations live in
//! the `style` attribute; the object keeps their texts for fast reads.
use super::*;
use crate::css::longhands;
use libjs::value::JsStr;

fn empty() -> JsValue {
    JsValue::String(String::new().into())
}

/// `style.color = "red"`. What the property does not take has no effect.
pub(super) fn filter(style: &mut JsObject, key: &str, value: &JsValue) -> Option<JsValue> {
    if matches!(
        key,
        "__nodeId" | "setProperty" | "getPropertyValue" | "removeProperty" | "getPropertyPriority" | "cssText" | "length" | "item"
    ) {
        return Some(value.clone());
    }
    let text = match value {
        JsValue::Null => JsStr::from(""),
        JsValue::String(text) => text.clone(),
        other => other.to_js_string().into(),
    };
    let trimmed = text.trim();
    let text = if trimmed.len() == text.len() { text } else { trimmed.into() };
    let name = css_prop_from_camel(key);
    if !text.is_empty() && !longhands::accepts(&name, &text) {
        return None;
    }
    let text = longhands::with_leading_zeros(&name, &text).map_or(text, JsStr::from);
    emit(style, &name, &text, false);
    Some(JsValue::String(text))
}

/// Pass a declaration on to the document and note what it does to others.
fn emit(style: &mut JsObject, name: &str, text: &str, important: bool) {
    // Observers hear of real changes only.
    let changed = match style.properties.get(&*camel_case(name)) {
        Some(Property { value: JsValue::String(known), .. }) => known.as_str() != text,
        _ => !text.is_empty(),
    };
    follow(style, name, text);
    let mut text = String::from(text);
    if important && !text.is_empty() {
        text.push_str(" !important");
    }
    if style.properties.contains_key(inline_style::RULE_TEXT) {
        return inline_style::declare_in_rule(style, name, &text);
    }
    declare(style.set_hook_data as usize as i64, name, text, changed);
}

/// Keep the texts of a shorthand and of its parts consistent.
pub(super) fn follow(style: &mut JsObject, name: &str, text: &str) {
    let put = |style: &mut JsObject, name: &str, text: JsStr| {
        let key = camel_case(name);
        if let Some(known) = style.properties.get_mut(&key) {
            known.value = JsValue::String(text);
        } else if !text.is_empty() {
            write(style, key, text);
        }
    };
    if longhands::is_shorthand(name) {
        let parts: Vec<_> = style.properties.iter()
            .filter(|(key, property)| matches!(&property.value, JsValue::String(text) if !text.is_empty()) && !key.starts_with('_'))
            .map(|(key, _)| css_prop_from_camel(key))
            .filter(|part| longhands::covers(name, part)).collect();
        for part in parts {
            put(style, &part, "".into());
        }
        if let Some(sides) = longhands::sides(name, text) {
            for (side, text) in sides {
                put(style, side, text.into());
            }
        }
    } else if let Some((shorthand, sides)) = longhands::box_around(name) {
        // Usually nobody has asked for the shorthand.
        let known = matches!(style.properties.get(&*camel_case(shorthand)), Some(Property { value: JsValue::String(text), .. }) if !text.is_empty());
        if known {
            let text = |side: &&str| if *side == name { text.into() } else {
                match style.properties.get(&*camel_case(side)) {
                    Some(Property { value: JsValue::String(text), .. }) => text.clone(),
                    _ => "".into(),
                }
            };
            let texts: [JsStr; 4] = [text(&sides[0]), text(&sides[1]), text(&sides[2]), text(&sides[3])];
            let joined = if texts.iter().any(|text| text.is_empty()) {
                String::new()
            } else {
                longhands::joined([&texts[0], &texts[1], &texts[2], &texts[3]])
            };
            put(style, shorthand, joined.into());
        }
    }
}

/// setProperty(name, value, priority)
pub(super) fn style_set_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !check_style_receiver(vm, true) {
        return JsValue::Undefined;
    }
    let name = css_prop_from_camel(&arg_string(vm, args, 0));
    let value = match args.get(1) {
        Some(JsValue::Null) => String::new(),
        _ => arg_string(vm, args, 1),
    };
    let priority = match args.get(2) {
        None | Some(JsValue::Undefined | JsValue::Null) => String::new(),
        _ => arg_string(vm, args, 2),
    };
    let value = value.trim();
    let important = priority.eq_ignore_ascii_case("important");
    if !priority.is_empty() && !important || !value.is_empty() && !longhands::accepts(&name, value) {
        return JsValue::Undefined;
    }
    let full = longhands::with_leading_zeros(&name, value);
    if let JsValue::Object(style) = &vm.current_this {
        store(&mut style.borrow_mut(), &name, full.as_deref().unwrap_or(value), important);
    }
    JsValue::Undefined
}

fn store(style: &mut JsObject, name: &str, value: &str, important: bool) {
    emit(style, name, value, important);
    write(style, camel_case(name), value.into());
}

/// Store a text without announcing it.
fn write(style: &mut JsObject, key: String, text: JsStr) {
    let hook = style.set_hook.take();
    style.set(key, JsValue::String(text));
    style.set_hook = hook;
}

/// removeProperty(name) gives the old value.
pub(super) fn style_remove_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !check_style_receiver(vm, true) {
        return JsValue::Undefined;
    }
    let name = css_prop_from_camel(&arg_string(vm, args, 0));
    let old = style_get_property_value(vm, args);
    if let JsValue::Object(style) = &vm.current_this {
        store(&mut style.borrow_mut(), &name, "", false);
    }
    old
}

/// getPropertyPriority(name)
pub(super) fn style_get_priority(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = css_prop_from_camel(&arg_string(vm, args, 0));
    let inline = matches!(&vm.current_this, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("CSSStyleDeclaration"));
    if !inline {
        return empty();
    }
    let JsValue::String(css) = inline_style::source(vm) else { return empty() };
    let mut important = false;
    crate::css::visit_declarations(&css, |declared, value| {
        if declared.eq_ignore_ascii_case(&name) || longhands::covers(declared, &name) {
            important = crate::css::strip_important(value).1;
        }
    });
    JsValue::String(if important { "important" } else { "" }.into())
}

/// Note the declaration for the next commit.
fn declare(node_id: i64, name: &str, mut text: String, changed: bool) {
    // A negative ID identifies a dynamically created node even after insertion.
    // Only an explicit animation can supply a replacement for authored CSS.
    if let Some(value) = super::super::motion_final_style_value(node_id, name) {
        if name == "opacity" && text == "0" || name == "transform" && text.starts_with("translate") {
            text = value;
        }
    }
    #[cfg(feature = "host")]
    if libjs::debug_flag!("SURF_DEBUG_STYLE_WRITES") && (name == "opacity" || name == "transform") {
        eprintln!("[js-dom-debug] style write nid={node_id} {name}={text}");
    }
    let Some(target) = super::super::hook_target() else { return };
    if changed {
        let bridge = unsafe { &*target };
        let observers = bridge.observers.clone();
        observers.borrow_mut().write(node_id, "style", || super::super::attribute_in(bridge, node_id, "style"));
    }
    // A virtual element can be styled before its first commit. Keep its
    // attribute and the eventual real node in sync across frames.
    if node_id < 0 {
        let vnodes = unsafe { &mut (*target).virtual_nodes };
        if let Some(vn) = vnodes.find_mut(node_id) {
            if let Some(attr) = vn.attrs.iter_mut().find(|(k, _)| k == "style") {
                attr.1 = crate::css::update_inline_style(&attr.1, name, &text);
            } else if !text.is_empty() {
                vn.attrs.push((String::from("style"), crate::css::update_inline_style("", name, &text)));
            }
        }
    }
    unsafe { &mut (*target).mutations }.push(DomMutation::SetStyleProperty { node_id, property: name.into(), value: text });
}

#[test]
fn shorthands_and_wrong_values() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html_no_js("<body><p id=x>A</p></body>");
    page.execute_js(&[String::from(r#"
        const style = document.getElementById("x").style, log = [];
        const note = () => log.push(style.cssText);
        style.marginLeft = "10px"; style.marginTop = "5px"; style.margin = null; note();
        style.margin = "1px 2px"; log.push(style.marginLeft, style.marginTop);
        style.marginLeft = "9px"; log.push(style.margin);
        style.marginLeft = ""; note(); log.push(style.margin === "");
        style.cssText = "";
        style.marginLeft = 10; style.width = "NaNpx"; style.display = "blok"; note();
        style.color = "red"; style.color = "redd"; note();
        style.setProperty("color", "blue", "important"); note();
        log.push(style.getPropertyPriority("color"), style.color, style.removeProperty("color")); note();
        style.background = "red"; style.backgroundColor = "blue"; style.background = ""; note();
        style.zIndex = 3; log.push(typeof style.zIndex);
        console.log(log.join("|"));
    "#)]);
    assert_eq!(
        page.js_console().join(" "),
        "|2px|1px|1px 2px 1px 9px|margin-top: 1px; margin-right: 2px; margin-bottom: 1px;|true||color: red;|\
         color: blue !important;|important|blue|blue|||string"
    );
}

/// The questions of jQuery 1.x. A wrong answer sends it down the paths for old
/// versions of Internet Explorer, where `attr()` found nothing.
#[test]
fn old_libraries_recognise_a_current_browser() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<p></p>");
    page.execute_js(&[String::from(r#"
        const div = document.createElement("div"), log = [];
        div.setAttribute("className", "t"); log.push(div.className === "", div.getAttribute("classname"));
        div.setAttribute("title", ""); const attr = div.getAttributeNode("title");
        log.push(attr.specified, attr.value === "", new Attr().specified !== false);
        div.innerHTML = "<input type=checkbox><input type=radio value=''><input type=checkbox value=7><input>";
        log.push([...div.children].map(i => i.value).join());
        const box = document.createElement("input"); box.type = "radio"; log.push(box.value);
        box.value = "x"; log.push(box.value, box.getAttribute("value"));
        console.log(log.join("|"));
    "#)]);
    assert_eq!(page.js_console().join(" "), "true|t|true|true|true|on,,7,|on|x|x");
}

#[test]
fn numbers_have_a_digit_in_front_of_the_point() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<p id=x style='opacity:.5'></p>");
    // jQuery decides by such an answer whether a browser knows opacity.
    page.execute_js(&[String::from(r#"
        const style = document.getElementById("x").style, log = [style.opacity, style.cssText];
        style.cssText = "top:1px;float:left;opacity:.55"; log.push(style.opacity);
        style.opacity = ".25"; log.push(style.opacity);
        style.setProperty("margin-left", "-.5em"); log.push(style.marginLeft);
        style.transform = "scale(.5,1.5)"; log.push(style.transform);
        style.setProperty("--a", ".5"); log.push(style.getPropertyValue("--a"));
        style.fontFamily = "'a .5'"; log.push(style.fontFamily.includes(" .5"));
        console.log(log.join("|"));
    "#)]);
    assert_eq!(page.js_console().join(" "), "0.5|opacity: 0.5;|0.55|0.25|-0.5em|scale(0.5,1.5)|.5|true");
}
