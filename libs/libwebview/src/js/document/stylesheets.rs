//! Document-owned stylesheet metadata. Only expose external sheets recorded
//! in the last applied CSS snapshot. The text of a cross-origin sheet is only
//! exposed if its server allows it.
mod rules;
mod switching;
pub(in crate::js) use switching::style_disabled;
pub(in crate::js) use rules::rule_edited;
pub(in crate::js) use rules::{adopted_sheets_property, construct, populate_prototype, register_property};
use crate::js::lists;
use super::{element, get_bridge, native_fn, selector, JsValue, Property, Query, Vec, Vm};

pub(super) fn collection() -> JsValue {
    let list = JsValue::new_object();
    if let JsValue::Object(o) = &list {
        let mut o = o.borrow_mut();
        o.internal_tag = Some("StyleSheetList".into());
        lists::iterate_by_index(&mut o, "StyleSheetList");
        o.properties.insert(
            "length".into(),
            Property::accessor(
                Some(native_fn("get length", |vm, _| {
                    JsValue::Number(owners(vm).len() as f64)
                })),
                None,
            ),
        );
        o.set_hidden(
            "item".into(),
            native_fn("item", |vm, args| {
                let index = args.first().map_or(0, |v| v.to_number() as i64 as u32);
                index_sheet(vm, index as usize).unwrap_or(JsValue::Null)
            }),
        );
        o.set_hidden(
            "\0index".into(),
            native_fn("get index", |vm, _| {
                let Ok(index) = vm.current_property_name.parse() else {
                    return JsValue::Undefined;
                };
                index_sheet(vm, index).unwrap_or(JsValue::Undefined)
            }),
        );
    }
    list
}

// A bridge spans one worker turn. Reuse its traversal across list reads,
// invalidating it at each DOM write and when handing the document back.
fn refresh(vm: &mut Vm) {
    use super::super::{live_attribute, read_attribute, read_tag_name};
    let Some(bridge) = get_bridge(vm) else { return };
    let revision = bridge.mutations.len();
    if bridge
        .sheet_cache
        .as_ref()
        .is_some_and(|(r, _)| *r == revision)
    {
        return;
    }
    let mut ids = Vec::new();
    Query::Css(selector::Selector::new("style,link")).visit(bridge, None, |id| {
        ids.push(id);
        true
    });
    ids.retain(|&id| {
        if let JsValue::String(kind) = live_attribute(vm, id, "type") {
            if !kind.is_empty() && !kind.eq_ignore_ascii_case("text/css") {
                return false;
            }
        }
        if read_tag_name(vm, id).eq_ignore_ascii_case("style") {
            return true;
        }
        let JsValue::String(rel) = live_attribute(vm, id, "rel") else {
            return false;
        };
        if !rel
            .split_ascii_whitespace()
            .any(|token| token.eq_ignore_ascii_case("stylesheet"))
        {
            return false;
        }
        if !live_attribute(vm, id, "disabled").is_null() {
            return false;
        }
        let href = live_attribute(vm, id, "href");
        if !matches!(&href,JsValue::String(s) if !s.is_empty())
            || !href.strict_eq(&read_attribute(vm, id, "href"))
        {
            return false;
        }
        get_bridge(vm).is_some_and(|b| b.measurement.has_sheet(id))
    });
    if let Some(bridge) = get_bridge(vm) {
        bridge.sheet_cache = Some((revision, ids));
    }
}

fn owners(vm: &mut Vm) -> &[i64] {
    refresh(vm);
    get_bridge(vm)
        .and_then(|b| b.sheet_cache.as_ref())
        .map_or(&[], |(_, ids)| ids.as_slice())
}

fn index_sheet(vm: &mut Vm, index: usize) -> Option<JsValue> {
    let id = *owners(vm).get(index)?;
    let owner = element::make_element(vm, id);
    Some(associated_sheet(vm, &owner, id))
}

pub(in crate::js) fn element_sheet(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let id = element::extract_node_id_pub(&owner);
    if !owners(vm).contains(&id) && !styles_a_shadow_tree(vm, &owner, id) {
        return JsValue::Null;
    }
    associated_sheet(vm, &owner, id)
}

/// Style elements of shadow trees have a sheet too, but the document does not
/// list them.
fn styles_a_shadow_tree(vm: &mut Vm, owner: &JsValue, id: i64) -> bool {
    if !super::super::read_tag_name(vm, id).eq_ignore_ascii_case("style") {
        return false;
    }
    if let JsValue::String(kind) = super::super::live_attribute(vm, id, "type") {
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("text/css") {
            return false;
        }
    }
    vm.get_property_invoking_getter(owner, "isConnected").to_boolean()
}

/// `styleSheets` of a shadow root.
pub(in crate::js) fn shadow_sheets_property() -> Property {
    Property::accessor(Some(native_fn("get styleSheets", |vm, _| {
        let root = vm.current_this.clone();
        let find = vm.get_property_invoking_getter(&root, "querySelectorAll");
        let found = vm.call_value(&find, &[JsValue::String("style,link".into())], root);
        let mut sheets = Vec::new();
        if let JsValue::Array(found) = found {
            let found = found.borrow().values_vec();
            for owner in found {
                let sheet = vm.get_property_invoking_getter(&owner, "sheet");
                if sheet.is_object() {
                    sheets.push(sheet);
                }
            }
        }
        JsValue::new_array(sheets)
    })), None)
}

fn associated_sheet(vm: &mut Vm, owner: &JsValue, id: i64) -> JsValue {
    let cached = owner.get_property("\0sheet");
    if cached.is_object() {
        switching::follow_attribute(vm, &cached, id);
        return cached;
    }
    let sheet = JsValue::new_object();
    if let JsValue::Object(obj) = &sheet {
        let mut o = obj.borrow_mut();
        o.internal_tag = Some("CSSStyleSheet".into());
        o.set_hidden("\0ownerId".into(), JsValue::Number(id as f64));
        o.properties.insert(
            "ownerNode".into(),
            Property::accessor(
                Some(native_fn("get ownerNode", |vm, _| {
                    let id = vm.current_this.get_property("\0ownerId").to_number() as i64;
                    let resolved = get_bridge(vm)
                        .and_then(|b| b.resolve_node_id(id))
                        .map_or(id, |n| n as i64);
                    element::make_element(vm, resolved)
                })),
                None,
            ),
        );
        let href = if super::super::read_tag_name(vm, id).eq_ignore_ascii_case("link") {
            let raw = super::super::read_attribute(vm, id, "href").to_js_string();
            JsValue::String(super::super::http::resolve_request_url(vm, &raw).into())
        } else {
            JsValue::Null
        };
        rules::install(&mut o);
        switching::install_media(vm, &mut o, id);
        o.properties.insert("href".into(), Property::readonly(href));
        o.properties.insert(
            "type".into(),
            Property::readonly(JsValue::String("text/css".into())),
        );
        o.properties
            .insert("parentStyleSheet".into(), Property::readonly(JsValue::Null));
    }
    owner.set_hidden_property("\0sheet".into(), sheet.clone());
    sheet
}

#[test]
fn live_sheets_follow_insertion_and_removal_in_document_order() {
    let dom=crate::html::parse("<!doctype html><head><style id=one>p{color:blue}</style><style type=text/plain></style><link rel=icon href=logo></head><body></body>");
    let mut js = crate::js::JsRuntime::new();
    js.execute_script_sources(&dom, "https://example.test/", &[alloc::string::String::from(r#"
        const sheets = document.styleSheets;
        const first = document.querySelector('#one');
        const added = document.createElement('style');
        added.textContent = 'body { color: red }';
        const seq = [sheets.length, sheets.item(0).ownerNode === first, sheets[0] === first.sheet];
        document.head.insertBefore(added, first);
        seq.push(sheets.length, sheets[0].ownerNode === added, sheets[1].href === null);
        document.head.removeChild(first);
        seq.push(sheets.length, sheets.item(1) === null, sheets[1] === undefined, first.sheet === null);
        window.answer = seq.join(',');
    "#)]);
    let answer = js.engine.vm().get_global("window").get_property("answer");
    assert_eq!(
        answer.to_js_string(),
        "1,true,true,2,true,true,1,true,true,true"
    );
}

#[test]
fn loaded_sheet_metadata_excludes_unloaded_links_and_nested_imports() {
    let mut page = crate::WebView::new_headless(900, 547);
    page.set_url("https://example.test/");
    page.set_html_no_js(
        r#"<!doctype html><head>
        <link rel=stylesheet href="https://cdn.test/theme.css" id=loaded>
        <style>p{color:blue}</style><link rel=stylesheet href=pending.css>
        </head><body></body>"#,
    );
    let dom = page.dom().unwrap();
    let owner = (0..dom.nodes.len())
        .find(|&n| dom.attr(n, "id") == Some("loaded"))
        .unwrap();
    for path in [
        alloc::vec![owner, 0, usize::MAX],
        alloc::vec![owner, usize::MAX],
    ] {
        let mut sheet = crate::css::parse_stylesheet("main { width: 10px }");
        sheet.source_order = path;
        page.add_parsed_stylesheet(sheet);
    }
    page.relayout();
    page.execute_js(&[alloc::string::String::from(r#"
        const sheets = document.styleSheets;
        const link = document.getElementById('loaded');
        console.log(sheets.length, sheets.item(0).href, sheets[0]===link.sheet);
        try { link.sheet.cssRules; } catch (e) { console.log(e.name); }
        try { link.sheet.insertRule('p{}'); } catch (e) { console.log(e.name); }
        link.removeAttribute('rel');
        console.log(sheets.length, link.sheet===null);
    "#)]);
    assert_eq!(
        page.js_console().join(" "),
        "2 https://cdn.test/theme.css true SecurityError SecurityError 1 true"
    );
}
