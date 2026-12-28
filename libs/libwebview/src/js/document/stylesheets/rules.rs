//! Inline CSSOM. Preserve the style element's text nodes and keep edited
//! rules on its sheet until the owner text is replaced.
use super::{element, get_bridge, native_fn, JsValue, Property, Vm};
use crate::js::lists;
use crate::js::{DomMutation, JsRuntime};
use alloc::string::String;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(super) fn install(sheet: &mut libjs::value::JsObject) {
    sheet.set_hidden("insertRule".into(), native_fn("insertRule", insert));
    sheet.set_hidden("deleteRule".into(), native_fn("deleteRule", delete));
    // The older names, https://drafts.csswg.org/cssom/#legacy-css-style-sheet-members
    sheet.set_hidden("addRule".into(), native_fn("addRule", add));
    sheet.set_hidden("removeRule".into(), native_fn("removeRule", |vm, args| {
        delete(vm, &[args.first().cloned().unwrap_or(JsValue::Number(0.0))])
    }));
    sheet.properties.insert(
        "rules".into(),
        Property::accessor(Some(native_fn("get rules", |vm, _| list(vm))), None),
    );
    sheet.properties.insert(
        "cssRules".into(),
        Property::accessor(Some(native_fn("get cssRules", |vm, _| list(vm))), None),
    );
}

/// Text of a sheet made with `new CSSStyleSheet()`. It has no owner element.
const TEXT: &str = "__sheetText";
/// The sheets a script assigned to `document.adoptedStyleSheets`.
const ADOPTED: &str = "\0adopted";

/// `new CSSStyleSheet()` (CSSOM, 6.2.1).
pub(in crate::js) fn construct(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let sheet = vm.current_this.clone();
    sheet.set_hidden_property(TEXT.into(), JsValue::String("".into()));
    sheet
}

pub(in crate::js) fn populate_prototype(proto: &JsValue) {
    if let JsValue::Object(object) = proto {
        let mut object = object.borrow_mut();
        install(&mut object);
        object.set_hidden("replaceSync".into(), native_fn("replaceSync", |vm, args| {
            replace(vm, args);
            JsValue::Undefined
        }));
        object.set_hidden("replace".into(), native_fn("replace", |vm, args| {
            replace(vm, args);
            let sheet = vm.current_this.clone();
            libjs::vm::native_promise::promise_resolve(vm, &[sheet])
        }));
    }
}

/// Imports are not allowed here and are dropped.
fn replace(vm: &mut Vm, args: &[JsValue]) {
    let text = args.first().map(JsValue::to_js_string).unwrap_or_default();
    let rules = crate::css::cssom_rules(&text, false).unwrap_or_default();
    let mut kept = String::new();
    for rule in rules.iter().filter(|rule| !rule.trim_start().starts_with("@import")) {
        kept.push_str(rule);
        kept.push('\n');
    }
    vm.current_this.set_hidden_property(TEXT.into(), JsValue::String(kept.into()));
    announce(vm);
}

/// Scripts also change the list in place, so reading it may lead to a change.
pub(in crate::js) fn adopted_sheets_property() -> Property {
    Property::accessor(
        Some(native_fn("get adoptedStyleSheets", |vm, _| {
            let document = vm.current_this.clone();
            if !matches!(document.get_property(ADOPTED), JsValue::Array(_)) {
                document.set_hidden_property(ADOPTED.into(), JsValue::new_array(Default::default()));
            }
            announce(vm);
            document.get_property(ADOPTED)
        })),
        Some(native_fn("set adoptedStyleSheets", |vm, args| {
            let sheets = match args.first() {
                Some(JsValue::Array(sheets)) => sheets.borrow().values_vec(),
                _ => return fail(vm, "TypeError"),
            };
            if sheets.iter().any(|sheet| !matches!(sheet.get_property(TEXT), JsValue::String(_))) {
                return fail(vm, "NotAllowedError");
            }
            vm.current_this.set_hidden_property(ADOPTED.into(), JsValue::new_array(sheets));
            announce(vm);
            JsValue::Undefined
        })),
    )
}

/// The rules of `CSS.registerProperty()`, kept as text on the document.
const REGISTERED: &str = "\0registered";

/// `CSS.registerProperty()` (CSS Properties and Values API 1, section 3).
pub(in crate::js) fn register_property(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let definition = args.first().cloned().unwrap_or(JsValue::Undefined);
    let text = |key: &str| match definition.get_property(key) {
        JsValue::Undefined => None,
        value => Some(value.to_js_string()),
    };
    let (Some(name), inherits @ JsValue::Bool(_)) = (text("name"), definition.get_property("inherits")) else {
        return fail(vm, "TypeError");
    };
    let syntax = text("syntax").unwrap_or_else(|| String::from("*"));
    let initial = text("initialValue");
    if crate::css::registered_property(&name, &syntax, inherits.to_boolean(), initial.clone()).is_none() {
        return fail_with(vm, "SyntaxError", "The custom property definition is not valid");
    }
    let document = vm.get_global("document");
    let mut rules = match document.get_property(REGISTERED) {
        JsValue::String(rules) => String::from(&*rules),
        _ => String::new(),
    };
    let start = alloc::format!("@property {name}{{");
    if rules.contains(&start) {
        return fail_with(vm, "InvalidModificationError", "The custom property is already registered");
    }
    rules.push_str(&start);
    rules.push_str(&alloc::format!("syntax:\"{syntax}\";inherits:{};", inherits.to_boolean()));
    if let Some(initial) = initial {
        rules.push_str(&alloc::format!("initial-value:{initial}"));
    }
    rules.push_str("}\n");
    document.set_hidden_property(REGISTERED.into(), JsValue::String(rules.into()));
    announce(vm);
    JsValue::Undefined
}

fn fail_with(vm: &mut Vm, name: &str, message: &str) -> JsValue {
    crate::js::window::exception::throw(vm, name, message)
}

fn fail(vm: &mut Vm, name: &str) -> JsValue {
    if name == "TypeError" {
        vm.throw_native(vm.make_type_error("The argument has the wrong type"));
        return JsValue::Undefined;
    }
    fail_with(vm, name, name)
}

/// What stands before the rules of a group, as in `@media print`.
const PRELUDE: &str = "\0prelude";
/// The group was edited itself, which its sheet does not know.
const EDITED_GROUP: &str = "\0editedGroup";
/// Only then the groups of a sheet are worth a look.
static GROUPS_EDITED: AtomicBool = AtomicBool::new(false);

/// A step of `@keyframes`.
fn keyframe(text: &str) -> JsValue {
    let (key, body) = text.split_once('{').unwrap_or((text, ""));
    let value = JsValue::new_object();
    if let JsValue::Object(object) = &value {
        let mut object = object.borrow_mut();
        let mut put = |name: &str, value: JsValue| {
            object.properties.insert(name.into(), Property::readonly(value));
        };
        put("cssText", JsValue::String(text.into()));
        put("parentRule", JsValue::Null);
        put("type", JsValue::Number(8.0));
        put("keyText", JsValue::String(match key.trim() {
            "from" => "0%",
            "to" => "100%",
            key => key,
        }.into()));
        put("style", declarations(body.trim_end().strip_suffix('}').unwrap_or(body)));
    }
    value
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
    let groups = matches!(kind, 4 | 12) || matches!(keyword, Some("layer" | "container" | "scope" | "starting-style"));
    if kind == 7 || groups && text.contains('{') {
        let rules = crate::css::cssom_rules(body, false).unwrap_or_default();
        let make = if kind == 7 { keyframe } else { rule };
        put("cssRules", rule_list(rules.iter().map(|text| make(text)).collect()));
        if kind != 7 {
            put("conditionText", string(rest));
            object.set_hidden(PRELUDE.into(), string(prelude));
            object.set_hidden("insertRule".into(), native_fn("insertRule", insert));
            object.set_hidden("deleteRule".into(), native_fn("deleteRule", delete));
            object.properties.insert("cssText".into(), Property::accessor(
                Some(native_fn("get cssText", |vm, _| JsValue::String(text_of_rule(&vm.current_this).into()))), None,
            ));
        }
        if kind == 4 {
            object.properties.insert("media".into(), Property::readonly(media_list(rest)));
        }
    }
    drop(object);
    value
}

/// The single queries of a MediaList (CSSOM, 4.4).
pub(super) fn media_list(text: &str) -> JsValue {
    let list = JsValue::new_object();
    let JsValue::Object(object) = &list else { return list };
    let mut media = object.borrow_mut();
    media.internal_tag = Some("MediaList".into());
    media.set("mediaText".into(), JsValue::String(text.into()));
    lists::iterate_by_index(&mut media, "MediaList");
    let queries = text.split(',').map(str::trim).filter(|query| !query.is_empty());
    let mut count = 0;
    for query in queries {
        media.set_hidden(alloc::format!("{count}"), JsValue::String(query.into()));
        count += 1;
    }
    media.set_hidden("length".into(), JsValue::Number(count as f64));
    media.set_hidden("item".into(), native_fn("item", |vm, args| {
        match vm.current_this.get_property(&alloc::format!("{}", index(args.first()))) {
            query @ JsValue::String(_) => query,
            _ => JsValue::Null,
        }
    }));
    drop(media);
    list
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
    if let JsValue::Object(object) = &style {
        lists::iterate_by_index(&mut object.borrow_mut(), "CSSStyleDeclaration");
    }
    style.set_hidden_property("item".into(), native_fn("item", |vm, args| {
        match vm.current_this.get_property(&alloc::format!("{}", index(args.first()))) {
            name @ JsValue::String(_) => name,
            _ => JsValue::String("".into()),
        }
    }));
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
    if let JsValue::String(_) = sheet.get_property(PRELUDE) {
        return sheet.get_property("cssRules");
    }
    let source = if let JsValue::String(text) = sheet.get_property(TEXT) {
        String::from(&*text)
    } else {
        let id = sheet.get_property("\0ownerId").to_number() as i64;
        if !super::super::super::read_tag_name(vm, id).eq_ignore_ascii_case("style") {
            let id = get_bridge(vm).and_then(|b| b.resolve_node_id(id)).map_or(id, |n| n as i64);
            // Only loaded sheets of the same origin or with CORS have a text.
            let Some(text) = get_bridge(vm).and_then(|b| b.measurement.sheet_text(id)) else {
                return fail(vm, "SecurityError");
            };
            if matches!(sheet.get_property("\0source"), JsValue::String(old) if *old == *text) {
                return sheet.get_property("\0rules");
            }
            return parse(&sheet, String::from(&*text));
        }
        let owner = element::make_element(vm, id);
        element::live_descendant_text(vm, &owner)
    };
    if let JsValue::String(old) = sheet.get_property("\0source") {
        if old == source {
            return sheet.get_property("\0rules");
        }
    }
    parse(&sheet, source)
}

/// Make the rules of a sheet from its text.
fn parse(sheet: &JsValue, source: String) -> JsValue {
    sheet.set_hidden_property("\0edited".into(), JsValue::Bool(false));
    let items = crate::css::cssom_rules(&source, false)
        .unwrap_or_default()
        .into_iter()
        .map(rule)
        .collect();
    let result = rule_list(items);
    sheet.set_hidden_property("\0source".into(), JsValue::String(source.into()));
    sheet.set_hidden_property("\0rules".into(), result.clone());
    result
}

fn rule_list(items: alloc::vec::Vec<JsValue>) -> JsValue {
    let result = JsValue::new_object();
    if let JsValue::Object(o) = &result {
        let mut o = o.borrow_mut();
        o.internal_tag = Some("CSSRuleList".into());
        lists::iterate_by_index(&mut o, "CSSRuleList");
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

/// `addRule(selector, declarations, index)`.
fn add(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let part = |at: usize| args.get(at).map_or_else(|| String::from("undefined"), JsValue::to_js_string);
    let text = alloc::format!("{} {{ {} }}", part(0), part(1));
    let place = match args.get(2) {
        Some(place) if !place.is_undefined() => place.clone(),
        _ => list(vm).get_property("length"),
    };
    insert(vm, &[JsValue::String(text.into()), place]);
    JsValue::Number(-1.0)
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

fn text_of(items: &JsValue) -> String {
    let mut text = String::new();
    let JsValue::Array(items) = items else { return text };
    for (_, value) in items.borrow().iter_entries() {
        text.push_str(&text_of_rule(&value));
        text.push('\n');
    }
    text
}

fn text_of_rule(rule: &JsValue) -> String {
    if let JsValue::String(prelude) = rule.get_property(PRELUDE) {
        let inside = text_of(&rule.get_property("cssRules").get_property("\0items"));
        return alloc::format!("{prelude} {{\n{inside}}}");
    }
    match rule.get_property("cssText") {
        JsValue::String(text) => String::from(&*text),
        _ => String::new(),
    }
}

/// Whether a script changed the rules within a group of this list.
fn group_edited(items: &JsValue) -> bool {
    let JsValue::Array(items) = items else { return false };
    items.borrow().iter_entries().any(|(_, rule)| {
        matches!(rule.get_property(PRELUDE), JsValue::String(_))
            && (rule.get_property(EDITED_GROUP).to_boolean()
                || group_edited(&rule.get_property("cssRules").get_property("\0items")))
    })
}

/// Whether the rules of the sheet differ from its text.
fn edited(sheet: &JsValue) -> bool {
    sheet.get_property("\0edited").to_boolean()
        || GROUPS_EDITED.load(Relaxed) && group_edited(&sheet.get_property("\0rules").get_property("\0items"))
}

fn changed(vm: &mut Vm) {
    let sheet = vm.current_this.clone();
    if let JsValue::String(_) = sheet.get_property(PRELUDE) {
        sheet.set_hidden_property(EDITED_GROUP.into(), JsValue::Bool(true));
        GROUPS_EDITED.store(true, Relaxed);
        return announce(vm);
    }
    sheet.set_hidden_property("\0edited".into(), JsValue::Bool(true));
    if let JsValue::String(_) = sheet.get_property(TEXT) {
        let text = JsValue::String(text_of(&sheet.get_property("\0rules").get_property("\0items")).into());
        sheet.set_hidden_property(TEXT.into(), text.clone());
        sheet.set_hidden_property("\0source".into(), text);
    }
    announce(vm);
}

fn announce(vm: &mut Vm) {
    let document = vm.get_global("document");
    if let Some(b) = get_bridge(vm) {
        b.forced.document = Some(document);
        // A layout for the script may have seen the last change already.
        if b.forced.applied >= b.mutations.len() || !matches!(b.mutations.last(), Some(DomMutation::StyleSheetChanged)) {
            b.mutations.push(DomMutation::StyleSheetChanged);
        }
    }
}

impl JsRuntime {
    /// Whether a script has asked for the sheet of this element.
    pub(crate) fn has_script_sheet(&self, id: usize) -> bool {
        self.element_wrappers.get(&(id as i64)).is_some_and(|owner| owner.get_property("\0sheet").is_object())
    }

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
        if !edited(&sheet) {
            return;
        }
        *text = text_of(&sheet.get_property("\0rules").get_property("\0items"));
    }

    /// What scripts made of a linked sheet, None within if it is unchanged.
    /// Nothing if no script has read this text.
    pub(crate) fn linked_sheet_edits(&self, id: usize, text: &str) -> Option<Option<String>> {
        let sheet = self.element_wrappers.get(&(id as i64))?.get_property("\0sheet");
        if !matches!(sheet.get_property("\0source"), JsValue::String(source) if *source == *text) {
            return None;
        }
        Some(edited(&sheet).then(|| text_of(&sheet.get_property("\0rules").get_property("\0items"))))
    }

    /// Adopted sheets in cascade order: the shadow root, or None for the
    /// document, and the text. `roots` are all shadow roots.
    pub(crate) fn adopted_sheets(&mut self, roots: alloc::vec::Vec<usize>) -> alloc::vec::Vec<(Option<usize>, String)> {
        let mut found = alloc::vec::Vec::new();
        let mut add = |tree: Option<usize>, owner: &JsValue| {
            let JsValue::Array(sheets) = owner.get_property(ADOPTED) else { return };
            for sheet in sheets.borrow().values_vec() {
                if let (JsValue::String(text), false) = (sheet.get_property(TEXT), sheet.get_property("disabled").to_boolean()) {
                    let changed = GROUPS_EDITED.load(Relaxed)
                        && matches!(sheet.get_property("\0source"), JsValue::String(source) if *source == *text)
                        && edited(&sheet);
                    let text = if changed {
                        text_of(&sheet.get_property("\0rules").get_property("\0items"))
                    } else {
                        String::from(&*text)
                    };
                    found.push((tree, text));
                }
            }
        };
        let document = self.sheet_document.clone().unwrap_or_else(|| self.engine.get_global("document"));
        add(None, &document);
        for id in roots {
            if let Some(root) = self.element_wrappers.get(&(id as i64)) {
                add(Some(id), root);
            }
        }
        if let JsValue::String(rules) = document.get_property(REGISTERED) {
            found.push((None, String::from(&*rules)));
        }
        found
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

#[test]
fn constructed_sheets_can_be_edited_and_adopted() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head><style>#x{width:30px}</style></head><body><div id=x>abc</div></body>");
    let width = |page: &mut crate::WebView, script: &str| {
        page.execute_js(&[String::from(script)]);
        let dom = page.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some("x")).unwrap();
        page.node_bounds(id).unwrap().2
    };
    assert_eq!(width(&mut page, "var s = new CSSStyleSheet(); s.insertRule('#x{width:41px}'); s.insertRule('p{}'); s.deleteRule(0)"), 30);
    assert_eq!(width(&mut page, "document.adoptedStyleSheets = [s]; console.log(s.cssRules.length, document.adoptedStyleSheets[0] === s)"), 41);
    assert_eq!(width(&mut page, "s.replaceSync('@import url(a.css); #x{width:52px}')"), 52);
    assert_eq!(width(&mut page, "var t = new CSSStyleSheet(); t.replace('#x{width:63px}').then(v => console.log(v === t)); document.adoptedStyleSheets.push(t)"), 63);
    assert_eq!(width(&mut page, "try { document.adoptedStyleSheets = [{}] } catch (e) { console.log(e.name) } document.adoptedStyleSheets = []"), 30);
    let out = page.js_console().join(" ");
    assert!(out.contains("1 true") && out.contains("NotAllowedError"), "{out}");
}

#[test]
fn shadow_roots_adopt_sheets_for_their_own_tree() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<body><b class=x>o</b><div id=host></div></body>");
    page.execute_js(&[String::from(r#"
        const sheet = new CSSStyleSheet(); sheet.replaceSync('.x{display:block;width:77px} :host{display:block;width:88px}');
        const root = document.getElementById('host').attachShadow({ mode: 'open' });
        root.innerHTML = '<style>.x{width:5px}</style><b class=x>i</b>'; root.adoptedStyleSheets = [sheet];
    "#)]);
    let dom = page.dom().unwrap();
    let ids: alloc::vec::Vec<usize> = (0..dom.nodes.len())
        .filter(|&n| dom.attr(n, "class") == Some("x") || dom.attr(n, "id") == Some("host")).collect();
    let widths: alloc::vec::Vec<i32> = ids.iter().map(|&id| page.node_bounds(id).map_or(-1, |b| b.2)).collect();
    assert!(widths[0] < 70 && widths[1..] == [88, 77], "{widths:?}");
}

// Components set their sheets and measure at once, long before the page does.
#[test]
fn layouts_for_scripts_know_adopted_and_edited_sheets() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html("<body><div id=host></div><p id=x>o</p></body>");
    page.execute_js(&[String::from(r#"
        const log = [], host = document.getElementById('host'), x = document.getElementById('x');
        const sheet = text => { const made = new CSSStyleSheet(); made.replaceSync(text); return made };
        const root = host.attachShadow({ mode: 'open' });
        root.innerHTML = '<b id=b><i>1</i><i>2</i></b>';
        const grid = root.getElementById('b'), columns = () => log.push(getComputedStyle(grid).gridTemplateColumns);
        columns();
        root.adoptedStyleSheets = [sheet('b{display:grid;width:300px;grid-template-columns:repeat(auto-fill,100px)}')];
        columns();
        document.adoptedStyleSheets = [sheet('p{width:123px}')]; log.push(x.offsetWidth);
        const style = document.head.appendChild(document.createElement('style'));
        style.sheet.insertRule('#x{width:77px}'); log.push(x.offsetWidth);
        setTimeout(() => { x.textContent = 'new'; grid.style.width = '200px'; columns(); log.push(x.offsetWidth); console.log(log.join('|')) });
    "#)]);
    for _ in 0..5 {
        page.tick(20);
    }
    let out = page.js_console().join(" ");
    assert!(out.contains("none|100px 100px 100px|123|77|100px 100px|77"), "{out}");
}

#[test]
fn style_elements_of_shadow_trees_have_sheets() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_no_js("<body><div id=h></div></body>");
    page.execute_js(&[String::from(r##"
        const root = document.getElementById('h').attachShadow({ mode: 'open' });
        const make = (parent, text) => { const s = document.createElement('style'); if (text) s.textContent = text; parent.append(s); return s; };
        const empty = make(root), full = make(root, 'b{} i{}'), loose = document.createElement('style');
        empty.sheet.insertRule('p { width: 42px }', 0);
        const p = document.createElement('p'); root.append(p);
        const below = document.createElement('div'); root.append(below);
        console.log(empty.sheet.cssRules.length, full.sheet.cssRules.length, loose.sheet, make(below).sheet !== null,
            p.offsetWidth, getComputedStyle(p).width, root.styleSheets.length, document.styleSheets.length);
        const host = document.createElement('div'), late = make(host.attachShadow({ mode: 'closed' }));
        const before = late.sheet; document.body.append(host); console.log(before, late.sheet !== null);
    "##)]);
    assert_eq!(page.js_console().join("|"), "1 2 null true 42 42px 3 0|null true");
}

#[test]
fn sheets_apply_in_the_order_of_their_elements() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_no_js("<head><title>x</title></head><body><p id=p>x</p></body>");
    page.execute_js(&[String::from(r##"
        const make = (parent, width) => { const s = document.createElement('style'); s.textContent = '#p { width: ' + width + 'px }'; parent.append(s); return s; };
        const p = document.getElementById('p'), below = make(document.body, 20);
        make(document.head, 10);
        console.log(p.offsetWidth);
        globalThis.below = below;
    "##)]);
    assert_eq!(page.js_console().join("|"), "20");
    page.relayout();
    let width = |page: &mut crate::WebView, script: &str| {
        page.execute_js(&[String::from(script)]);
        page.js_console().last().cloned().unwrap_or_default()
    };
    assert_eq!(width(&mut page, "console.log(p.offsetWidth)"), "20");
    assert_eq!(width(&mut page, "document.head.prepend(below); console.log(p.offsetWidth)"), "10");
    page.relayout();
    assert_eq!(width(&mut page, "console.log(p.offsetWidth)"), "10");
}

#[test]
fn array_methods_read_sheet_lists() {
    let mut page = crate::WebView::new_headless(400, 200);
    page.set_html_no_js("<style>a{} b{}</style><style id=s>i{}</style>");
    page.execute_js(&[String::from(r##"
        const sheets = document.styleSheets, rules = sheets[0].cssRules, own = document.getElementById('s').sheet;
        console.log([].indexOf.call(sheets, own), [].map.call(rules, r => r.selectorText).join(), 1 in rules, 2 in rules, '1' in sheets, -1 in sheets);
    "##)]);
    assert_eq!(page.js_console().join("|"), "1 a,b true false true false");
}

#[test]
fn linked_sheets_are_open_to_their_origin_and_with_cors() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_url("https://example.test/a/");
    page.set_html_no_js(
        r#"<head><link rel=stylesheet href="/own.css"><link rel=stylesheet href="https://cdn.test/x.css" crossorigin>
        <link rel=stylesheet href="https://cdn.test/y.css"></head><body><div id=x>abc</div></body>"#,
    );
    let dom = page.dom().unwrap();
    let links: alloc::vec::Vec<_> = (0..dom.nodes.len()).filter(|&n| dom.tag(n) == Some(crate::dom::Tag::Link)).collect();
    let find = |id: &str| (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(id)).unwrap();
    let x = find("x");
    assert!(page.sheet_is_readable(links[0], "https://example.test/own.css", None));
    assert!(!page.sheet_is_readable(links[0], "http://example.test/own.css", None));
    assert!(!page.sheet_is_readable(links[1], "https://cdn.test/x.css", None));
    assert!(!page.sheet_is_readable(links[1], "https://cdn.test/x.css", Some("https://other.test")));
    assert!(page.sheet_is_readable(links[1], "https://cdn.test/x.css", Some("https://example.test")));
    assert!(page.sheet_is_readable(links[1], "https://cdn.test/x.css", Some("*")));
    // Not asked for with CORS.
    assert!(!page.sheet_is_readable(links[2], "https://cdn.test/y.css", Some("*")));
    for (at, css) in [(0, "#x { width: 30px } p { color: red }"), (2, "#x { height: 9px }")] {
        let mut sheet = crate::css::parse_stylesheet(css);
        sheet.source_order = alloc::vec![links[at], usize::MAX];
        sheet.text = (at == 0).then(|| css.into());
        page.add_parsed_stylesheet(sheet);
    }
    page.relayout();
    page.execute_js(&[String::from(
        r##"
        const own = document.styleSheets[0], log = [own.cssRules.length, own.cssRules[1].selectorText];
        try { document.styleSheets[1].cssRules } catch (e) { log.push(e.name) }
        own.insertRule("#x { width: 42px }", 2);
        log.push(own.cssRules.length, document.getElementById("x").offsetWidth);
        console.log(log.join("|"));
    "##,
    )]);
    assert_eq!(page.js_console().join(" "), "2|p|SecurityError|3|42");
    assert_eq!(page.node_bounds(x).unwrap().2, 42);
    page.execute_js(&[String::from("document.styleSheets[0].deleteRule(2); console.log(document.styleSheets[0].cssRules.length)")]);
    assert_eq!(page.node_bounds(x).unwrap().2, 30);
    assert!(page.js_console().join(" ").ends_with("SecurityError|3|42 2"));
}

#[test]
fn rules_within_a_group_can_be_edited() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_html_no_js("<head><style>@media all{#y{width:20px}}</style></head><body><div id=x>a</div><div id=y>b</div></body>");
    page.execute_js(&[String::from(r##"
        const copy = (from, to) => {
            for (let i = 0; i < from.cssRules.length; i++) {
                const rule = from.cssRules.item(i);
                to.insertRule(rule.cssText, i);
                if (rule instanceof CSSGroupingRule) {
                    const made = to.cssRules[i];
                    made.deleteRule(0);
                    copy(rule, made);
                }
            }
            return to;
        };
        const sheet = new CSSStyleSheet();
        sheet.replaceSync('@media all { #x { width: 33px } } @keyframes k { from { top: 0 } to { top: 1px } }');
        const made = copy(sheet, new CSSStyleSheet());
        document.adoptedStyleSheets = [made];
        const steps = made.cssRules[1];
        console.log([made.cssRules[0].cssRules.length, steps.cssRules[1].keyText, steps.cssRules[1].type,
            steps instanceof CSSGroupingRule, made.cssRules[0] instanceof CSSMediaRule].join('|'));
        document.styleSheets[0].cssRules[0].insertRule('#y { width: 44px }', 1);
    "##)]);
    let out = page.js_console().join(" ");
    assert!(out.contains("1|100%|8|false|true"), "{out}");
    let width = |name: &str| {
        let dom = page.dom().unwrap();
        let id = (0..dom.nodes.len()).find(|&n| dom.attr(n, "id") == Some(name)).unwrap();
        page.node_bounds(id).unwrap().2
    };
    assert_eq!((width("x"), width("y")), (33, 44));
}

#[cfg(test)]
#[test]
fn rules_can_be_added_by_their_old_names() {
    let mut page = crate::WebView::new_headless(400, 300);
    page.set_html("<p id=x>x</p><script>
        const style = document.createElement('style'), log = []; document.head.append(style);
        log.push(style.sheet.addRule('#x', 'width: 30px'), style.sheet.addRule('i', 'width: 1px', 0));
        log.push(style.sheet.rules.length); style.sheet.removeRule();
        log.push(style.sheet.rules[0].selectorText);
    </script>");
    page.run_timers_with_budget(16, 8);
    page.eval_js_for_devtools("log.join() + ' ' + x.offsetWidth");
    assert_eq!(page.js_console().last().unwrap(), "< -1,-1,2,#x 30");
}
