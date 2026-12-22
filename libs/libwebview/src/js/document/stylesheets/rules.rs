//! Inline CSSOM. Preserve the style element's text nodes and keep edited
//! rules on its sheet until the owner text is replaced.
use super::{element, get_bridge, native_fn, JsValue, Property, Vm};
use crate::js::{DomMutation, JsRuntime};
use alloc::string::String;

pub(super) fn install(sheet: &mut libjs::value::JsObject) {
    sheet.set_hidden("insertRule".into(), native_fn("insertRule", insert));
    sheet.set_hidden("deleteRule".into(), native_fn("deleteRule", delete));
    sheet.properties.insert(
        "cssRules".into(),
        Property::accessor(Some(native_fn("get cssRules", |vm, _| list(vm))), None),
    );
}

fn fail(vm: &mut Vm, name: &str) -> JsValue {
    let err = vm.make_type_error(name);
    err.set_property("name".into(), JsValue::String(name.into()));
    vm.throw_native(err);
    JsValue::Undefined
}

fn rule(text: &str) -> JsValue {
    let value = JsValue::new_object();
    let JsValue::Object(object) = &value else { return value };
    let mut object = object.borrow_mut();
    let mut put = |name: &str, value: JsValue| {
        object.properties.insert(name.into(), Property::readonly(value));
    };
    let string = |text: &str| JsValue::String(text.into());
    put("cssText", string(text));
    put("parentRule", JsValue::Null);
    let (prelude, body) = text.split_once('{').unwrap_or((text, ""));
    let (prelude, body) = (prelude.trim(), body.trim_end().strip_suffix('}').unwrap_or(body));
    let keyword = prelude.strip_prefix('@').map(|rest| {
        rest.split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next().unwrap_or("")
    });
    let kind = match keyword {
        None => 1,
        Some("import") => 3,
        Some("media") => 4,
        Some("font-face") => 5,
        Some("page") => 6,
        Some("keyframes" | "-webkit-keyframes") => 7,
        Some("namespace") => 10,
        Some("supports") => 12,
        Some(_) => 0,
    };
    put("type", JsValue::Number(kind as f64));
    let rest = keyword.map_or("", |name| prelude[1 + name.len()..].trim());
    match kind {
        1 => {
            put("selectorText", string(prelude));
            put("style", declarations(body));
        }
        5 => put("style", declarations(body)),
        7 => put("name", string(rest)),
        3 => put("href", string(rest.trim_start_matches("url(").trim_matches(['"', '\'', ')', ';', ' ']))),
        _ => {}
    }
    if matches!(kind, 0 | 4 | 12) && keyword.is_some() {
        put("conditionText", string(rest));
        let rules = crate::css::cssom_rules(body, false).unwrap_or_default();
        put("cssRules", JsValue::new_array(rules.into_iter().map(rule).collect()));
        if kind == 4 {
            let media = JsValue::new_object();
            media.set_property("mediaText".into(), string(rest));
            put("media", media);
        }
    }
    drop(object);
    value
}

/// The declarations of a rule for reading, by CSS and by script name.
fn declarations(body: &str) -> JsValue {
    let style = JsValue::new_object();
    let mut names = alloc::vec::Vec::new();
    let mut depth = 0;
    let parts = body.split(|c| {
        depth += (c == '(') as i32 - (c == ')') as i32;
        c == ';' && depth <= 0
    });
    for (name, value) in parts.filter_map(|part| part.split_once(':')) {
        let name = name.trim();
        let important = value.trim_end().ends_with("!important");
        let value = value.trim().trim_end_matches("!important").trim_end();
        let mut script = String::new();
        let mut upper = false;
        for c in name.trim_start_matches('-').chars() {
            if c == '-' {
                upper = true;
            } else {
                script.push(if upper { c.to_ascii_uppercase() } else { c });
                upper = false;
            }
        }
        let value = JsValue::String(value.into());
        if !name.starts_with("--") {
            style.set_property(script, value.clone());
        }
        style.set_hidden_property(name.into(), value);
        if important {
            style.set_hidden_property(alloc::format!("\0!{name}"), JsValue::Bool(true));
        }
        names.push(JsValue::String(name.into()));
    }
    style.set_hidden_property("cssText".into(), JsValue::String(body.trim().into()));
    style.set_hidden_property("length".into(), JsValue::Number(names.len() as f64));
    for (i, name) in names.into_iter().enumerate() {
        style.set_hidden_property(alloc::format!("{i}"), name);
    }
    style.set_hidden_property("getPropertyValue".into(), native_fn("getPropertyValue", |vm, args| {
        match vm.current_this.get_property(&args.first().map(JsValue::to_js_string).unwrap_or_default()) {
            value @ JsValue::String(_) => value,
            _ => JsValue::String("".into()),
        }
    }));
    style.set_hidden_property("getPropertyPriority".into(), native_fn("getPropertyPriority", |vm, args| {
        let name = args.first().map(JsValue::to_js_string).unwrap_or_default();
        let set = vm.current_this.get_property(&alloc::format!("\0!{name}")).to_boolean();
        JsValue::String(if set { "important" } else { "" }.into())
    }));
    style
}

fn item(vm: &mut Vm, index: usize) -> JsValue {
    match vm.current_this.get_property("\0items") {
        JsValue::Array(a) => a.borrow().get(index),
        _ => JsValue::Undefined,
    }
}

fn list(vm: &mut Vm) -> JsValue {
    let sheet = vm.current_this.clone();
    let id = sheet.get_property("\0ownerId").to_number() as i64;
    // The applied snapshot has no verified origin-clean flag for linked sheets.
    if !super::super::super::read_tag_name(vm, id).eq_ignore_ascii_case("style") {
        return fail(vm, "SecurityError");
    }
    let owner = element::make_element(vm, id);
    let source = element::live_descendant_text(vm, &owner);
    if let JsValue::String(old) = sheet.get_property("\0source") {
        if old == source {
            return sheet.get_property("\0rules");
        }
    }
    sheet.set_hidden_property("\0edited".into(), JsValue::Bool(false));
    let items = crate::css::cssom_rules(&source, false)
        .unwrap_or_default()
        .into_iter()
        .map(rule)
        .collect();
    let result = JsValue::new_object();
    if let JsValue::Object(o) = &result {
        let mut o = o.borrow_mut();
        o.internal_tag = Some("CSSRuleList".into());
        o.set_hidden("\0items".into(), JsValue::new_array(items));
        o.properties.insert(
            "length".into(),
            Property::accessor(
                Some(native_fn("get length", |vm, _| {
                    vm.current_this
                        .get_property("\0items")
                        .get_property("length")
                })),
                None,
            ),
        );
        o.set_hidden(
            "\0index".into(),
            native_fn("get index", |vm, _| {
                let Ok(i) = vm.current_property_name.parse() else {
                    return JsValue::Undefined;
                };
                item(vm, i)
            }),
        );
        o.set_hidden(
            "item".into(),
            native_fn("item", |vm, args| {
                let v = item(vm, index(args.first()));
                if v.is_undefined() {
                    JsValue::Null
                } else {
                    v
                }
            }),
        );
    }
    sheet.set_hidden_property("\0source".into(), JsValue::String(source.into()));
    sheet.set_hidden_property("\0rules".into(), result.clone());
    result
}

fn index(value: Option<&JsValue>) -> usize {
    value.map_or(0, |v| v.to_number() as i64 as u32 as usize)
}

fn insert(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let JsValue::Array(a) = list(vm).get_property("\0items") else {
        return JsValue::Undefined;
    };
    let Some(value) = args.first() else {
        return fail(vm, "TypeError");
    };
    let text = value.to_js_string();
    let Some(rules) = crate::css::cssom_rules(&text, true) else {
        return fail(vm, "SyntaxError");
    };
    let [single] = rules.as_slice() else {
        return fail(vm, "SyntaxError");
    };
    let pos = index(args.get(1));
    if pos > a.borrow().len() {
        return fail(vm, "IndexSizeError");
    }
    a.borrow_mut().insert_and_shift(pos, rule(single));
    changed(vm);
    JsValue::Number(pos as f64)
}

fn delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let JsValue::Array(a) = list(vm).get_property("\0items") else {
        return JsValue::Undefined;
    };
    if args.is_empty() {
        return fail(vm, "TypeError");
    }
    let pos = index(args.first());
    if pos >= a.borrow().len() {
        return fail(vm, "IndexSizeError");
    }
    a.borrow_mut().remove_and_shift(pos);
    changed(vm);
    JsValue::Undefined
}

fn changed(vm: &mut Vm) {
    vm.current_this
        .set_hidden_property("\0edited".into(), JsValue::Bool(true));
    if let Some(b) = get_bridge(vm) {
        if !matches!(b.mutations.last(), Some(DomMutation::StyleSheetChanged)) {
            b.mutations.push(DomMutation::StyleSheetChanged);
        }
    }
}

impl JsRuntime {
    pub(crate) fn apply_sheet_edits(&self, id: usize, text: &mut String) {
        let Some(owner) = self.element_wrappers.get(&(id as i64)) else {
            return;
        };
        let sheet = owner.get_property("\0sheet");
        let JsValue::String(source) = sheet.get_property("\0source") else {
            return;
        };
        if source != *text {
            sheet.set_hidden_property("\0source".into(), JsValue::Undefined);
            return;
        }
        if !sheet.get_property("\0edited").to_boolean() {
            return;
        }
        let JsValue::Array(items) = sheet.get_property("\0rules").get_property("\0items") else {
            return;
        };
        text.clear();
        for (_, value) in items.borrow().iter_entries() {
            if let JsValue::String(css) = value.get_property("cssText") {
                text.push_str(&css);
                text.push('\n');
            }
        }
    }
}

#[test]
fn edits_keep_style_text_and_update_the_cascade() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js(
        "<head><style>#x{width:30px}</style></head><body><div id=x>abc</div></body>",
    );
    page.execute_js(&[String::from(
        r##"
        const sheet = document.querySelector("style").sheet;
        const log = [sheet.cssRules.length];
        const list = sheet.cssRules;
        log.push(sheet.insertRule("#x { width: 42px }", 1));
        log.push(sheet.insertRule("#x { width: 22px }"));
        log.push(list.length, sheet.ownerNode.textContent, list.item(3) === null);
        for (const rule of ["a{} b{}", "bad"]) {
            try { sheet.insertRule(rule); } catch (e) {log.push(e.name)}
        }
        try {sheet.insertRule("a{}",9)} catch (e) {log.push(e.name)}
        console.log(log.join("|"));
    "##,
    )]);
    let out = page.js_console().join(" ");
    assert!(
        out.contains("1|1|0|3|#x{width:30px}|true|SyntaxError|SyntaxError|IndexSizeError"),
        "{out}"
    );
    let dom = page.dom().unwrap();
    let id = (0..dom.nodes.len())
        .find(|&n| dom.attr(n, "id") == Some("x"))
        .unwrap();
    assert_eq!(page.node_bounds(id).unwrap().2, 42);
    page.execute_js(&[String::from("document.styleSheets[0].deleteRule(2)")]);
    assert_eq!(page.node_bounds(id).unwrap().2, 30);
}

#[test]
fn dynamic_sheet_handles_nested_text_and_replacement() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head></head><body><div id=x>abc</div></body>");
    page.execute_js(&[String::from(
        r##"
        const added = document.createElement('style');
        document.head.appendChild(added);
        const rules = added.sheet;
        rules.insertRule('@media all { .other { content:"}" } }');
        rules.insertRule('#x { width: 66px }', rules.cssRules.length);
        console.log(rules.cssRules[1].cssText);
    "##,
    )]);
    let dom = page.dom().unwrap();
    let id = (0..dom.nodes.len())
        .find(|&n| dom.attr(n, "id") == Some("x"))
        .unwrap();
    assert!(
        page.js_console().join(" ").contains("#x { width: 66px }"),
        "{:?}",
        page.js_console()
    );
    assert_eq!(page.node_bounds(id).unwrap().2, 66);
    page.execute_js(&[String::from(
        "document.querySelector('style').textContent = '#x { width: 77px }'",
    )]);
    assert_eq!(page.node_bounds(id).unwrap().2, 77);
}
