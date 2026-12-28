//! Switching a sheet off and changing its media from a script
//! (CSSOM, sections 4.4 and 6.1.2).
use super::{element_sheet, native_fn, rules, JsValue, Property, Vm};
use crate::js::{live_attribute, lists, JsRuntime};
use alloc::string::String;

const DISABLED: &str = "\0disabled";
const MEDIA: &str = "\0media";
/// The text of a media list, and the attribute it was made from.
const TEXT: &str = "\0text";
const ATTRIBUTE: &str = "\0attribute";
const CHANGED: &str = "\0changed";

pub(super) fn disabled_property() -> Property {
    Property::accessor(
        Some(native_fn("get disabled", |vm, _| JsValue::Bool(is_disabled(&vm.current_this)))),
        Some(native_fn("set disabled", |vm, args| {
            let sheet = vm.current_this.clone();
            switch(vm, &sheet, args.first().is_some_and(JsValue::to_boolean));
            JsValue::Undefined
        })),
    )
}

pub(super) fn is_disabled(sheet: &JsValue) -> bool {
    sheet.get_property(DISABLED).to_boolean()
}

fn switch(vm: &mut Vm, sheet: &JsValue, off: bool) {
    if is_disabled(sheet) != off {
        sheet.set_hidden_property(DISABLED.into(), JsValue::Bool(off));
        rules::announce(vm);
    }
}

/// `disabled` of a style element stands for its sheet, not for an attribute
/// (HTML, 4.2.6). Without a sheet it is false and cannot be set.
pub(in crate::js) fn style_disabled(vm: &mut Vm, value: Option<bool>) -> JsValue {
    let sheet = element_sheet(vm, &[]);
    if let (Some(off), true) = (value, sheet.is_object()) {
        switch(vm, &sheet, off);
    }
    JsValue::Bool(sheet.is_object() && is_disabled(&sheet))
}

/// The queries of a MediaList. Its text can be changed.
pub(super) fn media_list(text: &str) -> JsValue {
    let list = JsValue::new_object();
    if let JsValue::Object(object) = &list {
        let mut media = object.borrow_mut();
        media.internal_tag = Some("MediaList".into());
        lists::iterate_by_index(&mut media, "MediaList");
        media.properties.insert("mediaText".into(), Property::accessor(
            Some(native_fn("get mediaText", |vm, _| vm.current_this.get_property(TEXT))),
            Some(native_fn("set mediaText", |vm, args| {
                let text = args.first().map(JsValue::to_js_string).unwrap_or_default();
                let list = vm.current_this.clone();
                change(vm, &list, &text)
            })),
        ));
        media.set_hidden("item".into(), native_fn("item", |vm, args| {
            match vm.current_this.get_property(&alloc::format!("{}", rules::index(args.first()))) {
                query @ JsValue::String(_) => query,
                _ => JsValue::Null,
            }
        }));
        media.set_hidden("appendMedium".into(), native_fn("appendMedium", |vm, args| edit(vm, args, true)));
        media.set_hidden("deleteMedium".into(), native_fn("deleteMedium", |vm, args| edit(vm, args, false)));
    }
    fill(&list, text);
    list
}

fn queries(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').map(str::trim).filter(|query| !query.is_empty())
}

fn fill(list: &JsValue, text: &str) {
    let old = list.get_property("length").to_number() as usize;
    let mut count = 0;
    for query in queries(text) {
        list.set_hidden_property(alloc::format!("{count}"), JsValue::String(query.into()));
        count += 1;
    }
    for gone in count..old {
        list.delete_property(&alloc::format!("{gone}"));
    }
    list.set_hidden_property("length".into(), JsValue::Number(count as f64));
    list.set_hidden_property(TEXT.into(), JsValue::String(text.trim().into()));
}

fn change(vm: &mut Vm, list: &JsValue, text: &str) -> JsValue {
    fill(list, text);
    list.set_hidden_property(CHANGED.into(), JsValue::Bool(true));
    rules::announce(vm);
    JsValue::Undefined
}

fn edit(vm: &mut Vm, args: &[JsValue], add: bool) -> JsValue {
    let list = vm.current_this.clone();
    let wanted = args.first().map(JsValue::to_js_string).unwrap_or_default();
    let text = list.get_property(TEXT).to_js_string();
    let mut kept: alloc::vec::Vec<&str> = queries(&text).filter(|query| !query.eq_ignore_ascii_case(wanted.trim())).collect();
    if add {
        kept.push(wanted.trim());
    }
    change(vm, &list, &kept.join(", "))
}

/// `media` of a sheet. Assigning a text sets the text of the list.
pub(super) fn install_media(vm: &mut Vm, sheet: &mut libjs::value::JsObject, id: i64) {
    let text = attribute(vm, id);
    let list = media_list(&text);
    list.set_hidden_property(ATTRIBUTE.into(), JsValue::String(text.into()));
    sheet.set_hidden(MEDIA.into(), list);
    sheet.properties.insert("media".into(), Property::accessor(
        Some(native_fn("get media", |vm, _| vm.current_this.get_property(MEDIA))),
        Some(native_fn("set media", |vm, args| {
            let text = args.first().map(JsValue::to_js_string).unwrap_or_default();
            let list = vm.current_this.get_property(MEDIA);
            change(vm, &list, &text)
        })),
    ));
}

fn attribute(vm: &mut Vm, id: i64) -> String {
    match live_attribute(vm, id, "media") {
        JsValue::String(text) => String::from(&*text),
        _ => String::new(),
    }
}

/// A new `media` attribute replaces what a script had put into the list.
pub(super) fn follow_attribute(vm: &mut Vm, sheet: &JsValue, id: i64) {
    let text = attribute(vm, id);
    let list = sheet.get_property(MEDIA);
    if !matches!(list.get_property(ATTRIBUTE), JsValue::String(old) if *old == *text) {
        fill(&list, &text);
        list.set_hidden_property(ATTRIBUTE.into(), JsValue::String(text.into()));
        list.set_hidden_property(CHANGED.into(), JsValue::Bool(false));
    }
}

impl JsRuntime {
    /// The media of a sheet if a script changed it or switched the sheet off.
    pub(crate) fn sheet_media(&self, id: usize, attribute: &str) -> Option<String> {
        let sheet = self.element_wrappers.get(&(id as i64))?.get_property("\0sheet");
        if is_disabled(&sheet) {
            return Some("not all".into());
        }
        let list = sheet.get_property(MEDIA);
        let current = list.get_property(CHANGED).to_boolean()
            && matches!(list.get_property(ATTRIBUTE), JsValue::String(text) if *text == *attribute);
        current.then(|| list.get_property(TEXT).to_js_string())
    }
}

#[test]
fn scripts_switch_sheets_off_and_change_their_media() {
    let mut page = crate::WebView::new_headless(500, 300);
    page.set_html("<style id=s>p{color:rgb(1,0,0)}</style><style id=t media='(max-width:9px)'>p{color:rgb(2,0,0)}</style><p>x</p>");
    page.execute_js(&[String::from("
        const s=document.getElementById('s'),t=document.getElementById('t'),log=[];
        const note=()=>log.push(getComputedStyle(document.querySelector('p')).color.slice(4,5));
        const each=(...steps)=>steps.forEach(step=>{step();note()});
        each(()=>{},()=>s.sheet.disabled=true,()=>s.sheet.disabled=false,()=>s.disabled=true,()=>s.disabled=false,
            ()=>t.sheet.media.mediaText='all',()=>t.sheet.media='print',()=>t.sheet.media.appendMedium('screen'),
            ()=>t.sheet.media.deleteMedium('SCREEN'),()=>t.media='screen',()=>t.sheet.disabled=true);
        log.push(t.disabled,t.hasAttribute('disabled'),t.media,t.sheet.media.mediaText,t.sheet.media.length,
            document.createElement('style').disabled);
        const made=new CSSStyleSheet;made.replaceSync('p{color:rgb(3,0,0)}');document.adoptedStyleSheets=[made];
        each(()=>{},()=>made.disabled=true);console.log(log.join())")]);
    assert_eq!(page.js_console().last().map(String::as_str),
        Some("1,0,1,0,1,2,1,2,1,2,1,true,false,screen,screen,1,false,3,1"));
    page.relayout();
    let dom = page.dom().unwrap();
    let text = (0..dom.nodes.len()).find(|&n| dom.tag(n) == Some(crate::dom::Tag::P)).unwrap();
    assert_eq!(page.resolved_styles_cache[text].color, 0xff010000);
}
